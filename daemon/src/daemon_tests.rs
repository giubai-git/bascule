//! Night restart, kiosk, grace period, wake-up, shared GID (daemon with a fake system).

use std::cell::{Cell, RefCell};
use std::os::fd::OwnedFd;

use super::*;
use crate::system::SessionInfo;

const GEN: &str = "/nix/store/33333333333333333333333333333333-nixos-system-x";

#[derive(Default)]
struct FakeSys {
    sessions: RefCell<Vec<SessionInfo>>,
    reboots: Cell<u32>,
    refuse: Cell<bool>,
    chassis: RefCell<String>,
    wake_calls: RefCell<Vec<bool>>,
}

impl SysApi for FakeSys {
    async fn caller_uid(&self, _sender: &str) -> Result<u32, String> {
        Ok(1000)
    }
    async fn authorized(&self, _sender: &str, _action: &str) -> bool {
        true
    }
    async fn scheduled_shutdown(&self) -> Result<(String, u64), String> {
        Ok((String::new(), 0))
    }
    async fn schedule_reboot(&self, _real_ts: i64) -> Result<(), String> {
        Ok(())
    }
    async fn cancel_scheduled(&self) -> Result<bool, String> {
        Ok(true)
    }
    async fn reboot_now(&self) -> Result<(), String> {
        if self.refuse.get() {
            return Err("blocking inhibitor".into());
        }
        self.reboots.set(self.reboots.get() + 1);
        Ok(())
    }
    async fn inhibit_delay(&self, _what: &str, _why: &str) -> Result<OwnedFd, String> {
        Err("no logind".into())
    }
    async fn blocking_shutdown_inhibitors(&self) -> Result<Vec<(String, u32)>, String> {
        Ok(Vec::new())
    }
    async fn sessions(&self) -> Result<Vec<SessionInfo>, String> {
        Ok(self.sessions.borrow().clone())
    }
    async fn chassis(&self) -> String {
        self.chassis.borrow().clone()
    }
    async fn wake_timer(&self, active: bool) -> Result<(), String> {
        self.wake_calls.borrow_mut().push(active);
        Ok(())
    }
    async fn ntp_synchronized(&self) -> bool {
        true
    }
    async fn unit_result(&self, _unit: &str) -> String {
        "success".into()
    }
}

fn daemon(extra: serde_json::Value) -> (tempfile::TempDir, Daemon<FakeSys>, i64) {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = serde_json::json!({"version": 1, "daemon": {"active-hours-start": 0, "active-hours-end": 0,
                                                             "opportunistic-random-delay": 0}});
    for (k, v) in extra.as_object().unwrap() {
        cfg["daemon"][k] = v.clone();
    }
    let config = dir.path().join("config.json");
    std::fs::write(&config, cfg.to_string()).unwrap();
    let sys = FakeSys { chassis: RefCell::new("desktop".into()), ..Default::default() };
    let mut d = Daemon::open(sys, config.to_str().unwrap(), dir.path().to_path_buf());
    let now = d.now();
    let bid = d.state.boot.boot_id.clone();
    st::note_target(&mut d.state, GEN, now - 7200, &bid, "v2", &["n".into()], 0, None);
    (dir, d, now)
}

fn outcome(now: i64, pending: bool) -> Outcome {
    Outcome {
        pending,
        deadline: now + 86400,
        security_deadline: now + 86400,
        reboot_at: now + 86400,
        phase: Phase::Normal,
        window: (0, 0),
        scheduled: 0,
    }
}

fn session(uid: u32, class: &str, idle: bool, idle_since: i64, user: &str) -> SessionInfo {
    SessionInfo { uid, class: class.into(), idle, idle_since, user: user.into() }
}

#[tokio::test(flavor = "current_thread")]
async fn night_free_computer() {
    let (_dir, mut d, now) = daemon(serde_json::json!({}));
    d.state.boot.calm_since = now - 700;
    d.night(now, &outcome(now, true), false).await;
    assert_eq!(d.sys.reboots.get(), 1);
    assert_eq!(d.history.in_progress.as_ref().unwrap().reason, "opportunistic");
    d.night(now, &outcome(now, true), false).await;
    assert_eq!(d.sys.reboots.get(), 1); // request in progress: no second request
}

#[tokio::test(flavor = "current_thread")]
async fn night_open_session_or_login_screen() {
    let (_dir, mut d, now) = daemon(serde_json::json!({}));
    *d.sys.sessions.borrow_mut() = vec![session(1000, "user", true, system::real_now() - 7200, "agent")];
    d.state.boot.calm_since = now - 700;
    d.night(now, &outcome(now, true), false).await;
    assert_eq!((d.sys.reboots.get(), d.state.boot.calm_since), (0, 0));
    let (_dir, mut d, now) = daemon(serde_json::json!({}));
    *d.sys.sessions.borrow_mut() = vec![session(60, "greeter", false, 0, "gdm")];
    d.state.boot.calm_since = now - 700;
    d.night(now, &outcome(now, true), false).await;
    assert_eq!(d.sys.reboots.get(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn kiosque() {
    let (_dir, mut d, now) = daemon(serde_json::json!({"kiosk-user": "kiosk"}));
    *d.sys.sessions.borrow_mut() = vec![session(1001, "user", true, system::real_now() - 900, "kiosk")];
    d.state.boot.calm_since = now - 700;
    d.night(now, &outcome(now, true), false).await;
    assert_eq!(d.sys.reboots.get(), 1);
    let (_dir, mut d, now) = daemon(serde_json::json!({"kiosk-user": "kiosk"}));
    *d.sys.sessions.borrow_mut() = vec![session(1001, "user", false, 0, "kiosk")];
    d.state.boot.calm_since = now - 700;
    d.night(now, &outcome(now, true), false).await;
    assert_eq!(d.sys.reboots.get(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn night_refused_observation_suspension() {
    let (_dir, mut d, now) = daemon(serde_json::json!({}));
    d.sys.refuse.set(true);
    d.state.boot.calm_since = now - 700;
    d.night(now, &outcome(now, true), false).await;
    assert!(d.sys.reboots.get() == 0 && d.history.in_progress.is_none());
    let (_dir, mut o, now) = daemon(serde_json::json!({"enforce": false}));
    o.state.boot.calm_since = now - 700;
    o.night(now, &outcome(now, true), false).await;
    assert_eq!(o.sys.reboots.get(), 0);
    assert!(o.state.boot.would_reboot.iter().any(|m| m.starts_with("opportunistic@")));
    let (_dir, mut s, now) = daemon(serde_json::json!({}));
    s.state.boot.calm_since = now - 700;
    s.night(now, &outcome(now, true), true).await;
    assert_eq!(s.sys.reboots.get(), 0);
}

#[tokio::test(flavor = "current_thread")]
async fn grace_period_on_resume() {
    let (_dir, mut d, now) = daemon(serde_json::json!({}));
    let b = &mut d.state.boot;
    b.last_reboot_at = now + 600;
    b.scheduled = now - 10;
    b.sleep_started = now - 3 * 86400;
    assert!(d.on_prepare_sleep(false).await);
    let b = &d.state.boot;
    assert!(b.grace_used && (b.grace_until - (now + 14400)).abs() <= 2 && b.scheduled == 0);
    let first = b.grace_until;
    d.state.boot.sleep_started = d.now() - 3 * 86400;
    d.on_prepare_sleep(false).await;
    assert_eq!(d.state.boot.grace_until, first); // once per pending update
}

#[tokio::test(flavor = "current_thread")]
async fn desktop_wake_up() {
    let (_dir, mut d, now) = daemon(serde_json::json!({}));
    d.wake(&outcome(now, true), false).await;
    assert!(*d.sys.wake_calls.borrow() == [true] && d.state.boot.wake_active);
    d.wake(&outcome(now, true), false).await;
    assert_eq!(*d.sys.wake_calls.borrow(), [true]);
    d.wake(&outcome(now, false), false).await;
    assert_eq!(*d.sys.wake_calls.borrow(), [true, false]);
    let (_dir, mut p, now) = daemon(serde_json::json!({}));
    *p.sys.chassis.borrow_mut() = "laptop".into();
    p.wake(&outcome(now, true), false).await;
    assert!(p.sys.wake_calls.borrow().is_empty());
    let (_dir, mut o, now) = daemon(serde_json::json!({"enforce": false}));
    o.wake(&outcome(now, true), false).await;
    assert!(o.sys.wake_calls.borrow().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn shared_gid_suspends() {
    let (_dir, mut d, _now) = daemon(serde_json::json!({}));
    d.gid_others = vec!["other".into()];
    assert!(d.boot_check(true).await);
    assert_eq!(d.check, BootCheck::failed("gid-shared"));
}

#[tokio::test(flavor = "current_thread")]
async fn scheduling_and_support() {
    let (_dir, mut d, now) = daemon(serde_json::json!({"max-deferral": 86400}));
    let pending: Vec<PendingTarget> =
        d.state.targets.iter().map(|t| PendingTarget { first_seen: t.first_seen, max_deferral: 0 }).collect();
    let (r, reboot_at) = d.compute(now, &pending, false).await;
    d.publish(&r, reboot_at);
    assert!(d.view.pending && d.view.reboot_at > 0);
    let (low, _) = d.view.schedule_window;
    assert!(matches!(d.schedule(":1.1", low - 10).await, Err(ReprError::OutOfWindow(_))));
    d.schedule(":1.1", low + 60).await.unwrap();
    assert!(d.state.boot.scheduled != 0);
    d.cancel_schedule(":1.1").await.unwrap();
    assert_eq!(d.state.boot.scheduled, 0);
    assert!(matches!(d.reboot_soon(":1.1", "Jean Dupont").await, Err(ReprError::InvalidReason(_))));
    // Ticket number only: no free text (data minimization)
    assert!(matches!(d.reboot_soon(":1.1", "INC-123456 asked by John").await, Err(ReprError::InvalidReason(_))));
    d.reboot_soon(":1.1", "INC-123456").await.unwrap();
    assert!(matches!(d.reboot_soon(":1.1", "INC-123457").await, Err(ReprError::TooManyRequests(_))));
    assert!(d.enforced());
    // Extension: one per deadline, forward only
    let until = d.to_real(r.deadline) as u64 + 3600;
    d.extend(":1.1", until, "INC-1234").await.unwrap();
    assert!(matches!(d.extend(":1.1", until + 3600, "INC-1234").await, Err(ReprError::AlreadyExtended(_))));
    *d.sys.sessions.borrow_mut() = vec![session(1001, "user", false, 0, "other")];
    assert!(matches!(d.cancel_schedule(":1.1").await, Err(ReprError::OtherSessions(_))));
}
