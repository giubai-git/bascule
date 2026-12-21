// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Robustness of every reader of outside data, by generated inputs (proptest).
//!
//! Each reader gets arbitrary bytes, arbitrary JSON and JSON built from the keys it knows, and
//! must never panic; what it keeps must meet its own rules (bounds, cleaned text, allowed links),
//! and what it writes must read back the same. The daemon runs without root privileges, but a
//! panic would still stop it (`panic = "abort"`) until systemd restarts it.

use proptest::collection::{btree_map, vec};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

use crate::detect::{self, tests::make_pe};
use crate::release::{
    self, CATEGORIES, MAX_DESCRIPTION_BYTES, MAX_NOTE_BYTES, MAX_NOTES, MAX_VERSION_LEN, MAX_VERSIONS,
    MIN_MAX_DEFERRAL, RELEASE_FORMAT,
};
use crate::settings;
use crate::state::{self as st, LoadProblem};
use crate::time::RefTime;

/// Keys the readers know, so that generated objects reach past the first checks.
const KEYS: &[&str] = &[
    // release file
    "versions",
    "version",
    "notes",
    "title",
    "description",
    "category",
    "url",
    "detailsUrl",
    "maxDeferral",
    // bootctl
    "isDefault",
    "path",
    "options",
    "linux",
    "initrd",
    "type",
    // configuration
    "daemon",
    "ui",
    "system",
    "max-deferral",
    "active-hours-start",
    "active-hours-end",
    "kiosk-user",
    "allowed-url-prefixes",
    "product-name",
    "esp-path",
    "boot-loader",
    "tpm-check",
    // state files
    "format",
    "targets",
    "boot",
    "entries",
    "in_progress",
    "first_seen",
];

/// Texts that matter to the readers: links, store paths, invisible and bidirectional characters.
fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        any::<String>(),
        "[a-z0-9 ./:-]{0,40}",
        Just("https://intranet.example.org/notes".to_owned()),
        Just("www.example.org/".to_owned()),
        Just("\u{202E}secret\u{200B}".to_owned()),
        Just("init=/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-nixos-system-x/init".to_owned()),
        Just("../../etc".to_owned()),
        Just("security".to_owned()),
        // Past the length limits (300 bytes for a title, 1000 for a description)
        "[a-zA-Z ]{280,1100}",
    ]
}

fn key() -> impl Strategy<Value = String> {
    prop_oneof![3 => proptest::sample::select(KEYS).prop_map(str::to_owned), 1 => "[a-z-]{1,12}"]
}

/// A JSON scalar: numbers around the bounds of the settings, texts, booleans, null.
fn scalar() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        (-10i64..100_000).prop_map(Value::from),
        prop_oneof![Just(-1i64), Just(0), Just(23), Just(24), Just(5_184_000), Just(5_184_001), Just(i64::MAX)]
            .prop_map(Value::from),
        any::<f64>().prop_map(Value::from),
        text().prop_map(Value::from),
    ]
}

/// Any JSON value, a few levels deep.
fn json_value() -> impl Strategy<Value = Value> {
    scalar().prop_recursive(4, 48, 6, |inner| {
        prop_oneof![
            vec(inner.clone(), 0..6).prop_map(Value::Array),
            btree_map(key(), inner, 0..6).prop_map(|m| Value::Object(m.into_iter().collect::<Map<_, _>>())),
        ]
    })
}

/// A release file shaped like a real one, with any values in it.
fn release_file() -> impl Strategy<Value = Vec<u8>> {
    let note = prop_oneof![
        text().prop_map(Value::from),
        (text(), text(), text(), text())
            .prop_map(|(t, d, c, u)| json!({"title": t, "description": d, "category": c, "url": u})),
        json_value(),
    ];
    let version = prop_oneof![
        3 => (prop_oneof![text(), "[a-z0-9.-]{1,8}"], vec(note, 0..14), text(), any::<i64>())
            .prop_map(|(version, notes, url, md)| json!({"version": version, "notes": notes, "detailsUrl": url, "maxDeferral": md})),
        1 => json_value(),
    ];
    let format = prop_oneof![4 => Just(Value::from(RELEASE_FORMAT)), 1 => scalar()];
    (format, vec(version, 0..14))
        .prop_map(|(format, versions)| json!({"format": format, "versions": versions}))
        .prop_map(|v| serde_json::to_vec(&v).unwrap_or_default())
}

/// A section of the configuration: its own keys, with any values.
fn section(keys: &'static [&'static str]) -> impl Strategy<Value = Value> {
    let value = prop_oneof![4 => scalar(), 1 => json_value()];
    btree_map(proptest::sample::select(keys).prop_map(str::to_owned), value, 0..keys.len())
        .prop_map(|m| Value::Object(m.into_iter().collect()))
}

/// Bytes of a JSON value, or arbitrary bytes.
fn input() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        3 => json_value().prop_map(|v| serde_json::to_vec(&v).unwrap_or_default()),
        1 => vec(any::<u8>(), 0..512),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn release_file_keeps_only_what_its_rules_allow(data in prop_oneof![input(), release_file()]) {
        let prefixes = vec!["https://intranet.example.org/".to_owned()];
        let r = release::parse(&data, &prefixes);
        prop_assert!(r.versions.len() <= MAX_VERSIONS);
        for (k, v) in r.versions.iter().enumerate() {
            prop_assert!(!v.version.is_empty() && v.version.len() <= MAX_VERSION_LEN);
            prop_assert_eq!(r.position(&v.version), Some(k)); // all different
            prop_assert!(v.details_url.is_empty() || v.details_url.starts_with(&prefixes[0]));
            prop_assert!(v.max_deferral == 0 || v.max_deferral >= MIN_MAX_DEFERRAL);
            prop_assert!(v.notes.len() <= MAX_NOTES);
        }
        for n in r.versions.iter().flat_map(|v| &v.notes) {
            prop_assert!(!n.title.is_empty() && n.title.len() <= MAX_NOTE_BYTES);
            prop_assert!(n.description.len() <= MAX_DESCRIPTION_BYTES);
            prop_assert_eq!(&release::clean_text(&n.title), &n.title);
            prop_assert_eq!(&release::clean_text(&n.description), &n.description);
            prop_assert!(!release::contains_link(&n.title) && !release::contains_link(&n.description));
            prop_assert!(n.url.is_empty() || n.url.starts_with(&prefixes[0]));
            prop_assert!(n.category.is_empty() || CATEGORIES.contains(&n.category.as_str()));
        }
    }

    #[test]
    fn cleaned_text_is_clean_and_stable(s in text()) {
        let once = release::clean_text(&s);
        prop_assert_eq!(&release::clean_text(&once), &once);
        let invisible = ['\u{202E}', '\u{200B}'];
        prop_assert!(once.chars().all(|c| !c.is_control() && !invisible.contains(&c)), "{:?}", once);
        prop_assert!(!once.starts_with(' ') && !once.ends_with(' ') && !once.contains("  "));
    }

    #[test]
    fn allowed_links_are_https_under_a_prefix(url in text()) {
        let prefixes = vec!["https://intranet.example.org/".to_owned()];
        let v = release::validate_url(&url, &prefixes);
        prop_assert!(v.is_empty() || (v.starts_with(&prefixes[0]) && !v.contains(char::is_whitespace)));
    }

    #[test]
    fn bootctl_output_never_panics(data in input()) {
        let out = String::from_utf8_lossy(&data);
        if let Ok(entry) = detect::parse_bootctl(&out) {
            let root = tempfile::tempdir().unwrap();
            let _ = detect::target_from_entry(&entry, "/boot", root.path().to_str().unwrap());
        }
    }

    #[test]
    fn generation_read_from_a_command_line_is_in_the_store(cmdline in text()) {
        if let Ok(system) = detect::system_from_cmdline(&cmdline) {
            // One name directly in the store (a name may hold dots: no other path is reached)
            let name = system.strip_prefix("/nix/store/");
            prop_assert!(name.is_some_and(|n| !n.contains('/') && n.contains("-nixos-system-")));
        }
    }

    #[test]
    fn damaged_boot_images_are_refused_without_panic(
        flips in vec((0usize..400, any::<u8>()), 0..8),
        tail in vec(any::<u8>(), 0..64),
    ) {
        // A valid image, then bytes overwritten anywhere in its headers, and garbage appended
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.efi");
        make_pe(&path, &[(".linux", b"kernel"), (".cmdline", b"init=/nix/store/x/init")]);
        let mut data = std::fs::read(&path).unwrap();
        for (at, byte) in flips {
            if at < data.len() {
                data[at] = byte;
            }
        }
        data.extend(tail);
        std::fs::write(&path, &data).unwrap();
        if let Ok(sections) = detect::read_pe_sections(path.to_str().unwrap(), &[".linux", ".cmdline"]) {
            for content in sections.values() {
                prop_assert!(content.len() <= data.len());
            }
        }
    }

    #[test]
    fn settings_never_leave_their_bounds_and_read_back_the_same(
        daemon in prop_oneof![json_value(), section(&["max-deferral", "warning-delay", "active-hours-start", "active-hours-end", "allow-user-schedule", "opportunistic-random-delay", "absence-grace", "enforce", "max-extension", "kiosk-user", "allowed-url-prefixes"])],
        ui in prop_oneof![json_value(), section(&["reminder-interval", "product-name"])],
        system in prop_oneof![json_value(), section(&["esp-path", "boot-loader", "tpm-check", "pcrlock-dir", "pcrlock-policy", "pcrlock-unit"])],
    ) {
        let file = json!({"version": 1, "daemon": daemon, "ui": ui, "system": system});
        let (s, _problems) = settings::parse(Some(&serde_json::to_vec(&file).unwrap()));
        prop_assert!(s.active_hours_start <= s.active_hours_end);
        prop_assert!((0..=23).contains(&s.active_hours_start) && (0..=24).contains(&s.active_hours_end));
        prop_assert!((60..=4 * 3600).contains(&s.warning_delay));
        // What the daemon reports (event config, basculectl config) is a valid file of the same settings
        let mut again = settings::as_json(&s);
        again["version"] = json!(1);
        let (s2, problems) = settings::parse(Some(&serde_json::to_vec(&again).unwrap()));
        prop_assert_eq!(&s2, &s);
        prop_assert!(problems.is_empty(), "{:?}", problems);
    }

    #[test]
    fn state_files_read_anything_and_read_back_what_they_write(state in input(), history in input()) {
        let dir = tempfile::tempdir().unwrap();
        let (sp, hp) = (dir.path().join("state.json"), dir.path().join("history.json"));
        std::fs::write(&sp, &state).unwrap();
        std::fs::write(&hp, &history).unwrap();
        let mut s = st::load_state(&sp, RefTime::from_secs(1_797_000_000));
        let mut h = st::load_history(&hp);
        prop_assert!(h.entries.len() <= st::MAX_HISTORY);
        prop_assert!(matches!(s.reset_reason, None | Some(LoadProblem::Unreadable | LoadProblem::Format(_))));
        // Written by the daemon, read again: the same content (the reset reason is not saved)
        st::write_atomic(&sp, &serde_json::to_vec(&st::state_to_json(&s)).unwrap()).unwrap();
        st::write_atomic(&hp, &serde_json::to_vec(&st::history_to_json(&h)).unwrap()).unwrap();
        (s.reset_reason, h.reset_reason) = (None, None);
        prop_assert_eq!(st::load_state(&sp, RefTime::NONE), s);
        prop_assert_eq!(st::load_history(&hp), h);
    }
}
