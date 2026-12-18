# Bascule — specification

Restart after an update for NixOS: system daemon and GNOME application.

Version of 2026-12-18. This document describes the current behavior. It exists in English only; the user interface is in English with a French translation (§4.7).

The specification is split by subject; section numbers (§) are unchanged and shared by every part, so a reference such as §3.3 finds its part below. For a short tour of the code, read [`ARCHITECTURE.md`](../ARCHITECTURE.md) first.

- **[Goals and architecture](specification/overview.md)**
  - §1 Goals
  - §2 Architecture
- **[The basculed daemon](specification/daemon.md)**
  - §3 `basculed` daemon (no root privileges)
    - §3.1 Service, identity and permissions
    - §3.2 Detection and loop
    - §3.3 D-Bus interface `fr.giubai.Bascule1`
    - §3.4 Scheduling and polkit
    - §3.5 Restart carried out by logind
    - §3.6 History
    - §3.7 Night restart (idle computer outside active hours)
    - §3.8 Grace period after an absence
    - §3.9 Observation mode (pilot)
    - §3.10 Bootability check before a restart decided by the daemon
    - §3.11 Support: command-line tool and extension
    - §3.12 Release file and security deadline
    - §3.13 Desktop wake-up
    - §3.14 Following the state
    - §3.15 Kiosks
- **[The Updates application](specification/application.md)**
  - §4 Updates application (session)
    - §4.1 Start
    - §4.1bis Anti-phishing rule
    - §4.2 Updates window
    - §4.3 Notifications (`Gio.Notification`, GNOME Shell `org.gtk.Notifications` interface)
    - §4.4 Final notice
    - §4.5 "Your computer is up to date"
    - §4.6 Status icon (StatusNotifierItem)
    - §4.7 Languages
- **[Packages and NixOS module](specification/packaging.md)**
  - §5 Packages
  - §6 Standalone NixOS module `services.bascule`
    - §6.1 Settings
- **[Layout and tests](specification/development.md)**
  - §7 Layout
  - §8 Tests
- **[Security](specification/security.md)**
  - §9 Security — summary
    - §9.1 Personal data
- **[To check in a VM](specification/vm-checks.md)**
  - §10 To check in a VM
- **[Names and status](specification/names.md)**
  - §11 Names
  - §12 Status
