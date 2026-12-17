//! Computation of the restart time (pure, no side effect; specification §3.2).
//!
//! All times are seconds since the epoch (UTC), expressed in the daemon reference time.
//! The time zone is a parameter (read again at every pass).

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

/// Floor once the urgent phase has started.
pub const FLOOR_AFTER_URGENT: i64 = 120;
/// Upper bound of scheduling without a deadline.
pub const SCHEDULE_HORIZON: i64 = 7 * 86400;
/// Initial anchor kept without synchronization after 1 h.
pub const UNSYNCED_GIVE_UP: f64 = 3600.0;
/// Reported drift (event clock-jump).
pub const CLOCK_JUMP: i64 = 3600;
/// Night restart: computer quiet for 10 min.
pub const CALM_DELAY: i64 = 600;
/// Night restart: at least 15 min before the start of active hours.
pub const MARGIN_BEFORE_START: i64 = 900;
/// Recent resume from sleep: random delay ignored.
pub const RESUME_WINDOW: i64 = 600;
/// "Long" sleep opening the grace period.
pub const LONG_SLEEP: i64 = 24 * 3600;

// ---------------------------------------------------------------- reference time

/// Whole seconds of a clock reading in floating point: the conversion saturates (and NaN gives
/// 0), which is what a clock value needs.
#[allow(clippy::cast_possible_truncation)]
pub fn whole_seconds(x: f64) -> i64 {
    x as i64
}

/// Reference time: real time at the anchor + time elapsed on CLOCK_BOOTTIME.
pub fn reference_now(anchor_real: i64, anchor_boottime: f64, boottime: f64) -> i64 {
    anchor_real + whole_seconds((boottime - anchor_boottime).max(0.0))
}

/// Anchor of the reference time: real time and CLOCK_BOOTTIME read together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    pub real: i64,
    pub boottime: f64,
    /// Revised at synchronization (or given up after 1 h): never revised again.
    pub is_final: bool,
}

/// What a revision of the anchor did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorChange {
    None,
    /// First synchronization: anchor moved by this offset (event clock-sync).
    Synced(i64),
    /// No synchronization after 1 h: initial anchor kept (event clock-unsynced).
    GivenUp,
}

/// Anchor revised only once: at the first synchronization, or given up after 1 h.
pub fn revise_anchor(
    anchor: Anchor,
    synced: bool,
    real_now: i64,
    boottime: f64,
    boottime_at_start: f64,
) -> (Anchor, AnchorChange) {
    if anchor.is_final {
        return (anchor, AnchorChange::None);
    }
    if synced {
        let reference = reference_now(anchor.real, anchor.boottime, boottime);
        return (Anchor { real: real_now, boottime, is_final: true }, AnchorChange::Synced(real_now - reference));
    }
    if boottime - boottime_at_start >= UNSYNCED_GIVE_UP {
        return (Anchor { is_final: true, ..anchor }, AnchorChange::GivenUp);
    }
    (anchor, AnchorChange::None)
}

// ---------------------------------------------------------------- active hours

fn local(ts: i64, tz: &TimeZone) -> DateTime {
    let t = Timestamp::from_second(ts).unwrap_or(Timestamp::UNIX_EPOCH);
    tz.to_datetime(t)
}

/// Local time -> epoch. Nonexistent time (switch to summer time): after the jump;
/// ambiguous time: first occurrence (like `zoneinfo` with fold=0).
fn epoch(dt: DateTime, tz: &TimeZone) -> i64 {
    tz.to_ambiguous_zoned_datetime(dt).compatible().map(|z| z.timestamp().as_second()).unwrap_or(0)
}

fn at_hour(day: Date, hour: i64, tz: &TimeZone) -> i64 {
    let (day, hour) = if hour == 24 { (day.tomorrow().unwrap_or(day), 0) } else { (day, hour) };
    epoch(day.at(i8::try_from(hour).unwrap_or(0), 0, 0, 0), tz)
}

/// Pushes `ts` to the end of active hours if it falls within them (start == end: none).
pub fn outside_active_hours(ts: i64, tz: &TimeZone, start: i64, end: i64) -> i64 {
    if !in_active_hours(ts, tz, start, end) {
        return ts;
    }
    at_hour(local(ts, tz).date(), end, tz).max(ts)
}

pub fn in_active_hours(ts: i64, tz: &TimeZone, start: i64, end: i64) -> bool {
    if start == end {
        return false;
    }
    let hour = i64::from(local(ts, tz).hour());
    start <= hour && hour < end
}

// ---------------------------------------------------------------- computation

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingTarget {
    pub first_seen: i64,
    /// 0: no shortened deadline.
    pub max_deferral: i64,
}

#[derive(Debug, Clone)]
pub struct Inputs {
    pub now: i64,
    pub pending: Vec<PendingTarget>,
    pub max_deferral: i64,
    pub warning_delay: i64,
    pub max_extension: i64,
    pub active_start: i64,
    pub active_end: i64,
    pub tz: TimeZone,
    pub scheduled: i64,
    pub extended_until: i64,
    pub grace_until: i64,
    pub urgent_started: bool,
    pub suspended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    None,
    Normal,
    Urgent,
    Suspended,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::None => "none",
            Phase::Normal => "normal",
            Phase::Urgent => "urgent",
            Phase::Suspended => "suspended",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    pub pending: bool,
    /// 0: none.
    pub deadline: i64,
    /// Deadline of steps 1-2 (base of the extension cap).
    pub security_deadline: i64,
    /// 0: no automatic restart.
    pub reboot_at: i64,
    pub phase: Phase,
    pub window: (i64, i64),
    /// Schedule still valid (0 otherwise).
    pub scheduled: i64,
}

impl Outcome {
    /// What the urgent phase and an administrator takeover are tied to: the deadline, or the
    /// schedule when there is no deadline (0: neither).
    pub fn key(&self) -> i64 {
        if self.deadline != 0 { self.deadline } else { self.scheduled }
    }

    pub const NONE: Outcome = Outcome {
        pending: false,
        deadline: 0,
        security_deadline: 0,
        reboot_at: 0,
        phase: Phase::None,
        window: (0, 0),
        scheduled: 0,
    };
}

/// Steps 1 to 6 of the specification, in order.
pub fn compute_reboot_at(i: &Inputs) -> Outcome {
    if i.pending.is_empty() {
        return Outcome::NONE;
    }
    let push = |ts: i64| outside_active_hours(ts, &i.tz, i.active_start, i.active_end);

    // 1. Base: oldest first detection + max-deferral
    let mut candidates = Vec::new();
    if i.max_deferral > 0 {
        let oldest = i.pending.iter().map(|p| p.first_seen).min().unwrap_or(i.now);
        candidates.push(push(oldest + i.max_deferral));
    }
    // 2. Security: detection + maxDeferral of each pending generation
    candidates.extend(i.pending.iter().filter(|p| p.max_deferral > 0).map(|p| push(p.first_seen + p.max_deferral)));
    let step2 = candidates.into_iter().min().unwrap_or(0);
    let mut deadline = step2;
    // 3. Extension (forward, capped)
    if i.extended_until != 0 && step2 != 0 {
        deadline = deadline.max(i.extended_until.min(step2 + i.max_extension));
    }
    // 4. Grace period
    if i.grace_until != 0 {
        deadline = i.grace_until;
    }

    if i.suspended {
        return Outcome {
            pending: true,
            deadline,
            security_deadline: step2,
            reboot_at: 0,
            phase: Phase::Suspended,
            window: (0, 0),
            scheduled: 0,
        };
    }

    // 5. Schedule
    let scheduled = if i.scheduled != 0 && (deadline == 0 || i.scheduled < deadline) { i.scheduled } else { 0 };
    let mut reboot_at = if scheduled != 0 { scheduled } else { deadline };
    // 6. Notice floor
    if reboot_at != 0 {
        let floor = if i.urgent_started { FLOOR_AFTER_URGENT.min(i.warning_delay) } else { i.warning_delay };
        reboot_at = reboot_at.max(i.now + floor);
    }

    let low = i.now + i.warning_delay;
    let high = if deadline != 0 { deadline } else { i.now + SCHEDULE_HORIZON };
    let window = if low < high { (low, high) } else { (0, 0) };
    let phase = if reboot_at != 0 && i.now >= reboot_at - i.warning_delay { Phase::Urgent } else { Phase::Normal };
    Outcome { pending: true, deadline, security_deadline: step2, reboot_at, phase, window, scheduled }
}

// ---------------------------------------------------------------- night restart (§3.7)

/// Last end of active hours at or before `ts` (local time).
pub fn last_end_of_active_hours(ts: i64, tz: &TimeZone, end: i64) -> i64 {
    let day = local(ts, tz).date();
    let candidate = at_hour(day, end, tz);
    if candidate <= ts {
        return candidate;
    }
    let previous = day.checked_sub(1.day()).unwrap_or(day);
    at_hour(previous, end, tz)
}

#[derive(Debug, Clone)]
pub struct NightInputs {
    pub now: i64,
    pub tz: TimeZone,
    pub active_start: i64,
    pub active_end: i64,
    /// 0: a session blocks right now.
    pub calm_since: i64,
    /// Drawn once per pending update.
    pub random_offset: i64,
    /// Last resume from sleep (0: none).
    pub resumed_at: i64,
    pub oldest_detection: i64,
}

/// (night restart now?, next useful instant to examine; 0 if none).
pub fn night_reboot_due(i: &NightInputs) -> (bool, i64) {
    let mut threshold = if i.active_start != i.active_end {
        if in_active_hours(i.now, &i.tz, i.active_start, i.active_end)
            || in_active_hours(i.now + MARGIN_BEFORE_START, &i.tz, i.active_start, i.active_end)
        {
            return (false, outside_active_hours(i.now + MARGIN_BEFORE_START, &i.tz, i.active_start, i.active_end));
        }
        // The end "24" of a day is the next midnight; `at_hour` treats it as 0:00 the next day.
        last_end_of_active_hours(i.now, &i.tz, i.active_end) + i.random_offset
    } else {
        i.oldest_detection + i.random_offset
    };
    if i.calm_since == 0 {
        return (false, 0);
    }
    let calm_at = i.calm_since + CALM_DELAY;
    let resumed = i.resumed_at != 0
        && i.now - i.resumed_at <= RESUME_WINDOW
        && !in_active_hours(i.resumed_at, &i.tz, i.active_start, i.active_end);
    if resumed {
        threshold = 0; // wake-up already spread (staggered timer or user action)
    }
    let ready_at = calm_at.max(threshold);
    if i.now >= ready_at { (true, 0) } else { (false, ready_at) }
}

/// Grace period after a long sleep (§3.8); 0 if not granted.
pub fn grace_until(now: i64, slept: i64, reboot_at: i64, absence_grace: i64, already: bool) -> i64 {
    if already || absence_grace <= 0 || slept <= LONG_SLEEP || reboot_at == 0 {
        return 0;
    }
    if reboot_at - now >= absence_grace {
        return 0;
    }
    now + absence_grace
}
