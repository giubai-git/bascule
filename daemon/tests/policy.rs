// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Restart time computation: tables, properties, night, grace period.
#![allow(clippy::unwrap_used)] // test helpers: a failure must stop the test

use bascule::policy::{self, Inputs, NightInputs, PendingTarget, Phase, compute_reboot_at};
use bascule::time::{RealTime, RefTime};
use jiff::civil::date;
use jiff::tz::TimeZone;
use proptest::prelude::*;

/// No time.
const N: RefTime = RefTime::NONE;

fn paris() -> TimeZone {
    TimeZone::get("Europe/Paris").unwrap()
}

fn ts_in(tz: &TimeZone, y: i16, mo: i8, d: i8, h: i8, mi: i8) -> RefTime {
    let z = tz.to_ambiguous_zoned_datetime(date(y, mo, d).at(h, mi, 0, 0)).compatible().unwrap();
    RefTime::from_secs(z.timestamp().as_second())
}

fn ts(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> RefTime {
    ts_in(&paris(), y, mo, d, h, mi)
}

fn pt(first_seen: RefTime, max_deferral: i64) -> PendingTarget {
    PendingTarget { first_seen, max_deferral }
}

fn inputs(now: RefTime, pending: Vec<PendingTarget>) -> Inputs {
    Inputs {
        now,
        pending,
        max_deferral: 7 * 86400,
        warning_delay: 900,
        max_extension: 14 * 86400,
        active_start: 8,
        active_end: 18,
        tz: paris(),
        scheduled: N,
        extended_until: N,
        grace_until: N,
        urgent_started: false,
        suspended: false,
    }
}

// ---------------------------------------------------------------- active hours

#[test]
fn active_hours() {
    let p = paris();
    let out = |t, s, e| policy::outside_active_hours(t, &p, s, e);
    assert_eq!(out(ts(2026, 12, 14, 19, 0), 8, 18), ts(2026, 12, 14, 19, 0));
    assert_eq!(out(ts(2026, 12, 14, 7, 59), 8, 18), ts(2026, 12, 14, 7, 59));
    assert_eq!(out(ts(2026, 12, 14, 10, 0), 8, 18), ts(2026, 12, 14, 18, 0));
    assert_eq!(out(ts(2026, 12, 14, 8, 0), 8, 18), ts(2026, 12, 14, 18, 0));
    assert_eq!(out(ts(2026, 12, 14, 18, 0), 8, 18), ts(2026, 12, 14, 18, 0)); // 18:00 sharp: outside the hours
    assert_eq!(out(ts(2026, 12, 14, 10, 0), 0, 0), ts(2026, 12, 14, 10, 0)); // none
    assert_eq!(out(ts(2026, 12, 14, 10, 0), 8, 24), ts(2026, 12, 15, 0, 0));
}

#[test]
fn time_change_and_time_zone() {
    let p = paris();
    // 2027-03-28: switch to summer time (02:00 -> 03:00); 2027-10-31: back
    assert_eq!(policy::outside_active_hours(ts(2027, 3, 28, 12, 0), &p, 8, 18), ts(2027, 3, 28, 18, 0));
    assert_eq!(policy::outside_active_hours(ts(2027, 10, 31, 12, 0), &p, 8, 18), ts(2027, 10, 31, 18, 0));
    assert!(policy::outside_active_hours(ts(2027, 3, 28, 1, 0), &p, 1, 3) >= ts(2027, 3, 28, 1, 0));
    let ny = TimeZone::get("America/New_York").unwrap();
    let t = ts(2026, 12, 14, 16, 0); // 16:00 in Paris = 10:00 in New York
    assert_eq!(policy::outside_active_hours(t, &p, 8, 18), ts(2026, 12, 14, 18, 0));
    assert_eq!(policy::outside_active_hours(t, &ny, 8, 18), ts_in(&ny, 2026, 12, 14, 18, 0));
    assert_eq!(policy::last_end_of_active_hours(ts(2027, 3, 28, 20, 0), &p, 18), ts(2027, 3, 28, 18, 0));
    assert_eq!(policy::last_end_of_active_hours(ts(2027, 3, 29, 6, 0), &p, 18), ts(2027, 3, 28, 18, 0));
}

// ---------------------------------------------------------------- computation

#[test]
fn nothing_pending() {
    let r = compute_reboot_at(&inputs(ts(2026, 12, 14, 10, 0), vec![]));
    assert_eq!((r.pending, r.phase, r.reboot_at), (false, Phase::None, N));
}

#[test]
fn base_oldest_detection_and_security() {
    let now = ts(2026, 12, 14, 10, 0);
    let r = compute_reboot_at(&inputs(
        now,
        vec![pt(ts(2026, 12, 10, 9, 0), 0), pt(ts(2026, 12, 12, 9, 0), 0), pt(ts(2026, 12, 14, 9, 0), 0)],
    ));
    assert_eq!(r.deadline, ts(2026, 12, 17, 18, 0)); // 2026-12-10 9:00 + 7 d -> 2026-12-17 9:00 -> 18:00
    assert_eq!(r.reboot_at, r.deadline);
    // Security kept after an ordinary generation
    let r = compute_reboot_at(&inputs(now, vec![pt(ts(2026, 12, 13, 20, 0), 86400), pt(ts(2026, 12, 14, 9, 0), 0)]));
    assert_eq!(r.deadline, ts(2026, 12, 14, 20, 0));
    // Security never postpones
    let r =
        compute_reboot_at(&inputs(now, vec![pt(ts(2026, 12, 8, 20, 0), 0), pt(ts(2026, 12, 14, 9, 0), 30 * 86400)]));
    assert_eq!(r.deadline, ts(2026, 12, 15, 20, 0));
}

#[test]
fn without_ordinary_delay() {
    let now = ts(2026, 12, 14, 10, 0);
    let r = compute_reboot_at(&Inputs { max_deferral: 0, ..inputs(now, vec![pt(now - 100, 0)]) });
    assert_eq!((r.deadline, r.reboot_at, r.phase), (N, N, Phase::Normal));
    assert_eq!(r.window, (now + 900, now + 7 * 86400)); // horizon: 7 days
}

#[test]
fn capped_extension() {
    let now = ts(2026, 12, 14, 10, 0);
    let pending = vec![pt(ts(2026, 12, 10, 20, 0), 0)];
    let base = compute_reboot_at(&inputs(now, pending.clone())).deadline;
    let r = compute_reboot_at(&Inputs { extended_until: base + 30 * 86400, ..inputs(now, pending.clone()) });
    assert_eq!(r.deadline, base + 14 * 86400);
    let r = compute_reboot_at(&Inputs { extended_until: base - 3600, ..inputs(now, pending.clone()) });
    assert_eq!(r.deadline, base);
    // Nothing to extend without a deadline (ordinary delay disabled, no security deadline)
    let r = compute_reboot_at(&Inputs { max_deferral: 0, extended_until: base, ..inputs(now, pending) });
    assert!(r.deadline.is_none() && r.reboot_at.is_none());
}

#[test]
fn scheduling() {
    let now = ts(2026, 12, 14, 10, 0);
    let pending = vec![pt(ts(2026, 12, 13, 20, 0), 0)];
    let sched = ts(2026, 12, 14, 12, 30);
    let r = compute_reboot_at(&Inputs { scheduled: sched, ..inputs(now, pending.clone()) });
    assert_eq!((r.reboot_at, r.scheduled), (sched, sched));
    let r = compute_reboot_at(&Inputs { scheduled: ts(2027, 1, 30, 12, 0), ..inputs(now, pending.clone()) });
    assert!(r.scheduled.is_none() && r.reboot_at == r.deadline);
    // A schedule at the deadline itself is no schedule: the deadline applies
    let r = compute_reboot_at(&Inputs { scheduled: r.deadline, ..inputs(now, pending) });
    assert!(r.scheduled.is_none() && r.reboot_at == r.deadline);
}

#[test]
fn floor_suspension_window() {
    let now = ts(2026, 12, 14, 10, 0);
    let late = vec![pt(now - 30 * 86400, 0)]; // deadline long past
    let r = compute_reboot_at(&inputs(now, late.clone()));
    assert_eq!((r.reboot_at, r.phase), (now + 900, Phase::Urgent));
    let r = compute_reboot_at(&Inputs { urgent_started: true, ..inputs(now, late) });
    assert_eq!(r.reboot_at, now + policy::FLOOR_AFTER_URGENT);
    let r = compute_reboot_at(&Inputs { suspended: true, ..inputs(now, vec![pt(now - 86400, 0)]) });
    assert_eq!((r.phase, r.reboot_at, r.window), (Phase::Suspended, N, (N, N)));
    assert!(r.deadline.is_some());
    let now = ts(2026, 12, 14, 17, 50);
    let r = compute_reboot_at(&inputs(now, vec![pt(ts(2026, 12, 7, 17, 50), 0)]));
    assert_eq!(r.window, (N, N));
    // Notice delay ending exactly at the deadline: no time left to choose
    let now = ts(2026, 12, 14, 17, 45);
    let r = compute_reboot_at(&inputs(now, vec![pt(ts(2026, 12, 7, 17, 50), 0)]));
    assert_eq!((r.deadline, r.window), (now + 900, (N, N)));
}

#[test]
fn anchor() {
    use policy::{Anchor, AnchorChange};
    let real = RealTime::from_secs;
    let start = Anchor { real: real(1000), boottime: 10.0, is_final: false };
    let (a, change) = policy::revise_anchor(start, true, real(1000 + 172_800 + 300), 310.0, 10.0);
    assert!(a.is_final && change == AnchorChange::Synced(172_800));
    assert_eq!(policy::reference_now(a, 400.0), RefTime::from_secs(1000 + 172_800 + 390));
    assert_eq!(policy::revise_anchor(a, true, RealTime::NONE, 500.0, 10.0), (a, AnchorChange::None));
    let (a, change) = policy::revise_anchor(start, false, real(5000), 3000.0, 10.0);
    assert!(!a.is_final && change == AnchorChange::None);
    let (a, change) = policy::revise_anchor(start, false, real(5000), 3700.0, 10.0);
    assert!(a.is_final && change == AnchorChange::GivenUp && a.real == real(1000));
    // The hour counts from the start of the daemon, not from the boot
    let late = Anchor { boottime: 2000.0, ..start };
    assert_eq!(policy::revise_anchor(late, false, real(5000), 3000.0, 2000.0), (late, AnchorChange::None));
}

// ---------------------------------------------------------------- properties

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]
    #[test]
    fn invariants(
        now in 1_767_222_000i64..1_830_294_000,
        mut ages in proptest::collection::vec(0i64..40 * 86400, 1..=5),
        secs in proptest::collection::vec(prop_oneof![Just(0i64), Just(0), Just(0), Just(3600), Just(86400), Just(3 * 86400)], 5),
        sched in 0i64..20 * 86400,
        urgent: bool,
        start in 0i64..=12,
        length in 0i64..=12,
    ) {
        let now = RefTime::from_secs(now);
        let end = start + length;
        ages.sort_unstable_by(|a, b| b.cmp(a));
        let pending: Vec<PendingTarget> = ages.iter().enumerate().map(|(k, a)| pt(now - *a, secs[k])).collect();
        let i = Inputs { scheduled: if sched != 0 { now + sched } else { N }, urgent_started: urgent,
                         active_start: start, active_end: end, ..inputs(now, pending.clone()) };
        let r = compute_reboot_at(&i);
        let floor = if urgent { policy::FLOOR_AFTER_URGENT.min(900) } else { 900 };
        if r.reboot_at.is_some() {
            prop_assert!(r.reboot_at >= now + floor);
        }
        if r.deadline.is_some() && r.reboot_at.is_some() {
            prop_assert!(r.reboot_at <= r.deadline.max(now + floor));
        }
        // An extra generation, detected now, never postpones the deadline
        let mut more = pending;
        more.push(pt(now, 0));
        let r2 = compute_reboot_at(&Inputs { pending: more, ..i.clone() });
        prop_assert_eq!(r2.deadline, r.deadline);
        // Without schedule or floor, the automatic deadline falls outside active hours
        if r.deadline.is_some() && r.deadline > now + floor {
            prop_assert!(!policy::in_active_hours(r.deadline, &paris(), start, end));
        }
    }
}

// ---------------------------------------------------------------- night and grace period

fn night(now: RefTime, f: impl FnOnce(&mut NightInputs)) -> (bool, RefTime) {
    let mut i = NightInputs {
        now,
        tz: paris(),
        active_start: 8,
        active_end: 18,
        calm_since: now - 3600,
        random_offset: 600,
        resumed_at: N,
        oldest_detection: now - 86400,
    };
    f(&mut i);
    policy::night_reboot_due(&i)
}

#[test]
fn night_restart() {
    assert_eq!(night(ts(2026, 12, 14, 18, 20), |_| {}), (true, N));
    assert_eq!(night(ts(2026, 12, 14, 18, 5), |_| {}), (false, ts(2026, 12, 14, 18, 10)));
    assert!(!night(ts(2026, 12, 14, 12, 0), |_| {}).0);
    // Less than 15 min before 8:00: not now, next chance after the active hours
    assert_eq!(night(ts(2026, 12, 15, 7, 50), |_| {}), (false, ts(2026, 12, 15, 18, 0)));
    assert!(night(ts(2026, 12, 15, 7, 40), |_| {}).0); // 7:40: still allowed
    assert!(night(ts(2026, 12, 15, 3, 0), |_| {}).0); // last end = the day before at 18:00
    let now = ts(2026, 12, 14, 22, 0);
    assert_eq!(night(now, |i| i.calm_since = N), (false, N));
    assert_eq!(night(now, |i| i.calm_since = now - 300), (false, now + 300));
    // Resume from sleep: random delay ignored
    let now = ts(2026, 12, 14, 18, 2);
    assert!(!night(now, |i| (i.random_offset, i.calm_since) = (1800, now - 900)).0);
    assert!(night(now, |i| (i.random_offset, i.calm_since, i.resumed_at) = (1800, now - 900, now - 60)).0);
    // A resume long ago (outside active hours too) no longer counts
    let early = ts(2026, 12, 14, 3, 0);
    assert!(!night(now, |i| (i.random_offset, i.calm_since, i.resumed_at) = (1800, now - 900, early)).0);
    // Without active hours: delay counted from the oldest detection
    let now = ts(2026, 12, 14, 12, 0);
    assert!(!night(now, |i| (i.active_start, i.active_end, i.oldest_detection) = (0, 0, now - 100)).0);
    assert!(night(now, |i| (i.active_start, i.active_end, i.oldest_detection) = (0, 0, now - 700)).0);
}

#[test]
fn grace_period() {
    let now = ts(2026, 12, 16, 9, 0);
    assert_eq!(policy::grace_until(now, 3 * 86400, now - 3600, 14400, false), now + 14400);
    assert_eq!(policy::grace_until(now, 3 * 86400, now + 5 * 3600, 14400, false), N); // still enough time
    assert_eq!(policy::grace_until(now, 86400 + 1, now - 3600, 14400, false), now + 14400); // just over a day
    assert_eq!(policy::grace_until(now, 86400, now - 3600, 14400, false), N); // a day: not a long sleep
    assert_eq!(policy::grace_until(now, 12 * 3600, now - 3600, 14400, false), N); // a night
    assert_eq!(policy::grace_until(now, 3600, now - 3600, 14400, false), N); // short sleep
    assert_eq!(policy::grace_until(now, 3 * 86400, now - 3600, 14400, true), N); // already granted
    assert_eq!(policy::grace_until(now, 3 * 86400, now - 3600, 0, false), N); // disabled
}
