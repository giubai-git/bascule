//! reprised: daemon loop (single thread).
//!
//! A pass every 5 min (and at useful instants); D-Bus requests and logind signals are
//! handled by the same loop; `bootctl` runs while the loop keeps answering.
//! Liveness signal `WATCHDOG=1` every 30 s from a separate task.

use std::pin::Pin;
use std::time::Duration;

use futures_util::StreamExt;
use reprise::daemon::{Daemon, PASS_INTERVAL, WATCHDOG_INTERVAL};
use reprise::iface::{self, Action, BUS_NAME, Iface, OBJECT_PATH, Request};
use reprise::journal::sd_notify;
use reprise::system::{self, ZbusSys};
use tokio::sync::{mpsc, watch};

type Bootctl = Pin<Box<dyn Future<Output = Result<String, String>>>>;

#[tokio::main(flavor = "current_thread")]
async fn main() -> zbus::Result<()> {
    let conn = if system::session_bus_for_tests() {
        zbus::Connection::session().await?
    } else {
        zbus::Connection::system().await?
    };
    let sys = ZbusSys::new(conn.clone()).await?;
    let login = sys.login.clone();
    let mut daemon = Daemon::new(sys);
    daemon.start().await;

    let (view, view_rx) = watch::channel(daemon.view.clone());
    let (history, history_rx) = watch::channel(daemon.history.entries.clone());
    let (tx, mut rx) = mpsc::channel::<Request>(32);
    conn.object_server().at(OBJECT_PATH, Iface { view: view_rx, history: history_rx, tx }).await?;
    conn.request_name(BUS_NAME).await?;
    let iface_ref = conn.object_server().interface::<_, Iface>(OBJECT_PATH).await?;

    tokio::spawn(async {
        let mut tick = tokio::time::interval(Duration::from_secs(WATCHDOG_INTERVAL));
        loop {
            tick.tick().await;
            sd_notify("WATCHDOG=1");
        }
    });

    let mut sleep_signals = login.receive_prepare_for_sleep().await?;
    let mut shutdown_signals = login.receive_prepare_for_shutdown().await?;
    let every = Duration::from_secs(PASS_INTERVAL as u64);
    let mut periodic = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    periodic.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut wakeup: Option<Pin<Box<tokio::time::Sleep>>> = None;
    let mut bootctl: Option<Bootctl> = None;
    let mut wanted = true; // first pass right away

    loop {
        if wanted && bootctl.is_none() {
            wanted = false;
            let argv = daemon.bootctl_argv();
            bootctl = Some(Box::pin(async move { system::run_command(&argv).await }));
        }
        tokio::select! {
            // Sleep and shutdown first: logind waits for delay inhibitors 5 s at most
            biased;
            Some(signal) = sleep_signals.next() => {
                if let Ok(args) = signal.args() && daemon.on_prepare_sleep(args.start).await {
                    wanted = true;
                }
            }
            Some(signal) = shutdown_signals.next() => {
                if let Ok(args) = signal.args() {
                    daemon.on_prepare_shutdown(args.start);
                }
            }
            output = async { bootctl.as_mut().expect("pass in progress").await }, if bootctl.is_some() => {
                bootctl = None;
                let next = daemon.pass(output).await;
                wakeup = (next != 0).then(|| {
                    let delay = (next - daemon.now()).max(1) as u64;
                    Box::pin(tokio::time::sleep(Duration::from_secs(delay)))
                });
                let changed = daemon.view.changed(&view.borrow());
                view.send_replace(daemon.view.clone());
                history.send_if_modified(|h| {
                    let modified = *h != daemon.history.entries;
                    if modified {
                        h.clone_from(&daemon.history.entries);
                    }
                    modified
                });
                if !changed.is_empty() {
                    let _ = iface::emit_changed(&*iface_ref.get().await, iface_ref.signal_emitter(), &changed).await;
                }
            }
            _ = async { wakeup.as_mut().expect("wake-up").await }, if wakeup.is_some() => {
                wakeup = None;
                wanted = true;
            }
            _ = periodic.tick() => wanted = true,
            Some(req) = rx.recv() => {
                let sender = req.sender.clone();
                let result = match req.action {
                    Action::Schedule(when) => daemon.schedule(&sender, when).await,
                    Action::CancelSchedule => daemon.cancel_schedule(&sender).await,
                    Action::Extend(until, reason) => daemon.extend(&sender, until, &reason).await,
                    Action::RebootSoon(reason) => daemon.reboot_soon(&sender, &reason).await,
                };
                if result.is_ok() {
                    wanted = true;
                }
                let _ = req.reply.send(result);
            }
        }
    }
}
