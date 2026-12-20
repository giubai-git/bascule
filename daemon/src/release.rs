// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Release file (`etc/bascule/release.json` of each generation): reading, cleaning,
//! synthesis (§3.12).
//!
//! The content comes from the repository (unsigned): everything is validated again here,
//! on top of the Nix assertions. Nothing is interpreted as markup.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use unicode_general_category::{GeneralCategory, get_general_category};

/// Notes kept per generation, at most.
pub(crate) const MAX_NOTES: usize = 10;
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
pub(crate) const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Release file, relative to the generation.
pub(crate) const RELEASE_FILE: &str = "etc/bascule/release.json";
/// Smaller security deadlines are ignored.
pub(crate) const MIN_MAX_DEFERRAL: i64 = 3600;

/// One entry of what's new: a title, and optionally a description, a category and a link.
///
/// Stored as a plain string when it has a title only (short form, files of earlier
/// versions), otherwise as an object.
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

/// Release file of a generation, cleaned and checked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Release {
    /// Displayed version (empty if none).
    pub(crate) version: String,
    /// What's new.
    pub(crate) notes: Vec<Note>,
    /// "Learn more" link of the version, already checked (may be empty).
    pub(crate) details_url: String,
    /// 0 = no shortened deadline.
    pub(crate) max_deferral: i64,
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

/// Reads a release file; a missing, unreadable or invalid file gives an empty release.
pub(crate) fn parse(data: &[u8], allowed_prefixes: &[String]) -> Release {
    if data.is_empty() || data.len() as u64 > MAX_FILE_BYTES {
        return Release::default();
    }
    let Ok(Value::Object(raw)) = serde_json::from_slice::<Value>(data) else {
        return Release::default();
    };
    let version = raw.get("version").and_then(Value::as_str).filter(|v| version_ok(v)).unwrap_or("").to_owned();

    let mut notes: Vec<Note> = Vec::new();
    let mut link_in_notes = false;
    if let Some(list) = raw.get("notes").and_then(Value::as_array) {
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
                link_in_notes = true;
                continue;
            }
            // A refused link is dropped, the note is kept
            let url = validate_url(url_raw, allowed_prefixes);
            link_in_notes |= !url_raw.is_empty() && url.is_empty();
            let category = if CATEGORIES.contains(&category) { category.to_owned() } else { String::new() };
            push_unique(&mut notes, &Note { title, description, category, url });
            if notes.len() == MAX_NOTES {
                break;
            }
        }
    }

    let url_raw = raw.get("detailsUrl").and_then(Value::as_str).unwrap_or("");
    let details_url = validate_url(url_raw, allowed_prefixes);
    let url_rejected = (!url_raw.is_empty() && details_url.is_empty()) || link_in_notes;
    let max_deferral = raw.get("maxDeferral").and_then(Value::as_i64).filter(|&m| m >= MIN_MAX_DEFERRAL).unwrap_or(0);
    Release { version, notes, details_url, max_deferral, url_rejected }
}

impl Release {
    /// What the daemon keeps of it while the generation is pending.
    #[must_use]
    pub(crate) fn pending(&self) -> PendingRelease {
        PendingRelease { version: self.version.clone(), notes: self.notes.clone(), max_deferral: self.max_deferral }
    }
}

/// What the daemon keeps of a pending generation (order: oldest first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingRelease {
    /// Version of the generation.
    pub(crate) version: String,
    /// Its notes.
    pub(crate) notes: Vec<Note>,
    /// Its security deadline (0: none).
    pub(crate) max_deferral: i64,
}

/// Notes to announce: only for a version not announced yet.
///
/// Walk from the newest to the oldest: a version already seen (the booted system, or a
/// newer generation) brings no note; for a given version, only the notes of the newest
/// generation count.
#[must_use]
pub(crate) fn announced_notes(pending: &[PendingRelease], booted_version: &str) -> Vec<Note> {
    let mut seen = vec![booted_version.to_owned()];
    let mut result: Vec<Note> = Vec::new();
    for item in pending.iter().rev() {
        if seen.contains(&item.version) {
            continue;
        }
        seen.push(item.version.clone());
        for note in &item.notes {
            push_unique(&mut result, note);
        }
    }
    result.truncate(MAX_NOTES);
    result
}

/// Content of the D-Bus property `Release`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Synthesis {
    /// Version of the target.
    pub(crate) version: String,
    /// A new version is announced (different from the booted one).
    pub(crate) announce: bool,
    /// Notes to announce.
    pub(crate) notes: Vec<Note>,
    /// "Learn more" link of the target.
    pub(crate) details_url: String,
    /// A pending generation has a security deadline.
    pub(crate) security: bool,
}

/// Content of the `Release` property.
#[must_use]
pub(crate) fn synthesis(pending: &[PendingRelease], target: &Release, booted_version: &str) -> Synthesis {
    Synthesis {
        version: target.version.clone(),
        announce: !target.version.is_empty() && target.version != booted_version,
        notes: announced_notes(pending, booted_version),
        details_url: target.details_url.clone(),
        security: pending.iter().any(|p| p.max_deferral > 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefixes() -> Vec<String> {
        vec!["https://intranet.example.org/".into()]
    }

    #[test]
    fn notes_with_link_dropped() {
        for t in ["See https://example.org", "see www.example.org", "see example.org/page", "FTP://x"] {
            assert!(contains_link(t), "{t}");
        }
        for t in ["Teams: direct links", "Version 2.5", "Files .odt and .docx", "Firefox 140.0"] {
            assert!(!contains_link(t), "{t}");
        }
        let r = parse(br#"{"version": "1", "notes": ["New wallpaper", "See https://trap.example/x"]}"#, &[]);
        assert_eq!(titles(&r.notes), ["New wallpaper"]);
        assert!(r.url_rejected);
    }

    #[test]
    fn complete_release() {
        let data = br#"{"version": "2026.12.12", "notes": ["Teams: direct links", "Teams: direct links", "B"],
            "detailsUrl": "https://intranet.example.org/whats-new/2026.12.12", "maxDeferral": 86400}"#;
        let r = parse(data, &prefixes());
        assert_eq!(r.version, "2026.12.12");
        assert_eq!(titles(&r.notes), ["Teams: direct links", "B"]);
        assert_eq!(r.details_url, "https://intranet.example.org/whats-new/2026.12.12");
        assert_eq!(r.max_deferral, 86400);
        assert!(!r.url_rejected);
    }

    #[test]
    fn invalid_or_missing_release() {
        assert_eq!(parse(b"", &prefixes()), Release::default());
        assert_eq!(parse(b"[1]", &prefixes()), Release::default());
        let r = parse(br#"{"version": "a b", "notes": [1, ""], "maxDeferral": 10}"#, &prefixes());
        assert_eq!(r, Release::default());
        let r = parse(br#"{"maxDeferral": true}"#, &prefixes());
        assert_eq!(r.max_deferral, 0);
    }

    #[test]
    fn cleaning_and_length() {
        let note = format!("a\u{202E}b\u{200B}c\u{E000}\n  d {}", "é".repeat(200));
        let r = parse(serde_json::json!({ "notes": [note] }).to_string().as_bytes(), &prefixes());
        assert!(r.notes[0].title.starts_with("abc d éé"));
        assert!(r.notes[0].title.len() <= MAX_NOTE_BYTES);
        let many: Vec<String> = (0..12).map(|i| format!("n{i}")).collect();
        let r = parse(serde_json::json!({ "notes": many }).to_string().as_bytes(), &prefixes());
        assert_eq!(r.notes.len(), MAX_NOTES);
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
        let r = parse(br#"{"detailsUrl": "https://example.org/x"}"#, &p);
        assert!(r.url_rejected && r.details_url.is_empty());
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
        let data = serde_json::json!({ "version": "2", "notes": [
            "Short",
            { "title": "Teams", "description": "Links open in the application.", "category": "improvement",
              "url": "https://intranet.example.org/teams" },
            { "title": "Odd", "category": "other", "url": "https://elsewhere.example/x" },
            { "title": "Trap", "description": "see www.example.org" },
            { "description": "no title" },
            { "title": "Short" },
            42,
        ]});
        let r = parse(data.to_string().as_bytes(), &prefixes());
        assert_eq!(titles(&r.notes), ["Short", "Teams", "Odd"]);
        assert_eq!(r.notes[0], Note::short("Short"));
        let teams = &r.notes[1];
        assert_eq!(teams.description, "Links open in the application.");
        assert_eq!(
            (teams.category.as_str(), teams.url.as_str()),
            ("improvement", "https://intranet.example.org/teams")
        );
        // Unknown category ignored, refused link dropped (and reported), the note is kept
        assert_eq!((r.notes[2].category.as_str(), r.notes[2].url.as_str()), ("", ""));
        assert!(r.url_rejected);
        let long = serde_json::json!({ "notes": [{ "title": "t", "description": "d".repeat(3000) }] });
        assert_eq!(parse(long.to_string().as_bytes(), &[]).notes[0].description.len(), MAX_DESCRIPTION_BYTES);
    }

    #[test]
    fn note_storage_forms() {
        // Short form kept as a string: files of earlier versions read and written unchanged
        assert_eq!(serde_json::to_string(&Note::short("A")).unwrap(), r#""A""#);
        assert_eq!(serde_json::from_str::<Note>(r#""A""#).unwrap(), Note::short("A"));
        let full = Note { title: "T".into(), description: "D".into(), category: "fix".into(), url: String::new() };
        let text = serde_json::to_string(&full).unwrap();
        assert_eq!(text, r#"{"title":"T","description":"D","category":"fix"}"#);
        assert_eq!(serde_json::from_str::<Note>(&text).unwrap(), full);
        assert!(serde_json::from_str::<Note>("3").is_err());
    }

    fn pr(version: &str, notes: &[&str], md: i64) -> PendingRelease {
        PendingRelease {
            version: version.into(),
            notes: notes.iter().map(|s| Note::short(s)).collect(),
            max_deferral: md,
        }
    }

    #[test]
    fn announcement_by_version() {
        // Technical generation (same version as the booted system): no note
        assert_eq!(announced_notes(&[pr("v1", &["A"], 0)], "v1"), []);
        // Two generations with the same version: notes of the newest only
        assert_eq!(titles(&announced_notes(&[pr("v2", &["A"], 0), pr("v2", &["B"], 0)], "v1")), ["B"]);
        // Successive versions: newest first, no duplicate
        assert_eq!(
            titles(&announced_notes(&[pr("v2", &["A", "C"], 0), pr("v3", &["B", "A"], 0)], "v1")),
            ["B", "A", "C"]
        );
        let s = synthesis(
            &[pr("v2", &["A"], 86400), pr("v3", &[], 0)],
            &Release { version: "v3".into(), ..Default::default() },
            "v1",
        );
        assert!(s.announce && s.security);
        assert_eq!(titles(&s.notes), ["A"]);
        let s = synthesis(&[], &Release { version: "v1".into(), ..Default::default() }, "v1");
        assert!(!s.announce && !s.security);
    }
}
