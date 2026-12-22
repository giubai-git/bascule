# Bascule specification — The Updates application

Part of the [specification](../specification.md); section numbers (§) are shared by every part.

## 4. Updates application (session)

GTK 4 + libadwaita, `Adw.Application`, identifier `fr.giubai.Bascule`, displayed name "Updates" ("Mises à jour" in French), `DBusActivatable=true`, visible in the application grid. The texts quoted below are the English ones; §4.7 describes the translation.

### 4.1 Start

- Launched at login without a window (`/etc/xdg/autostart/fr.giubai.Bascule.desktop`, `Exec=bascule --gapplication-service`, `OnlyShowIn=GNOME;`).
- **Sessions concerned**: the application asks logind for the graphical session of the user (`GetUser(uid)` → `Display` property → `Class`) and stops if the class is not `user` (the login screen has class `greeter`). No UID bound and no dependency on the UID range of a directory. To check in a VM: reading `Display` from an application placed under `user@.service`.
- **No configuration of its own**: its only setting (reminder frequency) comes from the `UiSettings` D-Bus property of the daemon, read again at each `PropertiesChanged`. A single source.
- Notification or icon clicked while it is closed: started again by D-Bus, the window opens.
- **Accepted limit**: the user can disable the autostart (GNOME Tweaks). Icon and notifications then disappear until it is opened manually; the forced restart, decided by the daemon, is not affected.

### 4.1bis Anti-phishing rule

GNOME Shell does not check the identifier announced by an application installed outside Flatpak: a malicious program in the session can show a notification that seems to come from "Updates". Design rule, recalled in the guided tour and in the support procedure: **the application never asks for a password, a code or a recovery key, and opens no link outside the allowed prefixes** (`detailsUrl`, §3.12; in practice the organization's intranet). Any notification that does so is fraudulent. Accepted residual risk.

### 4.2 Updates window

```
┌ Updates ───────────────────────────────────────────────┐
│        ⟳  Restart required                             │
│  NixOS 2026.12.12 is installed. Automatic restart       │
│  Thursday, December 18 at 18:00 (in 3 days).            │
│  You can also shut down your computer at the end of     │
│  the day: the update will apply at the next start.      │
│  [ Restart now ]  [ Schedule… ]                         │
│  What's new                                Learn more   │
│  Improvements                                           │
│   Teams meeting links                                ↗  │
│   A meeting link received by e-mail now opens …         │
│  Active hours: 8:00 – 18:00  (You can change them)   ›  │
│  Update history                                      ›  │
└─────────────────────────────────────────────────────────┘
```
- **"Shutting down is enough"**: the pending generation is the default boot entry, so a shutdown followed by a start applies it like a restart. In the normal phase, the window says so under the deadline (discreet text); not in the urgent phase (time is short) nor when suspended (booting the target failed). No "Shut down" button: shutting down stays GNOME's. A shutdown by the user is recorded as a manual restart (`user`) in the history.
- Nothing pending: "Your computer is up to date", installed version, history.
- "Schedule…": `Adw.Dialog`, shortcuts (constant: in 1 hour, tonight at the end of active hours, tomorrow 12:30) + day (today → deadline day) and time (15 min steps) bounded by `ScheduleWindow`; daemon errors shown as a translated text chosen from the error name (`Adw.Toast`); "Cancel schedule" if scheduled. Day, hour and minutes fields have accessible names ("Day", "Hour", "Minutes"); Enter schedules (default button).
- **Accessibility** (reference: EN 301 549, chapter 11, software): every action reachable from the keyboard; information never carried by color alone (each state icon has a badge of its own shape: star, check, clock, dot, disc with "!", pause; doubled by the tooltip and the notifications); libadwaita widgets (high contrast, large text, dark style); decorative icons hidden from screen readers (`PRESENTATION` role); plain text. The forced restart is a time limit required for security, made up for by several days of notice, progressive reminders, free scheduling and the support extension: to be written in an accessibility statement if the organization publishes one.
- "Restart now": `org.gnome.SessionManager.Reboot` (GNOME end-of-session dialog).
- Notes shown as passed on by the daemon (cleaned by Nix and the daemon), **as plain text** (rows without markup): title, description under it, a "Learn more" button (icon, accessible name "Learn more: <title>") when the note has a link. Notes without a category first, then one group per category (New features, Improvements, Fixes, Security, Removed); the "Learn more" of the version stays next to the "What's new" heading. The history shows the notes of each entry (§3.6) the same way, without groups; an entry without notes is a plain row, not expandable.
- **Active hours** row: hours of `ActiveHours`. Set by the administrator: subtitle "Set by the IT department", not activatable. Left to the user (`UiSettings`, `active-hours-user`, §3.4.1): subtitle "You can change them", activatable; it opens an `Adw.Dialog` with the start and the end (lists of whole hours, the end bounded by `active-hours-latest-end`; accessible names "Start" and "End"), the limits in plain words, "Restore the default (8:00 – 18:00)", Cancel and Save. Save is unavailable, with the reason shown, while the hours are not allowed (end before start, longer than `active-hours-max-length`); refusals of the daemon shown as a translated text (`Adw.Toast`).
- "Schedule…" hidden when `ScheduleWindow = (0, 0)` (less than `warning-delay` before the deadline).
- **Main menu** (header bar): "About Updates", an `Adw.AboutDialog` with the version, the copyright, the license (GNU GPL v3 or later, with its text and the absence of warranty) and the links to the repository and its issues: the "Appropriate Legal Notices" of the GPL v3 (§0 and §5 d). `basculectl --version` shows the same notices.

### 4.3 Notifications (`Gio.Notification`, GNOME Shell `org.gtk.Notifications` interface)

| When | Priority | Text | Buttons |
|---|---|---|---|
| New pending update, then progressive reminders (§4.3.1) | high | "Restart required — Automatic restart Thursday, December 18 at 18:00. Shutting down at the end of the day also works." | Restart · Schedule · Later |
| Scheduled | normal, once | "Restart scheduled today at 18:00." | Change |
| New update during a schedule | normal | "A new update will be applied at the restart scheduled today at 18:00." | Show |
| Grace period granted | high, then every `reminder-interval` (1 h) | "Overdue update — Your computer will restart today at 13:10. Shutting down at the end of the day also works." | Restart · Schedule |
| H − `warning-delay` (15 min, `urgent` phase) and H − 1 min | urgent (shown even in Do Not Disturb) | "Restart in 15 minutes. Save your work." | Restart now |
| After the restart | normal | "Your computer is up to date — 2 new features: …" | Show what's new |
| Postponed for a system account inhibitor (§3.5) | normal, replaces the urgent notification | "Restart postponed to 15:30." | — |

**One notification per type, replaced and not stacked**: fixed identifiers (`reboot-reminder`, `reboot-scheduled`, `reboot-grace`, `reboot-urgent`, `reboot-suspended`, `up-to-date`); each reminder replaces the previous one in the notification list.

Observation mode: texts "Restart recommended before …", with no urgent notification. Security deadline: title "Security update". Release file with `detailsUrl`: "Learn more" button.

#### 4.3.1 Progressive reminders

| Time left before `RebootAt` | Reminder | Priority |
|---|---|---|
| more than 24 h (constant) | every 4 h (constant) | high |
| less than 24 h | every `reminder-interval` (1 h); icon in `NeedsAttention` | high |
| less than `warning-delay` (15 min), then 1 min | urgent notification | urgent (shown in Do Not Disturb) |

Buttons = application actions (`app.restart`, `app.schedule`, `app.show`, `app.details`): they work with the application closed (D-Bus activation). Notifications locked by dconf (§6).

### 4.4 Final notice

No countdown window: the final notice relies on the urgent notification at H − `warning-delay` and at H − 1 min (shown even in Do Not Disturb), and on the icon tooltip ("Restart in 14 minutes"). The exact time is in the notification and in the Updates window.

### 4.5 "Your computer is up to date"

One line per user: **version** (`release.json`, §3.12) of the last announced version, in `~/.local/state/bascule/last-version`.
- At login: version of the booted generation (current entry of `GetHistory`) different **and** notes not empty → notification; file updated when it is closed. A technical generation (same version) therefore triggers nothing, even for a user who had not logged in since.
- Different without notes → file updated without notification.
- File missing (new account, first launch) → version recorded without notification.

### 4.6 Status icon (StatusNotifierItem)

| State | `Status` | Icon | Tooltip |
|---|---|---|---|
| Nothing pending | `Passive` (hidden); with `ui.alwaysShowIcon`: `Active` | — ; with the option: `fr.giubai.Bascule-uptodate-symbolic` (check, `success`) | — ; with the option: "Your computer is up to date", menu: state · "Open Updates" |
| Normal phase, more than 24 h | `Active` | `fr.giubai.Bascule-symbolic` (eight-pointed star, foreground) | "Automatic restart Thursday, December 18 at 18:00" |
| Restart scheduled by the user, more than 24 h | `Active` | `fr.giubai.Bascule-scheduled-symbolic` (clock, `success`) | "Restart scheduled …" |
| Less than 24 h | `NeedsAttention` | `fr.giubai.Bascule-soon-symbolic` (dot, `warning`) | "Automatic restart today at 18:00" (or "Restart scheduled …") |
| Grace period | `NeedsAttention` | `fr.giubai.Bascule-soon-symbolic` | "Overdue update: restart at 13:10" |
| Urgent phase | `NeedsAttention` | `fr.giubai.Bascule-urgent-symbolic` (red disc with "!", `error`) | "Restart in 14 minutes" |
| Suspended (`Phase = suspended`) | `Active` | `fr.giubai.Bascule-paused-symbolic` (pause) | "Update suspended"; menu without "Schedule…" (and without "Restart now" for `target-boot-failed`) |

Menu: state · "Restart now" · "Schedule…" · "Open Updates". Click: opens the window. No "Quit" entry.
**State icons** (`data/app/icons/`, symbolic 16 × 16, recolored by the theme): the restart arrow, plus at the bottom right a badge that tells the state by its **shape**, and by a color class that tells a **level**, never a hue: the theme chooses the hue of each class (GNOME Shell draws the top bar with the palette of St, whose `warning` is orange; GTK uses an amber), so no state may depend on a given hue. The badge rises with the urgency: eight-pointed star (update pending, foreground: no alert yet), clock (scheduled, class `success`), dot (less than 24 h or grace period, class `warning`), disc with "!" cut out (urgent, class `error`; the dot of the previous state, marked, so the "!" alone tells the two apart without color), pause (suspended, panel color), check in a disc (up to date, class `success`, used by the window). The badge is cut out of the arrow, which stays whole (arrowhead included). Files in the symbolic icon format of GTK (read by its own parser since GTK 4.20): filled `<path>` elements only, colored by their class, no mask, stroke or `<polygon>`; generated by `tools/symbolic_icons.py` (skia-pathops), which turns the strokes into outlines and computes the cut-outs; `tests/app/test_icons.py` checks the format. One function (`tray.state_icon`) chooses the icon for the status icon and for the 64 px icon at the top of the window, dimmed except for the dot and the disc with "!". Installed by the package (`share/icons/hicolor/symbolic/apps`). Implementation: `app/tray.py` (about 280 lines: `org.kde.StatusNotifierWatcher`, `org.kde.StatusNotifierItem`, `com.canonical.dbusmenu` through `Gio.DBusConnection.register_object`; libayatana-appindicator depends on GTK 3). Without a watcher (extension missing): application without an icon, notifications intact. The extension is to be enabled by the host: the module does not touch the list of GNOME extensions.

### 4.7 Languages

- **Main language**: English for the code, comments, Nix options and assertions, D-Bus error messages, journal messages, `--help` of `basculectl` and documentation (`README.md`, this specification).
- **Application**: every displayed text goes through gettext (`bascule/common/i18n.py`, domain `bascule`; `_()` and `ngettext()` resolved at call time). Catalogs: `po/bascule.pot` (template), `po/<lang>.po`, list `po/LINGUAS` (today `fr`); source files with texts to translate: `po/POTFILES.in`; compiled with `msgfmt --check` by the package into `share/locale/<lang>/LC_MESSAGES/bascule.mo`. Lookup directory: `BASCULE_LOCALEDIR` (tests), otherwise `share/locale` of the package. Language chosen by gettext from the session (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`); English when nothing matches. Dates (`text.py`) are built from translated day and month names and translated formats: "Friday, December 18 at 18:00", French "vendredi 18 décembre à 18:00"; durations with plural forms; hour ranges "8:00 – 18:00", French "8 h – 18 h". Daemon errors are mapped by name to translated texts (`text.daemon_error`); the daemon message is only a fallback for an unknown name. Technical messages of the application (bus unavailable, history unreadable, time zone fallback) go to standard error, hence to the journal of the user session, in English, at the level set by `BASCULE_LOG_LEVEL` (default `WARNING`).
- **Desktop files, AppStream metadata, polkit**: English with `[fr]` keys and `xml:lang="fr"` elements, validated at build time.
- **Journal catalog**: `bascule.catalog` (English) and `bascule.fr.catalog` (French), §3.14.
- **`basculectl`**: English, French when the locale is French (§3.11).
- **English only**: the documentation (README, specification, contributing guide), its screenshots, code comments and the repository tooling.
- **Not translated**: release notes (written by the administrator in the language of the users, §3.12), journal `MESSAGE` fields and structured fields, `--json` outputs, D-Bus names and values.
- **Updating the catalogs** after a change of texts:
  ```sh
  xgettext --language=Python --keyword=_ --keyword=ngettext:1,2 --add-comments=Translators \
    --from-code=UTF-8 --package-name=bascule --package-version=0.7.0 \
    --msgid-bugs-address=https://github.com/giubai-git/bascule/issues -o po/bascule.pot --files-from=po/POTFILES.in
  msgmerge -U po/fr.po po/bascule.pot
  ```
  `tests/app/test_i18n.py` checks that every text of the sources has a French translation with the same placeholders, that no translation is obsolete, that `po/POTFILES.in` lists every file with texts, and a sample of French and English renderings. Adding a language: `po/<lang>.po` and a line in `po/LINGUAS`.
