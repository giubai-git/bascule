# Bascule

[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/giubai-git/bascule/badge)](https://scorecard.dev/viewer/?uri=github.com/giubai-git/bascule)

**Bascule restarts NixOS computers after an update, at a time that suits the people who use them.**

A NixOS computer can install an update on its own, but the new version only takes effect after a restart. On a fleet of shared computers, few people restart on their own, so updates, security fixes included, can wait for weeks.

Bascule works like Windows Update. It tells people that an update is ready and what is new in it. They choose when to restart. If they wait too long, the computer restarts by itself at the deadline, never during working hours and always after a warning.

<p align="center">
  <img src="docs/screenshots/pending.en.png" width="440" alt="The Updates window: Restart required. NixOS 2026.12 is installed, automatic restart Friday, December 18 at 18:00 (in 4 days). Buttons Restart now and Schedule. What's new, grouped into New features, Improvements and Fixes, each note with a short explanation. Active hours 8:00 to 18:00, which the user can change, link to the update history.">
</p>

## What people see

When an update is ready, the **Updates** application tells the person with notifications and an icon in the top bar. A click opens its window:

- **Restart required**: the date of the automatic restart, and what is new in the version, grouped by category (new features, improvements, fixes…), each with its explanation and, if there is one, a link to learn more.
- **Schedule…**: pick a time that suits the person, up to the deadline, in two clicks (*In 1 hour*, *Tonight*, *Tomorrow 12:30*, or any day and time).
- **Shutting down is enough**: an update installed during the day applies when the computer is switched on the next morning.
- **Update history**: the versions installed on the computer, with their notes.

Until the restart:

- **A status icon** in the top bar, as long as an update is waiting. Hovering over it shows the time of the restart; its menu offers *Restart now*, *Schedule…* and *Open Updates*. It changes look on the last day, then in the last minutes.
- **Reminders** (notifications) with *Restart*, *Schedule* and *Later* buttons: every 4 hours, then every hour during the last day (an interval the administrator can change). Once a restart is scheduled, a single notification confirms the time, and the reminders stop.
- **Last warning**: 15 minutes (by default) before an automatic restart, an urgent notification asks the person to save their work; a last one comes 1 minute before.
- **After the restart**, a notification says that the computer is up to date and lists what's new.

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/schedule.en.png" width="260" alt="Schedule the restart dialog: at the latest Friday, December 18 at 18:00. Shortcuts In 1 hour, Tonight 18:00, Tomorrow 12:30; day and time fields; Cancel and Schedule buttons."><br><sub>Choosing the time</sub></td>
    <td align="center"><img src="docs/screenshots/urgent.en.png" width="260" alt="The Updates window shortly before the deadline: automatic restart today at 10:22 (in 10 minutes), only the Restart now button remains."><br><sub>10 minutes before the deadline</sub></td>
    <td align="center"><img src="docs/screenshots/history.en.png" width="260" alt="Update history: NixOS 2026.11 scheduled, 2026.10 night restart, 2026.09 manual restart, with their dates."><br><sub>Update history</sub></td>
    <td align="center"><img src="docs/screenshots/hours.en.png" width="260" alt="Active hours dialog: the computer never restarts automatically during these hours, at most 18 hours, ending at 22:00 at the latest. Start 8:00, End 18:00; Restore the default button; Cancel and Save buttons."><br><sub>Active hours chosen by the user</sub></td>
  </tr>
</table>

The application only informs: closing it does not prevent the restart. It follows the language of the computer (English, or French).

## What administrators get

- **A deadline you set**, for example 7 days after the update, earlier for a security fix.
- **Active hours** (for example 8:00 to 18:00): never an automatic restart during them.
- **Night restarts** of computers that nobody is using, so that most updates go unnoticed.
- **No surprise for someone back from leave**: a grace period after a long absence.
- **Safety first**: before forcing a restart, Bascule checks that the new version can start. If a computer fails to start it, Bascule stops forcing restarts on that computer and tells its user to contact support.
- **A pilot mode** (observation): reminders only, no forced restart, while you check the behavior on a few computers.
- **A tool for support**: postpone the deadline of one computer, or ask for a quick restart, by ticket number.
- **Everything in the system journal**, ready for your monitoring tools.
- **Nothing sent over the network**, no personal data kept outside the computer.

## Requirements

- NixOS on UEFI, started with **systemd-boot** or **lanzaboote** (GRUB is not supported).
- nixpkgs 26.11 or later (systemd 262, libadwaita 1.5).
- For the application: the GNOME desktop. The status icon needs an AppIndicator extension. Without a desktop (servers, kiosks), Bascule works without an interface.

Precise conditions (ESP, XBOOTLDR, disk encryption bound to the TPM) are listed in [Technical details](#technical-details).

## Installation

With flakes:

```nix
{
  inputs.bascule.url = "github:giubai-git/bascule";
  outputs = { nixpkgs, bascule, ... }: {
    nixosConfigurations.desktop = nixpkgs.lib.nixosSystem {
      modules = [ bascule.nixosModules.bascule ./configuration.nix ];
    };
  };
}
```

Without flakes ([npins](https://github.com/andir/npins), niv):

```sh
npins add github giubai-git bascule --branch main
```

```nix
{ sources, ... }:
{
  imports = [ (import sources.bascule).nixosModules.bascule ];
}
```

## Configuration

```nix
services.bascule = {
  enable = true;
  ui.enable = true;                              # the Updates application (default with GNOME)
  reboot = {
    maxDeferral = "7d";                          # forced restart 7 days after the update (or seconds)
    activeHours = { start = 8; end = 18; };      # imposed; unset: 8-18, changeable by the user
    enforce = false;                             # pilot mode to begin with
  };
  support.groups = [ "desktop-support" ];        # members can use basculectl extend / reboot-soon
  release = {                                    # shown in the window
    versions = [                                 # version log, newest first
      {
        version = "2026.12";
        notes = [
          "New wallpaper."                       # short form: a title
          {
            title = "Teams meeting links";
            description = "A meeting link received by e-mail now opens in Teams.";
            category = "improvement";            # new, improvement, fix, security or removed
            url = "https://intranet.example.org/whats-new/teams";
          }
        ];
        detailsUrl = "https://intranet.example.org/whats-new/2026.12";
      }
      { version = "2026.11"; notes = [ "Firefox 140" ]; }
    ];
    allowedUrlPrefixes = [ "https://intranet.example.org/" ];
    learnMore = true;                            # false: no "Learn more" button at all
  };
};
```

To announce what's new, add a version at the top of `versions`: a generation built without changing the list (a fix, a technical update) announces nothing, and the versions of a generation never booted are announced with the next one. The whole log can stay in the configuration; the 10 most recent versions are written in each generation. Up to 10 notes per version, each a plain title or a title with a description, a category and its own "Learn more" link; the window groups them by category. Write them in the language of the users: they are shown as written, as plain text, and links are only accepted in `url` and `detailsUrl`, within the allowed prefixes. `learnMore = false` removes every "Learn more" button, for example on computers without access to the intranet. All options and their defaults are described in [`nix/module.nix`](nix/module.nix). A configuration that would be unsupported or dangerous is refused when the system is built.

## Technical details

### Components

- **`basculed` daemon** (Rust, unprivileged system user, about 8 MB of memory): detects the pending generation with `bootctl`, computes the deadline (active hours, security deadline, grace period after an absence), and schedules the restart with logind, which carries it out even if the daemon stops. It checks that the new generation can boot (image, kernel, initrd; TPM policy with lanzaboote), restarts idle computers at night, and has an observation mode for a pilot.
- **Updates application** (Python, GTK 4, libadwaita): window, progressive reminders, urgent alert 15 min before, status icon, scheduling, history, what's new.
- **`basculectl`** (Rust): status, history and settings (text or JSON); extension and quick restart for a support group.
- **D-Bus interface** `fr.giubai.Bascule1`, with permissions limited by polkit. It is the contract between the daemon and the application.

Typical configurations (pilot, office desktops, kiosk, security update, daemon only): [`docs/configurations.md`](docs/configurations.md).

Full specification: [`docs/specification.md`](docs/specification.md) (index, split by subject). Tour of the code: [`ARCHITECTURE.md`](ARCHITECTURE.md).

### Precise requirements

- systemd-boot with the ESP only (no XBOOTLDR), or lanzaboote.
- ESP declared in `fileSystems`; no `boot.initrd.secrets` if the module makes the ESP readable (option `boot.espAccess`, enabled by default).
- Disk encrypted and bound to the TPM without lanzaboote: no TPM check is possible, keep `reboot.enforce = false`.

### Languages

The application, its `.desktop` file, AppStream metadata, polkit messages, the journal catalog (`journalctl -x`) and `basculectl` are in English, with a French translation chosen from the session language (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`). Daemon journal messages and the specification are in English only. To add a language: see [`CONTRIBUTING.md`](CONTRIBUTING.md).

### Security

The daemon has neither root rights nor capabilities: polkit only grants it the scheduling of a restart, delay inhibitors for sleep and shutdown, and starting its wake-up timer. Settings come from a single file in the Nix store; release notes are shown as plain text; links are limited to the allowed prefixes. Details: specification, §9. To report a vulnerability: [`SECURITY.md`](SECURITY.md).

### Personal data

Bascule keeps no personal data outside the computer and sends nothing over the network. The system journal records the UID of the person who schedules or cancels a restart, and the UID and ticket number of support actions; the support reason is a ticket number only, so no name can reach the journal. The update history and the per-user state file contain no personal data. The journal retention period is set by the host (`MaxRetentionSec` of journald): choose it with your data protection officer. Details for the register of processing activities: specification, §9.1.

### Accessibility

The application uses standard GTK 4 and libadwaita widgets: everything works with the keyboard, the screen reader (Orca) gets a name for every field, information never relies on color alone, and the high contrast and large text settings apply. Reference: EN 301 549, chapter 11 (software). See the specification, §4.2.

## How this project is made

All the code, tests and documentation of Bascule were written by an AI, Claude (Anthropic), from the specifications and decisions of Anthony Bailly, who reviews every change, tests it on real machines, and signs and merges every commit. The tests, fuzzing, mutation testing and CI audits exist partly for that reason. Details: [`AI.md`](AI.md).

## Contributing

Building, tests, translations, screenshots and the release process: [`CONTRIBUTING.md`](CONTRIBUTING.md). Changes between versions: [`CHANGELOG.md`](CHANGELOG.md).

## License

GNU GPL version 3 or any later version (`GPL-3.0-or-later`), © 2026 Anthony Bailly. See [`LICENSE`](LICENSE). The licenses of the Rust crates built into the binaries are in [`THIRD-PARTY-LICENSES`](THIRD-PARTY-LICENSES), installed with the package in `share/doc/bascule`.
