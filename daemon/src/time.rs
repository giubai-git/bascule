// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! The two clocks of the daemon, as distinct types (§3.2): a time of one clock cannot be used as
//! a time of the other, or as a duration.
//!
//! - [`RefTime`], reference time: real time at the anchor plus the time elapsed on
//!   `CLOCK_BOOTTIME`. Every decision (deadline, schedule, night restart) is computed in it: a
//!   change of the wall clock moves no deadline.
//! - [`RealTime`], real (wall-clock) time: what logind, D-Bus and the history use.
//!
//! Both count seconds since the epoch; `0` means "none", as in the state files (serialized as
//! the bare number: formats unchanged). A duration stays an `i64` of seconds: `time + duration`
//! is a time, `time - time` a duration. The only conversions between the clocks are
//! `Daemon::to_real` and `Daemon::to_ref`, which apply the offset between them.
//!
//! ```
//! use bascule::time::{RealTime, RefTime};
//!
//! let seen = RefTime::from_secs(1_797_000_000);
//! let deadline = seen + 7 * 86_400; // a time plus a duration is a time
//! assert_eq!(deadline - seen, 604_800); // the gap between two times is a duration
//! assert!(RefTime::NONE.is_none() && deadline.is_some());
//! assert_eq!(seen.to_string(), "1797000000"); // journal fields: the bare number
//!
//! // A time of one clock is not a time of the other: this line does not compile
//! // let mixed: RealTime = deadline;
//! # let _ = RealTime::NONE;
//! ```
//!
//! ```compile_fail
//! use bascule::time::{RealTime, RefTime};
//! let real: RealTime = RefTime::from_secs(0); // mismatched types
//! ```

use std::fmt;
use std::ops::{Add, Sub};

use serde::{Deserialize, Serialize};

macro_rules! instant {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(i64);

        impl $name {
            /// No time (`0` in the files and on D-Bus).
            pub const NONE: Self = Self(0);

            /// Time from seconds since the epoch.
            #[must_use]
            pub const fn from_secs(secs: i64) -> Self {
                Self(secs)
            }

            /// Seconds since the epoch.
            #[must_use]
            pub(crate) const fn secs(self) -> i64 {
                self.0
            }

            /// No time set.
            #[must_use]
            pub const fn is_none(self) -> bool {
                self.0 == 0
            }

            /// A time is set.
            #[must_use]
            pub const fn is_some(self) -> bool {
                self.0 != 0
            }
        }

        /// Saturating, like every operation below: a time read from a file or received over
        /// D-Bus never wraps around (release builds do not check overflows).
        impl Add<i64> for $name {
            type Output = Self;
            fn add(self, secs: i64) -> Self {
                Self(self.0.saturating_add(secs))
            }
        }

        impl Sub<i64> for $name {
            type Output = Self;
            fn sub(self, secs: i64) -> Self {
                Self(self.0.saturating_sub(secs))
            }
        }

        /// Duration between two times of the same clock (seconds).
        impl Sub for $name {
            type Output = i64;
            fn sub(self, other: Self) -> i64 {
                self.0.saturating_sub(other.0)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

instant! {
    /// Reference time (seconds since the epoch): the clock of every decision.
    RefTime
}

instant! {
    /// Real (wall-clock) time (seconds since the epoch): logind, D-Bus, history.
    RealTime
}

impl RealTime {
    /// Real time now.
    #[must_use]
    pub(crate) fn now() -> Self {
        Self(crate::system::real_now())
    }

    /// Value published on D-Bus (unsigned; none or before the epoch: 0).
    #[must_use]
    pub(crate) fn to_dbus(self) -> u64 {
        crate::system::non_negative(self.0)
    }

    /// Time of logind (microseconds since the epoch), rounded down to the second.
    #[must_use]
    pub(crate) fn from_usec(usec: u64) -> Self {
        Self(crate::system::usec_to_secs(usec))
    }

    /// Time for logind (microseconds since the epoch); none or before the epoch: 0.
    #[must_use]
    pub(crate) fn to_usec(self) -> u64 {
        crate::system::secs_to_usec(self.0)
    }

    /// Time received over D-Bus; `None` beyond `i64::MAX`.
    #[must_use]
    pub(crate) fn from_dbus(secs: u64) -> Option<Self> {
        i64::try_from(secs).ok().map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_and_none() {
        let t = RefTime::from_secs(1000);
        assert_eq!((t + 60).secs(), 1060);
        assert_eq!((t - 60).secs(), 940);
        assert_eq!(t - RefTime::from_secs(400), 600);
        assert!(RefTime::NONE.is_none() && t.is_some());
        assert_eq!(RefTime::default(), RefTime::NONE);
        assert!(RefTime::from_secs(1) < t);
    }

    #[test]
    fn arithmetic_saturates() {
        let (max, min) = (RefTime::from_secs(i64::MAX), RefTime::from_secs(i64::MIN));
        assert_eq!(max + 1, max);
        assert_eq!(min - 1, min);
        assert_eq!(max - min, i64::MAX);
        assert_eq!(min - max, i64::MIN);
    }

    #[test]
    fn same_text_as_a_number() {
        // Files and journal fields unchanged: a time is written as its number of seconds
        assert_eq!(serde_json::to_string(&RefTime::from_secs(42)).unwrap(), "42");
        assert_eq!(serde_json::from_str::<RealTime>("7").unwrap(), RealTime::from_secs(7));
        assert_eq!(RealTime::from_secs(5).to_string(), "5");
    }

    #[test]
    fn dbus_values() {
        assert_eq!(RealTime::from_secs(-5).to_dbus(), 0);
        assert_eq!(RealTime::from_dbus(u64::MAX), None);
        assert_eq!(RealTime::from_dbus(9), Some(RealTime::from_secs(9)));
    }
}
