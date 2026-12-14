//! D-Bus interface `fr.giubai.Reprise1` (§3.3).
//!
//! The published object holds no logic: properties read the view published by the loop,
//! methods forward the request to it and wait for its answer. Times are exposed and
//! received as real time (seconds since the epoch).

use std::collections::HashMap;
use tokio::sync::{mpsc, oneshot, watch};
use zbus::interface;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::{OwnedVariant, Variant};

use crate::release::{self, Note, Synthesis};
use crate::state::HistoryEntry;

pub const BUS_NAME: &str = "fr.giubai.Reprise1";
pub const OBJECT_PATH: &str = "/fr/giubai/Reprise1";

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "fr.giubai.Reprise1.Error")]
pub enum ReprError {
    #[zbus(error)]
    ZBus(zbus::Error),
    TooManyRequests(String),
    Disabled(String),
    NotAuthorized(String),
    NothingPending(String),
    OtherSessions(String),
    OutOfWindow(String),
    AlreadyExtended(String),
    InvalidReason(String),
}

impl ReprError {
    /// Short name (event schedule-refused), taken from the D-Bus error name.
    pub fn kind(&self) -> String {
        let name = zbus::DBusError::name(self).to_string();
        name.rsplit('.').next().unwrap_or_default().to_owned()
    }
}

/// Published properties (real times).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub pending: bool,
    pub phase: String,
    pub grace_granted: bool,
    pub pending_since: u64,
    pub reboot_at: u64,
    pub deadline: u64,
    pub scheduled: u64,
    pub active_hours: (u8, u8),
    pub schedule_window: (u64, u64),
    /// `None`: empty dictionary (nothing pending).
    pub release: Option<Synthesis>,
    pub enforced: bool,
    pub boot_check: String,
    pub extended_until: u64,
    pub reminder_interval: u64,
    pub product_name: String,
}

impl Default for View {
    /// Nothing pending.
    fn default() -> Self {
        View {
            pending: false,
            phase: "none".into(),
            grace_granted: false,
            pending_since: 0,
            reboot_at: 0,
            deadline: 0,
            scheduled: 0,
            active_hours: (0, 0),
            schedule_window: (0, 0),
            release: None,
            enforced: true,
            boot_check: "unknown".into(),
            extended_until: 0,
            reminder_interval: 0,
            product_name: String::new(),
        }
    }
}

impl View {
    /// Names of the properties that differ.
    pub fn changed(&self, other: &View) -> Vec<&'static str> {
        let mut out = Vec::new();
        macro_rules! cmp {
            ($($field:ident => $name:literal),*) => { $(if self.$field != other.$field { out.push($name); })* };
        }
        cmp!(pending => "Pending", phase => "Phase", grace_granted => "GraceGranted", pending_since => "PendingSince",
             reboot_at => "RebootAt", deadline => "Deadline", scheduled => "Scheduled", active_hours => "ActiveHours",
             schedule_window => "ScheduleWindow", release => "Release", enforced => "Enforced",
             boot_check => "BootCheck", extended_until => "ExtendedUntil");
        if (self.reminder_interval, &self.product_name) != (other.reminder_interval, &other.product_name) {
            out.push("UiSettings");
        }
        out
    }
}

/// Request forwarded to the loop; the answer comes back through `reply`.
#[derive(Debug)]
pub enum Action {
    Schedule(u64),
    CancelSchedule,
    Extend(u64, String),
    RebootSoon(String),
}

#[derive(Debug)]
pub struct Request {
    pub sender: String,
    pub action: Action,
    pub reply: oneshot::Sender<Result<(), ReprError>>,
}

pub struct Iface {
    /// Last view published by the loop (`watch` channel: no lock to poison).
    pub view: watch::Receiver<View>,
    /// History published by the loop: `GetHistory` reads it without going through the loop (no
    /// queued request, no UID lookup: nothing to saturate).
    pub history: watch::Receiver<Vec<HistoryEntry>>,
    pub tx: mpsc::Sender<Request>,
}

fn owned(v: Variant<'_>) -> OwnedVariant {
    v.try_to_owned().expect("value without file descriptor")
}

/// `a{sv}` dictionary from pairs (text, boolean, integer, list of texts).
pub fn dict(pairs: Vec<(&str, Variant<'_>)>) -> HashMap<String, OwnedVariant> {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), owned(v))).collect()
}

impl Iface {
    fn get(&self) -> View {
        self.view.borrow().clone()
    }

    async fn ask(&self, hdr: &Header<'_>, action: Action) -> Result<(), ReprError> {
        let sender = hdr.sender().map(|s| s.to_string()).unwrap_or_default();
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Request { sender, action, reply })
            .await
            .map_err(|_| ReprError::ZBus(zbus::Error::Failure("daemon stopped".into())))?;
        rx.await.map_err(|_| ReprError::ZBus(zbus::Error::Failure("daemon stopped".into())))?
    }
}

#[interface(name = "fr.giubai.Reprise1")]
impl Iface {
    // --- state
    #[zbus(property, name = "Pending")]
    fn pending(&self) -> bool {
        self.get().pending
    }
    #[zbus(property, name = "Phase")]
    fn phase(&self) -> String {
        self.get().phase
    }
    #[zbus(property, name = "GraceGranted")]
    fn grace_granted(&self) -> bool {
        self.get().grace_granted
    }
    #[zbus(property, name = "PendingSince")]
    fn pending_since(&self) -> u64 {
        self.get().pending_since
    }
    #[zbus(property, name = "RebootAt")]
    fn reboot_at(&self) -> u64 {
        self.get().reboot_at
    }
    #[zbus(property, name = "Deadline")]
    fn deadline(&self) -> u64 {
        self.get().deadline
    }
    #[zbus(property, name = "Scheduled")]
    fn scheduled(&self) -> u64 {
        self.get().scheduled
    }
    #[zbus(property, name = "ActiveHours")]
    fn active_hours(&self) -> (u8, u8) {
        self.get().active_hours
    }
    #[zbus(property, name = "ScheduleWindow")]
    fn schedule_window(&self) -> (u64, u64) {
        self.get().schedule_window
    }
    #[zbus(property, name = "Release")]
    fn release(&self) -> HashMap<String, OwnedVariant> {
        match self.get().release {
            None => HashMap::new(),
            Some(r) => dict(vec![
                ("version", Variant::from(r.version)),
                ("announce", Variant::from(r.announce)),
                ("notes", Variant::from(release::titles(&r.notes))),
                ("items", Variant::from(items(&r.notes))),
                ("detailsUrl", Variant::from(r.details_url)),
                ("security", Variant::from(r.security)),
            ]),
        }
    }
    #[zbus(property, name = "Enforced")]
    fn enforced(&self) -> bool {
        self.get().enforced
    }
    #[zbus(property, name = "BootCheck")]
    fn boot_check(&self) -> String {
        self.get().boot_check
    }
    #[zbus(property, name = "ExtendedUntil")]
    fn extended_until(&self) -> u64 {
        self.get().extended_until
    }
    #[zbus(property, name = "UiSettings")]
    fn ui_settings(&self) -> HashMap<String, OwnedVariant> {
        let v = self.get();
        dict(vec![
            ("reminder-interval", Variant::from(v.reminder_interval)),
            ("product-name", Variant::from(v.product_name)),
        ])
    }

    // --- actions
    async fn schedule(&self, #[zbus(header)] hdr: Header<'_>, when: u64) -> Result<(), ReprError> {
        self.ask(&hdr, Action::Schedule(when)).await.map(|_| ())
    }

    async fn cancel_schedule(&self, #[zbus(header)] hdr: Header<'_>) -> Result<(), ReprError> {
        self.ask(&hdr, Action::CancelSchedule).await.map(|_| ())
    }

    fn get_history(&self) -> Vec<HashMap<String, OwnedVariant>> {
        history_dicts(&self.history.borrow())
    }

    async fn extend(&self, #[zbus(header)] hdr: Header<'_>, until: u64, reason: String) -> Result<(), ReprError> {
        self.ask(&hdr, Action::Extend(until, reason)).await.map(|_| ())
    }

    async fn reboot_soon(&self, #[zbus(header)] hdr: Header<'_>, reason: String) -> Result<(), ReprError> {
        self.ask(&hdr, Action::RebootSoon(reason)).await.map(|_| ())
    }
}

/// Notes as `a{sv}` dictionaries: title, description, category, url (empty when absent).
pub fn items(notes: &[Note]) -> Vec<HashMap<String, OwnedVariant>> {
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
pub fn history_dicts(entries: &[HistoryEntry]) -> Vec<HashMap<String, OwnedVariant>> {
    entries
        .iter()
        .map(|e| {
            dict(vec![
                ("time", Variant::from(e.time.max(0) as u64)),
                ("id", Variant::from(e.id.as_str())),
                ("version", Variant::from(e.version.as_str())),
                ("notes", Variant::from(release::titles(&e.notes))),
                ("items", Variant::from(items(&e.notes))),
                ("reason", Variant::from(e.reason.as_str())),
            ])
        })
        .collect()
}

/// Emits `PropertiesChanged` for the named properties.
pub async fn emit_changed(iface: &Iface, emitter: &SignalEmitter<'_>, names: &[&str]) -> zbus::Result<()> {
    for name in names {
        match *name {
            "Pending" => iface.pending_changed(emitter).await?,
            "Phase" => iface.phase_changed(emitter).await?,
            "GraceGranted" => iface.grace_granted_changed(emitter).await?,
            "PendingSince" => iface.pending_since_changed(emitter).await?,
            "RebootAt" => iface.reboot_at_changed(emitter).await?,
            "Deadline" => iface.deadline_changed(emitter).await?,
            "Scheduled" => iface.scheduled_changed(emitter).await?,
            "ActiveHours" => iface.active_hours_changed(emitter).await?,
            "ScheduleWindow" => iface.schedule_window_changed(emitter).await?,
            "Release" => iface.release_changed(emitter).await?,
            "Enforced" => iface.enforced_changed(emitter).await?,
            "BootCheck" => iface.boot_check_changed(emitter).await?,
            "ExtendedUntil" => iface.extended_until_changed(emitter).await?,
            "UiSettings" => iface.ui_settings_changed(emitter).await?,
            _ => {}
        }
    }
    Ok(())
}

/// Snapshot of the published interface: `data/fr.giubai.Reprise1.xml`, contract with the
/// application (Python) and the specification. A difference fails the test;
/// `REPRISE_UPDATE_INTROSPECTION=1 cargo test` rewrites the file after an intended change.
pub const INTROSPECTION_HEADER: &str = "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\"\n \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<!-- D-Bus contract of Reprise, checked by the daemon \"introspection\" test. Do not edit by hand. -->\n<node name=\"/fr/giubai/Reprise1\">\n";

pub fn introspection_xml(iface: &Iface) -> String {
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
    fn snapshot() {
        let view = View::default();
        let (tx, _rx) = mpsc::channel(1);
        let (_view_tx, view) = watch::channel(view);
        let (_history_tx, history) = watch::channel(Vec::new());
        let xml = introspection_xml(&Iface { view, history, tx });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/fr.giubai.Reprise1.xml");
        if std::env::var_os("REPRISE_UPDATE_INTROSPECTION").is_some() {
            std::fs::write(path, &xml).unwrap();
        }
        let saved = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            saved == xml,
            "D-Bus interface differs from {path}: run again with REPRISE_UPDATE_INTROSPECTION=1 if the change is intended"
        );
    }
}
