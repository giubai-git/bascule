# Architecture

A short tour of the code, for a contributor who opens the repository for the first time. The
behavior itself is described in the [specification](docs/specification.md); section numbers (§)
below point to it.

## In one paragraph

A system daemon, `basculed` (Rust, unprivileged user `bascule`), takes every decision: it reads
the default boot entry every 5 minutes, works out when the computer must restart, and asks logind
to restart it at that time. A session application, "Updates" (Python, GTK 4 and libadwaita), only
shows what the daemon publishes on the system bus and forwards the user's requests. logind carries
out the restart, even if the daemon is stopped. Nothing the user runs can delay a restart past the
deadline.

```mermaid
flowchart LR
    bootctl["bootctl --json"] -->|every 5 min| loop
    config["/etc/bascule/config.json"] --> loop
    subgraph basculed["basculed (one thread)"]
        loop["loop: passes, D-Bus requests"]
        guard["guard: sleep and shutdown"]
    end
    loop <-->|state.json, history.json| disk[("/var/lib/bascule")]
    loop -->|ScheduleShutdown| logind
    guard -->|cancel before sleep| logind
    logind -->|PrepareForSleep, PrepareForShutdown| guard
    loop <-->|"fr.giubai.Bascule1 (system bus)"| app["Updates application"]
    app -->|StatusNotifierItem| shell["GNOME Shell (AppIndicator)"]
    app -->|notifications| shell
```

## The daemon (`daemon/`)

One library crate and two binaries. Everything the binaries do not use is private to the crate.

| Where | What |
|---|---|
| `src/bin/basculed.rs` | The loop: passes, D-Bus requests, sleep signals and the watchdog, on a single tokio thread. |
| `src/daemon.rs` | `Daemon`: its state, its two clocks, the start and a pass. The submodules in `src/daemon/` add the logind schedule (`schedule.rs`), the night restart (`night.rs`), the D-Bus actions (`actions.rs`) and the power events (`power.rs`). |
| `src/policy.rs` | Pure computation: restart time, active hours, night restart, grace period. No I/O; tested with tables and properties (`tests/policy.rs`). |
| `src/guard.rs` | Next to the loop: holds the delay inhibitors, cancels the daemon's schedule before sleep, confirms the daemon's own shutdown. |
| `src/system.rs` | Everything outside the process: logind, polkit, systemd, hostnamed and timedated through the `SysApi` trait, `bootctl`, clocks. |
| `src/state.rs` | `state.json` and `history.json`: formats, atomic and durable writes, rules on pending targets. |
| `src/detect.rs`, `src/checks.rs` | What the default boot entry boots, and whether it can boot (systemd-boot, lanzaboote, pcrlock). |
| `src/dbus.rs` | The published D-Bus interface: a view of the state, and requests passed to the loop. |
| `src/settings.rs`, `src/release.rs`, `src/journal.rs`, `src/time.rs` | Configuration, version log of the release notes (what a target announces, notes of the history), journal events, the two time types. |
| `src/bin/basculectl.rs` | Support tool: reads the state, asks for an extension or a restart (§3.11). |

### A pass

Every 5 minutes, and at the instants the previous pass asked for, `Daemon::pass` runs these steps
in order (`src/daemon.rs`):

1. **Clock**: revise the anchor of the reference time once the clock is synchronized.
2. **Detect**: the default boot entry, from `bootctl` (run while the loop keeps answering D-Bus). A
   new generation becomes a pending target, with the time it was first seen.
3. **Check**: can the target boot? If not, the restart is suspended (§3.10).
4. **Compute**: `policy::compute_reboot_at` gives the deadline, the restart time, the phase and the
   scheduling window (§3.2, steps 1 to 6).
5. **Reconcile**: one restart scheduled in logind, matching the computation; a schedule made by an
   administrator is left alone (§3.5).
6. **Night**: restart an idle computer outside active hours, and wake desktops for it (§3.7,
   §3.13).
7. **Publish** the view on D-Bus, **save** the files, and return the next useful instant.

### Ideas to know before changing the daemon

- **Two clocks.** Every decision uses the *reference time* (`RefTime`): the real time at an anchor
  plus the time elapsed on `CLOCK_BOOTTIME`, so a wrong or changed wall clock never moves a
  deadline. logind, D-Bus and the history use the *real time* (`RealTime`). The types keep them
  apart; `Daemon::to_real` and `Daemon::to_ref` are the only conversions (§3.2).
- **One logind slot.** logind holds a single scheduled shutdown. The daemon remembers the one it
  made (`programmed_real`); any other one belongs to an administrator and is respected for that
  deadline.
- **The guard never waits for a pass.** Sleep and shutdown signals must be handled within the
  logind delay, so they go to the guard first, which runs next to the loop on the same thread.
- **Fail towards restarting.** When something cannot be read (logind, the clock, a state file),
  the daemon takes the cautious reading: the deadline stays, the user keeps at least the notice
  delay, and a journal event says why.
- **Contracts are files.** The D-Bus interface is `data/daemon/fr.giubai.Bascule1.xml`, checked against
  the daemon (snapshot test) and against the application (`tests/app/test_contract.py`). The bounds of
  the settings are checked between the NixOS module and the daemon (`nix/tests/limits.py`).

## The application (`bascule/`)

| Where | What |
|---|---|
| `common/contract.py` | The part of the D-Bus interface the application uses, and `Snapshot`, the typed state read once per change. |
| `app/main.py` | `Gio.Application`: session service without a window, actions, notifications. |
| `app/notify.py` | Pure: which notifications to send or withdraw for a state at a time (§4.3). |
| `app/tray.py` | Status icon (StatusNotifierItem and its menu); its state is computed by a pure function. |
| `app/window.py` | The Updates window and the scheduling dialog. |
| `app/client.py`, `app/session.py` | Proxy of the daemon; class of the graphical session and time zone. |
| `common/notes.py` | Release notes read from the daemon, grouped by category. |
| `common/text.py`, `common/i18n.py` | Every displayed text, through gettext (§4.7). |

Decisions (`notify.plan`, `tray.tray_state`) are pure functions of a `Snapshot` and a time: they
are tested without GTK and without a bus.

## Packaging (`nix/`)

`nix/daemon.nix` and `nix/app.nix` build the two packages; `nix/module.nix` is the NixOS module
`services.bascule` (§6), which writes `config.json`, the units, the polkit rules and the D-Bus
policy; its options follow the nixpkgs conventions (`mkPackageOption`, an `example` for each
setting, `meta.maintainers` from `nix/maintainers.nix`). `nix/tests/` holds the NixOS test (a
virtual machine running the whole chain), the bounds check and the check of the option
documentation. `default.nix` and `flake.nix` expose them for a pinned or a flake-based nixpkgs.

## Other folders

| Where | What |
|---|---|
| `data/daemon/` | Installed with the daemon: D-Bus contract, policy and activation, polkit actions, journal catalogs. |
| `data/app/` | Installed with the application: `.desktop` files, D-Bus activation, AppStream metadata, icons (`icons/`). |
| `po/` | Translations of the application (gettext, §4.7). |
| `tools/` | Scripts run by hand or by the release workflows: preparing a release, its notes, the signed commit, the state icons, the screenshots. |
| `docs/` | The specification, typical configurations, the screenshots of the README. |

## Tests

| Level | Where | Run by |
|---|---|---|
| Computation (tables, properties) | `daemon/tests/policy.rs` | `cargo test` |
| Daemon with a fake system | `daemon/src/daemon/tests.rs` | `cargo test` |
| Examples in the documentation | `///` blocks in `policy.rs`, `time.rs` | `cargo test` |
| Robustness of the readers (generated inputs) | `daemon/src/robustness.rs` | `cargo test` |
| Fuzzing of the readers (coverage-guided) | `daemon/fuzz/`, `daemon/src/fuzzing.rs` | workflow `Fuzzing` (ClusterFuzzLite), `cargo fuzz` |
| Coverage, mutation testing of the computation | workflow `Proofs` | `cargo llvm-cov`, `cargo mutants` |
| Daemon binary on a private bus | `tests/integration/test_daemon_dbus.py` | pytest, NixOS test |
| Application (pure decisions, contract, translations) | `tests/app/` | pytest |
| Release scripts, single version | `tests/tools/` | pytest |
| Whole chain in a virtual machine | `nix/tests/` | `nix build .#checks.x86_64-linux.nixos` |

[`CONTRIBUTING.md`](CONTRIBUTING.md) lists the commands and the rules of writing enforced by the CI.
