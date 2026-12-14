# Security

## Supported versions

Only the latest published version (the most recent `vX.Y.Z` tag) receives security fixes.

## Reporting a vulnerability

Please do not open a public issue. Use GitHub private vulnerability reporting ("Security" tab, "Report a vulnerability" button), or write to security@giubai.fr if it is not available. Describe the version, the configuration (`services.reprise`), the steps to reproduce and the observed effect. A first answer is given within 7 days. Reports in French are welcome.

Useful scope: `reprised` daemon (polkit permissions, D-Bus interface, ESP reading), `reprisectl` tool, NixOS module (systemd hardening, generated polkit rules), application (notifications, "Learn more" links).
