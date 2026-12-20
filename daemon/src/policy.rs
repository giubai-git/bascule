// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Computation of the restart time (pure, no side effect; specification §3.2).
//!
//! Every time is a [`RefTime`] (reference time of the daemon); durations are seconds (`i64`).
//! The time zone is a parameter (read again at every pass).

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

use crate::time::{RealTime, RefTime};

/// Floor once the urgent phase has started.
pub const FLOOR_AFTER_URGENT: i64 = 120;
/// Upper bound of scheduling without a deadline.
pub const SCHEDULE_HORIZON: i64 = 7 * 86400;
/// Initial anchor kept without synchronization after 1 h.
pub(crate) const UNSYNCED_GIVE_UP: f64 = 3600.0;
/// Reported drift (event clock-jump).
pub(crate) const CLOCK_JUMP: i64 = 3600;
/// Night restart: computer quiet for 10 min.
pub(crate) const CALM_DELAY: i64 = 600;
/// Night restart: at least 15 min before the start of active hours.
pub(crate) const MARGIN_BEFORE_START: i64 = 900;
/// Recent resume from sleep: random delay ignored.
pub(crate) const RESUME_WINDOW: i64 = 600;
/// "Long" sleep opening the grace period.
pub(crate) const LONG_SLEEP: i64 = 24 * 3600;

// ---------------------------------------------------------------- reference time

/// Whole seconds of a clock reading in floating point: the conversion saturates (and NaN gives
/// 0), which is what a clock value needs.
#[allow(clippy::cast_possible_truncation)]
#[must_use]
pub(crate) fn whole_seconds(x: f64) -> i64 {
    x as i64
}

/// Reference time: real time at the anchor + time elapsed on `CLOCK_BOOTTIME`.
///
/// ```
/// use bascule::policy::{Anchor, reference_now};
/// use bascule::time::{RealTime, RefTime};
///
/// // Anchored at 12:00:00 when the computer had been up 100 s; 60 s later on CLOCK_BOOTTIME:
/// let anchor = Anchor { real: RealTime::from_secs(1_797_000_000), boottime: 100.0, is_final: true };
/// assert_eq!(reference_now(anchor, 160.5), RefTime::from_secs(1_797_000_060));
/// // Whatever the wall clock says in the meantime: only the elapsed time counts
/// ```
#[must_use]
pub fn reference_now(anchor: Anchor, boottime: f64) -> RefTime {
    RefTime::from_secs(anchor.real.secs() + whole_seconds((boottime - anchor.boottime).max(0.0)))
}

/// Anchor of the reference time: real time and `CLOCK_BOOTTIME` read together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    /// Real time at the anchor.
    pub real: RealTime,
    /// `CLOCK_BOOTTIME` at the anchor.
    pub boottime: f64,
    /// Revised at synchronization (or given up after 1 h): never revised again.
    pub is_final: bool,
}

/// What a revision of the anchor did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorChange {
    /// Nothing changed.
    None,
    /// First synchronization: anchor moved by this offset, in seconds (event clock-sync).
    Synced(i64),
    /// No synchronization after 1 h: initial anchor kept (event clock-unsynced).
    GivenUp,
}

/// Anchor revised only once: at the first synchronization, or given up after 1 h.
#[must_use]
pub fn revise_anchor(
    anchor: Anchor,
    synced: bool,
    real_now: RealTime,
    boottime: f64,
    boottime_at_start: f64,
) -> (Anchor, AnchorChange) {
    if anchor.is_final {
        return (anchor, AnchorChange::None);
    }
    if synced {
        let reference = reference_now(anchor, boottime);
        let offset = real_now.secs() - reference.secs();
        return (Anchor { real: real_now, boottime, is_final: true }, AnchorChange::Synced(offset));
    }
    if boottime - boottime_at_start >= UNSYNCED_GIVE_UP {
        return (Anchor { is_final: true, ..anchor }, AnchorChange::GivenUp);
    }
    (anchor, AnchorChange::None)
}

// ---------------------------------------------------------------- active hours

fn local(ts: RefTime, tz: &TimeZone) -> DateTime {
    let t = Timestamp::from_second(ts.secs()).unwrap_or(Timestamp::UNIX_EPOCH);
    tz.to_datetime(t)
}

/// Local time -> epoch. Nonexistent time (switch to summer time): after the jump;
/// ambiguous time: first occurrence (like `zoneinfo` with fold=0).
fn epoch(dt: DateTime, tz: &TimeZone) -> RefTime {
    RefTime::from_secs(tz.to_ambiguous_zoned_datetime(dt).compatible().map_or(0, |z| z.timestamp().as_second()))
}

fn at_hour(day: Date, hour: i64, tz: &TimeZone) -> RefTime {
    let (day, hour) = if hour == 24 { (day.tomorrow().unwrap_or(day), 0) } else { (day, hour) };
    epoch(day.at(i8::try_from(hour).unwrap_or(0), 0, 0, 0), tz)
}

/// Pushes `ts` to the end of active hours if it falls within them (start == end: none).
///
/// ```
/// use jiff::tz::TimeZone;
/// use bascule::policy::outside_active_hours;
/// use bascule::time::RefTime;
///
/// let ten = RefTime::from_secs(1_797_242_400); // 2026-12-14 10:00 UTC
/// let six_pm = RefTime::from_secs(1_797_271_200); // 2026-12-14 18:00 UTC
/// assert_eq!(outside_active_hours(ten, &TimeZone::UTC, 8, 18), six_pm);
/// assert_eq!(outside_active_hours(six_pm, &TimeZone::UTC, 8, 18), six_pm); // 18:00 is outside
/// assert_eq!(outside_active_hours(ten, &TimeZone::UTC, 0, 0), ten); // no active hours
/// ```
#[must_use]
pub fn outside_active_hours(ts: RefTime, tz: &TimeZone, start: i64, end: i64) -> RefTime {
    if !in_active_hours(ts, tz, start, end) {
        return ts;
    }
    at_hour(local(ts, tz).date(), end, tz).max(ts)
}

/// Is `ts` within active hours (start == end: none)?
#[must_use]
pub fn in_active_hours(ts: RefTime, tz: &TimeZone, start: i64, end: i64) -> bool {
    if start == end {
        return false;
    }
    let hour = i64::from(local(ts, tz).hour());
    start <= hour && hour < end
}

// ---------------------------------------------------------------- computation

/// Pending generation as seen by the computation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingTarget {
    /// First detection.
    pub first_seen: RefTime,
    /// Security deadline after detection, in seconds (0: none).
    pub max_deferral: i64,
}

/// Everything the computation of the restart time depends on.
#[derive(Debug, Clone)]
pub struct Inputs {
    /// Now.
    pub now: RefTime,
    /// Pending generations, oldest first.
    pub pending: Vec<PendingTarget>,
    /// Delay before the forced restart, in seconds (0: none).
    pub max_deferral: i64,
    /// Notice before any restart decided by the daemon, in seconds.
    pub warning_delay: i64,
    /// Longest extension after the security deadline, in seconds.
    pub max_extension: i64,
    /// Start of active hours (local hour).
    pub active_start: i64,
    /// End of active hours (local hour, excluded).
    pub active_end: i64,
    /// Local time zone.
    pub tz: TimeZone,
    /// User schedule (none: not scheduled).
    pub scheduled: RefTime,
    /// Extension granted by the support (none: not extended).
    pub extended_until: RefTime,
    /// End of the grace period (none: no grace period).
    pub grace_until: RefTime,
    /// The urgent phase has started for this deadline (shorter floor).
    pub urgent_started: bool,
    /// Restart suspended (target-boot-failed, check failed).
    pub suspended: bool,
}

/// Phase published on D-Bus (`Phase`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Nothing pending.
    None,
    /// Restart planned, notice not started.
    Normal,
    /// Notice started: the restart is near.
    Urgent,
    /// Restart suspended until an intervention.
    Suspended,
}

impl Phase {
    /// Value of the `Phase` property.
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Phase::None => "none",
            Phase::Normal => "normal",
            Phase::Urgent => "urgent",
            Phase::Suspended => "suspended",
        }
    }
}

/// Result of the computation of the restart time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// A generation is pending.
    pub pending: bool,
    /// Deadline (none: no deadline).
    pub deadline: RefTime,
    /// Deadline of steps 1-2 (base of the extension cap).
    pub security_deadline: RefTime,
    /// Restart time (none: no automatic restart).
    pub reboot_at: RefTime,
    /// Phase of the restart.
    pub phase: Phase,
    /// Scheduling window (none, none: no scheduling).
    pub window: (RefTime, RefTime),
    /// Schedule still valid (none otherwise).
    pub scheduled: RefTime,
}

impl Outcome {
    /// What the urgent phase and an administrator takeover are tied to: the deadline, or the
    /// schedule when there is no deadline (none: neither).
    #[must_use]
    pub(crate) fn key(&self) -> RefTime {
        if self.deadline.is_some() { self.deadline } else { self.scheduled }
    }

    /// Nothing pending.
    pub(crate) const NONE: Outcome = Outcome {
        pending: false,
        deadline: RefTime::NONE,
        security_deadline: RefTime::NONE,
        reboot_at: RefTime::NONE,
        phase: Phase::None,
        window: (RefTime::NONE, RefTime::NONE),
        scheduled: RefTime::NONE,
    };
}

/// Steps 1 to 6 of the specification, in order.
///
/// ```
/// use jiff::tz::TimeZone;
/// use bascule::policy::{Inputs, PendingTarget, Phase, compute_reboot_at};
/// use bascule::time::RefTime;
///
/// let day = 86_400;
/// let now = RefTime::from_secs(1_797_242_400); // Monday 2026-12-14 10:00 UTC
/// let inputs = Inputs {
///     now,
///     // A generation seen yesterday at 10:00, without a security deadline of its own
///     pending: vec![PendingTarget { first_seen: now - day, max_deferral: 0 }],
///     max_deferral: 7 * day,
///     warning_delay: 900,
///     max_extension: 14 * day,
///     active_start: 8,
///     active_end: 18,
///     tz: TimeZone::UTC,
///     scheduled: RefTime::NONE,
///     extended_until: RefTime::NONE,
///     grace_until: RefTime::NONE,
///     urgent_started: false,
///     suspended: false,
/// };
/// let r = compute_reboot_at(&inputs);
/// // Seen + 7 days = Sunday 10:00, inside active hours: pushed to 18:00 the same day
/// assert_eq!(r.deadline, now + 6 * day + 8 * 3600);
/// assert_eq!((r.reboot_at, r.phase), (r.deadline, Phase::Normal));
/// ```
#[must_use]
pub fn compute_reboot_at(i: &Inputs) -> Outcome {
    if i.pending.is_empty() {
        return Outcome::NONE;
    }
    let push = |ts: RefTime| outside_active_hours(ts, &i.tz, i.active_start, i.active_end);

    // 1. Base: oldest first detection + max-deferral
    let mut candidates = Vec::new();
    if i.max_deferral > 0 {
        let oldest = i.pending.iter().map(|p| p.first_seen).min().unwrap_or(i.now);
        candidates.push(push(oldest + i.max_deferral));
    }
    // 2. Security: detection + maxDeferral of each pending generation
    candidates.extend(i.pending.iter().filter(|p| p.max_deferral > 0).map(|p| push(p.first_seen + p.max_deferral)));
    let step2 = candidates.into_iter().min().unwrap_or(RefTime::NONE);
    let mut deadline = step2;
    // 3. Extension (forward, capped)
    if i.extended_until.is_some() && step2.is_some() {
        deadline = deadline.max(i.extended_until.min(step2 + i.max_extension));
    }
    // 4. Grace period
    if i.grace_until.is_some() {
        deadline = i.grace_until;
    }

    if i.suspended {
        return Outcome {
            pending: true,
            deadline,
            security_deadline: step2,
            reboot_at: RefTime::NONE,
            phase: Phase::Suspended,
            window: (RefTime::NONE, RefTime::NONE),
            scheduled: RefTime::NONE,
        };
    }

    // 5. Schedule
    let scheduled = if i.scheduled.is_some() && (deadline.is_none() || i.scheduled < deadline) {
        i.scheduled
    } else {
        RefTime::NONE
    };
    let mut reboot_at = if scheduled.is_some() { scheduled } else { deadline };
    // 6. Notice floor
    if reboot_at.is_some() {
        let floor = if i.urgent_started { FLOOR_AFTER_URGENT.min(i.warning_delay) } else { i.warning_delay };
        reboot_at = reboot_at.max(i.now + floor);
    }

    let low = i.now + i.warning_delay;
    let high = if deadline.is_some() { deadline } else { i.now + SCHEDULE_HORIZON };
    let window = if low < high { (low, high) } else { (RefTime::NONE, RefTime::NONE) };
    let urgent = reboot_at.is_some() && i.now >= reboot_at - i.warning_delay;
    let phase = if urgent { Phase::Urgent } else { Phase::Normal };
    Outcome { pending: true, deadline, security_deadline: step2, reboot_at, phase, window, scheduled }
}

// ---------------------------------------------------------------- night restart (§3.7)

/// Last end of active hours at or before `ts` (local time).
#[must_use]
pub fn last_end_of_active_hours(ts: RefTime, tz: &TimeZone, end: i64) -> RefTime {
    let day = local(ts, tz).date();
    let candidate = at_hour(day, end, tz);
    if candidate <= ts {
        return candidate;
    }
    let previous = day.checked_sub(1.day()).unwrap_or(day);
    at_hour(previous, end, tz)
}

/// Everything the night restart depends on.
#[derive(Debug, Clone)]
pub struct NightInputs {
    /// Now.
    pub now: RefTime,
    /// Local time zone.
    pub tz: TimeZone,
    /// Start of active hours (local hour).
    pub active_start: i64,
    /// End of active hours (local hour, excluded).
    pub active_end: i64,
    /// No blocking session since (none: a session blocks right now).
    pub calm_since: RefTime,
    /// Random delay in seconds, drawn once per pending update.
    pub random_offset: i64,
    /// Last resume from sleep (none: none).
    pub resumed_at: RefTime,
    /// First detection of the oldest pending generation.
    pub oldest_detection: RefTime,
}

/// (night restart now?, next useful instant to examine; none if none).
#[must_use]
pub fn night_reboot_due(i: &NightInputs) -> (bool, RefTime) {
    let mut threshold = if i.active_start == i.active_end {
        i.oldest_detection + i.random_offset
    } else {
        if in_active_hours(i.now, &i.tz, i.active_start, i.active_end)
            || in_active_hours(i.now + MARGIN_BEFORE_START, &i.tz, i.active_start, i.active_end)
        {
            return (false, outside_active_hours(i.now + MARGIN_BEFORE_START, &i.tz, i.active_start, i.active_end));
        }
        // The end "24" of a day is the next midnight; `at_hour` treats it as 0:00 the next day.
        last_end_of_active_hours(i.now, &i.tz, i.active_end) + i.random_offset
    };
    if i.calm_since.is_none() {
        return (false, RefTime::NONE);
    }
    let calm_at = i.calm_since + CALM_DELAY;
    let resumed = i.resumed_at.is_some()
        && i.now - i.resumed_at <= RESUME_WINDOW
        && !in_active_hours(i.resumed_at, &i.tz, i.active_start, i.active_end);
    if resumed {
        threshold = RefTime::NONE; // wake-up already spread (staggered timer or user action)
    }
    let ready_at = calm_at.max(threshold);
    if i.now >= ready_at { (true, RefTime::NONE) } else { (false, ready_at) }
}

/// Grace period after a long sleep (§3.8): its end, or none if not granted. `slept` and
/// `absence_grace` in seconds.
///
/// ```
/// use bascule::policy::grace_until;
/// use bascule::time::RefTime;
///
/// let now = RefTime::from_secs(1_797_000_000);
/// let (week, hour) = (7 * 86_400, 3_600);
/// // Back after a week, restart due in 10 min: 4 h of grace
/// assert_eq!(grace_until(now, week, now + 600, 4 * hour, false), now + 4 * hour);
/// // Already granted, or restart still far away: none
/// assert!(grace_until(now, week, now + 600, 4 * hour, true).is_none());
/// assert!(grace_until(now, week, now + 5 * hour, 4 * hour, false).is_none());
/// ```
#[must_use]
pub fn grace_until(now: RefTime, slept: i64, reboot_at: RefTime, absence_grace: i64, already: bool) -> RefTime {
    if already || absence_grace <= 0 || slept <= LONG_SLEEP || reboot_at.is_none() {
        return RefTime::NONE;
    }
    if reboot_at - now >= absence_grace {
        return RefTime::NONE;
    }
    now + absence_grace
}

#[cfg(test)]
mod tests {
    use super::Phase;

    #[test]
    fn phase_values_published() {
        // Texts of the D-Bus property Phase (contract with the application)
        let all = [Phase::None, Phase::Normal, Phase::Urgent, Phase::Suspended];
        assert_eq!(all.map(Phase::as_str), ["none", "normal", "urgent", "suspended"]);
    }
}
