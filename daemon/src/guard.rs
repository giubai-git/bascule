// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sleep and shutdown, handled outside the loop (§3.5).
//!
//! logind waits for delay inhibitors 5 s at most (`InhibitDelayMaxSec`). The loop may be busy
//! with a pass longer than that (slow system service), so the inhibitors belong to this task,
//! which runs next to the loop on the same thread and does only what is urgent:
//! - before sleep: cancel the restart the daemon scheduled with logind (otherwise logind would
//!   restart at once on wake-up after the time, with no notice);
//! - before shutdown: record that the shutdown is the daemon's (file `shutdown-confirmed`,
//!   read at the next start), so that a failed boot of the target can be recognized;
//! - shutdown cancelled: confirmation withdrawn, inhibitor taken again.
//!
//! The loop then updates its own state (sleep and resume times, grace period).

use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::time::Duration;

use crate::journal::Event;
use crate::state as st;
use crate::system::SysApi;
use crate::time::RealTime;

/// Why of the sleep inhibitor (`systemd-inhibit --list`).
pub(crate) const SLEEP_WHY: &str = "Cancel the scheduled restart before sleep";
/// Why of the shutdown inhibitor.
pub(crate) const SHUTDOWN_WHY: &str = "Confirm the restart decided by the daemon";
/// A shutdown later than this after the scheduled time is not the daemon's.
pub(crate) const CONFIRM_LATE: i64 = 300;
/// A night request is considered in progress for this long.
pub(crate) const NIGHT_REQUEST_VALIDITY: i64 = 300;
/// Longest wait for a request to logind under way, before acting on sleep.
pub(crate) const SCHEDULING_WAIT: Duration = Duration::from_secs(2);
/// Confirmation file, next to the state.
pub(crate) const CONFIRMED_FILE: &str = "shutdown-confirmed";

/// What the loop and this task share (same thread: atomics without contention). The real times
/// are read and written through typed methods.
#[derive(Debug, Default)]
pub struct Shared {
    /// Real time of the restart scheduled by the daemon with logind (0: none).
    reboot_real: AtomicI64,
    /// Real time of the night restart request (0: none).
    night_real: AtomicI64,
    /// Time of the "in progress" history entry (0: none).
    in_progress: AtomicI64,
    /// A request to logind is under way (set by the loop around the call).
    pub(crate) scheduling: AtomicBool,
    /// Between `PrepareForSleep(true)` and `(false)`: the loop schedules nothing.
    pub(crate) sleeping: AtomicBool,
}

impl Shared {
    /// Restart scheduled by the daemon with logind (none: none).
    pub(crate) fn reboot(&self) -> RealTime {
        RealTime::from_secs(self.reboot_real.load(Relaxed))
    }

    /// Records the restart scheduled by the daemon with logind.
    pub(crate) fn set_reboot(&self, at: RealTime) {
        self.reboot_real.store(at.secs(), Relaxed);
    }

    /// Night restart request (none: none).
    pub(crate) fn night(&self) -> RealTime {
        RealTime::from_secs(self.night_real.load(Relaxed))
    }

    /// Records the night restart request.
    pub(crate) fn set_night(&self, at: RealTime) {
        self.night_real.store(at.secs(), Relaxed);
    }

    /// Time of the "in progress" history entry (none: none).
    pub(crate) fn in_progress(&self) -> RealTime {
        RealTime::from_secs(self.in_progress.load(Relaxed))
    }

    /// Records the time of the "in progress" history entry.
    pub(crate) fn set_in_progress(&self, at: RealTime) {
        self.in_progress.store(at.secs(), Relaxed);
    }

    /// Is a shutdown starting at `real` the daemon's?
    pub(crate) fn shutdown_is_ours(&self, real: RealTime) -> bool {
        let (reboot, night) = (self.reboot(), self.night());
        (reboot.is_some() && (reboot - 60..=reboot + CONFIRM_LATE).contains(&real))
            || (night.is_some() && real - night < NIGHT_REQUEST_VALIDITY)
    }
}

/// A request to logind is under way while this value lives: the guard waits for its result
/// before acting on sleep. The flag is cleared on every way out (error, early return).
pub(crate) struct Scheduling<'a>(&'a AtomicBool);

impl<'a> Scheduling<'a> {
    /// Marks a request to logind under way until the value is dropped.
    pub(crate) fn start(shared: &'a Shared) -> Self {
        shared.scheduling.store(true, Relaxed);
        Scheduling(&shared.scheduling)
    }
}

impl Drop for Scheduling<'_> {
    fn drop(&mut self) {
        self.0.store(false, Relaxed);
    }
}

/// Task that holds the delay inhibitors and acts on sleep and shutdown.
pub struct Guard<S: SysApi> {
    /// Access to the system (its own D-Bus proxies).
    pub(crate) sys: S,
    /// What the loop and the guard share.
    pub(crate) shared: std::sync::Arc<Shared>,
    /// `shutdown-confirmed` file.
    pub(crate) confirmed_path: PathBuf,
    fd_sleep: Option<OwnedFd>,
    fd_shutdown: Option<OwnedFd>,
}

impl<S: SysApi> Guard<S> {
    /// Guard without inhibitors yet (see `start`).
    pub fn new(sys: S, shared: std::sync::Arc<Shared>, confirmed_path: PathBuf) -> Self {
        Guard { sys, shared, confirmed_path, fd_sleep: None, fd_shutdown: None }
    }

    /// Delay inhibitors on sleep and shutdown.
    pub async fn start(&mut self) {
        match self.sys.inhibit_delay("sleep", SLEEP_WHY).await {
            Ok(fd) => self.fd_sleep = Some(fd),
            Err(e) => journal!(Event::ScheduleBlocked, error = format!("delay inhibitor unavailable: {e}")),
        }
        self.fd_shutdown = self.sys.inhibit_delay("shutdown", SHUTDOWN_WHY).await.ok();
    }

    /// `PrepareForSleep`: cancel before sleep (only the daemon's own schedule), then release the
    /// inhibitor; on resume, take it again.
    pub async fn on_sleep(&mut self, start: bool) {
        if !start {
            self.fd_sleep = self.sys.inhibit_delay("sleep", SLEEP_WHY).await.ok();
            self.shared.sleeping.store(false, Relaxed);
            return;
        }
        self.shared.sleeping.store(true, Relaxed);
        // A request to logind under way: its result decides what to cancel
        let waited = tokio::time::timeout(SCHEDULING_WAIT, async {
            while self.shared.scheduling.load(Relaxed) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        let _ = waited.await;
        let ours = self.shared.reboot();
        if ours.is_some()
            && let Ok((kind, usec)) = self.sys.scheduled_shutdown().await
            && kind == "reboot"
            && (RealTime::from_usec(usec) - ours).abs() <= 1
        {
            let _ = self.sys.cancel_scheduled().await; // logind unavailable: nothing to cancel
        }
        self.fd_sleep = None; // sleep can start
    }

    /// `PrepareForShutdown`: confirmation if the shutdown is the daemon's; shutdown cancelled:
    /// confirmation withdrawn and inhibitor taken again.
    pub async fn on_shutdown(&mut self, start: bool) {
        if !start {
            let _ = std::fs::remove_file(&self.confirmed_path);
            self.fd_shutdown = self.sys.inhibit_delay("shutdown", SHUTDOWN_WHY).await.ok();
            return;
        }
        let in_progress = self.shared.in_progress();
        if in_progress.is_some() && self.shared.shutdown_is_ours(RealTime::now()) {
            let data = st::encode(&serde_json::json!({ "time": in_progress }));
            if let Err(e) = st::write_atomic(&self.confirmed_path, &data) {
                journal!(Event::StateWriteFailed, error = e);
            }
        }
        self.fd_shutdown = None; // shutdown goes on
    }
}

/// Time of the confirmed "in progress" entry, read (and removed) at start.
#[must_use]
pub(crate) fn take_confirmation(path: &std::path::Path) -> Option<RealTime> {
    let data = st::read_bytes(path, 1024);
    let _ = std::fs::remove_file(path);
    serde_json::from_slice::<serde_json::Value>(&data?).ok()?.get("time")?.as_i64().map(RealTime::from_secs)
}
