// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! D-Bus interface `fr.giubai.Bascule1` (§3.3).
//!
//! The published object holds no logic: properties read the view published by the loop,
//! methods forward the request to it and wait for its answer. Times are exposed and
//! received as real time (seconds since the epoch).

use std::borrow::Cow;
use std::collections::HashMap;
use tokio::sync::{mpsc, oneshot, watch};
use zbus::interface;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::{OwnedVariant, Variant};

use crate::checks::CheckState;
use crate::policy::Phase;
use crate::release::{self, Note, Synthesis};
use crate::state::HistoryView;

/// Well-known name of the daemon on the system bus.
pub const BUS_NAME: &str = "fr.giubai.Bascule1";
/// Path of the published object.
pub const OBJECT_PATH: &str = "/fr/giubai/Bascule1";
/// Name of the published interface.
pub const INTERFACE: &str = "fr.giubai.Bascule1";

/// Named errors of the interface (`fr.giubai.Bascule1.Error.<name>`), English message.
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "fr.giubai.Bascule1.Error")]
pub enum BasculeError {
    /// D-Bus failure (daemon stopped, caller unknown).
    #[zbus(error)]
    ZBus(zbus::Error),
    /// Rate limit or `reboot-soon` more than once per hour.
    TooManyRequests(String),
    /// Scheduling disabled on this computer.
    Disabled(String),
    /// polkit refusal.
    NotAuthorized(String),
    /// Nothing pending, or no deadline to extend.
    NothingPending(String),
    /// Another user session is open.
    OtherSessions(String),
    /// Time outside the allowed range.
    OutOfWindow(String),
    /// An extension was already granted for this deadline.
    AlreadyExtended(String),
    /// Reason not given as a ticket number.
    InvalidReason(String),
}

impl BasculeError {
    /// Short name (event schedule-refused), taken from the D-Bus error name.
    #[must_use]
    pub(crate) fn kind(&self) -> String {
        let name = zbus::DBusError::name(self).to_string();
        name.rsplit('.').next().unwrap_or_default().to_owned()
    }
}

/// Declares the published properties from a single list: field of the view, type, value when
/// nothing is pending, D-Bus name. Generates the view, its comparison, the values sent in
/// `PropertiesChanged` and the D-Bus accessors; `Release` and `UiSettings` (dictionaries) are
/// written by hand below the list.
macro_rules! properties {
    ($($field:ident: $ty:ty = $default:expr => $name:literal),* $(,)?) => {
        /// Published properties (real times).
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct View {
            $(#[doc = concat!("Property `", $name, "`.")]
            pub(crate) $field: $ty,)*
            /// `None`: empty dictionary (nothing pending).
            pub(crate) release: Option<Synthesis>,
            /// Reminder interval of the application (`UiSettings`).
            pub(crate) reminder_interval: u64,
            /// Product name shown before versions (`UiSettings`).
            pub(crate) product_name: String,
            /// Status icon shown when nothing is pending too (`UiSettings`).
            pub(crate) always_show_icon: bool,
            /// Active hours a user may change: default start and end, longest length, latest
            /// end (`UiSettings`); `None`: set by the administrator.
            pub(crate) user_hours: Option<(u8, u8, u8, u8)>,
        }

        impl Default for View {
            /// Nothing pending.
            fn default() -> Self {
                View {
                    $($field: $default,)*
                    release: None,
                    reminder_interval: 0,
                    product_name: String::new(),
                    always_show_icon: false,
                    user_hours: None,
                }
            }
        }

        impl View {
            /// Names of the properties that differ.
            pub fn changed(&self, other: &View) -> Vec<&'static str> {
                let mut out = Vec::new();
                $(if self.$field != other.$field {
                    out.push($name);
                })*
                if self.release != other.release {
                    out.push("Release");
                }
                if (self.reminder_interval, &self.product_name, self.always_show_icon, self.user_hours)
                    != (other.reminder_interval, &other.product_name, other.always_show_icon, other.user_hours)
                {
                    out.push("UiSettings");
                }
                out
            }

            /// Value of a property, as sent in `PropertiesChanged`.
            fn value(&self, name: &str) -> Option<Variant<'static>> {
                match name {
                    $($name => Some(Variant::from(self.$field.clone())),)*
                    "Release" => Some(Variant::from(self.release_dict())),
                    "UiSettings" => Some(Variant::from(self.ui_dict())),
                    _ => None,
                }
            }
        }

        #[interface(name = "fr.giubai.Bascule1")]
        impl Iface {
            // --- state
            $(
                #[zbus(property, name = $name)]
                fn $field(&self) -> $ty {
                    self.get().$field
                }
            )*
            #[zbus(property, name = "Release")]
            fn release(&self) -> HashMap<String, OwnedVariant> {
                self.get().release_dict()
            }
            #[zbus(property, name = "UiSettings")]
            fn ui_settings(&self) -> HashMap<String, OwnedVariant> {
                self.get().ui_dict()
            }

            // --- actions
            async fn schedule(&self, #[zbus(header)] hdr: Header<'_>, when: u64) -> Result<(), BasculeError> {
                self.ask(&hdr, Action::Schedule(when)).await
            }

            async fn cancel_schedule(&self, #[zbus(header)] hdr: Header<'_>) -> Result<(), BasculeError> {
                self.ask(&hdr, Action::CancelSchedule).await
            }

            fn get_history(&self) -> Vec<HashMap<String, OwnedVariant>> {
                history_dicts(&self.history.borrow())
            }

            async fn extend(&self, #[zbus(header)] hdr: Header<'_>, until: u64, reason: String) -> Result<(), BasculeError> {
                self.ask(&hdr, Action::Extend(until, reason)).await
            }

            async fn reboot_soon(&self, #[zbus(header)] hdr: Header<'_>, reason: String) -> Result<(), BasculeError> {
                self.ask(&hdr, Action::RebootSoon(reason)).await
            }

            async fn set_active_hours(&self, #[zbus(header)] hdr: Header<'_>, start: u8, end: u8) -> Result<(), BasculeError> {
                self.ask(&hdr, Action::SetActiveHours(start, end)).await
            }
        }
    };
}

/// Publishes enums as D-Bus text (signature `s`, value given by `as_str`): the daemon handles
/// typed values, the interface stays the one of the introspection file.
macro_rules! text_properties {
    ($($t:ty),*) => {
        $(impl zbus::zvariant::Type for $t {
            const SIGNATURE: &'static zbus::Signature = &zbus::Signature::Str;
        }

        impl serde::Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl From<$t> for Variant<'static> {
            fn from(v: $t) -> Self {
                Variant::from(v.as_str())
            }
        })*
    };
}

text_properties!(Phase, CheckState);

// The order is the one of the introspection file (data/fr.giubai.Bascule1.xml).
properties! {
    pending: bool = false => "Pending",
    phase: Phase = Phase::None => "Phase",
    grace_granted: bool = false => "GraceGranted",
    pending_since: u64 = 0 => "PendingSince",
    reboot_at: u64 = 0 => "RebootAt",
    deadline: u64 = 0 => "Deadline",
    scheduled: u64 = 0 => "Scheduled",
    active_hours: (u8, u8) = (0, 0) => "ActiveHours",
    schedule_window: (u64, u64) = (0, 0) => "ScheduleWindow",
    enforced: bool = true => "Enforced",
    boot_check: CheckState = CheckState::Unknown => "BootCheck",
    extended_until: u64 = 0 => "ExtendedUntil",
}

impl View {
    /// `Release` property: empty dictionary when nothing is pending.
    fn release_dict(&self) -> HashMap<String, OwnedVariant> {
        match &self.release {
            None => HashMap::new(),
            Some(r) => dict(vec![
                ("version", Variant::from(r.version.as_str())),
                ("announce", Variant::from(r.announce)),
                ("notes", Variant::from(release::titles(&r.notes))),
                ("items", Variant::from(items(&r.notes))),
                ("detailsUrl", Variant::from(r.details_url.as_str())),
                ("security", Variant::from(r.security)),
            ]),
        }
    }

    /// `UiSettings` property: settings forwarded to the application.
    fn ui_dict(&self) -> HashMap<String, OwnedVariant> {
        let mut pairs = vec![
            ("reminder-interval", Variant::from(self.reminder_interval)),
            ("product-name", Variant::from(self.product_name.as_str())),
            ("always-show-icon", Variant::from(self.always_show_icon)),
            ("active-hours-user", Variant::from(self.user_hours.is_some())),
        ];
        if let Some((start, end, length, latest)) = self.user_hours {
            pairs.extend([
                ("active-hours-default", Variant::from((start, end))),
                ("active-hours-max-length", Variant::from(length)),
                ("active-hours-latest-end", Variant::from(latest)),
            ]);
        }
        dict(pairs)
    }
}

/// Request forwarded to the loop; the answer comes back through `reply`.
#[derive(Debug)]
pub enum Action {
    /// Schedule the restart at this real time.
    Schedule(u64),
    /// Cancel the user schedule.
    CancelSchedule,
    /// Extend the deadline to this real time, with a ticket number.
    Extend(u64, String),
    /// Restart within the notice delay, with a ticket number.
    RebootSoon(String),
    /// Active hours chosen by the user (start, end).
    SetActiveHours(u8, u8),
}

/// D-Bus call passed to the loop.
#[derive(Debug)]
pub struct Request {
    /// Unique bus name of the caller.
    pub sender: String,
    /// What is asked.
    pub action: Action,
    /// Where the loop sends its answer.
    pub reply: oneshot::Sender<Result<(), BasculeError>>,
}

/// Published object: reads the view and the history, passes actions to the loop.
pub struct Iface {
    /// Last view published by the loop (`watch` channel: no lock to poison).
    pub view: watch::Receiver<View>,
    /// History published by the loop: `GetHistory` reads it without going through the loop (no
    /// queued request, no UID lookup: nothing to saturate).
    pub history: watch::Receiver<Vec<HistoryView>>,
    /// Requests to the loop.
    pub tx: mpsc::Sender<Request>,
}

/// `a{sv}` dictionary from pairs (text, boolean, integer, list of texts).
///
/// # Panics
///
/// Never with the values the daemon builds (no file descriptor).
#[must_use]
pub(crate) fn dict(pairs: Vec<(&str, Variant<'_>)>) -> HashMap<String, OwnedVariant> {
    pairs
        .into_iter()
        .map(|(k, v)| (k.to_owned(), OwnedVariant::try_from(v).expect("value without file descriptor")))
        .collect()
}

impl Iface {
    fn get(&self) -> View {
        self.view.borrow().clone()
    }

    async fn ask(&self, hdr: &Header<'_>, action: Action) -> Result<(), BasculeError> {
        let sender = hdr.sender().map(ToString::to_string).unwrap_or_default();
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Request { sender, action, reply })
            .await
            .map_err(|_| BasculeError::ZBus(zbus::Error::Failure("daemon stopped".into())))?;
        rx.await.map_err(|_| BasculeError::ZBus(zbus::Error::Failure("daemon stopped".into())))?
    }
}

/// Notes as `a{sv}` dictionaries: title, description, category, url (empty when absent).
#[must_use]
pub(crate) fn items(notes: &[Note]) -> Vec<HashMap<String, OwnedVariant>> {
    notes
        .iter()
        .map(|n| {
            dict(vec![
                ("title", Variant::from(n.title.as_str())),
                ("description", Variant::from(n.description.as_str())),
                ("category", Variant::from(n.category.as_str())),
                ("url", Variant::from(n.url.as_str())),
            ])
        })
        .collect()
}

/// History as `a{sv}` dictionaries (time, id, version, notes and items, reason).
#[must_use]
pub(crate) fn history_dicts(entries: &[HistoryView]) -> Vec<HashMap<String, OwnedVariant>> {
    entries
        .iter()
        .map(|HistoryView { entry: e, notes }| {
            dict(vec![
                ("time", Variant::from(e.time.to_dbus())),
                ("id", Variant::from(e.id.as_str())),
                ("version", Variant::from(e.version.as_str())),
                ("notes", Variant::from(release::titles(notes))),
                ("items", Variant::from(items(notes))),
                ("reason", Variant::from(e.reason.as_str())),
            ])
        })
        .collect()
}

/// Emits a single `PropertiesChanged` signal with the values of the named properties.
///
/// # Errors
///
/// D-Bus error while sending the signal.
pub async fn emit_changed(view: &View, emitter: &SignalEmitter<'_>, names: &[&str]) -> zbus::Result<()> {
    let changed: HashMap<&str, Variant<'_>> = names.iter().filter_map(|&n| Some((n, view.value(n)?))).collect();
    let iface = zbus::names::InterfaceName::from_static_str_unchecked(INTERFACE);
    zbus::fdo::Properties::properties_changed(emitter, iface, changed, Cow::Borrowed(&[])).await
}

/// Snapshot of the published interface: `data/fr.giubai.Bascule1.xml`, contract with the
/// application (Python) and the specification. A difference fails the test;
/// `BASCULE_UPDATE_INTROSPECTION=1 cargo test` rewrites the file after an intended change.
#[cfg(test)]
const INTROSPECTION_HEADER: &str = "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\"\n \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<!-- D-Bus contract of Bascule, checked by the daemon \"introspection\" test. Do not edit by hand. -->\n<node name=\"/fr/giubai/Bascule1\">\n";

/// Introspection of the published interface, as in the contract file.
#[cfg(test)]
#[must_use]
fn introspection_xml(iface: &Iface) -> String {
    use zbus::object_server::Interface;
    let mut out = String::from(INTROSPECTION_HEADER);
    iface.introspect_to_writer(&mut out, 1);
    out.push_str("</node>\n");
    out
}

#[cfg(test)]
mod introspection {
    use super::*;

    #[test]
    fn every_changed_property_has_a_value() {
        let before = View::default();
        let after = View {
            pending: true,
            phase: Phase::Normal,
            grace_granted: true,
            pending_since: 1,
            reboot_at: 2,
            deadline: 3,
            scheduled: 4,
            active_hours: (8, 18),
            schedule_window: (5, 6),
            release: Some(Synthesis::default()),
            enforced: false,
            boot_check: CheckState::Ok,
            extended_until: 7,
            reminder_interval: 8,
            product_name: "MonOS".into(),
            always_show_icon: true,
            user_hours: Some((8, 18, 18, 22)),
        };
        let changed = after.changed(&before);
        assert_eq!(changed.len(), 14, "{changed:?}");
        for name in changed {
            assert!(after.value(name).is_some(), "{name}");
        }
        assert_eq!(after.value("Unknown"), None);
    }

    #[test]
    fn snapshot() {
        let view = View::default();
        let (tx, _rx) = mpsc::channel(1);
        let (_view_tx, view) = watch::channel(view);
        let (_history_tx, history) = watch::channel(Vec::new());
        let xml = introspection_xml(&Iface { view, history, tx });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/fr.giubai.Bascule1.xml");
        if std::env::var_os("BASCULE_UPDATE_INTROSPECTION").is_some() {
            std::fs::write(path, &xml).unwrap();
        }
        let saved = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            saved == xml,
            "D-Bus interface differs from {path}: run again with BASCULE_UPDATE_INTROSPECTION=1 if the change is intended"
        );
    }
}
