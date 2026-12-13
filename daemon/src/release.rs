//! Release file (`etc/reprise/release.json` of each generation): reading, cleaning,
//! synthesis (§3.12).
//!
//! The content comes from the repository (unsigned): everything is validated again here,
//! on top of the Nix assertions. Nothing is interpreted as markup.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use unicode_general_category::{GeneralCategory, get_general_category};

pub const MAX_NOTES: usize = 5;
pub const MAX_NOTE_BYTES: usize = 300;
pub const MAX_VERSION_LEN: usize = 32;
pub const MAX_URL_LEN: usize = 512;
pub const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Release file, relative to the generation.
pub const RELEASE_FILE: &str = "etc/reprise/release.json";
pub const MIN_MAX_DEFERRAL: i64 = 3600;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub notes: Vec<String>,
    pub details_url: String,
    /// 0 = no shortened deadline.
    pub max_deferral: i64,
    pub url_rejected: bool,
}

/// Removed characters: control (Cc), format and bidirectional (Cf), private use (Co).
fn removed(c: char) -> bool {
    matches!(
        get_general_category(c),
        GeneralCategory::Control | GeneralCategory::Format | GeneralCategory::PrivateUse | GeneralCategory::Surrogate
    )
}

/// Removes control, bidirectional, invisible and private use characters.
pub fn clean_text(text: &str) -> String {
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
pub fn validate_url(url: &str, allowed_prefixes: &[String]) -> String {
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

/// Reads a release file; a missing, unreadable or invalid file gives an empty release.
/// What GNOME Shell turns into a clickable link in a notification body
/// (`Util.findUrls`: `scheme://`, `www.`, `domain.tld/`). A note containing one would
/// bypass the allowed prefixes: it is dropped (link: `detailsUrl` only).
static LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:https?|ftp)://|www\d{0,3}\.|(?:[a-z0-9-]+\.)+[a-z]{2,4}/").expect("pattern"));

pub fn contains_link(text: &str) -> bool {
    LINK_RE.is_match(text)
}

pub fn parse(data: &[u8], allowed_prefixes: &[String]) -> Release {
    if data.is_empty() || data.len() as u64 > MAX_FILE_BYTES {
        return Release::default();
    }
    let Ok(Value::Object(raw)) = serde_json::from_slice::<Value>(data) else {
        return Release::default();
    };
    let version = raw.get("version").and_then(Value::as_str).filter(|v| version_ok(v)).unwrap_or("").to_owned();

    let mut notes: Vec<String> = Vec::new();
    let mut link_in_notes = false;
    if let Some(list) = raw.get("notes").and_then(Value::as_array) {
        for note in list.iter().filter_map(Value::as_str) {
            let cleaned = truncate_utf8(&clean_text(note), MAX_NOTE_BYTES);
            if contains_link(&cleaned) {
                link_in_notes = true;
                continue;
            }
            if !cleaned.is_empty() && !notes.contains(&cleaned) {
                notes.push(cleaned);
            }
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

/// What the daemon keeps of a pending generation (order: oldest first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRelease {
    pub version: String,
    pub notes: Vec<String>,
    pub max_deferral: i64,
}

/// Notes to announce: only for a version not announced yet.
///
/// Walk from the newest to the oldest: a version already seen (the booted system, or a
/// newer generation) brings no note; for a given version, only the notes of the newest
/// generation count.
pub fn announced_notes(pending: &[PendingRelease], booted_version: &str) -> Vec<String> {
    let mut seen = vec![booted_version.to_owned()];
    let mut result: Vec<String> = Vec::new();
    for item in pending.iter().rev() {
        if seen.contains(&item.version) {
            continue;
        }
        seen.push(item.version.clone());
        for note in &item.notes {
            if !result.contains(note) {
                result.push(note.clone());
            }
        }
    }
    result.truncate(MAX_NOTES);
    result
}

/// Content of the D-Bus property `Release`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Synthesis {
    pub version: String,
    pub announce: bool,
    pub notes: Vec<String>,
    pub details_url: String,
    pub security: bool,
}

pub fn synthesis(pending: &[PendingRelease], target: &Release, booted_version: &str) -> Synthesis {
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
        assert_eq!(r.notes, ["New wallpaper"]);
        assert!(r.url_rejected);
    }

    #[test]
    fn complete_release() {
        let data = br#"{"version": "2026.12.12", "notes": ["Teams: direct links", "Teams: direct links", "B"],
            "detailsUrl": "https://intranet.example.org/whats-new/2026.12.12", "maxDeferral": 86400}"#;
        let r = parse(data, &prefixes());
        assert_eq!(r.version, "2026.12.12");
        assert_eq!(r.notes, ["Teams: direct links", "B"]);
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
        assert!(r.notes[0].starts_with("abc d éé"));
        assert!(r.notes[0].len() <= MAX_NOTE_BYTES);
        let many: Vec<String> = (0..8).map(|i| format!("n{i}")).collect();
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

    fn pr(version: &str, notes: &[&str], md: i64) -> PendingRelease {
        PendingRelease {
            version: version.into(),
            notes: notes.iter().map(|s| s.to_string()).collect(),
            max_deferral: md,
        }
    }

    #[test]
    fn announcement_by_version() {
        // Technical generation (same version as the booted system): no note
        assert!(announced_notes(&[pr("v1", &["A"], 0)], "v1").is_empty());
        // Two generations with the same version: notes of the newest only
        assert_eq!(announced_notes(&[pr("v2", &["A"], 0), pr("v2", &["B"], 0)], "v1"), ["B"]);
        // Successive versions: newest first, no duplicate
        assert_eq!(announced_notes(&[pr("v2", &["A", "C"], 0), pr("v3", &["B", "A"], 0)], "v1"), ["B", "A", "C"]);
        let s = synthesis(
            &[pr("v2", &["A"], 86400), pr("v3", &[], 0)],
            &Release { version: "v3".into(), ..Default::default() },
            "v1",
        );
        assert!(s.announce && s.security);
        assert_eq!(s.notes, ["A"]);
        let s = synthesis(&[], &Release { version: "v1".into(), ..Default::default() }, "v1");
        assert!(!s.announce && !s.security);
    }
}
