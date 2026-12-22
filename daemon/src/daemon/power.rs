// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Previous boot (confirmed shutdown, target-boot-failed), sleep and resume.

use super::Daemon;
use crate::guard;
use crate::journal::Event;
use crate::policy;
use crate::state::{self as st, HistoryEntry, RebootReason};
use crate::system::{self, SysApi};
use crate::time::{RealTime, RefTime};

impl<S: SysApi> Daemon<S> {
    /// "In progress" entry, target-boot-failed suspension, applied entry, removal of targets.
    pub(crate) fn handle_previous_boot(&mut self) {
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
            let version = self.booted_release.version().to_owned();
            // Same version as the last entry: that entry takes the identifier (§3.6)
            self.history.record(HistoryEntry {
                // Start of the computer, not of the daemon (restarted later, possibly)
                time: system::system_boot_time(),
                id: self.booted.clone(),
                version: version.clone(),
                reason: reason.clone(),
            });
            journal!(Event::Applied, version = version, reason = reason);
        }
        st::on_boot(&mut self.state, &self.booted);
        self.save(false);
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
        let granted = policy::grace_until(
            now,
            slept,
            b.pending.last_reboot_at,
            self.settings.absence_grace,
            b.pending.grace_used,
        );
        if granted.is_some() {
            let old = b.pending.last_reboot_at;
            (b.pending.grace_until, b.pending.grace_used) = (granted, true);
            if b.pending.scheduled.is_some() && b.pending.scheduled < now {
                b.pending.scheduled = RefTime::NONE; // past schedule removed
            }
            let (before, after) = (self.to_real(old), self.to_real(granted));
            journal!(Event::Grace, before = before, after = after, slept = slept);
        }
        self.save(false);
        true
    }
}
