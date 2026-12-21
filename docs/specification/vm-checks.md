# Bascule specification — To check in a VM

Part of the [specification](../specification.md); section numbers (§) are shared by every part.

## 10. To check in a VM

1. `bootctl list --json=short` on a lanzaboote computer (`isDefault`, `init=` in `options`) with the full hardening.
2. `systemd-analyze security` around 1.0 (2.0 at most).
3. D-Bus activation of the application from a notification after closing it; autostart without a window.
4. Session class obtained by the application (`GetUser` → `Display` → `Class`) in a GNOME session; application absent on the login screen.
5. Urgent notification visible in Do Not Disturb, at H − 15 min and H − 1 min; a single visible notification (replacement).
6. Status icon: hidden, normal, urgent; menu; AppIndicator disabled → notifications intact.
7. Daemon killed after scheduling: logind restarts on time; `shutdown -c` by an administrator → respected, `schedule-overridden`.
8. Night restart: login screen at 18:00 → restart between 18:10 and 18:40; none with a locked session or SSH; refused during an fwupd update.
9. Grace period: sleep > 24 h then wake-up after the deadline → `GraceGranted`, +4 h, notification; second sleep → 15 min.
10. Restart reason present in `history.json` after a forced restart (durable write).
11. `basculectl config` and `/etc/bascule/config.json` = options; the application applies the `ui` section received over D-Bus; event `config` at daemon start.
12. Observation mode: no timer, event `would-reboot` at the deadline, "recommended" texts.
13. Bootability check: image missing → no restart, `BootCheck = failed`, message in the application, `Phase = suspended`; TPM policy check: "TPM check" item below.
14. `basculectl extend` / `reboot-soon` over SSH by a member of the support group → accepted and logged; by another account → refused.
15. Security deadline: generation with `maxDeferral = 86400` → deadline brought closer, "Security update".
16. Wake-up: desktop asleep → woken up at the planned time; laptop → never woken up.
17. Daemon permissions: reading `/var/lib/sops-nix`, `/run/secrets`, `/etc/shadow`, `/var/lib/sbctl` refused; `StartUnit` of another unit and `StartTransientUnit` refused; ESP readable, not writable; `bootctl` and image reading work.
18. Daemon stopped then started again after the deadline: restart with a `warning-delay` notice, not immediate; daemon crashing in a loop: restarts spaced up to 10 min, never given up.
19. Watchdog: frozen daemon (`kill -STOP`) → restarted by systemd after 2 min.
20. Abuse tests of §8 replayed in a VM.
21. Three successive generations installed by Comin → deadline set by the first one; security generation followed by an ordinary one → shortened deadline kept.
22. History and "Your computer is up to date" between two generations of the same nixpkgs version; version from `release.json` shown.
23. Generation deliberately unbootable, manual return to the previous one → `target-boot-failed`, no new forced restart; `reboot-soon` lifts the suspension.
24. Desktop woken up by the timer, login screen → restart before GDM puts it back to sleep.
25. Hardware clock one month ahead at boot, then NTP → detection date brought back, `clock-jump`.
26. Kernel file deleted on the ESP → check failing; lanzaboote sections read on the pinned version.
27. Kiosk: `IdleHint` of the automatic session, night restart, no restart during opening hours.
28. Watchdog with a slow subprocess (`bootctl` blocked 30 s): D-Bus answers and keep-alive maintained; system call filter `~@resources` without errors from the asynchronous runtime (tokio).
29. Time zone change on the way: active hours computed again at the next pass.
30. D-Bus policy: `Set` of a property and unknown method refused by the bus; `journalctl -x` shows the catalog in English, and in French with a French locale.
31. Confirmation at shutdown: delay inhibitor on shutdown taken by the guard; `shutdown-confirmed` written before the logind delay expires, also during a long pass; manual restart → no file, unconfirmed entry; cancelled shutdown → file removed.
32. Hardware clock 2 days off, NTP synchronization after boot → correct deadline, `clock-sync`.
33. TPM check (lanzaboote with measured boot): pcrlock component missing, policy not computed again → failure (`tpm-policy`); normal generation → success and unlocking without the recovery key; paths and read permissions confirmed.
34. Suspended state in the application and the icon: texts, no reminders and no buttons.
35. Two successive commits without changing `release.versions`, deployed by Comin → nothing announced again, window "An update is installed", a single history entry for the version.
36. ESP readable by group: Secure Boot boot and TPM unlocking without regression; `findmnt -no OPTIONS /boot` shows `fmask=0137,dmask=0027,gid=<gid>` after `umask=0077`.
37. Catalog: `journalctl --list-catalog` contains the Bascule events; `journalctl -x MESSAGE_ID=<pending>` shows the explanation.
38. Shared GID: second local group on the daemon GID → `gid-shared`, `BootCheck = failed`, no forced restart.
39. Assertions: `boot.initrd.secrets` not empty, systemd-boot with XBOOTLDR, GRUB → evaluation refused with a clear message.
40. systemd-boot (without lanzaboote): type 1 entry, kernel or initrd deleted on the ESP → `boot-check-failed`.
41. Languages: French session → application, notifications, icon menu, polkit prompt and `basculectl` in French; English session → English; other language → English.
42. Accessibility: whole path with the keyboard only (window, "Schedule…" dialog, history, notifications) and with the Orca screen reader (names of the day, hour and minutes fields, decorative icons silent); high contrast and large text.
