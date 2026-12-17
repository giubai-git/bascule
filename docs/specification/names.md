# Reprise specification — Names and status

Part of the [specification](../specification.md); section numbers (§) are shared by every part.

## 11. Names

| Element | Name |
|---|---|
| Project name | **Reprise** (technical name, understood in French and English, written with a capital letter in any text read by a person: documentation, journal catalog, polkit); name shown to users: "Updates" ("Mises à jour" in French, through the `.desktop` file, AppStream and gettext), with "Reprise" as a search keyword and in the description |
| Application (identifier, `.desktop`, notifications) | `fr.giubai.Reprise` (GNOME usage: domain in lower case, application name as it is written); notifications under `…/application/fr-giubai-reprise` (derived in lower case by GNOME) |
| Application command | `reprise` |
| Daemon (service, executable, journal) | `reprised`, system user and group `reprise` (GID 902) |
| Timer | `reprise-wake.timer` (static, desktop wake-up); restart scheduled by logind |
| Support tool | `reprisectl` |
| D-Bus | `fr.giubai.Reprise1`, object `/fr/giubai/Reprise1`, errors `…Error.*`; systemd alias `dbus-fr.giubai.Reprise1.service` |
| polkit | `fr.giubai.reprise.schedule`, `fr.giubai.reprise.manage` (lower case: polkit usage, the only form accepted by its older versions); file `fr.giubai.reprise.policy` |
| Configuration file | `/etc/reprise/config.json` (sections `daemon`, `ui`, `system`); state `/var/lib/reprise`; release file `etc/reprise/release.json` |
| Gettext domain | `reprise` (`share/locale/<lang>/LC_MESSAGES/reprise.mo`) |
| Nix packages and module | `reprise` (daemon and `reprisectl`), `reprise-gtk` (application, command `reprise`), module `services.reprise` (the repository, standalone) |

## 12. Status

Version 0.2.1: complete features; daemon in Rust tested by `cargo test` (tables, properties, fake system) and by the D-Bus integration test; application tested by pytest, in English and French; NixOS test in a virtual machine in the continuous integration. First rollout planned on a fleet of 2,000 computers, in observation mode first. English is the main language, with a French translation (§4.7).
