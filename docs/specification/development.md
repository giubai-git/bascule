# Reprise specification — Layout and tests

Part of the [specification](../specification.md); section numbers (§) are shared by every part.

## 7. Layout

```
daemon/                (Rust)
  Cargo.toml  Cargo.lock
  src/
    lib.rs
    time.rs          RefTime and RealTime: the two clocks, kept apart by their types (0: none)
    policy.rs        reference time, deadline, active hours, window, grace, night (pure, tested with tables and properties)
    settings.rs      reading and validation of /etc/reprise/config.json
    state.rs         state.json and history.json (formats, atomic and durable writes, rules on targets)
    release.rs       release file: cleaning, links, announcement by version, summary
    detect.rs        bootctl --json, strict target validation, bounded PE reader
    checks.rs        bootability check (systemd-boot, lanzaboote, pcrlock), daemon GID
    journal.rs       events (enum Event, built-in catalog), native journal protocol, sd_notify
    system.rs        clocks, bootctl, zbus proxies (logind, polkit, hostnamed, timedated, systemd), SysApi trait
    iface.rs         fr.giubai.Reprise1 interface (zbus), published view, named errors
    daemon.rs        state of the daemon, clocks, start, passes, D-Bus view, files
    daemon/
      schedule.rs    logind schedule: check before the time, reconciliation, start of a restart
      night.rs       night restart, desktop wake-up
      actions.rs     D-Bus actions (rate limit, polkit, schedule, extension, reboot-soon)
      power.rs       previous boot (confirmed shutdown), sleep and resume
      tests.rs       daemon with a fake system (SysApi)
    guard.rs         delay inhibitors: cancel before sleep, confirmation at shutdown (next to the loop)
    bin/reprised.rs     loop and guard (tokio, one thread), watchdog from the loop
    bin/reprisectl.rs   support tool (§3.11), English and French output
  tests/policy.rs    tables and properties (proptest), Paris time zone
reprise/               (Python: application only)
  common/i18n.py      gettext (domain reprise, catalog lookup)
  common/text.py      displayed texts, dates and durations (English, translated with gettext)
  common/contract.py  part of the interface used by the application (checked against the contract), typed state (Snapshot)
  app/  main.py  client.py  window.py  notify.py  tray.py  session.py
po/                    reprise.pot, fr.po, LINGUAS (translations, §4.7)
nix/                   packages (daemon.nix, app.nix), standalone module (module.nix, §6), NixOS test (tests/nixos.nix)
data/                  D-Bus contract (fr.giubai.Reprise1.xml), journal catalogs (English, French), icons, AppStream file, .desktop, D-Bus and polkit policies
tests/                 application (pytest, translations included), daemon integration on a fake bus (python-dbusmock)
```
Tooling: `flake.nix` and `flake.lock` (locked nixpkgs, `nix develop`), `daemon/deny.toml` (cargo deny), `daemon/about.toml` and `daemon/about.hbs` (cargo about: `THIRD-PARTY-LICENSES`, checked by the CI against `Cargo.lock`), `daemon/rustfmt.toml`, `daemon/clippy.toml`, `.github/` (CI, Dependabot), `SECURITY.md`, `ARCHITECTURE.md` (tour of the code), `CONTRIBUTING.md` (development, translations, screenshots, publishing), `docs/specification.md` (index of this specification, split by subject in `docs/specification/`), `README.md` and its French translation `README.fr.md`, with screenshots made by `docs/screenshots/capture.py` (the application against a fake daemon, at a fixed date).

Size (12/14): daemon about 4,400 lines of Rust, built-in tests included (of which about 770 in `daemon/tests.rs` and `tests/policy.rs`), application about 1,400 lines of Python, Nix module about 520. Daemon memory: about 8 MB (32 MB for the Python version). No line of JavaScript outside polkit rules.

## 8. Tests

- **Unit (`cargo test`)**: `policy::compute_reboot_at()` with tables (each step alone and combined: base, security, extension and cap, grace, schedule, notice floor; active hours, clock change; daemon restarted after the deadline, check good again, end of extension: never less than `warning-delay`), `policy.rs` (empty window, grace only once, same result through a wake-up from sleep or a late timer whatever the order), night restart conditions (open session, locked, greeter only, 7:50, random delay, refused by an inhibitor then new attempt), `detect.rs` (real `bootctl` JSON, `init=` missing, outside the store, invalid pattern, link leaving the store, `bootctl` failing → nothing pending), `state.rs` (interrupted write: old file intact; `boot` section emptied when the boot identifier changes, `targets` section kept), `daemon.rs` with a fake system (schedule refused by a block inhibitor then accepted, fwupd postponement, cancellation by an administrator respected, sleep: cancellation then new schedule), bootability check (image, kernel or initrd missing, unreadable paths in the image), security deadline (brings closer, never pushes back; extension wins), extension (cap, gone at restart), observation mode (no logind schedule, event `would-reboot`), wake-up (desktop chassis, laptop), progressive reminders, "Your computer is up to date" (file missing, same version, different with and without notes), journal catalogs (each event in the English and French catalogs).
- **Settings**: Nix evaluation (types, assertions, content of `config.json` for each option); reading of the settings in `settings.rs` (file missing, invalid JSON, unknown key, value out of range → defaults + `config-invalid`, daemon always started); `UiSettings` consistent with the `ui` section. Bounds of the numbers: the module writes only values the daemon accepts (check `limits`, from the option types of the evaluated module and the list of `settings.rs`).
- **D-Bus (python-dbusmock, `reprised` binary, independent of the daemon language; run in the NixOS test, where it cannot be skipped)**: introspection generated by zbus identical to `data/fr.giubai.Reprise1.xml`; application contract checked against this file; full cycle (detection, logind schedule, scheduling, named refusals, confirmation at shutdown, `target-boot-failed` suspension, observation, `reboot-soon`); `Extend` refused with a date earlier than the current deadline; `RebootSoon` effective in observation mode; fake polkit and logind (`ScheduleShutdown`, `CancelScheduledShutdown`, `ListInhibitors`, `PrepareForSleep`, `ScheduledShutdown`); table of checks of §3.4 for `Schedule` **and** `CancelSchedule`, `manage` action for `Extend` and `RebootSoon` (support group accepted, other account refused), rate limit. Only D-Bus error names are compared, never their messages.
- **Successive generations and edge cases**: three generations detected 2 days apart → deadline set by the first one; security generation followed by an ordinary one → shortened deadline kept; boot on X → X and older entries removed; future detection date brought back to now; history and `last-version` between two generations of the same nixpkgs version; "in progress" target not booted → `target-boot-failed`, no schedule, lifted by a new target and by `reboot-soon`; wake-up from sleep outside active hours → random delay ignored; kernel or initrd missing or with a different hash → check failing; kiosk: session of the `kiosk-user` account idle → night restart, active → none.
- **Announcement by version**: technical generation (same version, same notes) → `announce` false, no note in `Release`, `applied` entry without notes, no "Your computer is up to date" notification; new version → notes announced once; two pending generations of the same version → notes of the most recent one only; user away during two versions → notification at login with the current version.
- **State consistency**: hardware clock behind then ahead by 2 days, synchronization 5 min after boot → correct deadline, `clock-sync`; a second jump afterwards → ignored; no synchronization → `clock-unsynced` after 1 h, initial anchor kept; G2 with notes and `maxDeferral` followed by G3 without → `Release` with the notes of both and `security` true, then `applied` entry with both; sixth generation → merge with no loss of security deadline or notes; `target-boot-failed` → `Phase = suspended`, no reminder, no "Restart now" button; urgent phase started then sleep → 2 min floor on wake-up, application closed or not.
- **Abuse tests (boot menu, clock, content, support)**: manual restart then choice of the old generation → unconfirmed entry, no suspension; forced restart then the same choice → suspension; same action a second time within 30 days → `target-boot-failed-repeat`, notice then restart; clock moved 8 days ahead during a pending update → no restart before the deadline measured on the monotonic clock; `detailsUrl` outside the prefixes, with `user@`, with a port → empty string; notes with U+202E or U+200B → characters removed; support reason in the wrong form or followed by free text → refused.
- **Application**: `ruff` (pathlib, pytest style, complexity at most 12 per function, docstrings and annotations) and `mypy` (strict, tests and screenshot script included; daemon state read through a typed `Snapshot`); every named daemon error translated where it can arrive (`tests/test_errors.py`).
- **Abuse tests**: booting the old generation after the deadline (notice then restart to the target, `booted-older-generation`); repeated sleeps during the notice (2 min at the second wake-up); clock moved back 8 days (deadline reached, `clock-jump`); corrupted `state.json` (deadline never further away); two `extend` on the same deadline, two `reboot-soon` in one hour (second ones refused); slow `bootctl` (stopped at 30 s, no blocking).
- **NixOS in a VM (`nixosTest`)**: daemon start, switch of the `system` profile, properties through `busctl`, logind schedule present and made again after `shutdown -c` only at the next deadline, `Schedule`/`CancelSchedule` allowed from an active session and refused over SSH, daemon stopped after scheduling (logind restarts anyway), daemon without the right to create a unit or start another unit, 0700 permissions of the state directory, `systemd-analyze security` around 1.0 (2.0 at most), both journal catalogs installed.
- **Property tests** (`proptest`, 400 cases) on `compute_reboot_at()`, random states and times; invariants: `RebootAt ≥ now + floor`; `RebootAt ≤ Deadline`; a new generation never pushes the deadline back; the security deadline never pushes back; outside the grace period, no automatic restart during active hours. Clock and time zone injected everywhere: no direct call to the system time in `policy.rs`.
- **Quality**: `cargo clippy` without warnings, `pedantic` lints included (numeric conversions that can lose a sign or digits refused: checked conversions instead of `as`), every public item documented and `cargo doc` without warnings; Nix files checked by `statix` and `deadnix` (rules of writing: `CONTRIBUTING.md`), `cargo test` at Nix build time; `cargo deny` (RustSec vulnerabilities, MIT-compatible licenses, crates.io only); single version (`daemon/Cargo.toml`, used by the Nix packages, `pyproject.toml` checked by a test); application: `ruff` and `mypy`; file formats: conversion of each known format, refusal of an unknown format; time zone changed on the way; slow subprocess without blocking D-Bus answers or the watchdog.
- **Continuous integration** (`.github/workflows/ci.yml`, GitHub Actions; Nix and its store cache prepared by one local action, `.github/actions/setup-nix`): Nix build with the Rust and Python tests, `clippy`, `cargo deny`, third-party notices, `ruff`, `mypy`, `nixfmt` (x86_64-linux, and aarch64-linux on an ARM runner); `cargo test` with Rust 1.89; NixOS test in a virtual machine (D-Bus integration test included); `actionlint` and `zizmor` on the workflows; weekly RustSec check; Nix store kept in the GitHub Actions cache. Rust dependency and action updates grouped once a month with a 7-day cooldown (Dependabot).
- **Application**: texts (`common/text.py`) in English and French (`tests/test_i18n.py`: complete French catalog with the same placeholders, sample renderings); reading of `Release` and `GetHistory` (dictionaries); interface checked by hand in a VM. The application tests run in English (`LANGUAGE=en`, empty catalog directory).
