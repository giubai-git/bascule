// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! System access: logind, polkit, systemd, hostnamed, timedated, clocks, `bootctl`.
//!
//! Every outgoing D-Bus call has a 5 s timeout; `bootctl` runs without a shell, with a
//! minimal environment, a 30 s timeout and a bounded output.

#![allow(async_fn_in_trait)]

use std::collections::HashMap;
use std::future::Future;
use std::os::fd::OwnedFd;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use zbus::{Connection, proxy};
use zbus::{OwnedObjectPath, Variant};

use crate::time::RealTime;

/// Timeout of every outgoing D-Bus call.
pub(crate) const CALL_TIMEOUT: Duration = Duration::from_secs(5);
/// Reading of all sessions (three calls per session): bounded as a whole, so that a slow logind
/// cannot hold the loop beyond the logind delay for sleep and shutdown signals.
pub(crate) const SESSIONS_TIMEOUT: Duration = Duration::from_secs(4);
/// Timeout of `bootctl`.
pub(crate) const SUBPROCESS_TIMEOUT: Duration = Duration::from_secs(30);
/// Largest output read from `bootctl`.
pub(crate) const MAX_OUTPUT: u64 = 1024 * 1024;
/// Static timer that wakes desktops up for the night restart.
pub(crate) const WAKE_TIMER: &str = "bascule-wake.timer";

/// logind inhibitor: (what, who, why, mode, UID, PID).
pub(crate) type Inhibitor = (String, String, String, String, u32, u32);
/// logind session: (identifier, UID, user, seat, path).
pub(crate) type SessionEntry = (String, u32, String, String, OwnedObjectPath);

// ---------------------------------------------------------------- errors

/// Failure of a call to a system service (logind, polkit, systemd, D-Bus).
#[derive(Debug)]
pub enum SysError {
    /// The service answered with an error, or the bus failed.
    Bus(zbus::Error),
    /// No answer within this delay.
    Timeout(Duration),
}

impl std::fmt::Display for SysError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SysError::Bus(e) => e.fmt(f),
            SysError::Timeout(d) => write!(f, "timeout of {} s exceeded", d.as_secs()),
        }
    }
}

impl std::error::Error for SysError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SysError::Bus(e) => Some(e),
            SysError::Timeout(_) => None,
        }
    }
}

impl From<zbus::Error> for SysError {
    fn from(e: zbus::Error) -> Self {
        SysError::Bus(e)
    }
}

/// Failure of a subprocess (`bootctl`).
#[derive(Debug)]
pub enum CommandError {
    /// The program could not be started.
    Start(std::io::Error),
    /// Its output could not be read, or its end could not be waited for.
    Read(std::io::Error),
    /// No answer within this delay (the process is killed).
    Timeout(Duration),
    /// Output beyond 1 MiB (`MAX_OUTPUT`).
    OutputTooLong,
    /// Exit code other than 0 (`None`: ended by a signal).
    Exit(Option<i32>),
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CommandError::Start(e) | CommandError::Read(e) => e.fmt(f),
            CommandError::Timeout(d) => write!(f, "timeout of {} s exceeded", d.as_secs()),
            CommandError::OutputTooLong => f.write_str("output too long"),
            CommandError::Exit(code) => write!(f, "exit code {}", code.unwrap_or(-1)),
        }
    }
}

impl std::error::Error for CommandError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CommandError::Start(e) | CommandError::Read(e) => Some(e),
            _ => None,
        }
    }
}

/// `/etc/localtime` missing, unreadable or not in `TZif` format.
#[derive(Debug)]
pub enum TzError {
    /// File missing or unreadable.
    Read(std::io::Error),
    /// Content refused by the `TZif` reader.
    Invalid(jiff::Error),
}

impl std::fmt::Display for TzError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TzError::Read(e) => e.fmt(f),
            TzError::Invalid(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for TzError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TzError::Read(e) => Some(e),
            TzError::Invalid(e) => Some(e),
        }
    }
}

// ---------------------------------------------------------------- clocks

/// Real time (seconds since the epoch).
#[must_use]
pub(crate) fn real_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// logind time (microseconds since the epoch) -> seconds.
#[must_use]
pub(crate) fn usec_to_secs(usec: u64) -> i64 {
    i64::try_from(usec / 1_000_000).unwrap_or(i64::MAX)
}

/// Seconds -> logind time (microseconds); a negative time gives 0.
#[must_use]
pub(crate) fn secs_to_usec(secs: i64) -> u64 {
    non_negative(secs).saturating_mul(1_000_000)
}

/// Time or duration published over D-Bus (unsigned); a negative value gives 0.
#[must_use]
pub fn non_negative(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

/// Real time with its fraction of a second.
#[must_use]
pub(crate) fn real_now_precise() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Seconds since boot, sleep included (`CLOCK_BOOTTIME`).
#[must_use]
pub fn boottime() -> f64 {
    let ts = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    seconds_f64(ts.tv_sec) + seconds_f64(ts.tv_nsec) / 1e9
}

/// Whole seconds (or nanoseconds of a second) as floating point: exact below 2^53, that is for
/// any date of the next 285 million years.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub(crate) fn seconds_f64(s: i64) -> f64 {
    s as f64
}

/// Environment variable reserved for tests (session bus, paths, journal on standard
/// output): ignored when the daemon runs under systemd (`INVOCATION_ID`), so that a badly
/// written unit cannot, for example, divert the journal.
#[must_use]
pub fn test_env(name: &str) -> Option<String> {
    test_value(std::env::var_os("INVOCATION_ID").is_some(), std::env::var(name).ok())
}

fn test_value(under_systemd: bool, value: Option<String>) -> Option<String> {
    if under_systemd { None } else { value }
}

/// Connection bus: system, or session for tests (`BASCULE_BUS=session`).
#[must_use]
pub(crate) fn session_bus_for_tests() -> bool {
    test_env("BASCULE_BUS").is_some_and(|v| v == "session")
}

/// Connection to the system bus, or to the session bus for tests.
///
/// # Errors
///
/// Bus unreachable, or connection refused.
pub async fn connect() -> zbus::Result<Connection> {
    if session_bus_for_tests() { Connection::session().await } else { Connection::system().await }
}

/// Identifier of the current boot.
#[must_use]
pub(crate) fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").map(|s| s.trim().to_owned()).unwrap_or_default()
}

/// Real time when the computer started.
#[must_use]
pub(crate) fn system_boot_time() -> RealTime {
    RealTime::now() - crate::policy::whole_seconds(boottime())
}

/// Reading of `/etc/localtime` (`TZif` format), without fallback.
///
/// # Errors
///
/// File missing, unreadable or not in `TZif` format.
pub fn read_local_tz() -> Result<jiff::tz::TimeZone, TzError> {
    let data = std::fs::read("/etc/localtime").map_err(TzError::Read)?;
    jiff::tz::TimeZone::tzif("localtime", &data).map_err(TzError::Invalid)
}

/// Local time zone read from `/etc/localtime`; fallback to UTC reported once per daemon start
/// (`tz-fallback`), otherwise active hours would drift without a trace.
pub(crate) fn local_tz() -> jiff::tz::TimeZone {
    use std::sync::atomic::{AtomicBool, Ordering};
    static REPORTED: AtomicBool = AtomicBool::new(false);
    match read_local_tz() {
        Ok(tz) => tz,
        Err(reason) => {
            if !REPORTED.swap(true, Ordering::Relaxed) {
                journal!(crate::journal::Event::TzFallback, reason = reason);
            }
            jiff::tz::TimeZone::UTC
        }
    }
}

// ---------------------------------------------------------------- subprocesses

/// Runs `argv` (absolute path, no shell) and gives its output.
///
/// # Errors
///
/// Empty `argv`, start failure, read failure, timeout, output too long or exit code other than 0.
pub async fn run_command(argv: &[String]) -> Result<String, CommandError> {
    let Some((program, arguments)) = argv.split_first() else {
        return Err(CommandError::Start(std::io::ErrorKind::InvalidInput.into()));
    };
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(arguments)
        .env_clear()
        .envs([
            ("PATH", "/run/current-system/sw/bin"),
            ("LC_ALL", "C.UTF-8"),
            ("SYSTEMD_PAGER", ""),
            ("SYSTEMD_COLORS", "0"),
        ])
        .current_dir("/")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(CommandError::Start)?;
    let mut stdout = child.stdout.take().ok_or_else(|| CommandError::Read(std::io::ErrorKind::BrokenPipe.into()))?;
    let work = async {
        let mut out = Vec::new();
        (&mut stdout).take(MAX_OUTPUT + 1).read_to_end(&mut out).await.map_err(CommandError::Read)?;
        let status = child.wait().await.map_err(CommandError::Read)?;
        Ok((status, out))
    };
    let (status, out) = tokio::time::timeout(SUBPROCESS_TIMEOUT, work)
        .await
        .map_err(|_| CommandError::Timeout(SUBPROCESS_TIMEOUT))??;
    if out.len() as u64 > MAX_OUTPUT {
        return Err(CommandError::OutputTooLong);
    }
    if !status.success() {
        return Err(CommandError::Exit(status.code()));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

// ---------------------------------------------------------------- system services

/// User session as seen by logind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    /// Owner of the session.
    pub(crate) uid: u32,
    /// logind class (`user`, `greeter`…).
    pub(crate) class: String,
    /// Idle hint of the session.
    pub(crate) idle: bool,
    /// Seconds (`CLOCK_REALTIME`); 0 if unknown.
    pub(crate) idle_since: RealTime,
    /// Name of the owner.
    pub(crate) user: String,
}

/// Interactive session (local, SSH, remote desktop): every "user" class of logind, among them
/// root logins ("user-early", systemd 256), sessions without a user service manager
/// ("user-light", "user-early-light", systemd 258) and sessions not set up yet
/// ("user-incomplete", systemd-homed). Not interactive: "greeter", "lock-screen",
/// "background", "background-light", "manager", "manager-early".
#[must_use]
pub(crate) fn interactive(class: &str) -> bool {
    class == "user" || class.starts_with("user-")
}

/// What the daemon needs from the system; replaced by a fake in the tests.
pub trait SysApi {
    /// UID of the owner of a bus name.
    async fn caller_uid(&self, sender: &str) -> Result<u32, SysError>;
    /// polkit, system-bus-name subject, no interaction; refusal on timeout or error.
    async fn authorized(&self, sender: &str, action: &str) -> bool;
    /// Shutdown scheduled in logind: (kind, microseconds); kind empty if none.
    async fn scheduled_shutdown(&self) -> Result<(String, u64), SysError>;
    /// Restart scheduled in logind at this real time.
    async fn schedule_reboot(&self, at: RealTime) -> Result<(), SysError>;
    /// Cancel the shutdown scheduled in logind; true if there was one.
    async fn cancel_scheduled(&self) -> Result<bool, SysError>;
    /// Immediate restart; logind honors inhibitors (no ignore flag).
    async fn reboot_now(&self) -> Result<(), SysError>;
    /// Delay inhibitor on `what` (sleep, shutdown).
    async fn inhibit_delay(&self, what: &str, why: &str) -> Result<OwnedFd, SysError>;
    /// Blocking shutdown inhibitors held by system accounts (UID < 1000).
    async fn blocking_shutdown_inhibitors(&self) -> Result<Vec<(String, u32)>, SysError>;
    /// User sessions.
    async fn sessions(&self) -> Result<Vec<SessionInfo>, SysError>;
    /// Chassis (hostnamed); empty if unknown (never a wake-up).
    async fn chassis(&self) -> String;
    /// Starts or stops the static wake-up timer.
    async fn wake_timer(&self, active: bool) -> Result<(), SysError>;
    /// Clock synchronized by NTP.
    async fn ntp_synchronized(&self) -> bool;
    /// Result of the last run of a service unit ("unknown" on error).
    async fn unit_result(&self, unit: &str) -> String;
}

/// logind manager: schedule, restart, inhibitors, sessions, sleep and shutdown signals.
#[proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
pub trait LoginManager {
    /// Schedules a shutdown of `kind` (`reboot`) at `usec` (microseconds, real time).
    fn schedule_shutdown(&self, kind: &str, usec: u64) -> zbus::Result<()>;
    /// Cancels the scheduled shutdown; true if there was one.
    fn cancel_scheduled_shutdown(&self) -> zbus::Result<bool>;
    /// Immediate restart (logind honors inhibitors).
    fn reboot_with_flags(&self, flags: u64) -> zbus::Result<()>;
    /// Takes an inhibitor; released when the file descriptor is closed.
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::Result<zbus::OwnedFd>;
    /// Inhibitors held on the computer.
    fn list_inhibitors(&self) -> zbus::Result<Vec<Inhibitor>>;
    /// Sessions on the computer.
    fn list_sessions(&self) -> zbus::Result<Vec<SessionEntry>>;
    /// Shutdown scheduled: (kind, microseconds); kind empty if none.
    #[zbus(property)]
    fn scheduled_shutdown(&self) -> zbus::Result<(String, u64)>;
    /// Before sleep (`true`) and after resume (`false`).
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;
    /// Before shutdown (`true`), or shutdown cancelled (`false`).
    #[zbus(signal)]
    fn prepare_for_shutdown(&self, start: bool) -> zbus::Result<()>;
}

#[proxy(interface = "org.freedesktop.login1.Session", default_service = "org.freedesktop.login1")]
trait LoginSession {
    #[zbus(property)]
    fn class(&self) -> zbus::Result<String>;
    #[zbus(property)]
    fn idle_hint(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn idle_since_hint(&self) -> zbus::Result<u64>;
}

#[proxy(
    interface = "org.freedesktop.PolicyKit1.Authority",
    default_service = "org.freedesktop.PolicyKit1",
    default_path = "/org/freedesktop/PolicyKit1/Authority"
)]
trait Authority {
    #[allow(clippy::type_complexity)]
    fn check_authorization(
        &self,
        subject: &(&str, HashMap<&str, Variant<'_>>),
        action_id: &str,
        details: HashMap<&str, &str>,
        flags: u32,
        cancellation_id: &str,
    ) -> zbus::Result<(bool, bool, HashMap<String, String>)>;
}

#[proxy(
    interface = "org.freedesktop.hostname1",
    default_service = "org.freedesktop.hostname1",
    default_path = "/org/freedesktop/hostname1"
)]
trait Hostname {
    #[zbus(property)]
    fn chassis(&self) -> zbus::Result<String>;
}

#[proxy(
    interface = "org.freedesktop.timedate1",
    default_service = "org.freedesktop.timedate1",
    default_path = "/org/freedesktop/timedate1"
)]
trait Timedate {
    #[zbus(property, name = "NTPSynchronized")]
    fn ntp_synchronized(&self) -> zbus::Result<bool>;
}

#[proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1"
)]
trait SystemdManager {
    fn load_unit(&self, name: &str) -> zbus::Result<OwnedObjectPath>;
    fn start_unit(&self, name: &str, mode: &str) -> zbus::Result<OwnedObjectPath>;
    fn stop_unit(&self, name: &str, mode: &str) -> zbus::Result<OwnedObjectPath>;
}

#[proxy(interface = "org.freedesktop.systemd1.Service", default_service = "org.freedesktop.systemd1")]
trait SystemdService {
    #[zbus(property, name = "Result")]
    fn outcome(&self) -> zbus::Result<String>;
}

/// Blocking shutdown inhibitors held by system accounts, root included (fwupd and `PackageKit`
/// run as root): (who, UID).
#[must_use]
pub(crate) fn system_shutdown_blockers(list: Vec<Inhibitor>) -> Vec<(String, u32)> {
    list.into_iter()
        .filter(|(what, _, _, mode, uid, _)| mode == "block" && what.split(':').any(|w| w == "shutdown") && *uid < 1000)
        .map(|(_, who, _, _, uid, _)| (who, uid))
        .collect()
}

/// Call bounded to [`CALL_TIMEOUT`].
async fn call<T, E: Into<zbus::Error>>(fut: impl Future<Output = Result<T, E>>) -> Result<T, SysError> {
    tokio::time::timeout(CALL_TIMEOUT, fut)
        .await
        .map_err(|_| SysError::Timeout(CALL_TIMEOUT))?
        .map_err(|e| SysError::Bus(e.into()))
}

/// Real implementation, on the system bus (or the session bus for tests). Proxies created once,
/// without property cache (values read when needed, no signal subscription).
pub struct ZbusSys {
    /// Connection to the bus.
    pub(crate) conn: Connection,
    /// logind manager (its signals are also received by the loop).
    pub login: LoginManagerProxy<'static>,
    dbus: zbus::fdo::DBusProxy<'static>,
    authority: AuthorityProxy<'static>,
    hostname: HostnameProxy<'static>,
    timedate: TimedateProxy<'static>,
    systemd: SystemdManagerProxy<'static>,
}

impl ZbusSys {
    /// Proxies created once on `conn`.
    ///
    /// # Errors
    ///
    /// Bus error while creating a proxy.
    pub async fn new(conn: Connection) -> zbus::Result<Self> {
        use proxy::CacheProperties::No;
        Ok(ZbusSys {
            login: LoginManagerProxy::builder(&conn).cache_properties(No).build().await?,
            dbus: zbus::fdo::DBusProxy::builder(&conn).cache_properties(No).build().await?,
            authority: AuthorityProxy::builder(&conn).cache_properties(No).build().await?,
            hostname: HostnameProxy::builder(&conn).cache_properties(No).build().await?,
            timedate: TimedateProxy::builder(&conn).cache_properties(No).build().await?,
            systemd: SystemdManagerProxy::builder(&conn).cache_properties(No).build().await?,
            conn,
        })
    }
}

impl SysApi for ZbusSys {
    async fn caller_uid(&self, sender: &str) -> Result<u32, SysError> {
        let name = zbus::names::BusName::try_from(sender).map_err(SysError::Bus)?;
        call(self.dbus.get_connection_unix_user(name)).await
    }

    async fn authorized(&self, sender: &str, action: &str) -> bool {
        let subject = ("system-bus-name", HashMap::from([("name", Variant::from(sender))]));
        matches!(
            call(self.authority.check_authorization(&subject, action, HashMap::new(), 0, "")).await,
            Ok((true, _, _))
        )
    }

    async fn scheduled_shutdown(&self) -> Result<(String, u64), SysError> {
        call(self.login.scheduled_shutdown()).await
    }

    async fn schedule_reboot(&self, at: RealTime) -> Result<(), SysError> {
        call(self.login.schedule_shutdown("reboot", at.to_usec())).await
    }

    async fn cancel_scheduled(&self) -> Result<bool, SysError> {
        call(self.login.cancel_scheduled_shutdown()).await
    }

    async fn reboot_now(&self) -> Result<(), SysError> {
        call(self.login.reboot_with_flags(0)).await
    }

    async fn inhibit_delay(&self, what: &str, why: &str) -> Result<OwnedFd, SysError> {
        call(self.login.inhibit(what, "bascule", why, "delay")).await.map(OwnedFd::from)
    }

    async fn blocking_shutdown_inhibitors(&self) -> Result<Vec<(String, u32)>, SysError> {
        Ok(system_shutdown_blockers(call(self.login.list_inhibitors()).await?))
    }

    async fn sessions(&self) -> Result<Vec<SessionInfo>, SysError> {
        tokio::time::timeout(SESSIONS_TIMEOUT, self.read_sessions())
            .await
            .map_err(|_| SysError::Timeout(SESSIONS_TIMEOUT))?
    }

    async fn chassis(&self) -> String {
        call(self.hostname.chassis()).await.unwrap_or_default()
    }

    async fn wake_timer(&self, active: bool) -> Result<(), SysError> {
        let work = async {
            if active {
                self.systemd.start_unit(WAKE_TIMER, "replace").await
            } else {
                self.systemd.stop_unit(WAKE_TIMER, "replace").await
            }
        };
        call(work).await.map(|_| ())
    }

    async fn ntp_synchronized(&self) -> bool {
        call(self.timedate.ntp_synchronized())
            .await
            .unwrap_or_else(|_| std::path::Path::new("/run/systemd/timesync/synchronized").exists())
    }

    async fn unit_result(&self, unit: &str) -> String {
        let work = async {
            let path = self.systemd.load_unit(unit).await?;
            let service =
                SystemdServiceProxy::builder(&self.conn).path(path).cache_properties(proxy::CacheProperties::No);
            service.build().await?.outcome().await
        };
        call(work).await.unwrap_or_else(|_| "unknown".into())
    }
}

impl ZbusSys {
    async fn read_sessions(&self) -> Result<Vec<SessionInfo>, SysError> {
        let list = call(self.login.list_sessions()).await?;
        let mut out = Vec::new();
        for (_sid, uid, user, _seat, path) in list {
            let builder =
                LoginSessionProxy::builder(&self.conn).path(path).cache_properties(proxy::CacheProperties::No);
            let Ok(s) = call(builder.build()).await else {
                continue;
            };
            let Ok(class) = call(s.class()).await else {
                continue;
            }; // session gone between two calls
            out.push(SessionInfo {
                uid,
                class,
                idle: call(s.idle_hint()).await.unwrap_or(false),
                idle_since: call(s.idle_since_hint()).await.map_or(RealTime::NONE, RealTime::from_usec),
                user,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn checked_conversions() {
        use super::{non_negative, secs_to_usec, usec_to_secs};
        assert_eq!(usec_to_secs(1_700_000_000_999_999), 1_700_000_000);
        assert_eq!(usec_to_secs(u64::MAX), i64::try_from(u64::MAX / 1_000_000).unwrap());
        assert_eq!(secs_to_usec(1_700_000_000), 1_700_000_000_000_000);
        assert_eq!((secs_to_usec(-5), secs_to_usec(i64::MAX)), (0, u64::MAX));
        assert_eq!((non_negative(-1), non_negative(42)), (0, 42));
        assert_eq!(crate::policy::whole_seconds(f64::NAN), 0);
        assert_eq!(crate::policy::whole_seconds(1e300), i64::MAX);
    }

    #[test]
    fn error_texts() {
        use super::{CALL_TIMEOUT, CommandError, SysError};
        // Text of the journal fields, unchanged since the errors were plain text
        assert_eq!(SysError::Timeout(CALL_TIMEOUT).to_string(), "timeout of 5 s exceeded");
        assert_eq!(SysError::Bus(zbus::Error::Failure("refused".into())).to_string(), "refused");
        assert_eq!(CommandError::Exit(Some(2)).to_string(), "exit code 2");
        assert_eq!(CommandError::Exit(None).to_string(), "exit code -1");
        assert_eq!(CommandError::OutputTooLong.to_string(), "output too long");
        assert_eq!(CommandError::Timeout(super::SUBPROCESS_TIMEOUT).to_string(), "timeout of 30 s exceeded");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn missing_program() {
        let argv = vec!["/nonexistent/bascule-test".to_owned()];
        assert!(matches!(super::run_command(&argv).await, Err(super::CommandError::Start(_))));
        assert!(matches!(super::run_command(&[]).await, Err(super::CommandError::Start(_))));
    }

    #[test]
    fn system_blockers_include_root() {
        let inh = |what: &str, mode: &str, uid: u32| {
            (what.to_owned(), format!("who{uid}"), String::new(), mode.to_owned(), uid, 1)
        };
        let list = vec![
            inh("shutdown:sleep", "block", 0), // fwupd (root)
            inh("shutdown", "block", 980),     // system account
            inh("shutdown", "block", 1000),    // user session: not a system account
            inh("shutdown", "delay", 0),       // delay: honored by logind anyway
            inh("sleep", "block", 0),          // not shutdown
        ];
        assert_eq!(super::system_shutdown_blockers(list), [("who0".to_owned(), 0), ("who980".to_owned(), 980)]);
    }

    #[test]
    fn interactive_classes() {
        for c in ["user", "user-early", "user-incomplete", "user-light", "user-early-light"] {
            assert!(super::interactive(c), "{c}");
        }
        for c in ["greeter", "lock-screen", "background", "background-light", "manager", "manager-early", ""] {
            assert!(!super::interactive(c), "{c}");
        }
    }

    #[test]
    fn test_variables_ignored_under_systemd() {
        assert_eq!(super::test_value(false, Some("x".into())).as_deref(), Some("x"));
        assert_eq!(super::test_value(true, Some("x".into())), None);
    }
}
