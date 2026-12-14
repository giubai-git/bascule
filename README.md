# Reprise

*English · [Français](README.fr.md)*

Restart after an update for NixOS, in the manner of Windows Update: when a new generation is ready to boot (installed by Comin, `nixos-rebuild boot` or anything else), Reprise tells the user, lets them schedule the restart, then forces it after a delay, outside active hours, with a notice. It also presents what's new in the version.

The user interface is in English, with a French translation chosen from the computer's language.

## How it works

- **`reprised` daemon** (Rust, unprivileged system user, about 8 MB of memory): detects the pending generation with `bootctl`, computes the deadline (active hours, security deadline, grace period after an absence), and schedules the restart with logind, which carries it out even if the daemon stops. It checks that the new generation can boot (image, kernel, initrd; TPM policy with lanzaboote), restarts idle computers at night, and has an observation mode for a pilot.
- **Updates application** (Python, GTK 4, libadwaita): window, progressive reminders, urgent alert 15 min before, status icon, scheduling, history, what's new. It decides nothing: closing it does not prevent the restart.
- **`reprisectl`** (Rust): status, history and settings (text or JSON); extension and quick restart for a support group.
- **D-Bus interface** `fr.giubai.Reprise1`, with permissions limited by polkit.

Full specification: [`docs/specification.md`](docs/specification.md).

## Requirements

- NixOS on UEFI with **systemd-boot** (ESP only, no XBOOTLDR) or **lanzaboote**. GRUB is not supported.
- systemd 262 or later; libadwaita 1.5 or later for the application (nixpkgs 26.11).
- ESP declared in `fileSystems`; no `boot.initrd.secrets` if the module makes the ESP readable (option `boot.espAccess`, enabled by default).
- Application: GNOME, with a StatusNotifierItem (AppIndicator) extension for the status icon. The daemon alone works without an interface (servers, kiosks).
- Disk encrypted and bound to the TPM without lanzaboote: no TPM check is possible, keep `reboot.enforce = false`.

## Installation

With flakes:

```nix
{
  inputs.reprise.url = "github:<organization>/reprise";
  outputs = { nixpkgs, reprise, ... }: {
    nixosConfigurations.desktop = nixpkgs.lib.nixosSystem {
      modules = [ reprise.nixosModules.reprise ./configuration.nix ];
    };
  };
}
```

Without flakes (npins, niv):

```sh
npins add github <organization> reprise --branch main
```

```nix
{ sources, ... }:
{
  imports = [ (import sources.reprise).nixosModules.reprise ];
}
```

## Configuration

```nix
services.reprise = {
  enable = true;
  ui.enable = true;
  reboot = {
    maxDeferral = 7 * 86400;                     # forced restart after 7 days
    activeHours = { start = 8; end = 18; };      # never an automatic restart during these hours
    enforce = false;                             # observation mode to begin with
  };
  support.group = "desktop-support";             # reprisectl extend / reboot-soon
  release = {
    version = "2026.12";
    notes = [ "New default browser." ];
    detailsUrl = "https://intranet.example.org/whats-new/2026.12";
    allowedUrlPrefixes = [ "https://intranet.example.org/" ];
  };
};
```

The options and their defaults are described in [`nix/module.nix`](nix/module.nix). Unsupported or dangerous configurations are refused at evaluation.

## Languages

- Application: gettext catalogs in `po/` (domain `reprise`), compiled at build time into `share/locale`. The language follows the session (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`); English is used when no translation matches.
- `.desktop` files, AppStream metadata and polkit messages: English with French entries (`[fr]`, `xml:lang="fr"`).
- Journal catalog (`journalctl -x`): `reprise.catalog` (English) and `reprise.fr.catalog` (French).
- `reprisectl`: English output, French when the locale is French. Daemon journal messages and specification: English only.
- Release notes (`release.notes`) are shown as written: write them in the language of the users.

To add a language: copy `po/reprise.pot` to `po/<lang>.po`, translate it, add `<lang>` to `po/LINGUAS`. After a change of the texts: `xgettext` (command in `docs/specification.md`, §4.7), then `msgmerge -U po/fr.po po/reprise.pot`. `tests/test_i18n.py` fails if a text has no French translation.

## Security

The daemon has neither root rights nor capabilities: polkit only grants it the scheduling of a restart, delay inhibitors for sleep and shutdown, and starting its wake-up timer. Settings come from a single file in the Nix store; release notes are shown as plain text; links are limited to the allowed prefixes. Details: specification, §9. To report a vulnerability: [`SECURITY.md`](SECURITY.md).

## Personal data

Reprise keeps no personal data outside the computer and sends nothing over the network. The system journal records the UID of the person who schedules or cancels a restart, and the UID and ticket number of support actions; the support reason is a ticket number only, so no name can reach the journal. The update history and the per-user state file contain no personal data. The journal retention period is set by the host (`MaxRetentionSec` of journald): choose it with your data protection officer. Details for the register of processing activities: specification, §9.1.

## Accessibility

The application uses standard GTK 4 and libadwaita widgets: everything works with the keyboard, the screen reader (Orca) gets a name for every field, information never relies on color alone, and the high contrast and large text settings apply. Reference: EN 301 549, chapter 11 (software). See the specification, §4.2.

## Development

```sh
nix develop                                  # tools at the versions of the locked nixpkgs (those of the CI)
nix build .#reprise .#reprise-gtk           # builds; cargo test, pytest, .desktop, AppStream and XML validators
nix build .#checks.x86_64-linux.nixos        # NixOS test in a virtual machine (KVM), D-Bus test included
cd daemon && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo deny check
REPRISE_UPDATE_INTROSPECTION=1 cargo test introspection   # after an intended change of the D-Bus interface
ruff check . && ruff format --check . && mypy reprise
python -m pytest tests                       # application; D-Bus test of the binary if python-dbusmock is present
nix fmt                                      # formatting of the Nix files
nix flake update                             # once a month: new nixpkgs (flake.lock), then CI
(cd daemon && cargo about generate --locked about.hbs -o ../THIRD-PARTY-LICENSES)   # after any Cargo.lock change
```

The `REPRISE_*` test variables (session bus, paths, journal on standard output) are ignored when the daemon runs under systemd; only `REPRISE_BOOTCTL` is read in production.

Layout: `daemon/` (daemon and `reprisectl`, Rust), `reprise/` (application, Python), `po/` (translations), `nix/` (packages, NixOS module and NixOS test), `data/` (D-Bus, polkit, journal catalogs, icons), `tests/` (application, daemon integration on a fake bus). The contract between the daemon and the application is the D-Bus interface `fr.giubai.Reprise1`.

## Publishing

Repository settings (public repository): ruleset on `main` (pull request required, required checks: the jobs of the CI, no force push, no deletion), ruleset on `v*` tags (no update, no deletion), private vulnerability reporting, secret scanning with push protection, Dependabot alerts. Signed annotated version tags (`git tag -s vX.Y.Z`, key declared on GitHub); systems that pin Reprise with npins pin the commit hash. Commits written with an assistant carry a `Co-authored-by` trailer.

## License

MIT, © 2026 Anthony Bailly. See [`LICENSE`](LICENSE). The licenses of the Rust crates built into the binaries are in [`THIRD-PARTY-LICENSES`](THIRD-PARTY-LICENSES), installed with the package in `share/doc/reprise`.
