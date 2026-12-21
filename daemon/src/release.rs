// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Release file (`etc/bascule/release.json` of each generation): the version log, its
//! reading and cleaning, what a target announces, the notes of the history (§3.12, §3.6).
//!
//! The content comes from the repository (unsigned): everything is validated again here,
//! on top of the Nix assertions. Nothing is interpreted as markup.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use unicode_general_category::{GeneralCategory, get_general_category};

/// Notes kept per version, and shown for an update or a history entry, at most.
pub(crate) const MAX_NOTES: usize = 10;
/// Versions kept from the log of a generation, at most.
pub(crate) const MAX_VERSIONS: usize = 10;
/// Format of the release file.
pub(crate) const RELEASE_FORMAT: i64 = 1;
/// Title of a note (the whole note in the short form).
pub(crate) const MAX_NOTE_BYTES: usize = 300;
/// Description of a note, at most.
pub(crate) const MAX_DESCRIPTION_BYTES: usize = 1000;
/// Categories of a note, in the order of the window; any other value is ignored.
pub(crate) const CATEGORIES: [&str; 5] = ["new", "improvement", "fix", "security", "removed"];
/// Length of a version, at most.
pub(crate) const MAX_VERSION_LEN: usize = 32;
/// Length of a link, at most.
pub(crate) const MAX_URL_LEN: usize = 512;
/// Larger release files are ignored.
pub(crate) const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Release file, relative to the generation.
pub(crate) const RELEASE_FILE: &str = "etc/bascule/release.json";
/// Smaller security deadlines are ignored.
pub(crate) const MIN_MAX_DEFERRAL: i64 = 3600;

/// One entry of what's new: a title, and optionally a description, a category and a link.
///
/// In the release file, a plain string when it has a title only (short form), otherwise
/// an object.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "NoteRepr", into = "NoteRepr")]
pub(crate) struct Note {
    /// Title (plain text).
    pub(crate) title: String,
    /// Explanation under the title (may be empty).
    pub(crate) description: String,
    /// Category among `CATEGORIES` (may be empty).
    pub(crate) category: String,
    /// "Learn more" link, already checked (may be empty).
    pub(crate) url: String,
}

impl Note {
    /// Note with a title only.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn short(title: &str) -> Self {
        Note { title: title.to_owned(), ..Default::default() }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum NoteRepr {
    Short(String),
    Full {
        title: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        description: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        category: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        url: String,
    },
}

impl From<NoteRepr> for Note {
    fn from(r: NoteRepr) -> Self {
        match r {
            NoteRepr::Short(title) => Note { title, ..Default::default() },
            NoteRepr::Full { title, description, category, url } => Note { title, description, category, url },
        }
    }
}

impl From<Note> for NoteRepr {
    fn from(n: Note) -> Self {
        if n.description.is_empty() && n.category.is_empty() && n.url.is_empty() {
            NoteRepr::Short(n.title)
        } else {
            NoteRepr::Full { title: n.title, description: n.description, category: n.category, url: n.url }
        }
    }
}

/// Adds a note unless one with the same title is already there.
pub(crate) fn push_unique(list: &mut Vec<Note>, note: &Note) {
    if !list.iter().any(|n| n.title == note.title) {
        list.push(note.clone());
    }
}

/// Titles only (notifications, clients that only know the short form).
#[must_use]
pub(crate) fn titles(notes: &[Note]) -> Vec<String> {
    notes.iter().map(|n| n.title.clone()).collect()
}

/// One version of the log, cleaned and checked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LogEntry {
    /// Displayed version (never empty).
    pub(crate) version: String,
    /// What's new.
    pub(crate) notes: Vec<Note>,
    /// "Learn more" link of the version, already checked (may be empty).
    pub(crate) details_url: String,
    /// 0 = no shortened deadline.
    pub(crate) max_deferral: i64,
}

/// Version log of a generation, newest first, cleaned and checked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Release {
    /// Versions, newest first, all different.
    pub(crate) versions: Vec<LogEntry>,
    /// A link was refused (event `invalid-url`).
    pub(crate) url_rejected: bool,
}

/// Removed characters: control (Cc), format and bidirectional (Cf), private use (Co).
fn removed(c: char) -> bool {
    matches!(
        get_general_category(c),
        GeneralCategory::Control | GeneralCategory::Format | GeneralCategory::PrivateUse | GeneralCategory::Surrogate
    )
}

/// Removes control, bidirectional, invisible and private use characters.
#[must_use]
pub(crate) fn clean_text(text: &str) -> String {
    let kept: String = text.chars().filter(|&c| !removed(c)).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_utf8(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].trim_end().to_owned()
}

fn version_ok(v: &str) -> bool {
    (1..=MAX_VERSION_LEN).contains(&v.len()) && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// Normalized URL if allowed, otherwise an empty string.
///
/// https only, no credentials (`user@`), no port, no space or invisible character;
/// lower-case scheme and host; an allowed prefix is required.
#[must_use]
pub(crate) fn validate_url(url: &str, allowed_prefixes: &[String]) -> String {
    if url.is_empty() || url.len() > MAX_URL_LEN || allowed_prefixes.is_empty() {
        return String::new();
    }
    if url.chars().any(|c| removed(c) || c.is_whitespace()) {
        return String::new();
    }
    let Some(scheme_end) = url.find("://") else {
        return String::new();
    };
    if !url[..scheme_end].eq_ignore_ascii_case("https") {
        return String::new();
    }
    let rest = &url[scheme_end + 3..];
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(host_end);
    if host.is_empty() || host.contains(['@', ':', '[', ']']) {
        return String::new();
    }
    let tail = if tail.starts_with('/') { tail.to_owned() } else { format!("/{tail}") };
    let normalized = format!("https://{}{}", host.to_lowercase(), tail);
    if allowed_prefixes.iter().any(|p| normalized.starts_with(p.as_str())) { normalized } else { String::new() }
}

/// What GNOME Shell turns into a clickable link in a notification body
/// (`Util.findUrls`: `scheme://`, `www.`, `domain.tld/`). A note containing one would
/// bypass the allowed prefixes: it is dropped (link: `detailsUrl` only).
static LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:https?|ftp)://|www\d{0,3}\.|(?:[a-z0-9-]+\.)+[a-z]{2,4}/").expect("pattern"));

/// Would GNOME Shell make a link of this text?
pub(crate) fn contains_link(text: &str) -> bool {
    LINK_RE.is_match(text)
}

/// Notes of a version: cleaned, without links in the text, without duplicates by title.
/// True: a note or a link was refused.
fn parse_notes(list: &[Value], allowed_prefixes: &[String]) -> (Vec<Note>, bool) {
    let mut notes: Vec<Note> = Vec::new();
    let mut rejected = false;
    for item in list {
        let field = |k: &str| item.get(k).and_then(Value::as_str).unwrap_or("");
        let (title, description, category, url_raw) = match item {
            Value::String(s) => (s.as_str(), "", "", ""),
            Value::Object(_) => (field("title"), field("description"), field("category"), field("url")),
            _ => continue,
        };
        let title = truncate_utf8(&clean_text(title), MAX_NOTE_BYTES);
        let description = truncate_utf8(&clean_text(description), MAX_DESCRIPTION_BYTES);
        if title.is_empty() {
            continue;
        }
        if contains_link(&title) || contains_link(&description) {
            rejected = true;
            continue;
        }
        // A refused link is dropped, the note is kept
        let url = validate_url(url_raw, allowed_prefixes);
        rejected |= !url_raw.is_empty() && url.is_empty();
        let category = if CATEGORIES.contains(&category) { category.to_owned() } else { String::new() };
        push_unique(&mut notes, &Note { title, description, category, url });
        if notes.len() == MAX_NOTES {
            break;
        }
    }
    (notes, rejected)
}

/// One entry of `versions`; `None` without a valid version. True: a link was refused.
fn parse_version(raw: &Value, allowed_prefixes: &[String]) -> (Option<LogEntry>, bool) {
    let Some(version) = raw.get("version").and_then(Value::as_str).filter(|v| version_ok(v)) else {
        return (None, false);
    };
    let list = raw.get("notes").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let (notes, notes_rejected) = parse_notes(list, allowed_prefixes);
    let url_raw = raw.get("detailsUrl").and_then(Value::as_str).unwrap_or("");
    let details_url = validate_url(url_raw, allowed_prefixes);
    let rejected = notes_rejected || (!url_raw.is_empty() && details_url.is_empty());
    let max_deferral = raw.get("maxDeferral").and_then(Value::as_i64).filter(|&m| m >= MIN_MAX_DEFERRAL).unwrap_or(0);
    (Some(LogEntry { version: version.to_owned(), notes, details_url, max_deferral }), rejected)
}

/// Reads a release file. A missing, unreadable or invalid file, of another format or without
/// `versions`, gives an empty log; an entry without a valid version, or repeating one, is skipped.
pub(crate) fn parse(data: &[u8], allowed_prefixes: &[String]) -> Release {
    if data.is_empty() || data.len() as u64 > MAX_FILE_BYTES {
        return Release::default();
    }
    let Ok(Value::Object(raw)) = serde_json::from_slice::<Value>(data) else {
        return Release::default();
    };
    if raw.get("format").and_then(Value::as_i64) != Some(RELEASE_FORMAT) {
        return Release::default();
    }
    let mut log = Release::default();
    for item in raw.get("versions").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
        let (version, rejected) = parse_version(item, allowed_prefixes);
        log.url_rejected |= rejected;
        if let Some(v) = version.filter(|v| log.position(&v.version).is_none()) {
            log.versions.push(v);
            if log.versions.len() == MAX_VERSIONS {
                break;
            }
        }
    }
    log
}

/// Notes of several versions, newest version first, without duplicates by title, `MAX_NOTES` at most.
#[must_use]
pub(crate) fn merged_notes(versions: &[LogEntry]) -> Vec<Note> {
    let mut notes: Vec<Note> = Vec::new();
    for note in versions.iter().flat_map(|v| &v.notes) {
        push_unique(&mut notes, note);
    }
    notes.truncate(MAX_NOTES);
    notes
}

impl Release {
    /// Newest version of the log (empty if none): the version of the generation.
    #[must_use]
    pub(crate) fn version(&self) -> &str {
        self.versions.first().map_or("", |v| v.version.as_str())
    }

    /// Place of a version in the log (0: newest).
    #[must_use]
    pub(crate) fn position(&self, version: &str) -> Option<usize> {
        self.versions.iter().position(|v| v.version == version)
    }

    /// Versions this log announces to a computer that booted `booted`: those placed before the
    /// first version also in `booted` (all of them if none is).
    #[must_use]
    pub(crate) fn announced(&self, booted: &Release) -> &[LogEntry] {
        let known = self.versions.iter().position(|v| booted.position(&v.version).is_some());
        &self.versions[..known.unwrap_or(self.versions.len())]
    }

    /// Security deadline of a generation detected while `booted` runs: the smallest
    /// `maxDeferral` of the versions it announces (0: none).
    #[must_use]
    pub(crate) fn max_deferral(&self, booted: &Release) -> i64 {
        self.announced(booted).iter().map(|v| v.max_deferral).filter(|&m| m > 0).min().unwrap_or(0)
    }

    /// Notes of a history entry of version `version`, the previous entry having version
    /// `previous`, read from this log (that of the booted system): the versions more recent
    /// than `previous` up to `version` included; `previous` missing or not in the log: those
    /// of `version` only; `version` not in the log or not more recent than `previous`: none.
    #[must_use]
    pub(crate) fn history_notes(&self, version: &str, previous: Option<&str>) -> Vec<Note> {
        let Some(at) = self.position(version) else {
            return Vec::new();
        };
        match previous.and_then(|p| self.position(p)) {
            Some(prev) if prev <= at => Vec::new(),
            Some(prev) => merged_notes(&self.versions[at..prev]),
            None => merged_notes(&self.versions[at..=at]),
        }
    }
}

/// Content of the D-Bus property `Release`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Synthesis {
    /// Version of the target.
    pub(crate) version: String,
    /// At least one version is announced.
    pub(crate) announce: bool,
    /// Notes of the announced versions.
    pub(crate) notes: Vec<Note>,
    /// "Learn more" link of the target.
    pub(crate) details_url: String,
    /// A pending generation has a security deadline.
    pub(crate) security: bool,
}

/// Content of the `Release` property: what the target announces to the booted system;
/// `security`: a pending generation has a security deadline.
#[must_use]
pub(crate) fn synthesis(target: &Release, booted: &Release, security: bool) -> Synthesis {
    let announced = target.announced(booted);
    Synthesis {
        version: target.version().to_owned(),
        announce: !announced.is_empty(),
        notes: merged_notes(announced),
        details_url: target.versions.first().map(|v| v.details_url.clone()).unwrap_or_default(),
        security,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn prefixes() -> Vec<String> {
        vec!["https://intranet.example.org/".into()]
    }

    /// Release file with these versions (format of the module).
    pub(crate) fn file(versions: &Value) -> Vec<u8> {
        serde_json::json!({ "format": RELEASE_FORMAT, "versions": versions }).to_string().into_bytes()
    }

    /// Log of versions with short notes, newest first: (version, notes, maxDeferral).
    pub(crate) fn log(versions: &[(&str, &[&str], i64)]) -> Release {
        Release {
            versions: versions
                .iter()
                .map(|(v, notes, md)| LogEntry {
                    version: (*v).to_owned(),
                    notes: notes.iter().map(|s| Note::short(s)).collect(),
                    details_url: String::new(),
                    max_deferral: *md,
                })
                .collect(),
            url_rejected: false,
        }
    }

    /// The one version of a log read from one entry.
    fn one(entry: &Value) -> LogEntry {
        let r = parse(&file(&serde_json::json!([entry])), &prefixes());
        assert_eq!(r.versions.len(), 1, "{entry}");
        r.versions[0].clone()
    }

    #[test]
    fn notes_with_link_dropped() {
        for t in ["See https://example.org", "see www.example.org", "see example.org/page", "FTP://x"] {
            assert!(contains_link(t), "{t}");
        }
        for t in ["Teams: direct links", "Version 2.5", "Files .odt and .docx", "Firefox 140.0"] {
            assert!(!contains_link(t), "{t}");
        }
        let r = parse(
            &file(&serde_json::json!([{"version": "1", "notes": ["New wallpaper", "See https://trap.example/x"]}])),
            &[],
        );
        assert_eq!(titles(&r.versions[0].notes), ["New wallpaper"]);
        assert!(r.url_rejected);
    }

    #[test]
    fn complete_release() {
        let data = file(&serde_json::json!([
            {"version": "2026.12.21", "notes": ["Teams: direct links", "Teams: direct links", "B"],
             "detailsUrl": "https://intranet.example.org/whats-new/2026.12.21", "maxDeferral": 86400},
            {"version": "2026.12.12", "notes": ["A"]},
        ]));
        let r = parse(&data, &prefixes());
        assert_eq!(r.version(), "2026.12.21");
        let v = &r.versions[0];
        assert_eq!(titles(&v.notes), ["Teams: direct links", "B"]);
        assert_eq!(v.details_url, "https://intranet.example.org/whats-new/2026.12.21");
        assert_eq!(v.max_deferral, 86400);
        assert_eq!(r.versions[1].version, "2026.12.12");
        assert!(!r.url_rejected);
    }

    #[test]
    fn invalid_or_missing_release() {
        assert_eq!(parse(b"", &prefixes()), Release::default());
        assert_eq!(parse(b"[1]", &prefixes()), Release::default());
        // Former form (no format, no versions) and another format: empty log
        assert_eq!(parse(br#"{"version": "1", "notes": ["A"]}"#, &prefixes()), Release::default());
        assert_eq!(parse(br#"{"format": 2, "versions": [{"version": "1"}]}"#, &prefixes()), Release::default());
        assert_eq!(parse(br#"{"format": 1, "versions": {}}"#, &prefixes()), Release::default());
        // Entries without a valid version skipped, a repeated version keeps the first
        let r = parse(
            &file(&serde_json::json!([{"version": "a b"}, {"notes": ["x"]}, 3, {"version": "2", "notes": ["first"]},
                                       {"version": "2", "notes": ["second"]}, {"version": "1", "maxDeferral": 10}])),
            &prefixes(),
        );
        assert_eq!(r.versions.iter().map(|v| v.version.as_str()).collect::<Vec<_>>(), ["2", "1"]);
        assert_eq!(titles(&r.versions[0].notes), ["first"]);
        assert_eq!(r.versions[1].max_deferral, 0);
        assert_eq!(one(&serde_json::json!({"version": "1", "maxDeferral": true})).max_deferral, 0);
    }

    #[test]
    fn number_of_versions_and_size() {
        let many: Vec<Value> = (0..12).map(|i| serde_json::json!({"version": format!("v{i}")})).collect();
        let r = parse(&file(&Value::from(many)), &prefixes());
        assert_eq!(r.versions.len(), MAX_VERSIONS);
        assert_eq!(r.version(), "v0");
        let big = vec![b' '; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
        assert_eq!(parse(&big, &prefixes()), Release::default());
    }

    #[test]
    fn cleaning_and_length() {
        let note = format!("a\u{202E}b\u{200B}c\u{E000}\n  d {}", "é".repeat(200));
        let v = one(&serde_json::json!({ "version": "1", "notes": [note] }));
        assert!(v.notes[0].title.starts_with("abc d éé"));
        assert!(v.notes[0].title.len() <= MAX_NOTE_BYTES);
        let many: Vec<String> = (0..12).map(|i| format!("n{i}")).collect();
        assert_eq!(one(&serde_json::json!({ "version": "1", "notes": many })).notes.len(), MAX_NOTES);
    }

    #[test]
    fn refused_links() {
        let p = prefixes();
        for url in [
            "http://intranet.example.org/x",
            "https://example.org/x",
            "https://u@intranet.example.org/x",
            "https://intranet.example.org:8443/x",
            "https://intranet.example.org.evil.org/x",
            "https://intranet.example.org/\u{202E}x",
            "https://intranet.example.org/a b",
            "javascript:alert(1)",
        ] {
            assert_eq!(validate_url(url, &p), "", "{url}");
        }
        assert_eq!(validate_url("https://x/", &[]), "");
        let r = parse(&file(&serde_json::json!([{"version": "1", "detailsUrl": "https://example.org/x"}])), &p);
        assert!(r.url_rejected && r.versions[0].details_url.is_empty());
    }

    #[test]
    fn normalized_links() {
        let p = prefixes();
        assert_eq!(validate_url("HTTPS://INTRANET.example.org/a", &p), "https://intranet.example.org/a");
        assert_eq!(
            validate_url("https://intranet.example.org", &["https://intranet.example.org/".into()]),
            "https://intranet.example.org/"
        );
        assert_eq!(validate_url("https://intranet.example.org?q#f", &p), "https://intranet.example.org/?q#f");
    }

    #[test]
    fn structured_notes() {
        let data = serde_json::json!([{ "version": "2", "notes": [
            "Short",
            { "title": "Teams", "description": "Links open in the application.", "category": "improvement",
              "url": "https://intranet.example.org/teams" },
            { "title": "Odd", "category": "other", "url": "https://elsewhere.example/x" },
            { "title": "Trap", "description": "see www.example.org" },
            { "description": "no title" },
            { "title": "Short" },
            42,
        ]}]);
        let r = parse(&file(&data), &prefixes());
        let notes = &r.versions[0].notes;
        assert_eq!(titles(notes), ["Short", "Teams", "Odd"]);
        assert_eq!(notes[0], Note::short("Short"));
        let teams = &notes[1];
        assert_eq!(teams.description, "Links open in the application.");
        assert_eq!(
            (teams.category.as_str(), teams.url.as_str()),
            ("improvement", "https://intranet.example.org/teams")
        );
        // Unknown category ignored, refused link dropped (and reported), the note is kept
        assert_eq!((notes[2].category.as_str(), notes[2].url.as_str()), ("", ""));
        assert!(r.url_rejected);
        let long =
            one(&serde_json::json!({ "version": "1", "notes": [{ "title": "t", "description": "d".repeat(3000) }] }));
        assert_eq!(long.notes[0].description.len(), MAX_DESCRIPTION_BYTES);
    }

    #[test]
    fn note_forms() {
        assert_eq!(serde_json::to_string(&Note::short("A")).unwrap(), r#""A""#);
        assert_eq!(serde_json::from_str::<Note>(r#""A""#).unwrap(), Note::short("A"));
        let full = Note { title: "T".into(), description: "D".into(), category: "fix".into(), url: String::new() };
        let text = serde_json::to_string(&full).unwrap();
        assert_eq!(text, r#"{"title":"T","description":"D","category":"fix"}"#);
        assert_eq!(serde_json::from_str::<Note>(&text).unwrap(), full);
        assert!(serde_json::from_str::<Note>("3").is_err());
    }

    #[test]
    fn announcement_by_version() {
        let booted = log(&[("v1", &["old"], 0)]);
        // Technical generation (same log): nothing announced
        let s = synthesis(&booted, &booted, false);
        assert!(!s.announce && s.notes.is_empty());
        assert_eq!(s.version, "v1");
        // Two versions added (one never booted): notes of both, newest first, no duplicate
        let target = log(&[("v3", &["B", "A"], 0), ("v2", &["A", "C"], 86400), ("v1", &["old"], 0)]);
        let s = synthesis(&target, &booted, true);
        assert!(s.announce && s.security);
        assert_eq!(titles(&s.notes), ["B", "A", "C"]);
        assert_eq!(target.max_deferral(&booted), 86400);
        // Target built from an older configuration: nothing announced
        assert!(booted.announced(&target).is_empty());
        // Booted system without log: every version of the target
        assert_eq!(target.announced(&Release::default()).len(), 3);
        // Nothing in common: every version
        assert_eq!(log(&[("w2", &[], 0), ("w1", &[], 0)]).announced(&booted).len(), 2);
        // Empty target: nothing announced, no version
        let s = synthesis(&Release::default(), &booted, false);
        assert!(!s.announce && s.version.is_empty());
        assert_eq!(Release::default().max_deferral(&booted), 0);
    }

    #[test]
    fn notes_of_the_history() {
        let booted = log(&[("v4", &["D"], 0), ("v3", &["C"], 0), ("v2", &["B"], 0), ("v1", &["A"], 0)]);
        let h = |v: &str, prev: Option<&str>| titles(&booted.history_notes(v, prev));
        // From v1 to v3: v2 never booted, shown with v3
        assert_eq!(h("v3", Some("v1")), ["C", "B"]);
        assert_eq!(h("v4", Some("v3")), ["D"]);
        // First entry, or previous version unknown to the log: own notes only
        assert_eq!(h("v2", None), ["B"]);
        assert_eq!(h("v2", Some("v0")), ["B"]);
        assert_eq!(h("v2", Some("")), ["B"]);
        // Back to an older version, version unknown to the log, empty version: none
        assert!(h("v2", Some("v4")).is_empty());
        assert!(h("v9", Some("v1")).is_empty());
        assert!(h("", None).is_empty());
    }
}
