// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Previous boot (confirmed shutdown, target-boot-failed), sleep and resume.

use super::Daemon;
use crate::guard;
use crate::journal::Event;
use crate::policy;
use crate::release::{self, PendingRelease};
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
}
