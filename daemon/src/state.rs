// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Persistent state and history of the daemon (§3.2, §3.6).
//!
//! - `/var/lib/bascule/state.json`: sections `targets` (persistent) and `boot` (emptied when
//!   the boot identifier changes);
//! - `/var/lib/bascule/history.json`: history and "in progress" entry.
//!
//! Atomic and durable writes; versioned formats; an unreadable state is never in the user's
//! favor (deadline never later).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;

use crate::policy;
use crate::release::{Note, Release};
use crate::time::{RealTime, RefTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Format of `state.json`.
pub(crate) const STATE_FORMAT: i64 = 1;
/// Format of `history.json`.
pub(crate) const HISTORY_FORMAT: i64 = 1;
/// Pending generations kept, at most (beyond: merged).
pub(crate) const MAX_TARGETS: usize = 5;
/// History entries kept.
pub(crate) const MAX_HISTORY: usize = 20;
/// A detection date further in the future is brought back to now (seconds).
pub(crate) const FUTURE_TOLERANCE: i64 = 3600;
/// One target-boot-failed suspension per period (seconds).
pub(crate) const SUSPENSION_PERIOD: i64 = 30 * 86400;
/// Smallest security deadline after a merge (seconds).
pub(crate) const MIN_DEFERRAL_AFTER_MERGE: i64 = 1;
/// Larger state files are refused.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Directory of the state.
pub(crate) const STATE_DIR: &str = "/var/lib/bascule";

/// Pending generation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Target {
    /// Path of the system in the store.
    pub(crate) id: String,
    /// First detection (reference time).
    pub(crate) first_seen: RefTime,
    /// Detection order.
    pub(crate) seq: i64,
    /// Boot during which it was detected.
    pub(crate) boot_id: String,
    /// Its security deadline, computed at detection from its release file (0: none; §3.12).
    pub(crate) max_deferral: i64,
}

/// Section of the current boot in `state.json`: the clock anchor and the marks of the boot, and
/// those of the pending update (`pending`, emptied when nothing is pending any more).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct BootState {
    /// Boot this section belongs to (emptied when it changes).
    pub(crate) boot_id: String,
    /// Real time at the anchor.
    pub(crate) anchor_real: RealTime,
    /// `CLOCK_BOOTTIME` at the anchor.
    pub(crate) anchor_boottime: f64,
    /// Anchor revised at synchronization (or given up after 1 h).
    pub(crate) anchor_final: bool,
    /// What belongs to the pending update; written at the same level of `state.json` (format
    /// unchanged).
    #[serde(flatten)]
    pub(crate) pending: PendingUpdate,
    /// "reason@time" already logged (observation mode).
    pub(crate) would_reboot: Vec<String>,
    /// Last reboot-soon (limit of once per hour, kept across updates).
    pub(crate) reboot_soon_at: RefTime,
    /// Real time scheduled by the daemon with logind (reconciled by the pass).
    pub(crate) programmed_real: RealTime,
    /// booted-older-generation already logged.
    pub(crate) older_logged: bool,
    /// Last failed check reason logged.
    pub(crate) check_logged: String,
    /// No blocking session since (0: a session blocks).
    pub(crate) calm_since: RefTime,
    /// Real time of the `RebootWithFlags` request.
    pub(crate) night_requested_real: RealTime,
    /// Reference time when going to sleep.
    pub(crate) sleep_started: RefTime,
    /// Reference time when resuming from sleep.
    pub(crate) resumed_at: RefTime,
    /// Desktop wake-up timer started (reconciled by the pass).
    pub(crate) wake_active: bool,
}

/// Marks of the pending update, dropped together when nothing is pending any more
/// (`clear_targets`): a later update starts from its own deadline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PendingUpdate {
    /// User schedule (reference time).
    pub(crate) scheduled: RefTime,
    /// Extension granted by the support (reference time; 0: none).
    pub(crate) extended_until: RefTime,
    /// Deadline the extension applies to.
    pub(crate) extended_deadline: RefTime,
    /// End of the grace period (reference time; 0: none).
    pub(crate) grace_until: RefTime,
    /// Grace period already granted in this boot.
    pub(crate) grace_used: bool,
    /// Deadline for which the urgent phase has started.
    pub(crate) urgent_for: RefTime,
    /// Time of the restart requested by reboot-soon.
    pub(crate) soon_at: RefTime,
    /// Deadline for which an administrator took over.
    pub(crate) overridden_for: RefTime,
    /// Postponements for a system account inhibitor.
    pub(crate) postponed_count: i64,
    /// Postponed restart time (reference time; 0: none).
    pub(crate) postponed_to: RefTime,
    /// Last target logged (event pending).
    pub(crate) pending_logged: String,
    /// Random delay drawn for the night restart (`None`: to draw).
    pub(crate) night_offset: Option<i64>,
    /// Pending update the delay was drawn for (seq of the oldest generation).
    pub(crate) night_for: i64,
    /// Last computed `RebootAt` (grace period).
    pub(crate) last_reboot_at: RefTime,
}

impl BootState {
    /// Section of a new boot, anchored on these clocks.
    #[must_use]
    pub(crate) fn new(boot_id: String, anchor_real: RealTime, anchor_boottime: f64) -> Self {
        BootState { boot_id, anchor_real, anchor_boottime, ..Default::default() }
    }

    /// Anchor of the reference time.
    #[must_use]
    pub(crate) fn anchor(&self) -> policy::Anchor {
        policy::Anchor { real: self.anchor_real, boottime: self.anchor_boottime, is_final: self.anchor_final }
    }

    /// Stores a revised anchor.
    pub(crate) fn set_anchor(&mut self, a: policy::Anchor) {
        (self.anchor_real, self.anchor_boottime, self.anchor_final) = (a.real, a.boottime, a.is_final);
    }
}

/// Why the computer restarts (history entries and events; same text on disk as before).
///
/// A value unknown to this version (written by a newer one) is read as `User`: the entry is kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RebootReason {
    /// Deadline reached.
    Deadline,
    /// Time chosen by the user.
    Schedule,
    /// Night restart of a free computer.
    Opportunistic,
    /// Support request (`reboot-soon`).
    RebootSoon,
    /// Restart not decided by the daemon (last: it also reads unknown values).
    #[default]
    #[serde(other)]
    User,
}

impl RebootReason {
    /// Text written in the history and the events.
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            RebootReason::User => "user",
            RebootReason::Deadline => "deadline",
            RebootReason::Schedule => "schedule",
            RebootReason::Opportunistic => "opportunistic",
            RebootReason::RebootSoon => "reboot-soon",
        }
    }
}

/// Persistent state of the daemon (`state.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct State {
    /// Pending generations, oldest first.
    pub(crate) targets: Vec<Target>,
    /// Next detection order.
    pub(crate) next_seq: i64,
    /// Time of the last target-boot-failed suspension (0: none).
    pub(crate) last_suspension: RefTime,
    /// Generation whose boot failed (empty: none).
    pub(crate) suspended_target: String,
    /// Active hours chosen by a user (start, end); `None`: the default value of the settings.
    /// Used only while the settings let users change them (`active-hours-user`).
    pub(crate) user_active_hours: Option<(i64, i64)>,
    /// Section of the current boot.
    pub(crate) boot: BootState,
    /// Set when the state was recreated (event state-reset).
    #[serde(skip)]
    pub(crate) reset_reason: Option<LoadProblem>,
}

/// Restart under way, written before asking logind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct InProgress {
    /// Generation expected at the next boot.
    pub(crate) target: String,
    /// Why.
    pub(crate) reason: RebootReason,
    /// Real time of the restart.
    pub(crate) time: RealTime,
    /// The shutdown was the daemon's (confirmed at shutdown).
    #[serde(default)]
    pub(crate) confirmed: bool,
}

/// Version applied: real time, identifier of the last generation booted with it, version,
/// reason. No notes: they are read from the log of the booted system (§3.6); a `notes` field of
/// an earlier file is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// Start of the computer on this version (real time).
    pub(crate) time: RealTime,
    /// Last generation booted with this version.
    pub(crate) id: String,
    /// Its version (empty: no version declared).
    #[serde(default)]
    pub(crate) version: String,
    /// Why it was booted.
    #[serde(default)]
    pub(crate) reason: RebootReason,
}

/// History entry as published on D-Bus, with its notes (§3.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryView {
    /// The entry.
    pub(crate) entry: HistoryEntry,
    /// Notes computed from the log of the booted system.
    pub(crate) notes: Vec<Note>,
}

/// History of the versions applied and restart under way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// Entries, oldest first.
    pub entries: Vec<HistoryEntry>,
    /// Restart under way, if any.
    pub(crate) in_progress: Option<InProgress>,
    /// Set when the history was recreated (event state-reset).
    pub(crate) reset_reason: Option<LoadProblem>,
}

impl History {
    /// Adds an entry, keeping the most recent ones.
    pub(crate) fn append(&mut self, entry: HistoryEntry) {
        self.entries.push(entry);
        self.keep_last();
    }

    /// Records a booted generation: same non-empty version as the last entry → that entry takes
    /// its identifier (technical update); otherwise a new entry.
    pub(crate) fn record(&mut self, entry: HistoryEntry) {
        match self.entries.last_mut() {
            Some(last) if !entry.version.is_empty() && last.version == entry.version => last.id = entry.id,
            _ => self.append(entry),
        }
    }

    /// Entries with their notes, read from `log`, the log of the booted system (§3.6).
    #[must_use]
    pub(crate) fn view(&self, log: &Release) -> Vec<HistoryView> {
        let mut previous: Option<&str> = None;
        self.entries
            .iter()
            .map(|e| {
                let notes = log.history_notes(&e.version, previous);
                previous = Some(e.version.as_str());
                HistoryView { entry: e.clone(), notes }
            })
            .collect()
    }

    /// The `MAX_HISTORY` most recent entries.
    fn keep_last(&mut self) {
        let excess = self.entries.len().saturating_sub(MAX_HISTORY);
        self.entries.drain(..excess);
    }
}

// ---------------------------------------------------------------- formats

/// Why a state or history file was not used (a missing file is not a problem).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LoadProblem {
    /// Unreadable, too large, not JSON or with an invalid structure.
    Unreadable,
    /// Unknown or newer format (JSON value of `format`); the file is set aside.
    Format(String),
}

impl std::fmt::Display for LoadProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadProblem::Unreadable => f.write_str("unreadable"),
            LoadProblem::Format(v) => write!(f, "format {v}"),
        }
    }
}

/// Content of `state.json`.
#[must_use]
pub(crate) fn state_to_json(state: &State) -> Value {
    let mut v = serde_json::to_value(state).unwrap_or(Value::Null);
    v["format"] = STATE_FORMAT.into();
    v
}

fn state_from_json(raw: Value) -> Option<State> {
    serde_json::from_value(raw).ok()
}

/// Entries already limited to `MAX_HISTORY` (`append`, `history_from_json`).
#[must_use]
pub(crate) fn history_to_json(h: &History) -> Value {
    serde_json::json!({
        "format": HISTORY_FORMAT,
        "entries": h.entries,
        "in_progress": h.in_progress,
    })
}

/// Invalid entries ignored one by one; invalid structure refused.
fn history_from_json(raw: Value) -> Option<History> {
    let Value::Object(mut raw) = raw else {
        return None;
    };
    let entries = match raw.remove("entries") {
        None => Vec::new(),
        Some(Value::Array(list)) => {
            list.into_iter().filter_map(|e| serde_json::from_value::<HistoryEntry>(e).ok()).collect()
        }
        Some(_) => return None,
    };
    let in_progress = raw.remove("in_progress").and_then(|ip| serde_json::from_value(ip).ok());
    let mut h = History { entries, in_progress, reset_reason: None };
    h.keep_last();
    Some(h)
}

// ---------------------------------------------------------------- files

/// Content of a file, `None` if missing, unreadable or larger than `limit`.
pub fn read_bytes(path: impl AsRef<Path>, limit: u64) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path).ok()?.take(limit + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= limit).then_some(data)
}

/// File content (indented JSON).
#[must_use]
pub(crate) fn encode(content: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(content).unwrap_or_default()
}

/// Temporary file, fsync, rename, fsync of the directory.
///
/// # Errors
///
/// Input or output error; the temporary file is removed.
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".tmp-{}", std::process::id()));
    let result = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
        return result;
    }
    File::open(dir)?.sync_all()
}

/// A single set-aside file per type, replaced each time.
fn set_aside(path: &Path) {
    let mut aside = path.as_os_str().to_owned();
    aside.push(".discarded");
    let _ = fs::rename(path, aside);
}

/// Content of a state file; `Err(None)`: missing file.
fn load<T>(path: &Path, expected: i64, parser: fn(Value) -> Option<T>) -> Result<T, Option<LoadProblem>> {
    let Some(data) = read_bytes(path, MAX_FILE_BYTES) else {
        return Err(path.exists().then_some(LoadProblem::Unreadable));
    };
    let parsed = parse_file(&data, expected, parser);
    if matches!(parsed, Err(LoadProblem::Format(_))) {
        // Unknown or newer format (back to an older generation): never rewritten downwards
        set_aside(path);
    }
    parsed.map_err(Some)
}

/// Content of a state file from its bytes.
fn parse_file<T>(data: &[u8], expected: i64, parser: fn(Value) -> Option<T>) -> Result<T, LoadProblem> {
    let raw = serde_json::from_slice::<Value>(data).map_err(|_| LoadProblem::Unreadable)?;
    let format = raw.get("format").cloned().unwrap_or(Value::Null);
    if format != expected {
        return Err(LoadProblem::Format(format.to_string()));
    }
    parser(raw).ok_or(LoadProblem::Unreadable)
}

/// State read from the bytes of a state file (fuzzing: same reading as `load_state`).
#[cfg(fuzzing)]
pub(crate) fn state_from_bytes(data: &[u8]) -> Result<State, LoadProblem> {
    parse_file(data, STATE_FORMAT, state_from_json)
}

/// History read from the bytes of a history file (fuzzing: same reading as `load_history`).
#[cfg(fuzzing)]
pub(crate) fn history_from_bytes(data: &[u8]) -> Result<History, LoadProblem> {
    parse_file(data, HISTORY_FORMAT, history_from_json)
}

/// State read from `path`; a missing or unreadable file gives a new state.
pub(crate) fn load_state(path: &Path, system_boot_time: RefTime) -> State {
    let problem = match load(path, STATE_FORMAT, state_from_json) {
        Ok(s) => return s,
        Err(problem) => problem,
    };
    let mut fresh = State::default();
    if problem.is_some() {
        // Cautious bound: targets assumed known since the system started, and a recent
        // suspension assumed (no free postponement).
        fresh.reset_reason = problem;
        fresh.last_suspension = system_boot_time;
    }
    fresh
}

/// History read from `path`; a missing or unreadable file gives an empty history.
pub(crate) fn load_history(path: &Path) -> History {
    load(path, HISTORY_FORMAT, history_from_json)
        .unwrap_or_else(|problem| History { reset_reason: problem, ..Default::default() })
}

// ---------------------------------------------------------------- rules on targets

/// Brings any future detection date back to now. True if a date changed.
pub(crate) fn clamp_future(state: &mut State, now: RefTime) -> bool {
    let mut changed = false;
    for t in state.targets.iter_mut().filter(|t| t.first_seen > now + FUTURE_TOLERANCE) {
        t.first_seen = now;
        changed = true;
    }
    changed
}

/// When booting X: X and the entries detected before X are removed.
pub(crate) fn on_boot(state: &mut State, booted_id: &str) {
    if let Some(seq) = state.targets.iter().find(|t| t.id == booted_id).map(|t| t.seq) {
        state.targets.retain(|t| t.seq > seq);
    }
}

/// Records a pending generation with its security deadline (0: none). True if it is new.
///
/// `first_seen_floor`: date imposed for a recreated state (system start time).
/// Beyond `MAX_TARGETS`, merged with the newest of the kept entries.
///
/// # Panics
///
/// Never: `MAX_TARGETS` is above 0.
pub(crate) fn note_target(
    state: &mut State,
    target_id: &str,
    now: RefTime,
    boot_id: &str,
    max_deferral: i64,
    first_seen_floor: Option<RefTime>,
) -> bool {
    if state.targets.iter().any(|t| t.id == target_id) {
        return false;
    }
    let new = Target {
        id: target_id.to_owned(),
        first_seen: first_seen_floor.map_or(now, |f| now.min(f)),
        seq: state.next_seq,
        boot_id: boot_id.to_owned(),
        max_deferral,
    };
    state.next_seq += 1;
    if state.targets.len() < MAX_TARGETS {
        state.targets.push(new);
        return true;
    }
    let last = state.targets.last_mut().expect("MAX_TARGETS > 0");
    // Smallest security deadline of the two (detection + maxDeferral)
    let merged_deferral = [&*last, &new]
        .iter()
        .filter(|x| x.max_deferral > 0)
        .map(|x| x.first_seen + x.max_deferral)
        .min()
        .map_or(0, |m| MIN_DEFERRAL_AFTER_MERGE.max(m - last.first_seen));
    *last = Target { first_seen: last.first_seen, max_deferral: merged_deferral, ..new };
    true
}

/// Nothing pending any more (the default entry is the booted system again, for example after
/// a rollback by an administrator): the targets and everything tied to the pending update are
/// dropped, so that a later update starts from its own deadline. Kept: clock anchor, logind
/// schedule and wake-up timer (reconciled by the pass), reboot-soon hourly limit, logged marks.
pub(crate) fn clear_targets(state: &mut State) {
    state.targets.clear();
    state.suspended_target.clear();
    state.boot.pending = PendingUpdate::default();
}

/// One target-boot-failed suspension per computer and per 30-day period.
#[must_use]
pub(crate) fn may_suspend(state: &State, now: RefTime) -> bool {
    state.last_suspension.is_none() || now - state.last_suspension >= SUSPENSION_PERIOD
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference time from seconds.
    fn t(secs: i64) -> RefTime {
        RefTime::from_secs(secs)
    }

    /// Real time from seconds.
    fn r(secs: i64) -> RealTime {
        RealTime::from_secs(secs)
    }

    fn note(s: &mut State, id: &str, now: i64, md: i64) -> bool {
        note_target(s, id, t(now), "b", md, None)
    }

    #[test]
    fn reasons_as_on_disk() {
        // Read by the application (text.history_reason) from the history: never renamed
        let all = [
            RebootReason::User,
            RebootReason::Deadline,
            RebootReason::Schedule,
            RebootReason::Opportunistic,
            RebootReason::RebootSoon,
        ];
        let names: Vec<_> = all.iter().map(|r| r.as_str()).collect();
        assert_eq!(names, ["user", "deadline", "schedule", "opportunistic", "reboot-soon"]);
        // Written in the files as in the events; a value of a newer version is read as "user"
        for r in all {
            assert_eq!(serde_json::to_value(r).unwrap(), r.as_str());
            assert_eq!(serde_json::from_value::<RebootReason>(r.as_str().into()).unwrap(), r);
        }
        assert_eq!(serde_json::from_str::<RebootReason>("\"later\"").unwrap(), RebootReason::User);
    }

    #[test]
    fn pending_update_written_flat() {
        // Same `boot` section as before `PendingUpdate`: its fields at the level of the others
        let seed = include_str!("../fuzz/seeds/state_files/state.json");
        let raw: Value = serde_json::from_str(seed).unwrap();
        let state = state_from_json(raw.clone()).unwrap();
        assert_eq!(state_to_json(&state)["boot"], raw["boot"]);
        let mut s = State::default();
        s.boot.pending.scheduled = t(5);
        let boot = &state_to_json(&s)["boot"];
        assert_eq!((boot["scheduled"].as_i64(), boot.get("pending")), (Some(5), None));
        clear_targets(&mut s);
        assert_eq!(s.boot.pending, PendingUpdate::default());
    }

    #[test]
    fn round_trip_and_atomic_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let mut s = State::default();
        note(&mut s, "g1", 100, 0);
        s.boot.pending.scheduled = t(5);
        s.user_active_hours = Some((7, 17));
        // Found by fuzzing: a float must read back exactly (serde_json, float_roundtrip)
        s.boot.anchor_boottime = 4.444_444_144_444_446e40;
        write_atomic(&path, &encode(&state_to_json(&s))).unwrap();
        assert_eq!(load_state(&path, RefTime::NONE), s);
        assert!(!dir.path().read_dir().unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".tmp")));
    }

    #[test]
    fn unreadable_state_or_unknown_format() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        assert_eq!(load_state(&path, t(42)).reset_reason, None); // missing: new state without alert
        fs::write(&path, b"{not json").unwrap();
        let s = load_state(&path, t(42));
        assert_eq!((s.reset_reason, s.last_suspension), (Some(LoadProblem::Unreadable), t(42)));
        fs::write(&path, br#"{"format": 2, "targets": []}"#).unwrap();
        let s = load_state(&path, t(42));
        assert_eq!(s.reset_reason, Some(LoadProblem::Format("2".into())));
        assert_eq!(s.reset_reason.unwrap().to_string(), "format 2"); // field of state-reset
        assert!(dir.path().join("state.json.discarded").exists() && !path.exists());
        fs::write(&path, br#"{"format": 1, "targets": [1]}"#).unwrap();
        assert_eq!(load_state(&path, RefTime::NONE).reset_reason, Some(LoadProblem::Unreadable));
    }

    #[test]
    fn new_generation_never_postpones_and_removal_at_boot() {
        let mut s = State::default();
        assert!(note(&mut s, "g1", 100, 0));
        assert!(!note(&mut s, "g1", 200, 0));
        assert!(note(&mut s, "g2", 300, 0));
        assert!(note(&mut s, "g3", 400, 0));
        assert_eq!(s.targets[0].first_seen, t(100));
        on_boot(&mut s, "g2");
        assert_eq!(s.targets.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["g3"]);
        on_boot(&mut s, "older");
        assert_eq!(s.targets.len(), 1);
    }

    #[test]
    fn merge_beyond_five() {
        let mut s = State::default();
        for k in 0..5 {
            note(&mut s, &format!("g{k}"), 100 * k, if k == 4 { 50_000 } else { 0 });
        }
        note(&mut s, "g5", 1000, 0);
        assert_eq!(s.targets.len(), 5);
        let last = s.targets.last().unwrap();
        assert_eq!((last.id.as_str(), last.first_seen, last.max_deferral), ("g5", t(400), 50_000));
        note(&mut s, "g6", 2000, 3600);
        let last = s.targets.last().unwrap();
        assert_eq!(last.max_deferral, 2000 + 3600 - 400); // smallest security deadline
    }

    #[test]
    fn nothing_pending_resets_the_pending_update() {
        let mut s = State::default();
        note(&mut s, "g1", 100, 0);
        s.suspended_target = "g1".into();
        let b = &mut s.boot;
        (b.anchor_real, b.pending.scheduled, b.pending.soon_at, b.reboot_soon_at, b.pending.grace_until) =
            (r(7), t(1), t(2), t(3), t(4));
        (b.pending.extended_until, b.pending.extended_deadline, b.pending.urgent_for, b.pending.overridden_for) =
            (t(5), t(6), t(8), t(9));
        (b.pending.postponed_count, b.pending.night_offset, b.programmed_real, b.wake_active, b.pending.grace_used) =
            (1, Some(10), r(11), true, true);
        clear_targets(&mut s);
        let b = &s.boot;
        assert!(s.targets.is_empty() && s.suspended_target.is_empty());
        let none = RefTime::NONE;
        assert_eq!(
            (
                b.pending.scheduled,
                b.pending.soon_at,
                b.pending.grace_until,
                b.pending.grace_used,
                b.pending.extended_until
            ),
            (none, none, none, false, none)
        );
        assert_eq!(
            (b.pending.extended_deadline, b.pending.urgent_for, b.pending.overridden_for, b.pending.postponed_count),
            (none, none, none, 0)
        );
        assert_eq!(b.pending.night_offset, None);
        // Kept: clock anchor, hourly limit of reboot-soon, logind schedule and wake-up timer
        assert_eq!((b.anchor_real, b.reboot_soon_at, b.programmed_real, b.wake_active), (r(7), t(3), r(11), true));
    }

    #[test]
    fn future_dates_and_suspension() {
        let mut s = State::default();
        note(&mut s, "g1", 10_000, 0);
        assert!(clamp_future(&mut s, t(100)));
        assert_eq!(s.targets[0].first_seen, t(100));
        assert!(!clamp_future(&mut s, t(100)));
        assert!(may_suspend(&s, t(5)));
        s.last_suspension = t(5);
        assert!(!may_suspend(&s, t(5) + SUSPENSION_PERIOD - 1));
        assert!(may_suspend(&s, t(5) + SUSPENSION_PERIOD));
    }

    #[test]
    fn history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let mut h = History::default();
        for k in 0..30 {
            h.append(HistoryEntry {
                time: r(k),
                id: format!("g{k}"),
                version: String::new(),
                reason: RebootReason::User,
            });
        }
        h.in_progress =
            Some(InProgress { target: "x".into(), reason: RebootReason::Deadline, time: r(1), confirmed: false });
        write_atomic(&path, &encode(&history_to_json(&h))).unwrap();
        let h2 = load_history(&path);
        assert_eq!(h2.entries.len(), 20);
        assert_eq!(h2.entries.last().unwrap().id, "g29");
        assert_eq!(h2.in_progress.unwrap().target, "x");
        fs::write(
            &path,
            br#"{"format": 1, "entries": [{"time": 1, "id": "a", "notes": ["n"]}, {"time": "x", "id": "b"},
            {"id": "c"}, {"time": 2, "id": "d", "notes": [3]}, "text"]}"#,
        )
        .unwrap();
        // Notes of an earlier file ignored
        let h3 = load_history(&path);
        assert_eq!(h3.entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["a", "d"]);
    }

    fn entry(id: &str, version: &str, time: i64) -> HistoryEntry {
        HistoryEntry { time: r(time), id: id.into(), version: version.into(), reason: RebootReason::User }
    }

    #[test]
    fn one_history_entry_per_version() {
        let mut h = History::default();
        h.record(entry("g1", "v1", 1));
        h.record(entry("g2", "v1", 2)); // technical update: same entry, new identifier
        h.record(entry("g3", "v2", 3));
        h.record(entry("g4", "", 4));
        h.record(entry("g5", "", 5)); // empty version: never merged
        let ids: Vec<_> = h.entries.iter().map(|e| (e.id.as_str(), e.time)).collect();
        assert_eq!(ids, [("g2", r(1)), ("g3", r(3)), ("g4", r(4)), ("g5", r(5))]);
    }

    #[test]
    fn notes_of_the_history_view() {
        let mut h = History::default();
        for (id, v) in [("g1", "v1"), ("g3", "v3"), ("g0", "")] {
            h.record(entry(id, v, 0));
        }
        let booted = crate::release::tests::log(&[("v3", &["C"], 0), ("v2", &["B"], 0), ("v1", &["A"], 0)]);
        let titles: Vec<Vec<String>> = h.view(&booted).iter().map(|v| crate::release::titles(&v.notes)).collect();
        assert_eq!(titles, [vec!["A"], vec!["C", "B"], vec![]]);
    }
}
