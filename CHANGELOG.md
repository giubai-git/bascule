# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.7.0] — 2026-12-22

### Changed

- `basculectl config` and `config.json`: the settings of the night restart are named `night-enabled` and `night-random-delay`, like their module options `reboot.night.enable` and `reboot.night.randomDelay` (previously `opportunistic-enabled` and `opportunistic-random-delay`). Nothing to change in the configuration of the module.
- D-Bus interface: the `Release` property and the entries of `GetHistory` no longer carry `notes`, the titles alone; `items` carries the same notes in full. Same for `basculectl status --json` and `history --json`.

### Fixed

- Updates application: a refusal of the daemon without a translation of its own was shown cut after its first ": " ("18 hours at most…" instead of "Active hours outside the allowed range: 18 hours at most…").

### Security

- The release file of a generation (`etc/bascule/release.json`) is read only when its real path is a regular file in the Nix store, as the specification says: a link leaving the store, a FIFO or a device is no longer opened (a FIFO would have held the daemon until the watchdog restarted it).
- The random seed of systemd-boot (`loader/random-seed` on the ESP), readable by the daemon group since the ESP is mounted for it, is now hidden from the daemon by its unit (`InaccessiblePaths`). It was an accepted residual risk.

## [0.6.2] — 2026-12-21

### Changed

- **Breaking**: release notes are declared as a version log, newest first: `release.versions = [ { version; notes; detailsUrl; maxDeferral; } … ]` replaces `release.version`, `release.notes`, `release.detailsUrl` and `release.maxDeferral`. To announce what's new, add a version at the top of the list; the whole log can stay in the configuration, and the 10 most recent versions are written in each generation (`etc/bascule/release.json`, new format). A generation announces its versions that the booted system does not have: the versions of a generation never booted are announced with the next one, and a technical generation announces nothing.
- Update history: one entry per version. A new generation with the same version updates the last entry instead of adding an empty one. The notes are no longer stored in `history.json` or `state.json`: they are read from the version log of the booted system. Notes already in `history.json` are ignored.

### Fixed

- `basculectl` no longer crashes with a core dump when its output is closed early (`basculectl config --json | grep -q …`, `| head`): it now ends quietly with exit code 0.

## [0.6.1] — 2026-12-21

### Changed

- State icons: the colors tell a level, no longer a hue, since the theme chooses the hues (GNOME Shell draws the top bar with an orange warning color, so the "yellow" star of "restart needed" looked like the orange dot of the last day). The badge now rises with the urgency: star in the color of the top bar (restart needed, no alert yet), dot in the warning color (less than 24 h), disc with "!" in the error color (urgent); the shapes alone still tell the states apart. The dot is no longer drawn as two layers.

## [0.6.0] — 2026-12-21

### Added

- Active hours chosen by the user, as in Windows Update: when `reboot.activeHours.start` and `end` are left unset (new default), the hours start at 8:00 – 18:00 (`reboot.activeHours.userDefault`) and the user of the active local session can change them from the Updates window ("Active hours" row, then a dialog with the start, the end and "Restore the default"). Limits: at most 18 hours (`maxLength`), ending by 22:00 at the latest (`latestEnd`), so that a restart window always remains. Kept per computer across restarts. D-Bus method `SetActiveHours`, polkit action `fr.giubai.bascule.active-hours` (active local session), events `active-hours-changed` and `active-hours-refused`.

### Changed

- **Breaking**: `reboot.activeHours.start` and `end` now default to `null`, which means "left to the user" (see above); setting them imposes the hours, as before. No active hours at all is now `reboot.activeHours.enable = false` (previously both set to `null`). The hours set by the administrator must have their start before their end.
- When users may change their active hours, desktops are woken up for the night restart at `latestEnd` (22:00), never inside the active hours.

### Removed

- French translation of the README (`README.fr.md`) and French screenshots: the documentation is in English only. The software itself (application, `.desktop` files, AppStream metadata, polkit messages, journal catalog, `basculectl`) keeps its French translation.

## [0.5.1] — 2026-12-21

### Fixed

- Status icon shown as "…" in the GNOME panel (notably with `ui.alwaysShowIcon` when nothing is pending): the AppIndicator extension looks the icon up only in the `IconThemePath` folder, where a `hicolor` theme without `index.theme` does not list `symbolic/apps`, so no state icon was found and its loading placeholder stayed. `IconThemePath` now points to `share/bascule/icons`, a theme of its own with an `index.theme`.

## [0.5.0] — 2026-12-20

### Added

- Legal notices required by the GPL v3 for interactive interfaces: a main menu with "About Updates" in the window (version, copyright, license, links), and `basculectl --version` (`-V`: version only).
- Copyright and license of every file, following the REUSE specification: an SPDX header in the code, the license texts in `LICENSES/`, `REUSE.toml` for the other files; checked by `reuse lint` in CI.
- `AI.md` and a section of the READMEs: the code, tests and documentation are written by an AI (Claude), under the direction and review of the maintainer.

### Changed

- The license is the GNU GPL, version 3 or any later version (`GPL-3.0-or-later`), as in the `LICENSE` file since 0.2.0: the Cargo and Python metadata, the Nix packages, the AppStream file and the READMEs no longer say MIT. The crates of the project are no longer listed in `THIRD-PARTY-LICENSES`.
- **Breaking**: the project is renamed from Reprise to Bascule. Everything follows: the repository (`giubai-git/bascule`), the executables `basculed` and `basculectl`, the NixOS module `services.bascule` and its user and group, `/etc/bascule`, the state directory `/var/lib/bascule` (the state of the former daemon is not taken over: pending updates are counted again from the first start), the application `fr.giubai.Bascule`, the D-Bus name `fr.giubai.Bascule1`, the polkit actions `fr.giubai.bascule.*`, the Python package, the translation domain and the `BASCULE_*` environment variables. Earlier entries of this file use the new name.
- **Breaking**: `support.group` (one group or `null`) becomes `support.groups`, a list (empty by default): the members of any listed group may use `basculectl extend` and `reboot-soon`. Replace `support.group = "x";` with `support.groups = [ "x" ];`.

## [0.4.0] — 2026-12-18

### Fixed

- State icons drawn wrong in the window and the status icon with GTK 4.20 and later (light and dark styles): GTK reads symbolic icons with its own parser, which ignores masks, stroke paints and `<polygon>`. The icons are now filled paths only, colored by class, generated by `tools/symbolic_icons.py`; `tests/test_icons.py` checks the format. Same look as before.

### Changed

- Descriptions of the NixOS options rewritten as full sentences: unit, meaning of `null` and of `false`, related options linked. No change of behavior or of the generated configuration.
- Durations of the NixOS options (`reboot.maxDeferral`, `reboot.warningDelay`, `reboot.night.randomDelay`, `reboot.absenceGrace`, `support.maxExtension`, `ui.reminderInterval`, `release.maxDeferral`) may be written as `"7d"`, `"15min"` or `"1h30min"` as well as in seconds; defaults shown that way. `config.json` keeps integer seconds and is unchanged.
- `ui.enable` now defaults to true when the daemon is enabled on a GNOME desktop (`services.desktopManager.gnome.enable`); set it to false to keep the daemon alone.
- Options regrouped and renamed for readability: `reboot.opportunistic.{enable,randomDelay}`, `reboot.wakeDesktops` and `reboot.kioskUser` become `reboot.night.{enable,randomDelay,wakeDesktops,kioskUser}`; `reboot.bootCheck` becomes `boot.checkBeforeRestart`. **Breaking**: the former names are no longer accepted (evaluation fails with "option does not exist"); rename them in the host configuration. The generated configuration is unchanged.

### Added

- `docs/configurations.md`: typical configurations of the NixOS module (pilot, office desktops, kiosk, security update, daemon only).
- Option `ui.alwaysShowIcon` (default false): the status icon stays in the panel when nothing is pending, with the check icon, the tooltip "Your computer is up to date" and the "Open Updates" entry (setting `always-show-icon`, forwarded in the `UiSettings` property).

## [0.3.0] — 2026-12-18

### Added

- Documentation: `ARCHITECTURE.md`, a one-page tour of the code (components, a pass, the ideas to know before changing the daemon, where the tests are); the specification split by subject in `docs/specification/` (section numbers unchanged, `docs/specification.md` is its index); runnable examples in the Rust documentation (`time`, `policy`), run by `cargo test`.
- Tests: robustness of every reader of outside data (release file, `bootctl`, command line, boot images, configuration, state files) by generated inputs: never a panic, kept values within their rules, files read back the same. Tests of the computation strengthened where mutation testing showed a gap (scheduling horizon, length of a long sleep, delay before giving up the anchor). New workflow `Proofs` (not required): coverage with `cargo llvm-cov` and mutation testing of `policy.rs` and `time.rs` with `cargo mutants`; both tools in `nix develop`.
- CI: `zizmor` runs its online audits too (hash of an action that is no commit of it, action version with a known vulnerability, stale pin), with the read-only token, and annotates the pull request; its report is published in code scanning for `main` and every week (new job `Workflow audit (code scanning)`, not required). New workflow `Scorecard` (OpenSSF Scorecard, weekly and on each change of `main`; results in code scanning and on scorecard.dev, badge in the READMEs).
- Fuzzing: five `cargo fuzz` targets for the readers of outside data (release file, `bootctl` output and kernel command line, boot image, configuration, state files), with their rules checked by assertions and a seed corpus of real files; run by ClusterFuzzLite (workflow `Fuzzing`): five minutes on a pull request that changes the daemon, one hour every week. The boot image and the state files are now parsed from bytes (`detect::pe_sections`, `state::parse_file`), without a change of behavior. Dependabot also follows the fuzz targets and their build image.
- CI: can be run by hand (Actions tab, "Run workflow"), for example after a run that could not start, which GitHub does not let re-run.
- Way of working: Git hooks in `.githooks/` (`pre-commit`: format and lints of the staged files; `commit-msg`: form of the summary; `pre-push`: Clippy, tests, mypy), run inside `nix develop`, enabled with `git config core.hooksPath .githooks`; the CI checks the hooks with `shellcheck` and the title of a pull request with the `commit-msg` rule; the pull request template asks for the effect of the change (behavior, security surface, module options); `CONTRIBUTING.md` describes the hooks, the changes and signed commits.
- Release workflow: when a release `vX.Y.Z` is published (from the web or from a signed tag), it adds the source archive, its checksums (`SHA256SUMS`) and a provenance attestation signed with Sigstore (`.sigstore.json`, also kept in the GitHub attestations: `gh attestation verify`), and the notes of the changelog; the tag must name a signed commit of `main`, the version of `daemon/Cargo.toml` and a section of `CHANGELOG.md`.
- Journal event `support-refused` (notice): an extension or a restart asked by the support and refused by the daemon (caller outside the support group, reason not a ticket number, nothing pending, date out of range, already extended, more than once per hour) is logged with the UID, the action and the error name; a refused reason is never recorded. In both catalogs.
- Check `limits` (flake checks, CI): the bounds of the numeric settings in the module and in the daemon stay in step (the daemon accepts every value the module can write).

### Changed

- Rules of writing enforced by the CI (`CONTRIBUTING.md`): Clippy `pedantic` lints, every public Rust item documented and `cargo doc` without warnings; Ruff docstring and annotation rules, mypy strict on the tests and the screenshot script too; `statix` and `deadnix` on the Nix files. No change of behavior.
- State icons redrawn as one set, shared by the status icon and the window: the restart arrow stays whole, and a badge tells the state by its shape and by its color (yellow eight-pointed star: restart needed; green clock: scheduled; orange dot: less than 24 h; red disc with "!" cut out: urgent; pause: suspended; green check: up to date). The window no longer uses generic Adwaita icons; new icons `fr.giubai.Bascule-scheduled-symbolic` and `fr.giubai.Bascule-uptodate-symbolic`.
- New application icon: two blue arrows chasing each other on a white disc, in place of the arrow on a blue square.
- CI: Nix and its store cache prepared by one local composite action (`.github/actions/setup-nix`, followed by Dependabot) instead of the same steps in three jobs; job names unchanged.
- Code: `overlays.default` built from `packagesFor`; D-Bus integration test split into named steps; repeated set-ups of the Rust tests in helpers (no duplicated block left in the repository).
- Code of the application: the daemon properties are read once into a typed `Snapshot` (checked by mypy) instead of dictionary lookups in every module; notification decisions split into short functions; status icon menu items named; `pathlib` everywhere; stricter Ruff rules (pathlib, pytest style, complexity). A test checks that every daemon error is translated where it can arrive. No visible change.
- The daemon sends one `PropertiesChanged` signal per change, with every changed property, instead of one signal per property.
- `basculectl status --json` reads every property in one call (`GetAll`): `ScheduleWindow` and `UiSettings` now appear too.
- Code: events of the journal, D-Bus properties and settings are each declared once in the daemon (a single list generates the rest); no change to the D-Bus interface, the files or the settings.
- Code: closed types instead of free text in the daemon (restart reason, check state, boot loader, TPM check, anchor revision), shorter signatures, numeric conversions checked (Clippy lints `cast_possible_truncation`, `cast_possible_wrap`, `cast_sign_loss`); files and settings unchanged.
- Code: the two clocks of the daemon have their own types (`RefTime`, reference time; `RealTime`, wall-clock time), so one can no longer be used for the other; they are converted only at the D-Bus, logind and history boundary. The phase and the check state stay typed up to D-Bus. State and history files, journal fields and the D-Bus interface unchanged.
- Code: errors of the daemon are types instead of text (`SysError` for system services, `CommandError` for `bootctl`, `TzError` for the time zone, `LoadProblem` for state files), each implementing `std::error::Error`; journal fields keep the same text.
- Code: public surface of the daemon library reduced to what the binaries and the integration tests use (everything else `pub(crate)`, enforced by the `unreachable_pub` lint; `checks`, `detect` and `release` private modules; test-only helpers under `#[cfg(test)]`, one unused method removed). `daemon.rs` split by subject: `daemon/schedule.rs`, `night.rs`, `actions.rs`, `power.rs`, and the tests in `daemon/tests.rs`. No change of behavior.
- Code of the application: phase, check state and notification priority are `StrEnum`s (a value unknown to this version is logged and read safely: a new phase counts as a pending restart), module constants are `Final`; failures that were ignored without a trace (system bus, status icon, history, time zone, state file, restart refused) are logged to the user journal (`BASCULE_LOG_LEVEL`, default `WARNING`), checked by the Ruff `LOG` and `G` rules; tests share the fixtures `now`, `tz` and `snapshot`; a test checks the enum values against the daemon. No visible change.
- NixOS module after the nixpkgs conventions: options written with `mkOption` and named arguments, `package` and `ui.package` declared with `lib.mkPackageOption`, an `example` for each setting, `meta.maintainers` for the module and both packages (`nix/maintainers.nix`). New check `options` (CI): every option documented, every example accepted by its type. The generated configuration, units and packages are unchanged (same derivations).

### Fixed

- A state file did not always read back exactly: a float (anchor of the clock) could change in its last digit after a save and a read; `serde_json` now parses floats exactly (`float_roundtrip`). Found by the fuzzing, now covered by a test.
- Development shell: the reminder to enable the Git hooks goes to standard error; on standard output it broke the zizmor report sent to code scanning.

## [0.2.1] — 2026-12-14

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

- `basculectl history` showed no release note any more, and `status --json` and `history --json` gave `"items": null`: D-Bus values of any shape are now converted (dictionaries and lists of dictionaries included).
- Sleep and shutdown are handled by a task of their own (guard), next to the loop: the schedule is cancelled before sleep and the confirmation written before shutdown even while a pass waits for a slow system service (the loop could miss the 5 s logind delay, and logind would then restart at once on wake-up after the time). The confirmation now goes to `/var/lib/bascule/shutdown-confirmed`, read at the next start.
- A cancelled shutdown (`PrepareForShutdown(false)`) withdraws the confirmation and takes the inhibitor again (it could later be taken for a failed boot of the target).
- Watchdog sent by the loop itself (a stuck loop is now restarted by systemd).
- History entries dated with the start of the computer, not of the daemon.
- `boot.espAccess` without `fileSystems.<espPath>` declared: clear error message instead of the NixOS one on `fsType`.
- Python tests: every file of `tests/` is run by the package build (a new test was left out).
- French durations: non-breaking space between the number and the unit (« dans 4 jours » no longer splits across two lines).
- The offset between the reference time and the real time is rounded from both clocks read with their fraction of a second: it could jump by one second, so a time chosen by the user came back one second off.

### Security

- Night restart and the "other session" rule now count every interactive session of logind: root logins (class `user-early` since systemd 256), `user-light`, `user-early-light` and `user-incomplete`, not only `user` (an administrator logged in as root could be disconnected by a night restart).
- Allowed link prefixes checked by the daemon as strictly as by the NixOS module (host required, no credentials or port, final `/`): a prefix such as `https://` alone allowed every link.
- Times received over D-Bus (`Schedule`, `Extend`) converted without wrap-around.
- NixOS test: the `systemd-analyze security` exposure of the daemon must stay at 1.0 or below (0.5 today).
- `SECURITY.md`: e-mail contact in addition to GitHub private vulnerability reporting.

## [0.2.0] — 2026-12-14

### Changed

- `basculed` daemon and `basculectl` tool rewritten in Rust (zbus 6, tokio): same D-Bus interface, state files and journal events; memory from 32 to 8 MB; `MemoryDenyWriteExecute` enabled. The application stays in Python.
- English is the main language (code, Nix options, journal, documentation); French translation of the application (gettext), `.desktop` files, AppStream metadata, polkit messages, journal catalog and `basculectl` output; `README.fr.md`. The application state file is now `last-version`.
- Identifiers moved to `fr.giubai.*`: application `fr.giubai.Bascule`, D-Bus name `fr.giubai.Bascule1` (path `/fr/giubai/Bascule1`), polkit actions `fr.giubai.bascule.schedule` and `.manage`, dconf key `fr-giubai-bascule`.
- Packages renamed: `bascule` (daemon and `basculectl`, formerly `bascule-daemon`) and `bascule-gtk` (application, formerly `bascule`).
- Journal catalogs linked into `/usr/local/lib/systemd/catalog` (the systemd of nixpkgs does not read `/etc/systemd/catalog`).
- Support reason reduced to a ticket number (no free text in the journal).
- Syslog priority per journal event (failures at error or warning level); `config` event split per section.

### Added

- D-Bus interface frozen in `data/fr.giubai.Bascule1.xml`, checked on both sides; D-Bus integration test (daemon and `basculectl`) run inside the NixOS test.
- Events `tz-fallback` and `state-write-failed`; "Time zone" line of `basculectl status`; module warning without `time.timeZone`.
- `THIRD-PARTY-LICENSES` (notices of the Rust crates in the binaries, checked by the CI, installed in `share/doc/bascule`); personal data described (specification §9.1, README); accessibility of the scheduling dialog.
- CI: read-only token, actions pinned by hash, `cargo deny`, Dependabot, weekly RustSec check, NixOS test; `flake.lock` and `nix develop`.

### Fixed

- Blocking inhibitors held by root (fwupd, PackageKit) now postpone the restart.
- When nothing is pending any more (rollback), everything tied to the previous update is reset: a new update keeps its own deadline.
- "Other session" rule refused when logind does not answer; expired `reboot-soon` requests dropped; confirmation at shutdown bounded; sleep and shutdown signals handled first.

### Security

- Boot entry image validated before any read; `GetHistory` served outside the daemon loop; journal values cleaned of misleading characters; notes containing a link refused (GNOME Shell would make them clickable); `unsafe` forbidden, panic aborts the daemon (restarted by systemd); `SystemCallErrorNumber=EPERM`.

## [0.1.0] — 2026-12-13

First version: `basculed` daemon, Updates application, `basculectl` tool, NixOS module `services.bascule` (systemd-boot and lanzaboote), night restart, grace period, desktop wake-up, observation mode, bootability check, journal catalog.

[Unreleased]: https://github.com/giubai-git/bascule/compare/v0.7.0...HEAD
[0.7.0]: https://github.com/giubai-git/bascule/compare/v0.6.2...v0.7.0
[0.6.2]: https://github.com/giubai-git/bascule/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/giubai-git/bascule/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/giubai-git/bascule/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/giubai-git/bascule/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/giubai-git/bascule/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/giubai-git/bascule/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/giubai-git/bascule/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/giubai-git/bascule/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/giubai-git/bascule/releases/tag/v0.2.0
