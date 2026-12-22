// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! basculed daemon: passes, reconciliation with logind, D-Bus actions, sleep and shutdown.
//!
//! This file holds the state of the daemon, its clocks, the start and the passes; the
//! submodules add the logind schedule, the night restart, the D-Bus actions and the power
//! events to the same `Daemon`.
//!
//! Detection, deadline and active hours, scheduling, logind scheduling, sleep protection,
//! confirmation at shutdown, bootability check, target-boot-failed suspension, observation
//! mode, history, support tool, night restart, kiosk, grace period, desktop wake-up.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use regex::Regex;

use crate::checks::{self, BootCheck, CheckState};
use crate::detect::{self, BootTarget};
use crate::guard::{self, Shared};
use crate::iface::View;
use crate::journal::Event;
use crate::policy::{self, AnchorChange, Inputs, Outcome, PendingTarget, Phase};
use crate::release::{self, Release};
use crate::settings::{self, Settings};
use crate::state::{self as st, History, HistoryView, State};
use crate::system::{self, CommandError, SysApi};
use crate::time::{RealTime, RefTime};

mod actions; // D-Bus actions
mod night; // night restart, desktop wake-up
mod power; // previous boot, sleep and resume
mod schedule; // logind schedule, start of a restart

/// Periodic pass (seconds).
pub const PASS_INTERVAL: i64 = 300;
/// Liveness signal `WATCHDOG=1` sent to systemd (seconds).
pub const WATCHDOG_INTERVAL: u64 = 30;
/// Calls per minute and per UID.
pub(crate) const RATE_LIMIT: usize = 10;
/// `reboot-soon`: once per hour at most (seconds).
pub(crate) const REBOOT_SOON_INTERVAL: i64 = 3600;
/// polkit action of scheduling (active local session).
pub(crate) const ACTION_SCHEDULE: &str = "fr.giubai.bascule.schedule";
/// polkit action of the active hours chosen by the user (active local session).
pub(crate) const ACTION_ACTIVE_HOURS: &str = "fr.giubai.bascule.active-hours";
/// polkit action of the support (extension, restart within the notice delay).
pub(crate) const ACTION_MANAGE: &str = "fr.giubai.bascule.manage";
/// Marks of the observation mode kept (one per restart that would have happened).
pub(crate) const MAX_WOULD_REBOOT: usize = 20;
/// reboot-soon request abandoned when its time is this far behind (restart did not happen).
pub(crate) const SOON_STALE: i64 = 600;
/// Check 10 min before the time.
pub(crate) const PRECHECK_BEFORE: i64 = 600;
/// Postponement when a system account holds a blocking inhibitor.
pub(crate) const POSTPONE: i64 = 1800;
/// Postponements for a system account inhibitor, at most.
pub(crate) const MAX_POSTPONES: i64 = 2;
/// Group of the daemon, whose GID must not be shared (§3.1).
pub(crate) const GROUP_NAME: &str = "bascule";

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
    pub(crate) sys: S,
    /// Effective settings.
    pub(crate) settings: Settings,
    /// Persistent state (`state.json`).
    pub(crate) state: State,
    /// History and entry in progress (`history.json`).
    pub history: History,
    /// Path of `state.json`.
    pub(crate) state_path: PathBuf,
    /// Path of `history.json`.
    pub(crate) history_path: PathBuf,
    /// `bootctl` binary (set by the NixOS module).
    pub(crate) bootctl: String,
    /// Link to the booted system (`/run/booted-system`).
    pub(crate) booted_link: String,
    /// Booted generation (path in the store); empty if unknown.
    pub(crate) booted: String,
    /// Version log of the booted generation.
    pub(crate) booted_release: Release,
    /// Default boot entry found by the last pass.
    pub(crate) target: Option<BootTarget>,
    /// Version log of the target.
    pub(crate) target_release: Release,
    /// Last bootability check.
    pub(crate) check: BootCheck,
    /// Last computation of the restart time.
    pub(crate) result: Outcome,
    /// Properties published on D-Bus.
    pub view: View,
    /// Other groups holding the GID of the daemon (restart suspended if any).
    pub(crate) gid_others: Vec<String>,
    /// Detection date imposed for a recreated state (start of the computer).
    pub(crate) first_seen_floor: Option<RefTime>,
    /// `CLOCK_BOOTTIME` at the start of the daemon.
    pub(crate) boottime_at_start: f64,
    calls: HashMap<u32, VecDeque<Instant>>,
    /// Shared with the sleep and shutdown task (guard.rs).
    pub shared: Arc<Shared>,
    saved_state: Vec<u8>,
    saved_history: Vec<u8>,
}

impl<S: SysApi> Daemon<S> {
    /// Daemon with the paths of the environment (`BASCULE_CONFIG`, `BASCULE_STATE_DIR`) or the defaults.
    pub fn new(sys: S) -> Self {
        let config_path = env("BASCULE_CONFIG", settings::CONFIG_PATH);
        let state_dir = PathBuf::from(env("BASCULE_STATE_DIR", st::STATE_DIR));
        Self::open(sys, &config_path, &state_dir)
    }

    /// Daemon with explicit paths: settings file, directory of the state and history.
    pub(crate) fn open(sys: S, config_path: &str, state_dir: &Path) -> Self {
        let (settings, problems) = settings::parse(st::read_bytes(config_path, st::MAX_FILE_BYTES).as_deref());
        // One field per section: each one fits in a journal field
        let values = settings::as_json(&settings);
        journal!(Event::Config, daemon = values["daemon"], ui = values["ui"], system = values["system"]);
        if !problems.is_empty() {
            journal!(Event::ConfigInvalid, keys = problems.join(","));
        }
        // GID used in the ESP mount options: it must belong to the daemon only
        let gid = rustix::process::getgid().as_raw();
        let gid_others = checks::gid_shared(gid, GROUP_NAME, &env("BASCULE_GROUP_FILE", "/etc/group"));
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
            bootctl: std::env::var("BASCULE_BOOTCTL").unwrap_or_else(|_| "/run/current-system/sw/bin/bootctl".into()),
            booted_link: env("BASCULE_BOOTED_SYSTEM", "/run/booted-system"),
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
    pub(crate) fn offset(&self) -> i64 {
        let b = &self.state.boot;
        let reference = system::seconds_f64(b.anchor_real.secs()) + (system::boottime() - b.anchor_boottime).max(0.0);
        policy::whole_seconds((reference - system::real_now_precise()).round())
    }

    /// Reference time -> real time (none stays none). One of the two conversions between the clocks.
    pub(crate) fn to_real(&self, reference: RefTime) -> RealTime {
        if reference.is_some() { RealTime::from_secs(reference.secs() - self.offset()) } else { RealTime::NONE }
    }

    /// Real time -> reference time; `None` if out of range (no wrap-around). The other conversion.
    pub(crate) fn to_ref(&self, real: RealTime) -> Option<RefTime> {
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
                self.booted_release = self.read_release(&self.booted);
            }
            Err(e) => journal!(Event::DetectFailed, error = e),
        }
        if !self.booted.is_empty() {
            self.handle_previous_boot();
        }
    }

    fn read_release(&self, system_path: &str) -> Release {
        let data = detect::read_store_file(system_path, release::RELEASE_FILE, release::MAX_FILE_BYTES, "");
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
        let max_deferral = self.target_release.max_deferral(&self.booted_release);
        st::note_target(&mut self.state, &system, now, &boot_id, max_deferral, self.first_seen_floor);
        if st::clamp_future(&mut self.state, now) {
            journal!(Event::ClockJump, reason = "future detection date brought back to now");
        }
        if !self.state.suspended_target.is_empty() && self.state.suspended_target != system {
            self.state.suspended_target.clear(); // new target: suspension lifted
        }
        let b = &mut self.state.boot;
        if b.pending.pending_logged != system {
            b.pending.pending_logged.clone_from(&system);
            journal!(Event::Pending, target = system, version = self.target_release.version());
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

    /// Effective active hours (start, end): the choice of a user when the settings allow it and
    /// it is still within their limits, otherwise those of the settings (§3.4).
    pub(crate) fn active_hours(&self) -> (i64, i64) {
        let s = &self.settings;
        match self.state.user_active_hours {
            Some((start, end)) if s.active_hours_user && s.user_hours_allowed(start, end) => (start, end),
            _ => (s.active_hours_start, s.active_hours_end),
        }
    }

    fn inputs(&self, now: RefTime, pending: &[PendingTarget], suspended: bool, urgent: bool) -> Inputs {
        let (s, b) = (&self.settings, &self.state.boot);
        let (active_start, active_end) = self.active_hours();
        Inputs {
            now,
            pending: pending.to_vec(),
            max_deferral: s.max_deferral,
            warning_delay: s.warning_delay,
            max_extension: s.max_extension,
            active_start,
            active_end,
            tz: system::local_tz(),
            scheduled: b.pending.scheduled,
            extended_until: b.pending.extended_until,
            grace_until: b.pending.grace_until,
            urgent_started: urgent,
            suspended,
        }
    }

    /// Restart time: policy rules, then reboot-soon, 10-minute check and postponement.
    async fn compute(&mut self, now: RefTime, pending: &[PendingTarget], suspended: bool) -> (Outcome, RefTime) {
        // Floor: full until the urgent phase has started for this deadline
        let mut r = policy::compute_reboot_at(&self.inputs(now, pending, suspended, false));
        let key = r.key();
        if key.is_some() && self.state.boot.pending.urgent_for == key {
            r = policy::compute_reboot_at(&self.inputs(now, pending, suspended, true));
        }
        if r.phase == Phase::Urgent && key.is_some() {
            self.state.boot.pending.urgent_for = key;
        }
        let mut reboot_at = r.reboot_at;
        if self.state.boot.pending.soon_at.is_some() && now - self.state.boot.pending.soon_at > SOON_STALE {
            // reboot-soon whose restart did not happen (cancelled, refused): back to the policy time
            journal!(Event::ScheduleBlocked, reason = "reboot-soon request expired");
            self.state.boot.pending.soon_at = RefTime::NONE;
        }
        let soon_at = self.state.boot.pending.soon_at;
        if soon_at.is_some() && !pending.is_empty() && !suspended {
            reboot_at =
                if soon_at > now { soon_at } else { now + policy::FLOOR_AFTER_URGENT.min(self.settings.warning_delay) };
        }
        self.result = r;
        self.precheck(now, reboot_at).await;
        let b = &mut self.state.boot;
        if b.pending.postponed_to.is_some() && reboot_at.is_some() {
            reboot_at = reboot_at.max(b.pending.postponed_to);
        }
        b.pending.last_reboot_at = reboot_at;
        (r, reboot_at)
    }

    // ------------------------------------------------------------ D-Bus view

    fn empty_view(&self) -> View {
        let s = &self.settings;
        // Hours checked between 0 and 24 by the settings
        let hour = |h: i64| u8::try_from(h).unwrap_or(0);
        let (start, end) = self.active_hours();
        View {
            active_hours: (hour(start), hour(end)),
            enforced: s.enforce,
            reminder_interval: system::non_negative(s.reminder_interval),
            product_name: s.product_name.clone(),
            always_show_icon: s.always_show_icon,
            // Choice of the active hours: allowed, default value, limits (§3.4)
            user_hours: s.active_hours_user.then(|| {
                (
                    hour(s.active_hours_start),
                    hour(s.active_hours_end),
                    hour(s.active_hours_max_length),
                    hour(s.active_hours_latest_end),
                )
            }),
            ..View::default()
        }
    }

    fn publish(&mut self, r: &Outcome, reboot_at: RefTime) {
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
            grace_granted: self.state.boot.pending.grace_until.is_some(),
            pending_since: real(self.state.targets.iter().map(|t| t.first_seen).min().unwrap_or(RefTime::NONE)),
            reboot_at: real(reboot_at),
            deadline: real(r.deadline),
            scheduled: real(r.scheduled),
            schedule_window: window,
            release: r.pending.then(|| {
                let security = self.state.targets.iter().any(|t| t.max_deferral > 0);
                release::synthesis(&self.target_release, &self.booted_release, security)
            }),
            enforced: self.enforced(),
            boot_check,
            extended_until: real(self.state.boot.pending.extended_until),
            ..self.empty_view()
        };
    }

    // ------------------------------------------------------------ files

    /// History published on D-Bus: entries with their notes, read from the booted log (§3.6).
    #[must_use]
    pub fn history_view(&self) -> Vec<HistoryView> {
        self.history.view(&self.booted_release)
    }

    /// Writes only if the content changed (history: always when asked).
    pub(crate) fn save(&mut self, force_history: bool) {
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
mod tests;
