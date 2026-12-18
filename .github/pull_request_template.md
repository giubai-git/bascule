## What and why

<!-- One or two sentences. Link the issue if there is one. The title becomes the summary of the
squash commit: 72 characters at most, no final period. -->

## Effect

<!-- Tick what applies and say how it was checked. -->

- [ ] No change of behavior (refactoring, tests, documentation)
- [ ] Behavior of the daemon, the application or the module changed: tests added or updated for it
- [ ] Security surface touched (polkit rules or actions, D-Bus policy or interface, systemd hardening, ESP access, links shown to the user): explained above
- [ ] Module option added, renamed or removed: `CHANGELOG.md` says how to adapt a configuration

## Checklist

- [ ] Hooks enabled (`git config core.hooksPath .githooks`), or the same checks run by hand
- [ ] CI green (build and tests, Rust 1.89, NixOS test, workflows); for a change of the daemon, the `Proofs` workflow too (coverage threshold, no surviving mutant)
- [ ] `Cargo.lock` changed (Dependabot included): `THIRD-PARTY-LICENSES` regenerated (`cd daemon && cargo about generate --locked about.hbs -o ../THIRD-PARTY-LICENSES`)
- [ ] D-Bus interface changed: `data/fr.giubai.Bascule1.xml` updated on purpose (`BASCULE_UPDATE_INTROSPECTION=1 cargo test introspection`) and the application adapted
- [ ] Texts changed: `po/bascule.pot` regenerated and `po/fr.po` translated (specification §4.7)
- [ ] Window or texts changed visibly: screenshots regenerated (`CONTRIBUTING.md`, Screenshots)
- [ ] Journal event added: both catalogs (`data/bascule.catalog`, `data/bascule.fr.catalog`)
- [ ] `CHANGELOG.md` (section Unreleased), the specification (`docs/specification/`) and, if the structure changed, `ARCHITECTURE.md` updated
