// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Night restart of a free computer and desktop wake-up (§3.7).

use super::{Daemon, PASS_INTERVAL, PRECHECK_BEFORE, random_below};
use crate::guard::NIGHT_REQUEST_VALIDITY;
use crate::journal::Event;
use crate::policy::{self, NightInputs, Outcome};
use crate::state::RebootReason;
use crate::system::{self, SysApi, SysError};
use crate::time::{RealTime, RefTime};

impl<S: SysApi> Daemon<S> {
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
    pub(crate) async fn night(&mut self, now: RefTime, r: &Outcome, suspended: bool) -> RefTime {
        if !r.pending || suspended || !self.settings.opportunistic_enabled || self.state.targets.is_empty() {
            if !r.pending {
                self.state.boot.calm_since = RefTime::NONE;
            }
            return RefTime::NONE;
        }
        let blocking = self.blocking_sessions().await.unwrap_or(true); // logind unavailable: be cautious
        let (oldest_seq, oldest_seen) = (self.state.targets[0].seq, self.state.targets[0].first_seen);
        let (active_start, active_end) = self.active_hours();
        let b = &mut self.state.boot;
        if blocking {
            b.calm_since = RefTime::NONE;
        } else if b.calm_since.is_none() {
            b.calm_since = now;
        }
        if b.pending.night_for != oldest_seq || b.pending.night_offset.is_none() {
            b.pending.night_for = oldest_seq;
            b.pending.night_offset = Some(random_below(self.settings.opportunistic_random_delay));
        }
        let s = &self.settings;
        let (due, next_at) = policy::night_reboot_due(&NightInputs {
            now,
            tz: system::local_tz(),
            active_start,
            active_end,
            calm_since: b.calm_since,
            random_offset: b.pending.night_offset.unwrap_or(0),
            resumed_at: b.resumed_at,
            oldest_detection: oldest_seen,
        });
        if !due {
            return next_at;
        }
        let real = RealTime::now();
        if !s.enforce {
            let mark = format!("opportunistic@{}", b.pending.night_for);
            self.would_reboot(mark, RebootReason::Opportunistic, real);
        } else if (b.night_requested_real.is_none() || real - b.night_requested_real >= NIGHT_REQUEST_VALIDITY)
            && !self.begin_reboot(now, RebootReason::Opportunistic, real, Event::NightRefused).await
        {
            self.history.in_progress = None; // nothing is scheduled: no confirmation possible
        }
        RefTime::NONE
    }

    // ------------------------------------------------------------ desktop wake-up

    pub(super) async fn wake(&mut self, r: &Outcome, suspended: bool) {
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
    pub(super) fn next_wakeup(&self, now: RefTime, reboot_at: RefTime, night_at: RefTime) -> RefTime {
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
}
