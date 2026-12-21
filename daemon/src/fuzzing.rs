// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Entry points of the fuzz targets (`fuzz/`, built by `cargo fuzz` with `--cfg fuzzing`).
//!
//! Each one gives bytes from the fuzzer to a reader of outside data, as the daemon does, and checks
//! what the reader keeps against its own rules. A panic, a failed check or a memory error found by
//! the sanitizer is a finding. The same rules are checked with generated inputs by
//! `src/robustness.rs`, at every `cargo test`.

// Each entry point panics on a broken rule: that is how a fuzz target reports a finding
#![allow(clippy::missing_panics_doc)]

use std::io::Cursor;

use crate::release::{
    self, CATEGORIES, MAX_DESCRIPTION_BYTES, MAX_NOTE_BYTES, MAX_NOTES, MAX_VERSION_LEN, MAX_VERSIONS,
};
use crate::{detect, settings, state};

/// Allowed prefix of the links, as an administrator would set it.
const PREFIX: &str = "https://intranet.example.org/";

/// Release file of a generation (`etc/bascule/release.json`).
pub fn release_file(data: &[u8]) {
    let r = release::parse(data, &[PREFIX.to_owned()]);
    assert!(r.versions.len() <= MAX_VERSIONS);
    for (k, v) in r.versions.iter().enumerate() {
        assert!(!v.version.is_empty() && v.version.len() <= MAX_VERSION_LEN);
        assert_eq!(r.position(&v.version), Some(k)); // all different
        assert!(v.details_url.is_empty() || v.details_url.starts_with(PREFIX));
        assert!(v.notes.len() <= MAX_NOTES);
    }
    for n in r.versions.iter().flat_map(|v| &v.notes) {
        assert!(!n.title.is_empty() && n.title.len() <= MAX_NOTE_BYTES);
        assert!(n.description.len() <= MAX_DESCRIPTION_BYTES);
        assert_eq!(release::clean_text(&n.title), n.title);
        assert!(!release::contains_link(&n.title) && !release::contains_link(&n.description));
        assert!(n.url.is_empty() || n.url.starts_with(PREFIX));
        assert!(n.category.is_empty() || CATEGORIES.contains(&n.category.as_str()));
    }
}

/// Output of `bootctl --json=short list`, then the kernel command line of the entry.
pub fn bootctl(data: &[u8]) {
    let text = String::from_utf8_lossy(data);
    let _ = detect::parse_bootctl(&text);
    if let Ok(system) = detect::system_from_cmdline(&text) {
        // One name directly in the store: no other path can be reached from it ("..": a name)
        let name = system.strip_prefix("/nix/store/").expect("generation outside the store");
        assert!(!name.contains('/') && name.contains("-nixos-system-"));
    }
}

/// Unified kernel image (UKI) or lanzaboote stub: sections of a PE image.
pub fn boot_image(data: &[u8]) {
    let size = data.len() as u64;
    if let Ok(sections) = detect::pe_sections(Cursor::new(data), size, &[".linux", ".cmdline", ".osrel"]) {
        for content in sections.values() {
            assert!(content.len() <= data.len());
            let _ = detect::decode_section(content);
        }
    }
}

/// Configuration written by the NixOS module (`/etc/bascule/config.json`).
pub fn configuration(data: &[u8]) {
    let (s, _problems) = settings::parse(Some(data));
    assert!(s.active_hours_start <= s.active_hours_end);
    // What the daemon reports is a valid configuration of the same settings
    let mut again = settings::as_json(&s);
    again["version"] = serde_json::json!(1);
    let (s2, problems) = settings::parse(Some(&serde_json::to_vec(&again).expect("JSON of the settings")));
    assert_eq!(s2, s);
    assert_eq!(problems, Vec::<String>::new(), "faulty key in a configuration written by the daemon");
}

/// State and history files of the daemon (`/var/lib/bascule`), read back after a write.
pub fn state_files(data: &[u8]) {
    if let Ok(s) = state::state_from_bytes(data) {
        let written = serde_json::to_vec(&state::state_to_json(&s)).expect("JSON of the state");
        assert_eq!(state::state_from_bytes(&written).ok(), Some(s));
    }
    if let Ok(h) = state::history_from_bytes(data) {
        assert!(h.entries.len() <= state::MAX_HISTORY);
        let written = serde_json::to_vec(&state::history_to_json(&h)).expect("JSON of the history");
        assert_eq!(state::history_from_bytes(&written).ok(), Some(h));
    }
}
