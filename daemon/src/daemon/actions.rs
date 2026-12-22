// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! D-Bus actions: rate limit, polkit, schedule, cancel, extension and restart asked by the support.

use std::time::Instant;

use super::{ACTION_ACTIVE_HOURS, ACTION_MANAGE, ACTION_SCHEDULE, Daemon, RATE_LIMIT, REASON_RE, REBOOT_SOON_INTERVAL};
use crate::iface::BasculeError;
use crate::journal::Event;
use crate::system::{self, SysApi};
use crate::time::{RealTime, RefTime};

fn other_sessions() -> BasculeError {
    BasculeError::OtherSessions("Another session is open on this computer.".into())
}

impl<S: SysApi> Daemon<S> {
    // ------------------------------------------------------------ D-Bus actions

    pub(super) fn rate(&mut self, uid: u32) -> Result<(), BasculeError> {
        let t = Instant::now();
        let old = |f: &Instant| t.duration_since(*f).as_secs() > 60;
        self.calls.retain(|_, q| q.back().is_some_and(|f| !old(f))); // UIDs without recent calls
        let q = self.calls.entry(uid).or_default();
        while q.front().is_some_and(old) {
            q.pop_front();
        }
        if q.len() >= RATE_LIMIT {
            return Err(BasculeError::TooManyRequests("Too many requests: try again in a minute.".into()));
        }
        q.push_back(t);
        Ok(())
    }

    fn refuse(uid: u32, e: BasculeError) -> BasculeError {
        journal!(Event::ScheduleRefused, uid = uid, reason = e.kind());
        e
    }

    /// UID of the caller, within the rate limit.
    async fn caller(&mut self, sender: &str) -> Result<u32, BasculeError> {
        let uid =
            self.sys.caller_uid(sender).await.map_err(|e| BasculeError::ZBus(zbus::Error::Failure(e.to_string())))?;
        self.rate(uid)?;
        Ok(uid)
    }

    /// Schedule and Cancel: rate, setting, polkit, no other open session.
    async fn common_checks(&mut self, sender: &str) -> Result<u32, BasculeError> {
        let uid = self.caller(sender).await?;
        if !self.settings.allow_user_schedule {
            return Err(Self::refuse(uid, BasculeError::Disabled("Scheduling is disabled on this computer.".into())));
        }
        if !self.sys.authorized(sender, ACTION_SCHEDULE).await {
            return Err(Self::refuse(
                uid,
                BasculeError::NotAuthorized("Scheduling is reserved for the active local session.".into()),
            ));
        }
        if self.other_sessions(uid).await {
            return Err(Self::refuse(uid, other_sessions()));
        }
        Ok(uid)
    }

    /// Another interactive session than the caller's is open; logind unavailable: true (the
    /// rule must not open on an error).
    async fn other_sessions(&self, uid: u32) -> bool {
        self.sys.sessions().await.map_or(true, |l| l.iter().any(|s| system::interactive(&s.class) && s.uid != uid))
    }

    /// Active hours chosen by the user of the active local session (§3.4): within the limits of
    /// the settings; the default value is stored as "no choice", so that a new default applies.
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `active-hours-refused`).
    pub async fn set_active_hours(&mut self, sender: &str, start: u8, end: u8) -> Result<(), BasculeError> {
        let uid = self.caller(sender).await?;
        let result = self.set_active_hours_as(uid, sender, i64::from(start), i64::from(end)).await;
        result.inspect_err(|e| journal!(Event::ActiveHoursRefused, uid = uid, reason = e.kind()))
    }

    async fn set_active_hours_as(&mut self, uid: u32, sender: &str, start: i64, end: i64) -> Result<(), BasculeError> {
        let s = &self.settings;
        if !s.active_hours_user {
            return Err(BasculeError::Disabled("Active hours are set by the administrator.".into()));
        }
        if !self.sys.authorized(sender, ACTION_ACTIVE_HOURS).await {
            return Err(BasculeError::NotAuthorized("Active hours are reserved for the active local session.".into()));
        }
        if self.other_sessions(uid).await {
            return Err(other_sessions());
        }
        if !s.user_hours_allowed(start, end) {
            return Err(BasculeError::OutOfWindow(format!(
                "Active hours outside the allowed range: {} hours at most, ending at {}:00 at the latest.",
                s.active_hours_max_length, s.active_hours_latest_end
            )));
        }
        let default = (start, end) == (s.active_hours_start, s.active_hours_end);
        self.state.user_active_hours = (!default).then_some((start, end));
        // Published and kept now: the next pass may stop early (boot loader unreadable)
        let hour = |h: i64| u8::try_from(h).unwrap_or(0);
        self.view.active_hours = (hour(start), hour(end));
        self.save(false);
        journal!(Event::ActiveHoursChanged, uid = uid, start = start, end = end, default = default);
        Ok(())
    }

    /// Schedule asked by the user of the active local session (real time).
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `schedule-refused`).
    pub async fn schedule(&mut self, sender: &str, when_real: u64) -> Result<(), BasculeError> {
        let uid = self.common_checks(sender).await?;
        if !self.view.pending {
            return Err(Self::refuse(uid, BasculeError::NothingPending("No pending update.".into())));
        }
        let (low, high) = self.view.schedule_window;
        let out_of_window = || BasculeError::OutOfWindow("Time outside the allowed range.".into());
        if low == 0 || when_real < low || when_real > high {
            return Err(Self::refuse(uid, out_of_window()));
        }
        let Some(scheduled) = RealTime::from_dbus(when_real).and_then(|t| self.to_ref(t)) else {
            return Err(Self::refuse(uid, out_of_window()));
        };
        self.state.boot.pending.scheduled = scheduled;
        self.state.boot.pending.urgent_for = RefTime::NONE;
        journal!(Event::Scheduled, uid = uid, at = when_real);
        Ok(())
    }

    /// Cancel of the user schedule.
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `schedule-refused`).
    pub async fn cancel_schedule(&mut self, sender: &str) -> Result<(), BasculeError> {
        let uid = self.common_checks(sender).await?;
        if self.state.boot.pending.scheduled.is_some() {
            self.state.boot.pending.scheduled = RefTime::NONE;
            journal!(Event::ScheduleCancelled, uid = uid);
        }
        Ok(())
    }

    /// Refused support action (event support-refused): action and error name only, never the
    /// reason given (it may be free text when it is refused).
    fn support_refused(uid: u32, action: &str, e: BasculeError) -> BasculeError {
        journal!(Event::SupportRefused, uid = uid, action = action, reason = e.kind());
        e
    }

    /// Support group (polkit) and reason given as a ticket number.
    async fn support_checks(&self, sender: &str, reason: &str) -> Result<(), BasculeError> {
        if !self.sys.authorized(sender, ACTION_MANAGE).await {
            return Err(BasculeError::NotAuthorized("Action reserved for the support group.".into()));
        }
        // Ticket number only (ASCII, no free text): nothing personal or misleading reaches the journal
        if !REASON_RE.is_match(reason) {
            return Err(BasculeError::InvalidReason("Expected reason: ticket number (e.g. INC-123456).".into()));
        }
        Ok(())
    }

    /// Extension of the deadline (support); a refusal is logged with the caller's UID.
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `support-refused`).
    pub async fn extend(&mut self, sender: &str, until_real: u64, reason: &str) -> Result<(), BasculeError> {
        let uid = self.caller(sender).await?;
        let result = self.extend_as(uid, sender, until_real, reason).await;
        result.map_err(|e| Self::support_refused(uid, "extend", e))
    }

    async fn extend_as(&mut self, uid: u32, sender: &str, until_real: u64, reason: &str) -> Result<(), BasculeError> {
        self.support_checks(sender, reason).await?;
        let r = self.result;
        if !r.pending || r.security_deadline.is_none() {
            return Err(BasculeError::NothingPending("No current deadline.".into()));
        }
        let until = RealTime::from_dbus(until_real).and_then(|t| self.to_ref(t)).unwrap_or(RefTime::NONE);
        if until <= r.deadline {
            return Err(BasculeError::OutOfWindow(
                "The date must be after the current deadline (to bring it forward: reboot-soon).".into(),
            ));
        }
        if self.state.boot.pending.extended_deadline == r.security_deadline {
            return Err(BasculeError::AlreadyExtended("An extension was already granted for this deadline.".into()));
        }
        let b = &mut self.state.boot;
        b.pending.extended_until = until.min(r.security_deadline + self.settings.max_extension);
        b.pending.extended_deadline = r.security_deadline;
        let at = self.to_real(self.state.boot.pending.extended_until);
        journal!(Event::Extended, uid = uid, until = at, reason = reason);
        Ok(())
    }

    /// Restart within the notice delay (support); a refusal is logged with the caller's UID.
    ///
    /// # Errors
    ///
    /// Named error of the interface when a check refuses (logged as `support-refused`).
    pub async fn reboot_soon(&mut self, sender: &str, reason: &str) -> Result<(), BasculeError> {
        let uid = self.caller(sender).await?;
        let result = self.reboot_soon_as(uid, sender, reason).await;
        result.map_err(|e| Self::support_refused(uid, "reboot-soon", e))
    }

    async fn reboot_soon_as(&mut self, uid: u32, sender: &str, reason: &str) -> Result<(), BasculeError> {
        self.support_checks(sender, reason).await?;
        let now = self.now();
        if !self.result.pending {
            return Err(BasculeError::NothingPending("No pending update.".into()));
        }
        let b = &mut self.state.boot;
        if b.reboot_soon_at.is_some() && now - b.reboot_soon_at < REBOOT_SOON_INTERVAL {
            return Err(BasculeError::TooManyRequests("reboot-soon: at most once per hour.".into()));
        }
        b.reboot_soon_at = now;
        b.pending.soon_at = now + self.settings.warning_delay;
        b.pending.overridden_for = RefTime::NONE;
        self.state.suspended_target.clear(); // lifts a target-boot-failed suspension
        let at = self.to_real(self.state.boot.pending.soon_at);
        journal!(Event::RebootSoon, uid = uid, at = at, reason = reason);
        Ok(())
    }
}
