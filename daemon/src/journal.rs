//! Structured journal events (§3.14) and systemd notification (sd_notify).
//!
//! The catalog (`data/reprise.catalog`, embedded at compile time) is the single source of
//! events: identifier (MESSAGE_ID) and subject. `MESSAGE` is a fixed text per type; every
//! value goes into a `REPRISE_*` field, after removal of non-printable characters.

use std::collections::HashMap;
use std::os::unix::net::UnixDatagram;
use std::sync::LazyLock;

use regex::Regex;

pub const CATALOG: &str = include_str!("../../data/reprise.catalog");

/// Every event emitted by the daemon; a test checks that each one is in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    Config,
    ConfigInvalid,
    Pending,
    DetectFailed,
    InvalidTarget,
    Scheduled,
    ScheduleCancelled,
    ScheduleRefused,
    Reboot,
    Applied,
    WouldReboot,
    BootCheckFailed,
    Extended,
    RebootSoon,
    BootedOlderGeneration,
    TargetBootFailed,
    TargetBootFailedRepeat,
    InvalidUrl,
    ClockJump,
    ClockSync,
    ClockUnsynced,
    TzFallback,
    StateReset,
    ScheduleBlocked,
    InhibitorPostponed,
    ScheduleOverridden,
    Grace,
    WakeArmed,
    NightRefused,
    GidShared,
    StateWriteFailed,
}

impl Event {
    pub const ALL: [Event; 31] = [
        Event::Config,
        Event::ConfigInvalid,
        Event::Pending,
        Event::DetectFailed,
        Event::InvalidTarget,
        Event::Scheduled,
        Event::ScheduleCancelled,
        Event::ScheduleRefused,
        Event::Reboot,
        Event::Applied,
        Event::WouldReboot,
        Event::BootCheckFailed,
        Event::Extended,
        Event::RebootSoon,
        Event::BootedOlderGeneration,
        Event::TargetBootFailed,
        Event::TargetBootFailedRepeat,
        Event::InvalidUrl,
        Event::ClockJump,
        Event::ClockSync,
        Event::ClockUnsynced,
        Event::TzFallback,
        Event::StateReset,
        Event::ScheduleBlocked,
        Event::InhibitorPostponed,
        Event::ScheduleOverridden,
        Event::Grace,
        Event::WakeArmed,
        Event::NightRefused,
        Event::GidShared,
        Event::StateWriteFailed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Event::Config => "config",
            Event::ConfigInvalid => "config-invalid",
            Event::Pending => "pending",
            Event::DetectFailed => "detect-failed",
            Event::InvalidTarget => "invalid-target",
            Event::Scheduled => "scheduled",
            Event::ScheduleCancelled => "schedule-cancelled",
            Event::ScheduleRefused => "schedule-refused",
            Event::Reboot => "reboot",
            Event::Applied => "applied",
            Event::WouldReboot => "would-reboot",
            Event::BootCheckFailed => "boot-check-failed",
            Event::Extended => "extended",
            Event::RebootSoon => "reboot-soon",
            Event::BootedOlderGeneration => "booted-older-generation",
            Event::TargetBootFailed => "target-boot-failed",
            Event::TargetBootFailedRepeat => "target-boot-failed-repeat",
            Event::InvalidUrl => "invalid-url",
            Event::ClockJump => "clock-jump",
            Event::ClockSync => "clock-sync",
            Event::ClockUnsynced => "clock-unsynced",
            Event::TzFallback => "tz-fallback",
            Event::StateReset => "state-reset",
            Event::ScheduleBlocked => "schedule-blocked",
            Event::InhibitorPostponed => "inhibitor-postponed",
            Event::ScheduleOverridden => "schedule-overridden",
            Event::Grace => "grace",
            Event::WakeArmed => "wake-armed",
            Event::NightRefused => "night-refused",
            Event::GidShared => "gid-shared",
            Event::StateWriteFailed => "state-write-failed",
        }
    }

    /// syslog priority: failures visible with `journalctl -p warning` (and to a log collection).
    pub fn priority(self) -> u8 {
        use Event::*;
        match self {
            TargetBootFailed | BootCheckFailed | GidShared | StateWriteFailed => 3,
            DetectFailed
            | InvalidTarget
            | StateReset
            | ConfigInvalid
            | InvalidUrl
            | ScheduleBlocked
            | NightRefused
            | ClockJump
            | ClockUnsynced
            | TzFallback
            | ScheduleOverridden
            | InhibitorPostponed
            | TargetBootFailedRepeat => 4,
            Reboot | Applied | Extended | RebootSoon | Grace => 5,
            _ => 6,
        }
    }
}

/// (identifier, subject) per event name, read from the catalog.
pub static ENTRIES: LazyLock<HashMap<String, (String, String)>> = LazyLock::new(|| {
    let re =
        Regex::new(r#"(?ms)^-- ([0-9a-f]{32})\nSubject: Reprise: ([^\n]+)\n.*?Event "([a-z-]+)""#).expect("pattern");
    re.captures_iter(CATALOG).map(|c| (c[3].to_owned(), (c[1].to_owned(), c[2].to_owned()))).collect()
});

/// Longest value of a field (the effective settings of one section fit).
pub const MAX_FIELD_CHARS: usize = 1000;

/// Value of a field on one line, without misleading characters (controls, bidirectional,
/// invisible), MAX_FIELD_CHARS characters at most.
fn clean(value: &str) -> String {
    let spaced: String = value.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    crate::release::clean_text(&spaced).chars().take(MAX_FIELD_CHARS).collect()
}

/// Native journal encoding (`NAME=value` fields, values on one line).
fn encode(event: Event, fields: &[(&str, String)]) -> Vec<u8> {
    let (id, subject) = ENTRIES.get(event.name()).cloned().unwrap_or_default();
    let mut lines = vec![
        format!("MESSAGE={}", if subject.is_empty() { event.name() } else { &subject }),
        format!("PRIORITY={}", event.priority()),
        "SYSLOG_IDENTIFIER=reprised".to_owned(),
        format!("REPRISE_EVENT={}", event.name()),
    ];
    if !id.is_empty() {
        lines.push(format!("MESSAGE_ID={id}"));
    }
    for (key, value) in fields {
        lines.push(format!("REPRISE_{}={}", key.to_uppercase(), clean(value)));
    }
    let mut out = lines.join("\n").into_bytes();
    out.push(b'\n');
    out
}

/// Writes an event; `REPRISE_JOURNAL=stdout` (tests) or journal unavailable: standard output.
pub fn send(event: Event, fields: &[(&str, String)]) {
    let stdout = crate::system::test_env("REPRISE_JOURNAL").is_some_and(|v| v == "stdout");
    if !stdout {
        let sent =
            UnixDatagram::unbound().and_then(|s| s.send_to(&encode(event, fields), "/run/systemd/journal/socket"));
        if sent.is_ok() {
            return;
        }
    }
    let subject = ENTRIES.get(event.name()).map(|e| e.1.as_str()).unwrap_or("");
    let shown: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={}", clean(v))).collect();
    println!("[{}] {} {}", event.name(), subject, shown.join(" "));
}

/// Shortcut: `journal!(Event::Pending, target = x, version = y)`.
#[macro_export]
macro_rules! journal {
    ($event:expr $(, $key:ident = $value:expr)* $(,)?) => {
        $crate::journal::send($event, &[$((stringify!($key), ($value).to_string())),*])
    };
}

/// systemd notification (`NOTIFY_SOCKET`, abstract socket included); no effect outside systemd.
pub fn sd_notify(message: &str) {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::SocketAddr;
    let Ok(path) = std::env::var("NOTIFY_SOCKET") else {
        return;
    };
    let addr = match path.strip_prefix('@') {
        Some(name) => SocketAddr::from_abstract_name(name.as_bytes()),
        None => SocketAddr::from_pathname(&path),
    };
    if let (Ok(sock), Ok(addr)) = (UnixDatagram::unbound(), addr) {
        let _ = sock.send_to_addr(message.as_bytes(), &addr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_event_in_both_catalogs() {
        let french = include_str!("../../data/reprise.fr.catalog");
        for (id, _) in ENTRIES.values() {
            assert!(french.contains(&format!("\n-- {id} fr\n")), "{id} missing from the French catalog");
        }
        for e in Event::ALL {
            assert!(ENTRIES.contains_key(e.name()), "{} missing from the catalog", e.name());
        }
        let ids: std::collections::HashSet<_> = ENTRIES.values().map(|v| &v.0).collect();
        assert_eq!(ids.len(), ENTRIES.len());
        assert_eq!(ENTRIES.len(), Event::ALL.len());
    }

    #[test]
    fn priorities() {
        assert_eq!(Event::TargetBootFailed.priority(), 3);
        assert_eq!(Event::DetectFailed.priority(), 4);
        assert_eq!(Event::Reboot.priority(), 5);
        assert_eq!(Event::Pending.priority(), 6);
        let data = String::from_utf8(encode(Event::GidShared, &[])).unwrap();
        assert!(data.contains("PRIORITY=3\n"), "{data}");
    }

    #[test]
    fn encoding_without_forged_line() {
        let data = String::from_utf8(encode(Event::Scheduled, &[("reason", "INC-1\nMESSAGE=fake".into())])).unwrap();
        assert!(data.contains("REPRISE_REASON=INC-1 MESSAGE=fake\n"));
        assert_eq!(data.matches("\nMESSAGE=").count() + usize::from(data.starts_with("MESSAGE=")), 1);
        assert!(data.contains("PRIORITY=6\n"));
        assert!(data.contains("MESSAGE_ID=4f6c1a2e8b3d4c51a9e07d2f6b1c8a35"));
        // Bidirectional and invisible characters removed (misleading display in journalctl)
        let data = String::from_utf8(encode(Event::Extended, &[("reason", "INC-123456 \u{202E}fdp\u{200B}x".into())]))
            .unwrap();
        assert!(data.contains("REPRISE_REASON=INC-123456 fdpx\n"), "{data}");
    }
}
