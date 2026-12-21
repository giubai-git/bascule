<!-- Title: the summary of the squash commit, 72 characters at most, no final period. -->

## Why

<!-- The problem or the need, in one or two sentences. "Fixes #123" if there is an issue. -->

## What

<!-- What changes for a user or an administrator, and how it was tested. -->

## Checklist

- [ ] `CHANGELOG.md`, section `[Unreleased]`: an entry for the users (none for refactoring, tests or CI); a renamed or removed module option says how to adapt the configuration
- [ ] Security surface touched (polkit, D-Bus policy or interface, systemd hardening, ESP access, links shown to the user): explained above
- [ ] Documentation follows (`docs/specification/`; `ARCHITECTURE.md` if the structure changed; screenshots if the window changed visibly)
