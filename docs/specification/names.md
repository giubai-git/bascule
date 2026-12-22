# Bascule specification — Names

Part of the [specification](../specification.md); section numbers (§) are shared by every part.

## 11. Names

| Element | Name |
|---|---|
| Project name | **Bascule** (technical name, understood in French and English, written with a capital letter in any text read by a person: documentation, journal catalog, polkit); name shown to users: "Updates" ("Mises à jour" in French, through the `.desktop` file, AppStream and gettext), with "Bascule" as a search keyword and in the description |
| Application (identifier, `.desktop`, notifications) | `fr.giubai.Bascule` (GNOME usage: domain in lower case, application name as it is written); notifications under `…/application/fr-giubai-bascule` (derived in lower case by GNOME) |
| Application command | `bascule` |
| Daemon (service, executable, journal) | `basculed`, system user and group `bascule` (GID 902) |
| Timer | `bascule-wake.timer` (static, desktop wake-up); restart scheduled by logind |
| Support tool | `basculectl` |
| D-Bus | `fr.giubai.Bascule1`, object `/fr/giubai/Bascule1`, errors `…Error.*`; systemd alias `dbus-fr.giubai.Bascule1.service` |
| polkit | `fr.giubai.bascule.schedule`, `fr.giubai.bascule.active-hours`, `fr.giubai.bascule.manage` (lower case: polkit usage, the only form accepted by its older versions); file `fr.giubai.bascule.policy` |
| Configuration file | `/etc/bascule/config.json` (sections `daemon`, `ui`, `system`); state `/var/lib/bascule`; release file `etc/bascule/release.json` |
| Gettext domain | `bascule` (`share/locale/<lang>/LC_MESSAGES/bascule.mo`) |
| Nix packages and module | `bascule` (daemon and `basculectl`), `bascule-gtk` (application, command `bascule`), module `services.bascule` (the repository, standalone) |
