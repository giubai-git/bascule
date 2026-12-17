## What and why

<!-- One or two sentences. Link the issue if there is one. -->

## Checklist

- [ ] CI green (build and tests, Rust 1.89, NixOS test, workflows)
- [ ] `Cargo.lock` changed (Dependabot included): `THIRD-PARTY-LICENSES` regenerated (`cd daemon && cargo about generate --locked about.hbs -o ../THIRD-PARTY-LICENSES`)
- [ ] D-Bus interface changed: `data/fr.giubai.Reprise1.xml` updated on purpose (`REPRISE_UPDATE_INTROSPECTION=1 cargo test introspection`) and the application adapted
- [ ] Texts changed: `po/reprise.pot` regenerated and `po/fr.po` translated (specification §4.7)
- [ ] Window or texts changed visibly: screenshots regenerated (`CONTRIBUTING.md`, Screenshots)
- [ ] Journal event added: both catalogs (`data/reprise.catalog`, `data/reprise.fr.catalog`)
- [ ] `CHANGELOG.md` (section Unreleased), the specification (`docs/specification/`) and, if the structure changed, `ARCHITECTURE.md` updated
