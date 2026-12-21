# Bascule specification — Packages and NixOS module

Part of the [specification](../specification.md); section numbers (§) are shared by every part.

## 5. Packages

```
bascule                                 (system user, no GTK)
  libexec/basculed                      daemon
  bin/basculectl                        support tool (§3.11)
  share/dbus-1/system.d/fr.giubai.Bascule1.conf
  share/dbus-1/interfaces/fr.giubai.Bascule1.xml   (interface contract, §3.3)
  share/dbus-1/system-services/fr.giubai.Bascule1.service   (User=bascule, required on the system bus; Exec=/bin/false; SystemdService=basculed.service)
  share/polkit-1/actions/fr.giubai.bascule.policy   (schedule, active-hours and manage actions)
  lib/systemd/catalog/bascule.catalog      (event catalog, English, §3.14; linked into /usr/local/lib/systemd/catalog by the module)
  lib/systemd/catalog/bascule.fr.catalog   (French translation of the catalog)
  share/doc/bascule/LICENSE, THIRD-PARTY-LICENSES   (license, notices of the Rust crates built into the binaries)

bascule-gtk                             (session)
  bin/bascule
  share/applications/fr.giubai.Bascule.desktop
  etc/xdg/autostart/fr.giubai.Bascule.desktop
  share/dbus-1/services/fr.giubai.Bascule.service
  share/icons/hicolor/scalable/apps/fr.giubai.Bascule.svg   (and -symbolic variants; Icon= in the .desktop files)
  share/bascule/icons/hicolor/index.theme   (theme of its own for IconThemePath of the status icon: symbolic/apps, linked to the -symbolic variants)
  share/metainfo/fr.giubai.Bascule.metainfo.xml   (AppStream: name, description, developer, languages)
  share/locale/fr/LC_MESSAGES/bascule.mo   (French translation, §4.7)
  share/doc/bascule-gtk/LICENSE
```
- Daemon: `rustPlatform.buildRustPackage` (`daemon/` directory, dependencies checked by the checksums of `Cargo.lock`: `cargoLock.lockFile`, no global hash to maintain); `cargo test` at build time; catalog built into the binary at compile time and installed for `journalctl`, with its French translation.
- Application: `python3Packages.buildPythonApplication`, `pygobject3`, `wrapGAppsHook4`, `gtk4`, `libadwaita`, `gettext` (build only); application tests (notifications, status icon, translations) at build time.
- Application texts: `bascule/common/text.py` (dates, durations, messages, English with gettext).

## 6. Standalone NixOS module `services.bascule`

The repository contains the daemon, the application, the module (`nix/module.nix`) and the tests. The module only uses NixOS options; lanzaboote is detected if imported. Supported boot loaders: **systemd-boot** (ESP only) and **lanzaboote** (GRUB and systemd-boot with XBOOTLDR refused by assertion: detection goes through `bootctl` and the check assumes the ESP). **Checked versions**: systemd 262 or later (assertion), libadwaita 1.5 or later (assertion if `ui.enable`); daemon in Rust with no dependency on the host nixpkgs other than the compiler (Rust 1.89 or later (`rust-version` of `Cargo.toml`), edition 2024; dependencies pinned by `Cargo.lock`).

```nix
imports = [ <directory>/nix/module.nix ];
services.bascule = {
  enable = true;              # daemon (+ support tool)
  ui.enable = true;           # application (default with GNOME)
  reboot = { … };             # policy (§6.1)
  support.groups = [ "…" ];
  release = { versions = [ { version = "…"; notes = [ … ]; detailsUrl = "…"; } ]; learnMore = true; allowedUrlPrefixes = [ … ]; };
};
```

| Module-specific option | Default | Role |
|---|---|---|
| `package`, `ui.package` | `callPackage` of the derivations of the directory | daemon and application packages |
| `gid` | 902 | fixed GID of the daemon group (ESP mount options), to be chosen free on the system; checked at start (event `gid-shared`) |
| `boot.loader` | `auto` | `lanzaboote` if `boot.lanzaboote.enable`, otherwise `systemd-boot` |
| `boot.tpmCheck` | `auto` | `pcrlock` if `boot.lanzaboote.measuredBoot.enable` (lanzaboote only), otherwise `none`; directory and policy taken from the lanzaboote options |
| `boot.pcrlockUnit` | `systemd-pcrlock-make-policy.service` | unit computing the policy |
| `boot.espPath` | `boot.loader.efi.efiSysMountPoint` | ESP mount point |
| `boot.espAccess` | true | adds `fmask=0137,dmask=0027,gid=<gid>` **after** the options of `fileSystems.<espPath>` (`mkAfter`); vfat applies the options in order, they replace a `umask=0077` placed before. No partition module to change. `fileSystems.<espPath>` must be declared; refused if `boot.initrd.secrets` is not empty (§3.1) |
| `ui.productName` | `system.nixos.distroName` | name shown before versions ("NixOS 2026.12.12") |
| `ui.enable` | `enable` and `services.desktopManager.gnome.enable` | Updates application; on by default with the daemon on a GNOME desktop |
| `ui.alwaysShowIcon` | false | status icon kept when nothing is pending (check, "Your computer is up to date"); false: shown only while an update waits for a restart |
| `ui.lockNotifications` | true | locked dconf database added to the `user` profile of `programs.dconf` (notifications cannot be disabled) |

The module generates: `bascule` user and group, `basculed.service` (§3.1), wake-up timer (§3.13), polkit rules (daemon, timer, support group), `/etc/bascule/config.json` (§6.1), `/etc/bascule/release.json` (§3.12), ESP mount options, dconf database for the notifications, journal catalogs (links in `/usr/local/lib/systemd/catalog/` and `bascule-catalog.service`, §3.14). It does not touch GNOME extensions: the status icon needs a StatusNotifierItem extension enabled by the host.

### 6.1 Settings

**Principle**: the settings are **typed Nix options**, written after the nixpkgs conventions (description, `example`, `defaultText`; packages through `lib.mkPackageOption`, overridable with `services.bascule.package` and `services.bascule.ui.package`); the module writes them into a single file, `/etc/bascule/config.json` (Nix store, read-only, owned by root), read by the daemon at start. Durations are written either in seconds (`604800`) or as a string with the units `s`, `min`, `h`, `d` and `w` (`"7d"`, `"1h30min"`); the module converts them to seconds, so `config.json` only holds integers. dconf is only used to lock the notifications of the application, which is a GNOME setting.

```
options services.bascule.*  ──►  /etc/bascule/config.json { daemon, ui }
                                              │
                                              ▼
                                       daemon ──(D-Bus property UiSettings)──►  application
```
- **Checks at build time**: Nix types (bounded integers, booleans, enumerations), consistency assertions (`warning-delay < max-deferral`, active hours start before end, default value of the user within `maxLength` and `latestEnd`, `absence-grace = 0 or > warning-delay`). Night active hours (start after end, crossing midnight) not supported: to add if night services use the computers. A typo in an option name makes the evaluation fail.
- **Check by the daemon** (defense in depth): unreadable file or invalid JSON → built-in defaults for the whole file; unknown key ignored, value out of range → default value for this key; event `config-invalid` in both cases. The daemon always starts: the forced restart never depends on a correct file.
- **Application**: no configuration of its own, `ui` section received over D-Bus.
- **Viewing**: `basculectl config` (effective settings), `cat /etc/bascule/config.json`, event `config` at daemon start.
- **Taking effect**: at restart (Comin, boot mode); after a `switch`, daemon restart through `restartTriggers` on this single file.
- **Security**: file in the store, not modifiable by users; the daemon reads no other source of settings.
- Kiosks: no dependency on dconf or GNOME.
- The key names of the file are those of the tables below; durations in seconds, whole hours.

**`daemon` section** (17 settings)

| File key | Type | Default | Nix option | Role |
|---|---|---|---|---|
| `max-deferral` | integer | 604800 | `reboot.maxDeferral` (`null` → 0) | delay before the forced restart, 0 = no ordinary delay (security deadline and support still applied) |
| `warning-delay` | integer | 900 | `reboot.warningDelay` | urgent phase before the time |
| `active-hours-start` | integer | 8 | `reboot.activeHours.start` if set, otherwise `reboot.activeHours.userDefault.start`; 0 when `reboot.activeHours.enable = false` | `start = end`: no active hours |
| `active-hours-end` | integer | 18 | `reboot.activeHours.end` if set, otherwise `reboot.activeHours.userDefault.end`; 0 without active hours | |
| `active-hours-user` | boolean | false | true when `reboot.activeHours.start` and `end` are `null` (module default) and active hours are enabled | the two keys above are then a default value that the user may change (§3.4.1) |
| `active-hours-max-length` | integer | 18 | `reboot.activeHours.maxLength` | longest active hours a user may choose |
| `active-hours-latest-end` | integer | 22 | `reboot.activeHours.latestEnd` | latest end a user may choose; wake-up time of desktops in that case (§3.13) |
| `allow-user-schedule` | boolean | true | `reboot.allowUserSchedule` | scheduling methods allowed |
| `opportunistic-enabled` | boolean | true | `reboot.night.enable` | §3.7 |
| `opportunistic-random-delay` | integer | 1800 | `reboot.night.randomDelay` | spread over the fleet |
| `absence-grace` | integer | 14400 | `reboot.absenceGrace` | §3.8, 0 = disabled |
| `enforce` | boolean | true | `reboot.enforce` | false = observation mode (§3.9) |
| `boot-check` | boolean | true | `boot.checkBeforeRestart` | bootability check (§3.10), to disable only for troubleshooting |
| `max-extension` | integer | 1209600 | `support.maxExtension` | maximum extension (14 d) |
| `wake-desktops` | boolean | true | `reboot.night.wakeDesktops` | desktop wake-up (§3.13) |
| `kiosk-user` | text or `null` | `null` | `reboot.night.kioskUser` (Unix name pattern) | auto-login account of a kiosk (§3.15) |
| `allowed-url-prefixes` | list of texts | `[]` | `release.allowedUrlPrefixes` | allowed prefixes for "Learn more" (§3.12) |

**`ui` section** (2 settings, passed on to the application)

| File key | Type | Default | Nix option | Role |
|---|---|---|---|---|
| `reminder-interval` | integer | 3600 | `ui.reminderInterval` | reminders of the last 24 h and of the grace period |
| `product-name` | text (40 char.) | `""` | `ui.productName` (default `system.nixos.distroName`) | name shown before versions |
| `always-show-icon` | boolean | false | `ui.alwaysShowIcon` | status icon kept when nothing is pending |

**`system` section** (derived from the computer configuration, not from the policy)

| File key | Daemon default | Origin in the module |
|---|---|---|
| `esp-path` | `/boot` | `boot.espPath` |
| `boot-loader` | `systemd-boot` | `boot.loader` (`lanzaboote` or `systemd-boot`) |
| `tpm-check` | `none` | `boot.tpmCheck` (`pcrlock` refused outside lanzaboote) |
| `pcrlock-dir`, `pcrlock-policy` | `/var/lib/pcrlock.d`, `/var/lib/systemd/pcrlock.json` | options `boot.lanzaboote.measuredBoot.*` |
| `pcrlock-unit` | `systemd-pcrlock-make-policy.service` | `boot.pcrlockUnit` |

**Split**: the file holds each **policy setting**, that is what an administrator has a reason to change. Technical details, format limits and security protections are **constants** of the code, documented here; changing them requires a new version of the package.

| Constant | Value | Reason |
|---|---|---|
| Lower bound of the scheduling window | `warning-delay` | a schedule always leaves the full notice |
| Refusal to schedule or cancel with another session open | always | security rule; must not be weakened |
| Rate limit (scheduling, support) | 10 calls per minute and per UID | internal protection |
| Night restart: computer quiet for | 10 min | technical detail |
| Night restart: margin before active hours | 15 min | technical detail |
| "Long" sleep opening the grace period | 24 h | the duration of the grace remains adjustable (`absence-grace`) |
| Periodic check | 5 min | only detection of new generations |
| What's new: number and length | 10 versions written in `release.json` (256 KiB at most); 10 notes per version; title 300 bytes, description 1,000 bytes | format of `release.json`, also enforced by the type of the Nix option; the configuration may keep a longer log |
| History size | 20 entries | |
| Switch to frequent reminders | 24 h before `RebootAt` | |
| Reminders before the last 24 h | every 4 h | |
| Scheduling shortcuts | in 1 hour, tonight at the end of active hours, tomorrow 12:30 | |
| Locked session blocking the night restart | always | |
| Target source | default boot loader entry, no fallback | `bootctl` failing: nothing pending for this pass |
| "Your computer is up to date", status icon | always, when the application is installed | |
| Future detection date tolerated | now + 1 h | beyond, brought back to now (§3.2) |
| `target-boot-failed` suspensions | 1 per computer and per 30 days | beyond, the deadline applies |
| Form of the support reason | ticket number only (`^[A-Z]{2,5}-?[0-9]{3,10}$`) | no personal data in the journal (§9.1) |
| Set-aside state file | 1 per type | |
| Displayed version (`release.json`) | 32 characters | |
| Check before the time (bootability, system account inhibitors) | 10 min before | last check before logind carries it out |
| Postponement if a system account holds a block inhibitor | 30 min, twice at most | do not interrupt a firmware update |
| GID of the `bascule` group | 902 | used in the ESP mount; uniqueness checked by NixOS |
| Floor once the urgent phase has started | 2 min | repeated sleep no longer pushes the restart back |
| Clock gap reported | 1 h | event `clock-jump` |
| Subprocess: duration, output, image size | 30 s, 1 MB, 512 MB | parsers exposed to the ESP |
| PE section read, release file | 64 KiB each | untrusted inputs bounded |
| Scheduling window without a deadline (`max-deferral = 0`) | 7 days | no endless schedule |
| Random delay ignored after a wake-up from sleep | for 10 min | |
| Confirmation at shutdown | 1 min before to 5 min after the scheduled time | a later shutdown is not the daemon's (§3.2) |
| Expired reboot-soon request | 10 min after its time | the restart did not happen: back to the policy time |
| Reading of the sessions (logind) | 4 s for all sessions | the loop stays free for the sleep and shutdown signals (5 s logind limit) |
| Validity of a night restart request | 5 min | no new request during this delay; beyond, a shutdown is no longer confirmed as its own (§3.2) |
| Support: extensions per deadline, `reboot-soon` per computer | 1, 1 per hour | limits abuse of the role |
| Generations kept in the `targets` section | 5 (the oldest) | |
| D-Bus and polkit names, paths, `state.json` format, target validation pattern | — | |

`ui.enable` and `support.groups` remain Nix-only options (installation, polkit rule). Notes, link and security deadline are version data (`release.json`), not computer settings. Daemon settings are per computer.
