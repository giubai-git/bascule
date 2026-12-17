//! reprised daemon: passes, reconciliation with logind, D-Bus actions, sleep and shutdown.
//!
//! Detection, deadline and active hours, scheduling, logind scheduling, sleep protection,
//! confirmation at shutdown, bootability check, target-boot-failed suspension, observation
//! mode, history, support tool, night restart, kiosk, grace period, desktop wake-up.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use regex::Regex;

use crate::checks::{self, BootCheck, CheckState};
use crate::detect::{self, BootTarget};
use crate::guard::{self, NIGHT_REQUEST_VALIDITY, Shared};
use crate::iface::{ReprError, View};
use crate::journal::Event;
use crate::policy::{self, AnchorChange, Inputs, NightInputs, Outcome, PendingTarget, Phase};
use crate::release::{self, PendingRelease, Release};
use crate::settings::{self, Settings};
use crate::state::{self as st, History, HistoryEntry, InProgress, RebootReason, State};
use crate::system::{self, CommandError, SysApi, SysError};
use crate::time::{RealTime, RefTime};

/// Periodic pass (seconds).
pub const PASS_INTERVAL: i64 = 300;
/// Liveness signal `WATCHDOG=1` sent to systemd (seconds).
pub const WATCHDOG_INTERVAL: u64 = 30;
/// Calls per minute and per UID.
pub const RATE_LIMIT: usize = 10;
/// `reboot-soon`: once per hour at most (seconds).
pub const REBOOT_SOON_INTERVAL: i64 = 3600;
/// polkit action of scheduling (active local session).
pub const ACTION_SCHEDULE: &str = "fr.giubai.reprise.schedule";
/// polkit action of the support (extension, restart within the notice delay).
pub const ACTION_MANAGE: &str = "fr.giubai.reprise.manage";
/// Marks of the observation mode kept (one per restart that would have happened).
pub const MAX_WOULD_REBOOT: usize = 20;
/// reboot-soon request abandoned when its time is this far behind (restart did not happen).
pub const SOON_STALE: i64 = 600;
/// Check 10 min before the time.
pub const PRECHECK_BEFORE: i64 = 600;
/// Postponement when a system account holds a blocking inhibitor.
pub const POSTPONE: i64 = 1800;
/// Postponements for a system account inhibitor, at most.
pub const MAX_POSTPONES: i64 = 2;
/// Group of the daemon, whose GID must not be shared (§3.1).
pub const GROUP_NAME: &str = "reprise";

static REASON_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{2,5}-?[0-9]{3,10}$").expect("pattern"));

/// Path used by tests, otherwise the production value.
fn env(name: &str, default: &str) -> String {
    system::test_env(name).unwrap_or_else(|| default.to_owned())
}

/// Random draw in [0, n]; without a random source, a value derived from the boot identifier, so
/// that the fleet stays spread out.
fn random_below(n: i64) -> i64 {
    let mut b = [0u8; 8];
    let seed = if let Ok(()) = getrandom::fill(&mut b) {
        u64::from_le_bytes(b)
    } else {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        system::boot_id().hash(&mut h);
        h.finish()
    };
    i64::try_from(seed % system::non_negative(n).saturating_add(1)).unwrap_or(0)
}

/// The daemon: settings, state and history, and the decisions of every pass and D-Bus action.
pub struct Daemon<S: SysApi> {
    /// Access to the system (logind, polkit, systemd…), a fake in the tests.
    pub sys: S,
    /// Effective settings.
    pub settings: Settings,
    /// Persistent state (`state.json`).
    pub state: State,
    /// History and entry in progress (`history.json`).
    pub history: History,
    /// Path of `state.json`.
    pub state_path: PathBuf,
    /// Path of `history.json`.
    pub history_path: PathBuf,
    /// `bootctl` binary (set by the NixOS module).
    pub bootctl: String,
    /// Link to the booted system (`/run/booted-system`).
    pub booted_link: String,
    /// Booted generation (path in the store); empty if unknown.
    pub booted: String,
    /// Release file of the booted generation.
    pub booted_release: Release,
    /// Default boot entry found by the last pass.
    pub target: Option<BootTarget>,
    /// Release file of the target.
    pub target_release: Release,
    /// Last bootability check.
    pub check: BootCheck,
    /// Last computation of the restart time.
    pub result: Outcome,
    /// Properties published on D-Bus.
    pub view: View,
    /// Other groups holding the GID of the daemon (restart suspended if any).
    pub gid_others: Vec<String>,
    /// Detection date imposed for a recreated state (start of the computer).
    pub first_seen_floor: Option<RefTime>,
    /// `CLOCK_BOOTTIME` at the start of the daemon.
    pub boottime_at_start: f64,
    calls: HashMap<u32, VecDeque<Instant>>,
    /// Shared with the sleep and shutdown task (guard.rs).
    pub shared: Arc<Shared>,
    saved_state: Vec<u8>,
    saved_history: Vec<u8>,
}

impl<S: SysApi> Daemon<S> {
    /// Daemon with the paths of the environment (`REPRISE_CONFIG`, `REPRISE_STATE_DIR`) or the defaults.
    pub fn new(sys: S) -> Self {
        let config_path = env("REPRISE_CONFIG", settings::CONFIG_PATH);
        let state_dir = PathBuf::from(env("REPRISE_STATE_DIR", st::STATE_DIR));
        Self::open(sys, &config_path, &state_dir)
    }

    /// Daemon with explicit paths: settings file, directory of the state and history.
    pub fn open(sys: S, config_path: &str, state_dir: &Path) -> Self {
        let (settings, problems) = settings::parse(st::read_bytes(config_path, st::MAX_FILE_BYTES).as_deref());
        // One field per section: each one fits in a journal field
        let values = settings::as_json(&settings);
        journal!(Event::Config, daemon = values["daemon"], ui = values["ui"], system = values["system"]);
        if !problems.is_empty() {
            journal!(Event::ConfigInvalid, keys = problems.join(","));
        }
        // GID used in the ESP mount options: it must belong to the daemon only
        let gid = rustix::process::getgid().as_raw();
        let gid_others = checks::gid_shared(gid, GROUP_NAME, &env("REPRISE_GROUP_FILE", "/etc/group"));
        if !gid_others.is_empty() {
            journal!(Event::GidShared, gid = gid, groups = gid_others.join(","));
        }

        let real = RealTime::now();
        let boottime_at_start = system::boottime();
        // Start of the computer, before any anchor of this boot: the reference time starts from
        // the real time, so the start of the computer stands for its reference time
        let started = RefTime::from_secs(system::system_boot_time().secs());
        let mut state = st::load_state(&state_dir.join("state.json"), started);
        let mut first_seen_floor = None;
        if let Some(reason) = &state.reset_reason {
            journal!(Event::StateReset, file = "state.json", reason = reason);
            first_seen_floor = Some(started);
        }
        let history = st::load_history(&state_dir.join("history.json"));
        if let Some(reason) = &history.reset_reason {
            journal!(Event::StateReset, file = "history.json", reason = reason);
        }
        let bid = system::boot_id();
        if state.boot.boot_id != bid {
            state.boot = st::BootState::new(bid, real, boottime_at_start);
        }
        let mut d = Daemon {
            sys,
            view: View::default(),
            settings,
            state,
            history,
            state_path: state_dir.join("state.json"),
            history_path: state_dir.join("history.json"),
            // Only variable read in production: bootctl path set by the NixOS module
            bootctl: std::env::var("REPRISE_BOOTCTL").unwrap_or_else(|_| "/run/current-system/sw/bin/bootctl".into()),
            booted_link: env("REPRISE_BOOTED_SYSTEM", "/run/booted-system"),
            booted: String::new(),
            booted_release: Release::default(),
            target: None,
            target_release: Release::default(),
            check: BootCheck::ok(),
            result: Outcome::NONE,
            gid_others,
            first_seen_floor,
            boottime_at_start,
            calls: HashMap::new(),
            shared: Arc::new(Shared::default()),
            saved_state: Vec::new(),
            saved_history: Vec::new(),
        };
        d.view = d.empty_view();
        d.sync_shared();
        d
    }

    /// `shutdown-confirmed` file, next to the state (written by the sleep and shutdown task).
    pub fn confirmed_path(&self) -> PathBuf {
        self.state_path.with_file_name(guard::CONFIRMED_FILE)
    }

    /// What the sleep and shutdown task must know: logind schedule, night request, entry in progress.
    fn sync_shared(&self) {
        let s = &self.shared;
        s.set_reboot(self.state.boot.programmed_real);
        s.set_night(self.state.boot.night_requested_real);
        s.set_in_progress(self.history.in_progress.as_ref().map_or(RealTime::NONE, |ip| ip.time));
    }

    // ------------------------------------------------------------ clock

    /// Reference time at a given `CLOCK_BOOTTIME` reading (time of a logind signal).
    fn reference_at(&self, boottime: f64) -> RefTime {
        policy::reference_now(self.state.boot.anchor(), boottime)
    }

    /// Reference time now.
    pub fn now(&self) -> RefTime {
        self.reference_at(system::boottime())
    }

    /// Offset between the reference time and the real time, rounded from both clocks read with
    /// their fraction of a second: subtracting two truncated readings made it jump by one second
    /// from one call to the next (a time chosen by the user came back one second off). Seconds,
    /// reference minus real.
    pub fn offset(&self) -> i64 {
        let b = &self.state.boot;
        let reference = system::seconds_f64(b.anchor_real.secs()) + (system::boottime() - b.anchor_boottime).max(0.0);
        policy::whole_seconds((reference - system::real_now_precise()).round())
    }

    /// Reference time -> real time (none stays none). One of the two conversions between the clocks.
    pub fn to_real(&self, reference: RefTime) -> RealTime {
        if reference.is_some() { RealTime::from_secs(reference.secs() - self.offset()) } else { RealTime::NONE }
    }

    /// Real time -> reference time; `None` if out of range (no wrap-around). The other conversion.
    pub fn to_ref(&self, real: RealTime) -> Option<RefTime> {
        real.secs().checked_add(self.offset()).map(RefTime::from_secs)
    }

    async fn revise_anchor(&mut self) {
        let anchor = self.state.boot.anchor();
        let synced = anchor.is_final || self.sys.ntp_synchronized().await;
        let (anchor, change) =
            policy::revise_anchor(anchor, synced, RealTime::now(), system::boottime(), self.boottime_at_start);
        self.state.boot.set_anchor(anchor);
        match change {
            AnchorChange::Synced(offset) => journal!(Event::ClockSync, offset = offset),
            AnchorChange::GivenUp => journal!(Event::ClockUnsynced),
            AnchorChange::None if anchor.is_final && self.offset().abs() > policy::CLOCK_JUMP => {
                journal!(Event::ClockJump, offset = self.offset());
            }
            AnchorChange::None => {}
        }
    }

    // ------------------------------------------------------------ start

    /// Daemon start: booted generation, previous boot (delay inhibitors: guard.rs).
    pub fn start(&mut self) {
        match detect::booted_system(&self.booted_link) {
            Ok(b) => {
                self.booted = b;
                self.booted_release = self.read_release(&self.booted.clone());
            }
            Err(e) => journal!(Event::DetectFailed, error = e),
        }
        if !self.booted.is_empty() {
            self.handle_previous_boot();
        }
    }

    /// "In progress" entry, target-boot-failed suspension, applied entry, removal of targets.
    pub fn handle_previous_boot(&mut self) {
        let now = self.now();
        let mut ip = self.history.in_progress.take();
        // Confirmation written at shutdown by the sleep and shutdown task (files written before 0.2.1:
        // `confirmed` already in the entry)
        let confirmed_at = guard::take_confirmation(&self.confirmed_path());
        if let Some(ip) = ip.as_mut()
            && confirmed_at == Some(ip.time)
        {
            ip.confirmed = true;
        }
        let mut reason = RebootReason::User.as_str().to_owned();
        let failed = ip.as_ref().is_some_and(|ip| ip.confirmed && ip.target != self.booted);
        if let Some(ip) = &ip {
            if failed {
                if st::may_suspend(&self.state, now) {
                    self.state.suspended_target.clone_from(&ip.target);
                    self.state.last_suspension = now;
                    journal!(Event::TargetBootFailed, target = ip.target, booted = self.booted);
                } else {
                    journal!(Event::TargetBootFailedRepeat, target = ip.target, booted = self.booted);
                }
            } else if ip.confirmed {
                reason.clone_from(&ip.reason);
            }
        }
        let known = self.history.entries.iter().any(|e| e.id == self.booted);
        if !known && !failed {
            let booted_seq = self.state.targets.iter().find(|t| t.id == self.booted).map_or(-1, |t| t.seq);
            let previous_version = self.history.entries.last().map(|e| e.version.clone());
            let version = self.booted_release.version.clone();
            let mut notes = Vec::new();
            if previous_version.as_deref() != Some(version.as_str()) {
                let mut pending: Vec<PendingRelease> =
                    self.state.targets.iter().filter(|t| t.seq <= booted_seq).map(st::Target::release).collect();
                pending.push(PendingRelease {
                    version: version.clone(),
                    notes: self.booted_release.notes.clone(),
                    max_deferral: 0,
                });
                notes = release::announced_notes(&pending, previous_version.as_deref().unwrap_or(""));
            }
            self.history.append(HistoryEntry {
                // Start of the computer, not of the daemon (restarted later, possibly)
                time: system::system_boot_time(),
                id: self.booted.clone(),
                version: version.clone(),
                notes,
                reason: reason.clone(),
            });
            journal!(Event::Applied, version = version, reason = reason);
        }
        st::on_boot(&mut self.state, &self.booted.clone());
        self.save(false);
    }

    fn read_release(&self, system_path: &str) -> Release {
        let data = st::read_bytes(format!("{system_path}/{}", release::RELEASE_FILE), release::MAX_FILE_BYTES);
        let r = release::parse(data.as_deref().unwrap_or_default(), &self.settings.allowed_url_prefixes);
        if r.url_rejected {
            journal!(Event::InvalidUrl, generation = system_path);
        }
        r
    }

    /// `bootctl` command line for a pass.
    pub fn bootctl_argv(&self) -> Vec<String> {
        vec![
            self.bootctl.clone(),
            format!("--esp-path={}", self.settings.esp_path),
            "list".into(),
            "--json=short".into(),
            "--no-pager".into(),
        ]
    }

    // ------------------------------------------------------------ passes

    /// Detection, bootability check, time computation, then actions.
    /// Returns the next useful instant (reference time; 0: none before the periodic pass).
    pub async fn pass(&mut self, bootctl: Result<String, CommandError>) -> RefTime {
        self.revise_anchor().await;
        let now = self.now();
        if !self.detect(now, bootctl) {
            return RefTime::NONE; // nothing new this pass; state and logind schedule stay as they are
        }
        let pending: Vec<PendingTarget> = self
            .state
            .targets
            .iter()
            .map(|t| PendingTarget { first_seen: t.first_seen, max_deferral: t.max_deferral })
            .collect();
        let suspended = self.boot_check(!pending.is_empty()).await;
        let (r, reboot_at) = self.compute(now, &pending, suspended).await;
        self.reconcile(now, reboot_at, &r).await;
        self.observe(now, reboot_at);
        let night_at = self.night(now, &r, suspended).await;
        self.wake(&r, suspended).await;
        self.publish(&r, reboot_at);
        self.save(false);
        self.next_wakeup(now, reboot_at, night_at)
    }

    /// Target of the default entry and update of the pending targets. False: pass abandoned.
    fn detect(&mut self, now: RefTime, bootctl: Result<String, CommandError>) -> bool {
        let output = match bootctl {
            Ok(o) => o,
            Err(e) => {
                journal!(Event::DetectFailed, error = e);
                return false;
            }
        };
        let target = match detect::parse_bootctl(&output)
            .and_then(|e| detect::target_from_entry(&e, &self.settings.esp_path, ""))
        {
            Ok(t) => t,
            Err(e) => {
                journal!(Event::InvalidTarget, error = e);
                return false;
            }
        };
        let system = target.system.clone();
        self.target = Some(target);
        if system == self.booted {
            st::clear_targets(&mut self.state);
            self.target_release = self.booted_release.clone();
            return true;
        }
        self.target_release = self.read_release(&system);
        let boot_id = self.state.boot.boot_id.clone();
        st::note_target(&mut self.state, &system, now, &boot_id, &self.target_release.pending(), self.first_seen_floor);
        if st::clamp_future(&mut self.state, now) {
            journal!(Event::ClockJump, reason = "future detection date brought back to now");
        }
        if !self.state.suspended_target.is_empty() && self.state.suspended_target != system {
            self.state.suspended_target.clear(); // new target: suspension lifted
        }
        let b = &mut self.state.boot;
        if b.pending_logged != system {
            b.pending_logged.clone_from(&system);
            journal!(Event::Pending, target = system, version = self.target_release.version);
        }
        // Older generation booted: a target detected during a previous boot is still pending
        // (it would have been removed if the computer had booted it).
        if !b.older_logged && self.state.targets.iter().any(|t| t.boot_id != b.boot_id) {
            b.older_logged = true;
            journal!(Event::BootedOlderGeneration, booted = self.booted, target = system);
        }
        true
    }

    /// Bootability check of the target. True if the restart is suspended.
    async fn boot_check(&mut self, pending: bool) -> bool {
        self.check = if self.gid_others.is_empty() { BootCheck::ok() } else { BootCheck::failed("gid-shared") };
        let target_system = self.target.as_ref().map(|t| t.system.clone()).unwrap_or_default();
        let target_failed = !self.state.suspended_target.is_empty() && self.state.suspended_target == target_system;
        let s = &self.settings;
        if pending
            && s.boot_check
            && !target_failed
            && self.gid_others.is_empty()
            && let Some(t) = &self.target
        {
            // D-Bus call only when the result is used
            let unit_result =
                if s.pcrlock_check() { self.sys.unit_result(&s.pcrlock_unit).await } else { String::new() };
            self.check = checks::boot_check(t, s, &unit_result);
            let b = &mut self.state.boot;
            if !self.check.ok && b.check_logged != self.check.reason {
                b.check_logged.clone_from(&self.check.reason);
                journal!(Event::BootCheckFailed, reason = self.check.reason, target = t.system);
            }
            if self.check.ok {
                b.check_logged.clear();
            }
        }
        target_failed || !self.check.ok
    }

    fn inputs(&self, now: RefTime, pending: &[PendingTarget], suspended: bool, urgent: bool) -> Inputs {
        let (s, b) = (&self.settings, &self.state.boot);
        Inputs {
            now,
            pending: pending.to_vec(),
            max_deferral: s.max_deferral,
            warning_delay: s.warning_delay,
            max_extension: s.max_extension,
            active_start: s.active_hours_start,
            active_end: s.active_hours_end,
            tz: system::local_tz(),
            scheduled: b.scheduled,
            extended_until: b.extended_until,
            grace_until: b.grace_until,
            urgent_started: urgent,
            suspended,
        }
    }

    /// Restart time: policy rules, then reboot-soon, 10-minute check and postponement.
    async fn compute(&mut self, now: RefTime, pending: &[PendingTarget], suspended: bool) -> (Outcome, RefTime) {
        // Floor: full until the urgent phase has started for this deadline
        let mut r = policy::compute_reboot_at(&self.inputs(now, pending, suspended, false));
        let key = r.key();
        if key.is_some() && self.state.boot.urgent_for == key {
            r = policy::compute_reboot_at(&self.inputs(now, pending, suspended, true));
        }
        if r.phase == Phase::Urgent && key.is_some() {
            self.state.boot.urgent_for = key;
        }
        let mut reboot_at = r.reboot_at;
        if self.state.boot.soon_at.is_some() && now - self.state.boot.soon_at > SOON_STALE {
            // reboot-soon whose restart did not happen (cancelled, refused): back to the policy time
            journal!(Event::ScheduleBlocked, reason = "reboot-soon request expired");
            self.state.boot.soon_at = RefTime::NONE;
        }
        let soon_at = self.state.boot.soon_at;
        if soon_at.is_some() && !pending.is_empty() && !suspended {
            reboot_at =
                if soon_at > now { soon_at } else { now + policy::FLOOR_AFTER_URGENT.min(self.settings.warning_delay) };
        }
        self.result = r;
        self.precheck(now, reboot_at).await;
        let b = &mut self.state.boot;
        if b.postponed_to.is_some() && reboot_at.is_some() {
            reboot_at = reboot_at.max(b.postponed_to);
        }
        b.last_reboot_at = reboot_at;
        (r, reboot_at)
    }

    /// 10 min before the time: blocking inhibitor of a system account -> postponed by 30 min (twice).
    async fn precheck(&mut self, now: RefTime, reboot_at: RefTime) {
        let b = &self.state.boot;
        if reboot_at.is_none() || reboot_at - now > PRECHECK_BEFORE || b.postponed_count >= MAX_POSTPONES {
            return;
        }
        if b.postponed_to.is_some() && b.postponed_to > now + PRECHECK_BEFORE {
            return;
        }
        let Ok(holders) = self.sys.blocking_shutdown_inhibitors().await else {
            return;
        };
        if !holders.is_empty() {
            let b = &mut self.state.boot;
            b.postponed_count += 1;
            b.postponed_to = reboot_at + POSTPONE;
            let to = self.to_real(self.state.boot.postponed_to);
            journal!(Event::InhibitorPostponed, holders = format!("{holders:?}"), to = to);
        }
    }

    fn enforced(&self) -> bool {
        self.settings.enforce || self.state.boot.soon_at.is_some()
    }

    /// logind schedule matching the expected state (a single slot, administrator respected).
    async fn reconcile(&mut self, now: RefTime, reboot_at: RefTime, r: &Outcome) {
        if self.shared.sleeping.load(Relaxed) {
            return; // going to sleep: the schedule was cancelled by the guard, nothing is scheduled
        }
        let key = r.key();
        let desired = if reboot_at.is_some() && self.enforced() { self.to_real(reboot_at) } else { RealTime::NONE };
        let (kind, usec) = match self.sys.scheduled_shutdown().await {
            Ok(v) => v,
            Err(e) => {
                journal!(Event::ScheduleBlocked, error = format!("reading logind: {e}"));
                return;
            }
        };
        let current = if kind.is_empty() { RealTime::NONE } else { RealTime::from_usec(usec) };
        let b = &mut self.state.boot;
        let ours = b.programmed_real.is_some() && kind == "reboot" && (current - b.programmed_real).abs() <= 1;
        if b.programmed_real.is_some() && !ours {
            // Replaced or cancelled by an administrator: respected for this deadline
            journal!(Event::ScheduleOverridden, ours = b.programmed_real, logind = current, kind = kind);
            b.programmed_real = RealTime::NONE;
            b.overridden_for = key;
        }
        if !kind.is_empty() && !ours {
            return; // slot used by an administrator
        }
        if desired.is_some() && key.is_some() && b.overridden_for == key {
            return;
        }
        if desired.is_none() {
            if ours {
                let _ = self.sys.cancel_scheduled().await;
                self.state.boot.programmed_real = RealTime::NONE;
                self.history.in_progress = None;
            }
            return;
        }
        if ours && (current - desired).abs() <= 60 {
            return;
        }
        let reason = if b.soon_at.is_some() {
            RebootReason::RebootSoon
        } else if r.scheduled.is_some() {
            RebootReason::Schedule
        } else {
            RebootReason::Deadline
        };
        self.begin_reboot(now, reason, desired, Event::ScheduleBlocked).await;
    }

    /// Durable reason in the history, then request to logind. False: refused (retried at the next pass).
    async fn begin_reboot(&mut self, now: RefTime, reason: RebootReason, at_real: RealTime, refused: Event) -> bool {
        if self.shared.sleeping.load(Relaxed) {
            return false; // going to sleep: retried after resume
        }
        let target = self.target.as_ref().map(|t| t.system.clone()).unwrap_or_default();
        self.history.in_progress =
            Some(InProgress { target, reason: reason.as_str().to_owned(), time: at_real, confirmed: false });
        self.save(true);
        // The guard waits for the end of the request before acting on sleep (flag cleared on
        // every way out of this block)
        {
            let _busy = guard::Scheduling::start(&self.shared);
            let night = reason == RebootReason::Opportunistic;
            let result = if night { self.sys.reboot_now().await } else { self.sys.schedule_reboot(at_real).await };
            if let Err(e) = result {
                journal!(refused, error = e);
                return false;
            }
            if night {
                self.state.boot.night_requested_real = at_real;
            } else {
                self.state.boot.programmed_real = at_real;
            }
            self.sync_shared();
        }
        let oldest = self.state.targets.iter().map(|t| t.first_seen).min().unwrap_or(now);
        journal!(Event::Reboot, reason = reason.as_str(), at = at_real, since = now - oldest);
        true
    }

    /// Observation mode: "would have restarted", once per mark.
    fn would_reboot(&mut self, mark: String, reason: RebootReason, at_real: RealTime) {
        let b = &mut self.state.boot;
        if !b.would_reboot.contains(&mark) {
            b.would_reboot.push(mark);
            let excess = b.would_reboot.len().saturating_sub(MAX_WOULD_REBOOT);
            b.would_reboot.drain(..excess);
            let check = if self.check.reason.is_empty() { "ok".to_owned() } else { self.check.reason.clone() };
            journal!(Event::WouldReboot, reason = reason.as_str(), at = at_real, boot_check = check);
        }
    }

    fn observe(&mut self, now: RefTime, reboot_at: RefTime) {
        if self.enforced() || reboot_at.is_none() || now < reboot_at {
            return;
        }
        let reason = if self.result.scheduled.is_some() { RebootReason::Schedule } else { RebootReason::Deadline };
        let at = self.to_real(reboot_at);
        self.would_reboot(format!("{}@{reboot_at}", reason.as_str()), reason, at);
    }

    // ------------------------------------------------------------ night restart

    /// A user session (local, SSH, remote desktop, locked; root included) blocks.
    ///
    /// The login screen (greeter) does not count; the session of the kiosk account
    /// (`kiosk-user`) does not block if logind reports it idle for 10 min.
    async fn blocking_sessions(&self) -> Result<bool, SysError> {
        let real = RealTime::now();
        let kiosk = self.settings.kiosk_user.as_deref();
        Ok(self.sys.sessions().await?.iter().any(|s| {
            system::interactive(&s.class)
                && !(kiosk == Some(s.user.as_str())
                    && s.idle
                    && s.idle_since.is_some()
                    && real - s.idle_since >= policy::CALM_DELAY)
        }))
    }

    /// Night restart of a free computer (§3.7). Returns the next useful instant (none: none).
    pub async fn night(&mut self, now: RefTime, r: &Outcome, suspended: bool) -> RefTime {
        if !r.pending || suspended || !self.settings.opportunistic_enabled || self.state.targets.is_empty() {
            if !r.pending {
                self.state.boot.calm_since = RefTime::NONE;
            }
            return RefTime::NONE;
        }
        let blocking = self.blocking_sessions().await.unwrap_or(true); // logind unavailable: be cautious
        let (oldest_seq, oldest_seen) = (self.state.targets[0].seq, self.state.targets[0].first_seen);
        let b = &mut self.state.boot;
        if blocking {
            b.calm_since = RefTime::NONE;
        } else if b.calm_since.is_none() {
            b.calm_since = now;
        }
        if b.night_for != oldest_seq || b.night_offset.is_none() {
            b.night_for = oldest_seq;
            b.night_offset = Some(random_below(self.settings.opportunistic_random_delay));
        }
        let s = &self.settings;
        let (due, next_at) = policy::night_reboot_due(&NightInputs {
            now,
            tz: system::local_tz(),
            active_start: s.active_hours_start,
            active_end: s.active_hours_end,
            calm_since: b.calm_since,
            random_offset: b.night_offset.unwrap_or(0),
            resumed_at: b.resumed_at,
            oldest_detection: oldest_seen,
        });
        if !due {
            return next_at;
        }
        let real = RealTime::now();
        if !s.enforce {
            let mark = format!("opportunistic@{}", b.night_for);
            self.would_reboot(mark, RebootReason::Opportunistic, real);
        } else if (b.night_requested_real.is_none() || real - b.night_requested_real >= NIGHT_REQUEST_VALIDITY)
            && !self.begin_reboot(now, RebootReason::Opportunistic, real, Event::NightRefused).await
        {
            self.history.in_progress = None; // nothing is scheduled: no confirmation possible
        }
        RefTime::NONE
    }

    // ------------------------------------------------------------ desktop wake-up

    async fn wake(&mut self, r: &Outcome, suspended: bool) {
        let s = &self.settings;
        let mut wanted = r.pending && !suspended && s.enforce && s.opportunistic_enabled && s.wake_desktops;
        if wanted {
            wanted = matches!(self.sys.chassis().await.as_str(), "desktop" | "server");
        }
        if wanted == self.state.boot.wake_active {
            return;
        }
        if let Err(e) = self.sys.wake_timer(wanted).await {
            // polkit permission missing (wake-up not deployed): retried at the next pass
            journal!(Event::WakeArmed, active = wanted, error = e);
            return;
        }
        self.state.boot.wake_active = wanted;
        journal!(Event::WakeArmed, active = wanted);
    }

    /// Next extra pass: urgent phase, 10-minute check, night restart.
    fn next_wakeup(&self, now: RefTime, reboot_at: RefTime, night_at: RefTime) -> RefTime {
        let mut moments: Vec<RefTime> = if reboot_at.is_some() {
            [reboot_at - self.settings.warning_delay, reboot_at - PRECHECK_BEFORE, reboot_at]
                .into_iter()
                .filter(|&m| m > now)
                .collect()
        } else {
            Vec::new()
        };
        if night_at > now {
            moments.push(night_at);
        }
        match moments.into_iter().min() {
            Some(m) if m - now + 1 < PASS_INTERVAL => (m + 1).max(now + 1),
            _ => RefTime::NONE,
        }
    }

    // ------------------------------------------------------------ D-Bus view

    fn empty_view(&self) -> View {
        let s = &self.settings;
        View {
            // Hours checked between 0 and 24 by the settings
            active_hours: (
                u8::try_from(s.active_hours_start).unwrap_or(0),
                u8::try_from(s.active_hours_end).unwrap_or(0),
            ),
            enforced: s.enforce,
            reminder_interval: system::non_negative(s.reminder_interval),
            product_name: s.product_name.clone(),
            ..View::default()
        }
    }

    fn publish(&mut self, r: &Outcome, reboot_at: RefTime) {
        let pending_rel: Vec<PendingRelease> = self.state.targets.iter().map(st::Target::release).collect();
        let boot_check = if !r.pending {
            CheckState::Unknown
        } else if !self.state.suspended_target.is_empty() && r.phase == Phase::Suspended {
            CheckState::TargetBootFailed
        } else if !self.check.ok {
            CheckState::Failed
        } else {
            CheckState::Ok
        };
        let real = |v: RefTime| self.to_real(v).to_dbus();
        let window = if self.settings.allow_user_schedule { (real(r.window.0), real(r.window.1)) } else { (0, 0) };
        self.view = View {
            pending: r.pending,
            phase: r.phase,
            grace_granted: self.state.boot.grace_until.is_some(),
            pending_since: real(self.state.targets.iter().map(|t| t.first_seen).min().unwrap_or(RefTime::NONE)),
            reboot_at: real(reboot_at),
            deadline: real(r.deadline),
            scheduled: real(r.scheduled),
            schedule_window: window,
            release: r
                .pending
                .then(|| release::synthesis(&pending_rel, &self.target_release, &self.booted_release.version)),
            enforced: self.enforced(),
            boot_check,
            extended_until: real(self.state.boot.extended_until),
            ..self.empty_view()
        };
    }

    // ------------------------------------------------------------ D-Bus actions

    fn rate(&mut self, uid: u32) -> Result<(), ReprError> {
        let t = Instant::now();
        let old = |f: &Instant| t.duration_since(*f).as_secs() > 60;
        self.calls.retain(|_, q| q.back().is_some_and(|f| !old(f))); // UIDs without recent calls
        let q = self.calls.entry(uid).or_default();
        while q.front().is_some_and(old) {
            q.pop_front();
        }
        if q.len() >= RATE_LIMIT {
            return Err(ReprError::TooManyRequests("Too many requests: try again in a minute.".into()));
        }
        q.push_back(t);
        Ok(())
    }

    fn refuse(uid: u32, e: ReprError) -> ReprError {
        journal!(Event::ScheduleRefused, uid = uid, reason = e.kind());
        e
    }

    /// UID of the caller, within the rate limit.
    async fn caller(&mut self, sender: &str) -> Result<u32, ReprError> {
        let uid =
            self.sys.caller_uid(sender).await.map_err(|e| ReprError::ZBus(zbus::Error::Failure(e.to_string())))?;
        self.rate(uid)?;
        Ok(uid)
    }

    /// Schedule and Cancel: rate, setting, polkit, no other open session.
    async fn common_checks(&mut self, sender: &str) -> Result<u32, ReprError> {
        let uid = self.caller(sender).await?;
        if !self.settings.allow_user_schedule {
            return Err(Self::refuse(uid, ReprError::Disabled("Scheduling is disabled on this computer.".into())));
        }
        if !self.sys.authorized(sender, ACTION_SCHEDULE).await {
            return Err(Self::refuse(
                uid,
                ReprError::NotAuthorized("Scheduling is reserved for the active local session.".into()),
            ));
        }
        // logind unavailable: refused (the rule must not open on an error)
        let others =
            self.sys.sessions().await.map_or(true, |l| l.iter().any(|s| system::interactive(&s.class) && s.uid != uid));
        if others {
            return Err(Self::refuse(
                uid,
                ReprError::OtherSessions("Another session is open on this computer.".into()),
            ));
        }
        Ok(uid)
    }

    /// Schedule asked by the user of the active local session (real time).
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `schedule-refused`).
    pub async fn schedule(&mut self, sender: &str, when_real: u64) -> Result<(), ReprError> {
        let uid = self.common_checks(sender).await?;
        if !self.view.pending {
            return Err(Self::refuse(uid, ReprError::NothingPending("No pending update.".into())));
        }
        let (low, high) = self.view.schedule_window;
        let out_of_window = || ReprError::OutOfWindow("Time outside the allowed range.".into());
        if low == 0 || when_real < low || when_real > high {
            return Err(Self::refuse(uid, out_of_window()));
        }
        let Some(scheduled) = RealTime::from_dbus(when_real).and_then(|t| self.to_ref(t)) else {
            return Err(Self::refuse(uid, out_of_window()));
        };
        self.state.boot.scheduled = scheduled;
        self.state.boot.urgent_for = RefTime::NONE;
        journal!(Event::Scheduled, uid = uid, at = when_real);
        Ok(())
    }

    /// Cancel of the user schedule.
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `schedule-refused`).
    pub async fn cancel_schedule(&mut self, sender: &str) -> Result<(), ReprError> {
        let uid = self.common_checks(sender).await?;
        if self.state.boot.scheduled.is_some() {
            self.state.boot.scheduled = RefTime::NONE;
            journal!(Event::ScheduleCancelled, uid = uid);
        }
        Ok(())
    }

    /// Refused support action (event support-refused): action and error name only, never the
    /// reason given (it may be free text when it is refused).
    fn support_refused(uid: u32, action: &str, e: ReprError) -> ReprError {
        journal!(Event::SupportRefused, uid = uid, action = action, reason = e.kind());
        e
    }

    /// Support group (polkit) and reason given as a ticket number.
    async fn support_checks(&self, sender: &str, reason: &str) -> Result<(), ReprError> {
        if !self.sys.authorized(sender, ACTION_MANAGE).await {
            return Err(ReprError::NotAuthorized("Action reserved for the support group.".into()));
        }
        // Ticket number only (ASCII, no free text): nothing personal or misleading reaches the journal
        if !REASON_RE.is_match(reason) {
            return Err(ReprError::InvalidReason("Expected reason: ticket number (e.g. INC-123456).".into()));
        }
        Ok(())
    }

    /// Extension of the deadline (support); a refusal is logged with the caller's UID.
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `support-refused`).
    pub async fn extend(&mut self, sender: &str, until_real: u64, reason: &str) -> Result<(), ReprError> {
        let uid = self.caller(sender).await?;
        let result = self.extend_as(uid, sender, until_real, reason).await;
        result.map_err(|e| Self::support_refused(uid, "extend", e))
    }

    async fn extend_as(&mut self, uid: u32, sender: &str, until_real: u64, reason: &str) -> Result<(), ReprError> {
        self.support_checks(sender, reason).await?;
        let r = self.result;
        if !r.pending || r.security_deadline.is_none() {
            return Err(ReprError::NothingPending("No current deadline.".into()));
        }
        let until = RealTime::from_dbus(until_real).and_then(|t| self.to_ref(t)).unwrap_or(RefTime::NONE);
        if until <= r.deadline {
            return Err(ReprError::OutOfWindow(
                "The date must be after the current deadline (to bring it forward: reboot-soon).".into(),
            ));
        }
        if self.state.boot.extended_deadline == r.security_deadline {
            return Err(ReprError::AlreadyExtended("An extension was already granted for this deadline.".into()));
        }
        let b = &mut self.state.boot;
        b.extended_until = until.min(r.security_deadline + self.settings.max_extension);
        b.extended_deadline = r.security_deadline;
        let at = self.to_real(self.state.boot.extended_until);
        journal!(Event::Extended, uid = uid, until = at, reason = reason);
        Ok(())
    }

    /// Restart within the notice delay (support); a refusal is logged with the caller's UID.
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `support-refused`).
    pub async fn reboot_soon(&mut self, sender: &str, reason: &str) -> Result<(), ReprError> {
        let uid = self.caller(sender).await?;
        let result = self.reboot_soon_as(uid, sender, reason).await;
        result.map_err(|e| Self::support_refused(uid, "reboot-soon", e))
    }

    async fn reboot_soon_as(&mut self, uid: u32, sender: &str, reason: &str) -> Result<(), ReprError> {
        self.support_checks(sender, reason).await?;
        let now = self.now();
        if !self.result.pending {
            return Err(ReprError::NothingPending("No pending update.".into()));
        }
        let b = &mut self.state.boot;
        if b.reboot_soon_at.is_some() && now - b.reboot_soon_at < REBOOT_SOON_INTERVAL {
            return Err(ReprError::TooManyRequests("reboot-soon: at most once per hour.".into()));
        }
        b.reboot_soon_at = now;
        b.soon_at = now + self.settings.warning_delay;
        b.overridden_for = RefTime::NONE;
        self.state.suspended_target.clear(); // lifts a target-boot-failed suspension
        let at = self.to_real(self.state.boot.soon_at);
        journal!(Event::RebootSoon, uid = uid, at = at, reason = reason);
        Ok(())
    }

    // ------------------------------------------------------------ sleep and shutdown

    /// `PrepareForSleep`, after the guard (which cancelled the daemon's schedule before sleep):
    /// times of sleep and resume, grace period on resume. `boottime`: `CLOCK_BOOTTIME` when the
    /// signal came. True: a pass is needed.
    pub fn on_prepare_sleep(&mut self, start: bool, boottime: f64) -> bool {
        if start {
            self.state.boot.sleep_started = self.reference_at(boottime);
            self.state.boot.programmed_real = RealTime::NONE; // cancelled by the guard if logind still had it
            self.save(false);
            return false;
        }
        let now = self.reference_at(boottime);
        let b = &mut self.state.boot;
        b.resumed_at = now;
        let slept = if b.sleep_started.is_some() { now - b.sleep_started } else { 0 };
        let granted = policy::grace_until(now, slept, b.last_reboot_at, self.settings.absence_grace, b.grace_used);
        if granted.is_some() {
            let old = b.last_reboot_at;
            (b.grace_until, b.grace_used) = (granted, true);
            if b.scheduled.is_some() && b.scheduled < now {
                b.scheduled = RefTime::NONE; // past schedule removed
            }
            let (before, after) = (self.to_real(old), self.to_real(granted));
            journal!(Event::Grace, before = before, after = after, slept = slept);
        }
        self.save(false);
        true
    }

    // ------------------------------------------------------------ files

    /// Writes only if the content changed (history: always when asked).
    pub fn save(&mut self, force_history: bool) {
        self.sync_shared();
        let data = st::encode(&st::state_to_json(&self.state));
        let hdata = st::encode(&st::history_to_json(&self.history));
        let result = (|| {
            if data != self.saved_state {
                st::write_atomic(&self.state_path, &data)?;
                self.saved_state = data;
            }
            if force_history || hdata != self.saved_history {
                st::write_atomic(&self.history_path, &hdata)?;
                self.saved_history = hdata;
            }
            Ok::<_, std::io::Error>(())
        })();
        if let Err(e) = result {
            journal!(Event::StateWriteFailed, error = e);
        }
    }
}

#[cfg(test)]
#[path = "daemon_tests.rs"]
mod tests;
