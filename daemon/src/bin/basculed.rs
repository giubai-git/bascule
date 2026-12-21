// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! basculed: daemon loop (single thread).
//!
//! A pass every 5 min (and at useful instants); D-Bus requests are handled by the same loop;
//! `bootctl` runs while the loop keeps answering. Sleep and shutdown signals go first to the
//! guard (guard.rs), which runs next to the loop and acts within the logind delay even during a
//! pass; the loop then updates its state. Liveness signal `WATCHDOG=1` every 30 s from the loop
//! itself: a loop stuck for more than 2 min is restarted by systemd.

use std::pin::Pin;
use std::time::Duration;

use bascule::daemon::{Daemon, PASS_INTERVAL, WATCHDOG_INTERVAL};
use bascule::guard::Guard;
use bascule::iface::{self, Action, BUS_NAME, Iface, OBJECT_PATH, Request};
use bascule::journal::sd_notify;
use bascule::system::{self, ZbusSys};
use futures_util::StreamExt;
use tokio::sync::{mpsc, watch};

type Bootctl = Pin<Box<dyn Future<Output = Result<String, system::CommandError>>>>;

#[tokio::main(flavor = "current_thread")]
async fn main() -> zbus::Result<()> {
    let conn = system::connect().await?;
    let sys = ZbusSys::new(conn.clone()).await?;
    let login = sys.login.clone();
    let mut daemon = Daemon::new(sys);
    daemon.start();

    // Signals subscribed before the inhibitors are taken: none is missed
    let mut sleep_signals = login.receive_prepare_for_sleep().await?;
    let mut shutdown_signals = login.receive_prepare_for_shutdown().await?;
    let mut guard = Guard::new(ZbusSys::new(conn.clone()).await?, daemon.shared.clone(), daemon.confirmed_path());
    guard.start().await;
    let (sleep_tx, mut sleep_rx) = mpsc::unbounded_channel::<(bool, f64)>();
    let guard_task = async move {
        loop {
            tokio::select! {
                Some(signal) = sleep_signals.next() => {
                    let boottime = system::boottime();
                    if let Ok(args) = signal.args() {
                        guard.on_sleep(args.start).await;
                        let _ = sleep_tx.send((args.start, boottime));
                    }
                }
                Some(signal) = shutdown_signals.next() => {
                    if let Ok(args) = signal.args() {
                        guard.on_shutdown(args.start).await;
                    }
                }
            }
        }
    };

    let (view, view_rx) = watch::channel(daemon.view.clone());
    let (history, history_rx) = watch::channel(daemon.history.entries.clone());
    let (tx, mut rx) = mpsc::channel::<Request>(32);
    conn.object_server().at(OBJECT_PATH, Iface { view: view_rx, history: history_rx, tx }).await?;
    conn.request_name(BUS_NAME).await?;
    let iface_ref = conn.object_server().interface::<_, Iface>(OBJECT_PATH).await?;

    let every = Duration::from_secs(system::non_negative(PASS_INTERVAL));
    let mut periodic = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    periodic.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut watchdog = tokio::time::interval(Duration::from_secs(WATCHDOG_INTERVAL));
    let mut wakeup: Option<Pin<Box<tokio::time::Sleep>>> = None;
    let mut bootctl: Option<Bootctl> = None;
    let mut wanted = true; // first pass right away

    let main_loop = async {
        loop {
            if wanted && bootctl.is_none() {
                wanted = false;
                let argv = daemon.bootctl_argv();
                bootctl = Some(Box::pin(async move { system::run_command(&argv).await }));
            }
            tokio::select! {
                biased;
                _ = watchdog.tick() => sd_notify("WATCHDOG=1"),
                Some((start, boottime)) = sleep_rx.recv() => {
                    if daemon.on_prepare_sleep(start, boottime) {
                        wanted = true;
                    }
                }
                output = async { bootctl.as_mut().expect("pass in progress").await }, if bootctl.is_some() => {
                    bootctl = None;
                    let next = daemon.pass(output).await;
                    wakeup = next.is_some().then(|| {
                        let delay = system::non_negative(next - daemon.now()).max(1);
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
                        let _ = iface::emit_changed(&daemon.view, iface_ref.signal_emitter(), &changed).await;
                    }
                }
                () = async { wakeup.as_mut().expect("wake-up").await }, if wakeup.is_some() => {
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
                        Action::SetActiveHours(start, end) => daemon.set_active_hours(&sender, start, end).await,
                    };
                    if result.is_ok() {
                        wanted = true;
                    }
                    let _ = req.reply.send(result);
                }
            }
        }
    };
    // Both run on this thread, polled in turn: the guard is never held up by a pass
    tokio::join!(guard_task, main_loop);
    Ok(())
}
