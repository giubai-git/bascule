// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Night restart, kiosk, grace period, wake-up, shared GID, logind schedule, sleep and shutdown
//! (daemon and guard with a fake system).

use std::cell::{Cell, RefCell};
use std::future::{Future, ready};
use std::os::fd::OwnedFd;
use std::sync::atomic::Ordering::Relaxed;

use super::*;
use crate::iface::BasculeError;
use crate::state::{InProgress, RebootReason};
use crate::system::{SessionInfo, SysError};

const GEN: &str = "/nix/store/33333333333333333333333333333333-nixos-system-x";

#[derive(Default)]
struct FakeSys {
    sessions: RefCell<Vec<SessionInfo>>,
    reboots: Cell<u32>,
    refuse: Cell<bool>,
    chassis: RefCell<String>,
    wake_calls: RefCell<Vec<bool>>,
    logind_down: Cell<bool>,
    /// logind schedule (kind, microseconds)
    scheduled: RefCell<(String, u64)>,
    cancels: Cell<u32>,
    inhibitors: RefCell<Vec<(String, u32)>>,
}

// The fake answers at once: each method returns a ready future (no `async` without `.await`).
impl SysApi for FakeSys {
    fn caller_uid(&self, _sender: &str) -> impl Future<Output = Result<u32, SysError>> {
        ready(Ok(1000))
    }
    fn authorized(&self, _sender: &str, _action: &str) -> impl Future<Output = bool> {
        ready(true)
    }
    fn scheduled_shutdown(&self) -> impl Future<Output = Result<(String, u64), SysError>> {
        ready(Ok(self.scheduled.borrow().clone()))
    }
    fn schedule_reboot(&self, at: RealTime) -> impl Future<Output = Result<(), SysError>> {
        *self.scheduled.borrow_mut() = ("reboot".into(), at.to_usec());
        ready(Ok(()))
    }
    fn cancel_scheduled(&self) -> impl Future<Output = Result<bool, SysError>> {
        self.cancels.set(self.cancels.get() + 1);
        *self.scheduled.borrow_mut() = (String::new(), 0);
        ready(Ok(true))
    }
    fn reboot_now(&self) -> impl Future<Output = Result<(), SysError>> {
        if self.refuse.get() {
            return ready(Err(SysError::Bus(zbus::Error::Failure("blocking inhibitor".into()))));
        }
        self.reboots.set(self.reboots.get() + 1);
        ready(Ok(()))
    }
    fn inhibit_delay(&self, _what: &str, _why: &str) -> impl Future<Output = Result<OwnedFd, SysError>> {
        ready(Err(SysError::Bus(zbus::Error::Failure("no logind".into()))))
    }
    fn blocking_shutdown_inhibitors(&self) -> impl Future<Output = Result<Vec<(String, u32)>, SysError>> {
        ready(Ok(self.inhibitors.borrow().clone()))
    }
    fn sessions(&self) -> impl Future<Output = Result<Vec<SessionInfo>, SysError>> {
        if self.logind_down.get() {
            return ready(Err(SysError::Timeout(system::SESSIONS_TIMEOUT)));
        }
        ready(Ok(self.sessions.borrow().clone()))
    }
    fn chassis(&self) -> impl Future<Output = String> {
        ready(self.chassis.borrow().clone())
    }
    fn wake_timer(&self, active: bool) -> impl Future<Output = Result<(), SysError>> {
        self.wake_calls.borrow_mut().push(active);
        ready(Ok(()))
    }
    fn ntp_synchronized(&self) -> impl Future<Output = bool> {
        ready(true)
    }
    fn unit_result(&self, _unit: &str) -> impl Future<Output = String> {
        ready("success".into())
    }
}

fn daemon(extra: &serde_json::Value) -> (tempfile::TempDir, Daemon<FakeSys>, RefTime) {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = serde_json::json!({"version": 1, "daemon": {"active-hours-start": 0, "active-hours-end": 0,
                                                             "night-random-delay": 0}});
    for (k, v) in extra.as_object().unwrap() {
        cfg["daemon"][k] = v.clone();
    }
    let config = dir.path().join("config.json");
    std::fs::write(&config, cfg.to_string()).unwrap();
    let sys = FakeSys { chassis: RefCell::new("desktop".into()), ..Default::default() };
    let mut d = Daemon::open(sys, config.to_str().unwrap(), dir.path());
    let now = d.now();
    let bid = d.state.boot.boot_id.clone();
    st::note_target(&mut d.state, GEN, now - 7200, &bid, 0, None);
    (dir, d, now)
}

fn outcome(now: RefTime, pending: bool) -> Outcome {
    Outcome {
        pending,
        deadline: now + 86400,
        security_deadline: now + 86400,
        reboot_at: now + 86400,
        phase: Phase::Normal,
        window: (RefTime::NONE, RefTime::NONE),
        scheduled: RefTime::NONE,
    }
}

fn session(uid: u32, class: &str, idle: bool, idle_since: RealTime, user: &str) -> SessionInfo {
    SessionInfo { uid, class: class.into(), idle, idle_since, user: user.into() }
}

/// Computer quiet for more than 10 min, pending update: night pass (`suspended`: restart suspended).
async fn night_after_calm(d: &mut Daemon<FakeSys>, now: RefTime, suspended: bool) {
    d.state.boot.calm_since = now - 700;
    d.night(now, &outcome(now, true), suspended).await;
}

#[tokio::test(flavor = "current_thread")]
async fn night_free_computer() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    night_after_calm(&mut d, now, false).await;
    assert_eq!(d.sys.reboots.get(), 1);
    assert_eq!(d.history.in_progress.as_ref().unwrap().reason, RebootReason::Opportunistic);
    d.night(now, &outcome(now, true), false).await;
    assert_eq!(d.sys.reboots.get(), 1); // request in progress: no second request
}

#[tokio::test(flavor = "current_thread")]
async fn night_open_session_or_login_screen() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    *d.sys.sessions.borrow_mut() = vec![session(1000, "user", true, RealTime::now() - 7200, "agent")];
    night_after_calm(&mut d, now, false).await;
    assert_eq!((d.sys.reboots.get(), d.state.boot.calm_since), (0, RefTime::NONE));
    // Root logged in over SSH (class "user-early" since systemd 256): blocks too
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    *d.sys.sessions.borrow_mut() = vec![session(0, "user-early", false, RealTime::NONE, "root")];
    night_after_calm(&mut d, now, false).await;
    assert_eq!((d.sys.reboots.get(), d.state.boot.calm_since), (0, RefTime::NONE));
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    *d.sys.sessions.borrow_mut() = vec![session(60, "greeter", false, RealTime::NONE, "gdm")];
    night_after_calm(&mut d, now, false).await;
    assert_eq!(d.sys.reboots.get(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn kiosk() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({"kiosk-user": "kiosk"}));
    *d.sys.sessions.borrow_mut() = vec![session(1001, "user", true, RealTime::now() - 900, "kiosk")];
    night_after_calm(&mut d, now, false).await;
    assert_eq!(d.sys.reboots.get(), 1);
    let (_dir, mut d, now) = daemon(&serde_json::json!({"kiosk-user": "kiosk"}));
    *d.sys.sessions.borrow_mut() = vec![session(1001, "user", false, RealTime::NONE, "kiosk")];
    night_after_calm(&mut d, now, false).await;
    assert_eq!(d.sys.reboots.get(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn night_refused_observation_suspension() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    d.sys.refuse.set(true);
    night_after_calm(&mut d, now, false).await;
    assert!(d.sys.reboots.get() == 0 && d.history.in_progress.is_none());
    let (_dir, mut o, now) = daemon(&serde_json::json!({"enforce": false}));
    night_after_calm(&mut o, now, false).await;
    assert_eq!(o.sys.reboots.get(), 0);
    assert!(o.state.boot.would_reboot.iter().any(|m| m.starts_with("opportunistic@")));
    let (_dir, mut s, now) = daemon(&serde_json::json!({}));
    night_after_calm(&mut s, now, true).await;
    assert_eq!(s.sys.reboots.get(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn grace_period_on_resume() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    let b = &mut d.state.boot;
    b.pending.last_reboot_at = now + 600;
    b.pending.scheduled = now - 10;
    b.sleep_started = now - 3 * 86400;
    assert!(d.on_prepare_sleep(false, system::boottime()));
    let b = &d.state.boot;
    assert!(
        b.pending.grace_used && (b.pending.grace_until - (now + 14400)).abs() <= 2 && b.pending.scheduled.is_none()
    );
    let first = b.pending.grace_until;
    d.state.boot.sleep_started = d.now() - 3 * 86400;
    d.on_prepare_sleep(false, system::boottime());
    assert_eq!(d.state.boot.pending.grace_until, first); // once per pending update
}

#[tokio::test(flavor = "current_thread")]
async fn desktop_wake_up() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    d.wake(&outcome(now, true), false).await;
    assert!(*d.sys.wake_calls.borrow() == [true] && d.state.boot.wake_active);
    d.wake(&outcome(now, true), false).await;
    assert_eq!(*d.sys.wake_calls.borrow(), [true]);
    d.wake(&outcome(now, false), false).await;
    assert_eq!(*d.sys.wake_calls.borrow(), [true, false]);
    let (_dir, mut p, now) = daemon(&serde_json::json!({}));
    *p.sys.chassis.borrow_mut() = "laptop".into();
    p.wake(&outcome(now, true), false).await;
    assert_eq!(*p.sys.wake_calls.borrow(), Vec::<bool>::new());
    let (_dir, mut o, now) = daemon(&serde_json::json!({"enforce": false}));
    o.wake(&outcome(now, true), false).await;
    assert_eq!(*o.sys.wake_calls.borrow(), Vec::<bool>::new());
}

#[tokio::test(flavor = "current_thread")]
async fn shared_gid_suspends() {
    let (_dir, mut d, _now) = daemon(&serde_json::json!({}));
    d.gid_others = vec!["other".into()];
    assert!(d.boot_check(true).await);
    assert_eq!(d.check, BootCheck::failed("gid-shared"));
}

#[tokio::test(flavor = "current_thread")]
async fn scheduling_and_support() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({"max-deferral": 86400}));
    let pending: Vec<PendingTarget> =
        d.state.targets.iter().map(|t| PendingTarget { first_seen: t.first_seen, max_deferral: 0 }).collect();
    let (r, reboot_at) = d.compute(now, &pending, false).await;
    d.publish(&r, reboot_at);
    assert!(d.view.pending && d.view.reboot_at > 0);
    let (low, _) = d.view.schedule_window;
    assert!(matches!(d.schedule(":1.1", low - 10).await, Err(BasculeError::OutOfWindow(_))));
    d.schedule(":1.1", low + 60).await.unwrap();
    assert!(d.state.boot.pending.scheduled.is_some());
    d.cancel_schedule(":1.1").await.unwrap();
    assert!(d.state.boot.pending.scheduled.is_none());
    assert!(matches!(d.reboot_soon(":1.1", "Jean Dupont").await, Err(BasculeError::InvalidReason(_))));
    // Ticket number only: no free text (data minimization)
    assert!(matches!(d.reboot_soon(":1.1", "INC-123456 asked by John").await, Err(BasculeError::InvalidReason(_))));
    d.reboot_soon(":1.1", "INC-123456").await.unwrap();
    assert!(matches!(d.reboot_soon(":1.1", "INC-123457").await, Err(BasculeError::TooManyRequests(_))));
    assert!(d.enforced());
    // Out-of-range times: refused, never wrapped around (no overflow, even in a debug build)
    assert!(matches!(d.schedule(":1.1", u64::MAX).await, Err(BasculeError::OutOfWindow(_))));
    assert!(matches!(d.extend(":1.1", u64::MAX, "INC-1234").await, Err(BasculeError::OutOfWindow(_))));
    d.calls.clear(); // per-UID limit (10 calls a minute): tested in rate_limit_per_uid
    // Extension: one per deadline, forward only
    let until = (d.to_real(r.deadline) + 3600).to_dbus();
    d.extend(":1.1", until, "INC-1234").await.unwrap();
    assert!(matches!(d.extend(":1.1", until + 3600, "INC-1234").await, Err(BasculeError::AlreadyExtended(_))));
    *d.sys.sessions.borrow_mut() = vec![session(1001, "user", false, RealTime::NONE, "other")];
    assert!(matches!(d.cancel_schedule(":1.1").await, Err(BasculeError::OtherSessions(_))));
}

#[tokio::test(flavor = "current_thread")]
async fn active_hours_chosen_by_the_user() {
    // Set by the administrator: not changeable
    let (_dir, mut d, _now) = daemon(&serde_json::json!({}));
    assert!(matches!(d.set_active_hours(":1.1", 7, 17).await, Err(BasculeError::Disabled(_))));
    assert_eq!(d.view.user_hours, None);
    // Left to the user: default 8-18, 18 h at most, ending at 22:00 at the latest
    let user = serde_json::json!({"active-hours-start": 8, "active-hours-end": 18, "active-hours-user": true});
    let (dir, mut d, now) = daemon(&user);
    assert_eq!((d.view.active_hours, d.view.user_hours), ((8, 18), Some((8, 18, 18, 22))));
    d.set_active_hours(":1.1", 7, 17).await.unwrap();
    assert_eq!((d.state.user_active_hours, d.active_hours(), d.view.active_hours), (Some((7, 17)), (7, 17), (7, 17)));
    let inputs = d.inputs(now, &pending(&d), false, false);
    assert_eq!((inputs.active_start, inputs.active_end), (7, 17));
    for (start, end) in [(3, 22), (10, 23), (12, 12), (18, 8)] {
        assert!(
            matches!(d.set_active_hours(":1.1", start, end).await, Err(BasculeError::OutOfWindow(_))),
            "{start}-{end}"
        );
    }
    assert_eq!(d.active_hours(), (7, 17)); // refusals change nothing
    d.calls.clear();
    // Kept across a restart of the daemon (saved at once)
    let config = dir.path().join("config.json");
    let reopened = Daemon::open(FakeSys::default(), config.to_str().unwrap(), dir.path());
    assert_eq!((reopened.active_hours(), reopened.view.active_hours), ((7, 17), (7, 17)));
    // Default value restored: stored as "no choice", so that a new default applies
    d.set_active_hours(":1.1", 8, 18).await.unwrap();
    assert_eq!(d.state.user_active_hours, None);
    *d.sys.sessions.borrow_mut() = vec![session(1001, "user", false, RealTime::NONE, "other")];
    assert!(matches!(d.set_active_hours(":1.1", 9, 17).await, Err(BasculeError::OtherSessions(_))));
    // The administrator sets the hours later: the earlier choice no longer applies
    d.state.user_active_hours = Some((9, 17));
    d.settings.active_hours_user = false;
    assert_eq!(d.active_hours(), (8, 18));
}

fn pending(d: &Daemon<FakeSys>) -> Vec<PendingTarget> {
    d.state.targets.iter().map(|t| PendingTarget { first_seen: t.first_seen, max_deferral: t.max_deferral }).collect()
}

#[tokio::test(flavor = "current_thread")]
async fn rollback_then_new_update_keeps_its_own_deadline() {
    // reboot-soon on G2, rollback by an administrator (nothing pending), then G3 in the same boot
    let (_dir, mut d, now) = daemon(&serde_json::json!({"max-deferral": 604_800}));
    d.state.boot.pending.soon_at = now + 900;
    d.state.boot.pending.grace_until = now + 600;
    d.state.boot.pending.scheduled = now + 1800;
    st::clear_targets(&mut d.state);
    let bid = d.state.boot.boot_id.clone();
    let g3 = "/nix/store/44444444444444444444444444444444-nixos-system-y";
    st::note_target(&mut d.state, g3, now, &bid, 0, None);
    let (_r, at) = d.compute(now + 1000, &pending(&d), false).await;
    assert!(at >= now + 604_800, "G3 restarted {} s after its detection", at - now);
}

#[tokio::test(flavor = "current_thread")]
async fn expired_reboot_soon_is_dropped() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({"max-deferral": 604_800}));
    d.state.boot.pending.soon_at = now - SOON_STALE - 1; // restart did not happen
    let (_r, at) = d.compute(now, &pending(&d), false).await;
    assert!(d.state.boot.pending.soon_at.is_none());
    assert!(at > now + 86_400);
}

#[tokio::test(flavor = "current_thread")]
async fn other_session_rule_closed_when_logind_fails() {
    let (_dir, mut d, _now) = daemon(&serde_json::json!({}));
    d.sys.logind_down.set(true);
    assert!(matches!(d.cancel_schedule(":1.1").await, Err(BasculeError::OtherSessions(_))));
    d.sys.logind_down.set(false);
    assert!(d.cancel_schedule(":1.1").await.is_ok());
    // An administrator logged in as root counts as another session
    *d.sys.sessions.borrow_mut() = vec![session(0, "user-early", false, RealTime::NONE, "root")];
    assert!(matches!(d.cancel_schedule(":1.1").await, Err(BasculeError::OtherSessions(_))));
    *d.sys.sessions.borrow_mut() = vec![
        session(1000, "user", false, RealTime::NONE, "agent"),
        session(0, "manager-early", false, RealTime::NONE, "root"),
    ];
    assert!(d.cancel_schedule(":1.1").await.is_ok());
}

#[test]
fn random_draw_in_range() {
    for _ in 0..50 {
        assert!((0..=10).contains(&random_below(10)));
    }
    assert_eq!(random_below(0), 0);
}

#[test]
fn rate_limit_per_uid() {
    let (_dir, mut d, _now) = daemon(&serde_json::json!({}));
    for _ in 0..RATE_LIMIT {
        assert!(d.rate(1000).is_ok());
    }
    assert!(matches!(d.rate(1000), Err(BasculeError::TooManyRequests(_))));
    assert!(d.rate(1001).is_ok()); // other UID: own budget
}

#[tokio::test(flavor = "current_thread")]
async fn offset_is_stable() {
    let (_dir, d, _now) = daemon(&serde_json::json!({}));
    let first = d.offset();
    for _ in 0..200 {
        assert_eq!(d.offset(), first);
        std::thread::sleep(std::time::Duration::from_millis(7));
    }
}

// ---------------------------------------------------------------- logind schedule (reconcile)

fn deadline_outcome(now: RefTime) -> Outcome {
    Outcome { reboot_at: now + 3600, ..outcome(now, true) }
}

#[tokio::test(flavor = "current_thread")]
async fn reconcile_schedules_then_respects_the_administrator() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    let r = deadline_outcome(now);
    d.reconcile(now, r.reboot_at, &r).await;
    let at = d.to_real(r.reboot_at);
    assert_eq!(d.sys.scheduled.borrow().clone(), ("reboot".to_owned(), at.to_usec()));
    assert_eq!(d.state.boot.programmed_real, at);
    assert_eq!(d.shared.reboot(), at); // known to the guard at once
    assert_eq!(d.history.in_progress.as_ref().unwrap().reason, RebootReason::Deadline);
    // An administrator replaces the schedule: respected for this deadline, never overwritten
    *d.sys.scheduled.borrow_mut() = ("poweroff".into(), (at + 7200).to_usec());
    d.reconcile(now, r.reboot_at, &r).await;
    assert_eq!((d.state.boot.programmed_real, d.state.boot.pending.overridden_for), (RealTime::NONE, r.deadline));
    assert_eq!(d.sys.scheduled.borrow().0, "poweroff");
    *d.sys.scheduled.borrow_mut() = (String::new(), 0); // and then cancels it
    d.reconcile(now, r.reboot_at, &r).await;
    assert_eq!(d.sys.scheduled.borrow().0, "");
}

#[tokio::test(flavor = "current_thread")]
async fn reconcile_cancels_its_own_schedule_when_no_longer_wanted() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    let r = deadline_outcome(now);
    d.reconcile(now, r.reboot_at, &r).await;
    d.settings.enforce = false; // observation mode now: nothing scheduled any more
    d.reconcile(now, r.reboot_at, &r).await;
    assert_eq!((d.sys.cancels.get(), d.state.boot.programmed_real), (1, RealTime::NONE));
    assert!(d.history.in_progress.is_none());
}

#[tokio::test(flavor = "current_thread")]
async fn nothing_scheduled_while_going_to_sleep() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    let r = deadline_outcome(now);
    d.shared.sleeping.store(true, Relaxed);
    d.reconcile(now, r.reboot_at, &r).await;
    assert_eq!(d.sys.scheduled.borrow().0, "");
    night_after_calm(&mut d, now, false).await;
    assert_eq!(d.sys.reboots.get(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn system_inhibitor_postpones_twice() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    *d.sys.inhibitors.borrow_mut() = vec![("fwupd".into(), 0)];
    d.precheck(now, now + 300).await;
    assert_eq!((d.state.boot.pending.postponed_count, d.state.boot.pending.postponed_to), (1, now + 300 + POSTPONE));
    d.precheck(now + POSTPONE, now + POSTPONE + 300).await;
    d.precheck(now + 2 * POSTPONE, now + 2 * POSTPONE + 300).await;
    assert_eq!(d.state.boot.pending.postponed_count, MAX_POSTPONES); // twice at most
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    *d.sys.inhibitors.borrow_mut() = vec![("fwupd".into(), 0)];
    d.precheck(now, now + 3600).await; // more than 10 min before: not checked yet
    assert_eq!(d.state.boot.pending.postponed_count, 0);
}

// ---------------------------------------------------------------- sleep and shutdown (guard)

fn guard(dir: &Path) -> guard::Guard<FakeSys> {
    guard::Guard::new(FakeSys::default(), Arc::new(Shared::default()), dir.join(guard::CONFIRMED_FILE))
}

/// Guard with a restart scheduled in logind in one hour (`ours`: the daemon's own); returns its time.
fn guard_with_schedule(dir: &Path, ours: bool) -> (guard::Guard<FakeSys>, RealTime) {
    let g = guard(dir);
    let at = RealTime::now() + 3600;
    if ours {
        g.shared.set_reboot(at);
    }
    *g.sys.scheduled.borrow_mut() = ("reboot".into(), at.to_usec());
    (g, at)
}

#[tokio::test(flavor = "current_thread")]
async fn guard_cancels_only_the_daemon_schedule_before_sleep() {
    let dir = tempfile::tempdir().unwrap();
    let (mut g, at) = guard_with_schedule(dir.path(), true);
    g.on_sleep(true).await;
    assert_eq!(g.sys.cancels.get(), 1);
    assert!(g.shared.sleeping.load(Relaxed));
    g.on_sleep(false).await;
    assert!(!g.shared.sleeping.load(Relaxed));
    // Schedule of an administrator: left alone
    *g.sys.scheduled.borrow_mut() = ("poweroff".into(), at.to_usec());
    g.on_sleep(true).await;
    assert_eq!(g.sys.cancels.get(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn guard_waits_for_a_request_under_way() {
    let dir = tempfile::tempdir().unwrap();
    let (mut g, at) = guard_with_schedule(dir.path(), false);
    let shared = g.shared.clone();
    shared.scheduling.send_replace(true);
    // The loop finishes its request to logind while the guard handles the sleep signal
    let loop_side = async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        shared.set_reboot(at);
        shared.scheduling.send_replace(false);
    };
    let started = Instant::now();
    tokio::join!(g.on_sleep(true), loop_side);
    assert_eq!(g.sys.cancels.get(), 1);
    assert!(started.elapsed() < guard::SCHEDULING_WAIT);
}

#[tokio::test(flavor = "current_thread")]
async fn guard_stops_waiting_for_a_request_at_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let (mut g, _) = guard_with_schedule(dir.path(), true);
    let shared = g.shared.clone();
    let _busy = guard::Scheduling::start(&shared); // never ends
    let started = Instant::now();
    g.on_sleep(true).await;
    let waited = started.elapsed();
    assert!(waited >= guard::SCHEDULING_WAIT && waited < guard::SCHEDULING_WAIT * 2, "{waited:?}");
    assert_eq!(g.sys.cancels.get(), 1); // the daemon's schedule is cancelled all the same
}

#[tokio::test(flavor = "current_thread")]
async fn guard_is_not_held_up_by_a_long_pass() {
    let dir = tempfile::tempdir().unwrap();
    let (mut g, _) = guard_with_schedule(dir.path(), true);
    // Pass waiting on a slow service (8 s) next to the guard, as in basculed
    let pass = tokio::time::sleep(std::time::Duration::from_secs(8));
    let started = Instant::now();
    tokio::select! {
        () = pass => panic!("the guard waited for the pass"),
        () = g.on_sleep(true) => {}
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    assert_eq!(g.sys.cancels.get(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn guard_confirms_only_the_daemon_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let mut g = guard(dir.path());
    let path = g.confirmed_path.clone();
    g.shared.set_in_progress(RealTime::from_secs(42));
    g.shared.set_reboot(RealTime::now() - guard::CONFIRM_LATE - 60); // too late
    g.on_shutdown(true).await;
    assert!(!path.exists());
    g.shared.set_reboot(RealTime::now() - 10);
    g.on_shutdown(true).await;
    assert_eq!(guard::take_confirmation(&path), Some(RealTime::from_secs(42)));
    assert!(!path.exists()); // read once
    // Shutdown cancelled: confirmation withdrawn
    g.on_shutdown(true).await;
    g.on_shutdown(false).await;
    assert!(!path.exists());
    // Night request
    g.shared.set_reboot(RealTime::NONE);
    g.shared.set_night(RealTime::now() - 30);
    g.on_shutdown(true).await;
    assert!(path.exists());
}

#[tokio::test(flavor = "current_thread")]
async fn confirmed_shutdown_then_other_generation_suspends() {
    let (dir, mut d, _now) = daemon(&serde_json::json!({}));
    let ip = |secs| {
        Some(InProgress {
            target: GEN.into(),
            reason: RebootReason::Deadline,
            time: RealTime::from_secs(secs),
            confirmed: false,
        })
    };
    d.booted = "/nix/store/44444444444444444444444444444444-nixos-system-old".into();
    // Confirmation for another entry: not ours, no suspension
    d.history.in_progress = ip(7);
    std::fs::write(dir.path().join(guard::CONFIRMED_FILE), r#"{"time": 8}"#).unwrap();
    d.handle_previous_boot();
    assert_eq!(d.state.suspended_target, "");
    assert!(!dir.path().join(guard::CONFIRMED_FILE).exists());
    // Confirmed: the target did not boot -> target-boot-failed
    d.history.in_progress = ip(7);
    std::fs::write(dir.path().join(guard::CONFIRMED_FILE), r#"{"time": 7}"#).unwrap();
    d.handle_previous_boot();
    assert_eq!(d.state.suspended_target, GEN);
}

#[tokio::test(flavor = "current_thread")]
async fn sleep_forgets_the_cancelled_schedule() {
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    d.state.boot.programmed_real = RealTime::now() + 3600;
    assert!(!d.on_prepare_sleep(true, system::boottime()));
    assert!(d.state.boot.programmed_real.is_none());
    assert!(d.shared.reboot().is_none());
    assert!((d.state.boot.sleep_started - now).abs() <= 2);
}

#[test]
fn scheduling_flag_cleared_on_every_way_out() {
    let shared = Shared::default();
    {
        let _busy = guard::Scheduling::start(&shared);
        assert!(*shared.scheduling.borrow());
    }
    assert!(!*shared.scheduling.borrow());
}

#[tokio::test(flavor = "current_thread")]
async fn version_log_announcement_and_history() {
    use crate::release::tests::log;
    let (_dir, mut d, now) = daemon(&serde_json::json!({}));
    st::clear_targets(&mut d.state);
    let (g1, g2, g3) = (
        "/nix/store/55555555555555555555555555555555-nixos-system-a",
        "/nix/store/66666666666666666666666666666666-nixos-system-b",
        "/nix/store/77777777777777777777777777777777-nixos-system-c",
    );
    let v1 = log(&[("v1", &["A"], 0)]);
    let v3 = log(&[("v3", &["C"], 0), ("v2", &["B"], 7200), ("v1", &["A"], 0)]);
    // Booted on v1: first entry
    (d.booted, d.booted_release) = (g1.into(), v1.clone());
    d.handle_previous_boot();
    // Technical generation (same log): same entry, new identifier, nothing announced
    (d.booted, d.booted_release) = (g2.into(), v1.clone());
    d.handle_previous_boot();
    assert_eq!(d.history.entries.len(), 1);
    assert_eq!(d.history.entries[0].id, g2);
    // Target with two new versions: both announced, security deadline of v2 kept
    d.target_release = v3.clone();
    let bid = d.state.boot.boot_id.clone();
    st::note_target(&mut d.state, g3, now, &bid, d.target_release.max_deferral(&d.booted_release), None);
    assert_eq!(d.state.targets[0].max_deferral, 7200);
    let s = release::synthesis(&d.target_release, &d.booted_release, true);
    assert!(s.announce);
    assert_eq!(release::titles(&s.notes), ["C", "B"]);
    // Booted on v3: new entry showing v3 and v2, v1 keeps its notes
    (d.booted, d.booted_release) = (g3.into(), v3);
    d.handle_previous_boot();
    let view = d.history_view();
    let shown: Vec<(&str, Vec<String>)> =
        view.iter().map(|v| (v.entry.version.as_str(), release::titles(&v.notes))).collect();
    assert_eq!(shown, [("v1", vec!["A".to_owned()]), ("v3", vec!["C".to_owned(), "B".to_owned()])]);
    assert_eq!(d.state.targets, []);
}
