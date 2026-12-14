# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Option `release.learnMore` (default true): false hides every "Learn more" button, of the version and of the notes (no link written in the generation).
- Richer release notes: each note can have a description, a category (`new`, `improvement`, `fix`, `security`, `removed`) and its own "Learn more" link, checked against the allowed prefixes like `detailsUrl`; the window groups the notes by category. Plain strings are still accepted. Up to 10 notes (was 5); D-Bus key `items` in `Release` and in the `GetHistory` entries (`notes` keeps the titles); state files of earlier versions read unchanged.
- CI: Nix store cache (GitHub Actions cache), aarch64-linux build, `actionlint` and `zizmor` checks of the workflows, tests with Rust 1.89 (instead of a compilation check only).
- Dependabot: 7-day cooldown before proposing a new release.
- `.editorconfig`, `CODEOWNERS`, pull request template.
- README rewritten for a wider audience, with screenshots of the application (English and French) made by `docs/screenshots/capture.py`; development, translations and publishing moved to `CONTRIBUTING.md`.

### Changed

- Nix files grouped in `nix/`: `nix/daemon.nix`, `nix/app.nix`, `nix/module.nix`, `nix/tests/nixos.nix`. Users of `nixosModules`, `packagesFor`, `overlays` or the flake outputs are not affected.

### Fixed

- French durations: non-breaking space between the number and the unit (« dans 4 jours » no longer splits across two lines).
- The offset between the reference time and the real time is rounded from both clocks read with their fraction of a second: it could jump by one second, so a time chosen by the user came back one second off.

### Security

- `SECURITY.md`: e-mail contact in addition to GitHub private vulnerability reporting.

## [0.2.0] — 2026-12-14

### Changed

- `reprised` daemon and `reprisectl` tool rewritten in Rust (zbus 6, tokio): same D-Bus interface, state files and journal events; memory from 32 to 8 MB; `MemoryDenyWriteExecute` enabled. The application stays in Python.
- English is the main language (code, Nix options, journal, documentation); French translation of the application (gettext), `.desktop` files, AppStream metadata, polkit messages, journal catalog and `reprisectl` output; `README.fr.md`. The application state file is now `last-version`.
- Identifiers moved to `fr.giubai.*`: application `fr.giubai.Reprise`, D-Bus name `fr.giubai.Reprise1` (path `/fr/giubai/Reprise1`), polkit actions `fr.giubai.reprise.schedule` and `.manage`, dconf key `fr-giubai-reprise`.
- Packages renamed: `reprise` (daemon and `reprisectl`, formerly `reprise-daemon`) and `reprise-gtk` (application, formerly `reprise`).
- Journal catalogs linked into `/usr/local/lib/systemd/catalog` (the systemd of nixpkgs does not read `/etc/systemd/catalog`).
- Support reason reduced to a ticket number (no free text in the journal).
- Syslog priority per journal event (failures at error or warning level); `config` event split per section.

### Added

- D-Bus interface frozen in `data/fr.giubai.Reprise1.xml`, checked on both sides; D-Bus integration test (daemon and `reprisectl`) run inside the NixOS test.
- Events `tz-fallback` and `state-write-failed`; "Time zone" line of `reprisectl status`; module warning without `time.timeZone`.
- `THIRD-PARTY-LICENSES` (notices of the Rust crates in the binaries, checked by the CI, installed in `share/doc/reprise`); personal data described (specification §9.1, README); accessibility of the scheduling dialog.
- CI: read-only token, actions pinned by hash, `cargo deny`, Dependabot, weekly RustSec check, NixOS test; `flake.lock` and `nix develop`.

### Fixed

- Blocking inhibitors held by root (fwupd, PackageKit) now postpone the restart.
- When nothing is pending any more (rollback), everything tied to the previous update is reset: a new update keeps its own deadline.
- "Other session" rule refused when logind does not answer; expired `reboot-soon` requests dropped; confirmation at shutdown bounded; sleep and shutdown signals handled first.

### Security

- Boot entry image validated before any read; `GetHistory` served outside the daemon loop; journal values cleaned of misleading characters; notes containing a link refused (GNOME Shell would make them clickable); `unsafe` forbidden, panic aborts the daemon (restarted by systemd); `SystemCallErrorNumber=EPERM`.

## [0.1.0] — 2026-12-13

First version: `reprised` daemon, Updates application, `reprisectl` tool, NixOS module `services.reprise` (systemd-boot and lanzaboote), night restart, grace period, desktop wake-up, observation mode, bootability check, journal catalog.

[Unreleased]: https://github.com/giubai-git/reprise/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/giubai-git/reprise/releases/tag/v0.2.0
