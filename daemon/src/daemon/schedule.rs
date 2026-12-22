// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! logind schedule: check before the time, reconciliation (a single slot, administrator
//! respected), start of a restart, observation mode.

use std::sync::atomic::Ordering::Relaxed;

use super::{Daemon, MAX_POSTPONES, MAX_WOULD_REBOOT, POSTPONE, PRECHECK_BEFORE};
use crate::guard;
use crate::journal::Event;
use crate::policy::Outcome;
use crate::state::{InProgress, RebootReason};
use crate::system::SysApi;
use crate::time::{RealTime, RefTime};

impl<S: SysApi> Daemon<S> {
    /// 10 min before the time: blocking inhibitor of a system account -> postponed by 30 min (twice).
    pub(super) async fn precheck(&mut self, now: RefTime, reboot_at: RefTime) {
        let b = &self.state.boot;
        if reboot_at.is_none() || reboot_at - now > PRECHECK_BEFORE || b.pending.postponed_count >= MAX_POSTPONES {
            return;
        }
        if b.pending.postponed_to.is_some() && b.pending.postponed_to > now + PRECHECK_BEFORE {
            return;
        }
        let Ok(holders) = self.sys.blocking_shutdown_inhibitors().await else {
            return;
        };
        if !holders.is_empty() {
            let b = &mut self.state.boot;
            b.pending.postponed_count += 1;
            b.pending.postponed_to = reboot_at + POSTPONE;
            let to = self.to_real(self.state.boot.pending.postponed_to);
            journal!(Event::InhibitorPostponed, holders = format!("{holders:?}"), to = to);
        }
    }

    pub(super) fn enforced(&self) -> bool {
        self.settings.enforce || self.state.boot.pending.soon_at.is_some()
    }

    /// logind schedule matching the expected state (a single slot, administrator respected).
    pub(super) async fn reconcile(&mut self, now: RefTime, reboot_at: RefTime, r: &Outcome) {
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
            b.pending.overridden_for = key;
        }
        if !kind.is_empty() && !ours {
            return; // slot used by an administrator
        }
        if desired.is_some() && key.is_some() && b.pending.overridden_for == key {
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
        let reason = if b.pending.soon_at.is_some() {
            RebootReason::RebootSoon
        } else if r.scheduled.is_some() {
            RebootReason::Schedule
        } else {
            RebootReason::Deadline
        };
        self.begin_reboot(now, reason, desired, Event::ScheduleBlocked).await;
    }

    /// Durable reason in the history, then request to logind. False: refused (retried at the next pass).
    pub(super) async fn begin_reboot(
        &mut self,
        now: RefTime,
        reason: RebootReason,
        at_real: RealTime,
        refused: Event,
    ) -> bool {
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
    pub(super) fn would_reboot(&mut self, mark: String, reason: RebootReason, at_real: RealTime) {
        let b = &mut self.state.boot;
        if !b.would_reboot.contains(&mark) {
            b.would_reboot.push(mark);
            let excess = b.would_reboot.len().saturating_sub(MAX_WOULD_REBOOT);
            b.would_reboot.drain(..excess);
            let check = if self.check.reason.is_empty() { "ok".to_owned() } else { self.check.reason.clone() };
            journal!(Event::WouldReboot, reason = reason.as_str(), at = at_real, boot_check = check);
        }
    }

    pub(super) fn observe(&mut self, now: RefTime, reboot_at: RefTime) {
        if self.enforced() || reboot_at.is_none() || now < reboot_at {
            return;
        }
        let reason = if self.result.scheduled.is_some() { RebootReason::Schedule } else { RebootReason::Deadline };
        let at = self.to_real(reboot_at);
        self.would_reboot(format!("{}@{reboot_at}", reason.as_str()), reason, at);
    }
}
