# Bascule specification — Security

Part of the [specification](../specification.md); section numbers (§) are shared by every part.

## 9. Security — summary

| Threat | Countermeasure |
|---|---|
| User preventing the restart | decision by the system daemon, execution by logind; application not needed |
| User choosing active hours that avoid every restart | hours left to the user only when the administrator does not set them; at most 18 hours, ending by 22:00 (settings), checked by the daemon: a restart window remains every day; forced restart only waits for their end; polkit action of its own, active local session only, other session refused; logged (`active-hours-changed`) |
| Successive deployments pushing the deadline back | deadline set by the oldest pending generation; security deadline kept |
| User influencing the daemon settings | single file in the Nix store, read-only, owned by root; no other source of settings |
| Abusive D-Bus calls | polkit (active local session), other session refused, rate limit, time validation; reads (properties, `GetHistory`) served outside the loop |
| Forged boot path | strict validation of `init=`, reading limited to two files of the store; entry image validated before any read (under the ESP, no `.` or `..`, real path under the ESP) |
| Compromised daemon | **unprivileged system user**: no capability, no reading of root files, no unit creation; polkit permissions limited to scheduling or cancelling a restart, sleep delay inhibitor, starting or stopping the wake-up timer. At worst: a restart with the logind notice |
| Frozen or stopped daemon | watchdog, restarts without giving up; a schedule made is carried out by logind even with the daemon stopped |
| Restart during a firmware update | inhibitor check 10 min before, postponed by 30 min (twice); night restart through `RebootWithFlags(0)`, which honors inhibitors |
| Restart without notice | notice floor in the single computation; no timer in the past; timer stopped if the bootability check fails |
| Booby-trapped version content | plain text everywhere; link validated again by the daemon; no note containing a link (GNOME Shell would make the link clickable) |
| Forced restart to a generation that does not boot | bootability check (image, kernel, initrd, TPM) before any restart decided by the daemon; `target-boot-failed` suspension after an unsuccessful attempt (no loop); observation mode for the pilot |
| Abuse of support functions | dedicated, restricted group, validated name, required reason, logging, one extension per deadline (capped, forward only), `reboot-soon` once per hour |
| Staying on an old generation through the boot menu | first detection of the target persistent; deadline never reset; event `booted-older-generation`; boot menu kept |
| Postponing by repeated sleeps | full floor only once per deadline, then 2 min |
| Clock moved back or ahead (unauthenticated NTP) | deadlines measured on the monotonic clock during a boot; future detection date brought back to now; `clock-jump`; active hours depend on the local time: authenticated time recommended for the fleet |
| Computer stuck at the LUKS recovery key prompt | TPM check blocking for `enforce = true` in production |
| Fake "Updates" notification | the application never asks for a secret; rule communicated to the users |
| Image damaged after its installation (signature, hash) | not checked by the daemon: refused by the firmware at boot; `target-boot-failed` suspension afterwards, no loop |
| Exposed parsers (ESP) | `bootctl` only, run without privileges; bounded PE reader in Rust (memory-safe); time limits, maximum sizes, empty environment |
| Secrets read on the ESP | ESP reading refused by assertion if `boot.initrd.secrets` is not empty; daemon GID checked at start (`gid-shared`) |
| Module used on an unsupported system | assertions: boot loader (GRUB, XBOOTLDR), systemd and libadwaita versions |
| ESP random seed readable by the daemon group | hidden from the daemon by its unit (`InaccessiblePaths`) |
| Deliberate choice of an old generation after a forced restart | suspension only after a confirmed restart by the daemon, one per computer and per 30 days; visible (journal, `basculectl status`, notification); lifted by support |
| Link of the release file to an external site | allowed prefixes (none by default), checked by Nix and by the daemon |
| Member removed from the support group | depends on the directory cache (NSS); emergency removal by a generation |
| Misleading text in the notes (Unicode) | control, direction override and invisible characters removed |
| Personal data in support reasons | reason limited to a ticket number |
| Daemon code | memory-safe Rust (`unsafe` forbidden); abort on panic; `MemoryDenyWriteExecute`; dependencies pinned by `Cargo.lock` |
| Forgeable journal | fixed `MESSAGE`, caller values in dedicated fields |
| Information exposed to other accounts | no user name in the properties; system journal |
| Translations | catalogs compiled at build time from the repository, read-only in the store; texts shown as plain text; placeholders checked by a test |
| Personal data in the journal | UID and ticket number only, nothing sent off the computer; retention set by the host (§9.1) |

Out of this component, by design: local administrators (sudo) can stop the daemon, cancel the schedule (`shutdown -c`) or change the ESP (traceability through system auditing); the actions of the application, `Schedule` and `CancelSchedule`, can be triggered by any process of the active user's session, without elevation or interaction (polkit `allow_active`): a malicious program in the session can schedule a restart within the window or cancel a schedule (accepted risk: the user can already restart the computer; the deadline is never pushed back). The journal contains UIDs and support ticket numbers: retention period to be set by the organization (§9.1).

**Procedures to write** (by the organization): during a remote intervention through a tool that does not open a logind session, take a block inhibitor on shutdown (`systemd-inhibit --what=shutdown --mode=block`), honored by the night restart and by the check 10 min before the time; emergency removal of a support member (generation that changes the group); reasons limited to the ticket number.

### 9.1 Personal data

| Data | Where | Who can read it | Personal |
|---|---|---|---|
| UID of the caller (events `scheduled`, `schedule-cancelled`, `schedule-refused`, `active-hours-changed`, `active-hours-refused`, `extended`, `reboot-soon`, `support-refused`) | system journal | root and the groups allowed to read the system journal | yes (indirect identifier) |
| Support reason: ticket number only (§3.11) | system journal | same | no in itself (links to a ticket) |
| Update history (date, generation, version, technical reason; notes read from the booted generation) | `/var/lib/bascule/history.json`, `GetHistory` | every account of the computer | no |
| Last announced version | `~/.local/state/bascule/last-version` (per user, XDG state directory) | the user | no |

- **Purpose**: traceability of the actions on the restart (scheduling, support actions) and security of the fleet. No other use.
- **No transfer**: nothing leaves the computer (`PrivateNetwork = true`, no telemetry); no user name on D-Bus.
- **Retention**: the journal of the host; systemd only limits its size by default. The host sets a duration (`MaxRetentionSec` of journald); the CNIL recommends a rolling period of six months to one year for this kind of journal.
- **Information**: the organization records the processing in its register and informs the users (for example in the IT charter). This table is the description to reuse.
