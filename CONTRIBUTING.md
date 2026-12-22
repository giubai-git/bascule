# Contributing to Bascule

Contributions are welcome through pull requests on `main`. The CI must pass; fill in the checklist of the pull request template. Start with [`ARCHITECTURE.md`](ARCHITECTURE.md) (tour of the code), then the part of the [specification](docs/specification.md) you change.

## Development

```sh
nix develop                                  # tools at the versions of the locked nixpkgs (those of the CI)
nix build .#bascule .#bascule-gtk           # builds; cargo test, pytest, .desktop, AppStream and XML validators
nix build .#checks.x86_64-linux.nixos        # NixOS test in a virtual machine (KVM), D-Bus test included
cd daemon && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo deny check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items   # documentation, in daemon/
BASCULE_UPDATE_INTROSPECTION=1 cargo test introspection   # after an intended change of the D-Bus interface
cargo llvm-cov --lib --tests --summary-only               # coverage by the tests, in daemon/
cargo mutants --in-place -f src/policy.rs -f src/time.rs  # each mutant must be caught (git stash first)
cargo +nightly fuzz run release_file fuzz/seeds/release_file  # a fuzz target (fuzz/), Ctrl-C to stop; boot_image: seed in fuzz/seeds/boot_image.b64
ruff check . && ruff format --check . && mypy          # mypy: application, tests, screenshot script
python -m pytest tests                       # application; D-Bus test of the binary if python-dbusmock is present
nix fmt                                      # formatting of the Nix files
statix check . && deadnix --fail .           # Nix lints (statix.toml)
nix flake update                             # once a month: new nixpkgs (flake.lock), then CI
(cd daemon && cargo about generate --locked about.hbs -o ../THIRD-PARTY-LICENSES)   # after any Cargo.lock change
```

### State icons

The symbolic icons of `data/app/icons/` (`*-symbolic.svg`) are generated: change `tools/symbolic_icons.py`, then run it (`nix-shell -p 'python3.withPackages (p: [ p.skia-pathops ])' --run 'python3 tools/symbolic_icons.py'`) and regenerate the screenshots. GTK 4.20 and later read only filled `<path>`, `<circle>` and `<rect>` elements colored by class (`warning`, `error`, `success`) in these files: no mask, stroke or `<polygon>` (`tests/app/test_icons.py`).

### Git hooks

Enable them once per clone: `git config core.hooksPath .githooks` (`nix develop` reminds you until it is done). They run inside `nix develop` when started outside it, so with the tools of the CI.

| Hook | When | What |
|---|---|---|
| `pre-commit` | each commit, seconds | format and lints of the staged files only: `cargo fmt`, Ruff, `nixfmt`, `statix`, `deadnix`, `actionlint` and `zizmor` for `.github/`, `shellcheck` for the hooks; refuses leftovers of local tools (`mutants.out`, coverage data, `daemon/target`) |
| `commit-msg` | each commit | summary of 72 characters at most, no final period, blank line before the body (the CI applies the same rule to the title of a pull request, which becomes the squash commit) |
| `pre-push` | each push, about two minutes | Clippy, Rust tests and documentation, mypy, application tests |

`--no-verify` skips them once; the CI runs the same checks anyway.

### Changes

One subject per pull request, on a branch from an up-to-date `main`; merged by squash, so the title of the pull request is the commit that stays. A change of behavior comes with its tests. The pull request template asks only what a reviewer must check by hand; the rest follows the change, and the CI fails when it is forgotten:

- `Cargo.lock` changed (Dependabot included): regenerate `THIRD-PARTY-LICENSES` (command above; checked by the CI).
- D-Bus interface changed on purpose: update `data/daemon/fr.giubai.Bascule1.xml` (`BASCULE_UPDATE_INTROSPECTION=1 cargo test introspection`; checked by `cargo test`) and adapt the application.
- Texts changed: regenerate `po/bascule.pot` and translate `po/fr.po` ([Translations](#translations); a text without French translation fails `tests/app/test_i18n.py`).
- Journal event added: both catalogs, `data/daemon/bascule.catalog` and `data/daemon/bascule.fr.catalog` (checked by `cargo test`).
- Change of the daemon: the `Proofs` workflow too (coverage threshold, no surviving mutant).

The `BASCULE_*` test variables (session bus, paths, journal on standard output) are ignored when the daemon runs under systemd; only `BASCULE_BOOTCTL` is read in production.

## Rules of writing

The CI enforces them; a deliberate exception is written next to the code, with its reason.

- **Rust** ([Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)): Clippy with the `pedantic` lints, conversions that may lose a sign or digits refused, no `unsafe`; every public item documented (`missing_docs`), with `# Errors` and `# Panics` sections where they apply; `cargo doc` without warnings. Times are `RefTime` (reference time, every decision) or `RealTime` (wall-clock time: logind, D-Bus, history), never a bare `i64`; durations stay `i64` seconds. A closed set of values is an `enum`, turned into text only at the boundary (files, journal, D-Bus). Errors are types too (`SysError`, `CommandError`, `LoadProblem`…), implementing `std::error::Error`; their text is written only in the journal or a D-Bus answer. Only what the binaries and the integration tests use is `pub`; everything else is `pub(crate)` or narrower (lint `unreachable_pub`), and items kept only for tests are `#[cfg(test)]`. A module that mixes several subjects is split into submodules, one per subject (as `daemon/`). A public pure function whose use is not obvious carries a runnable example (`cargo test` runs them).
- **Python** (PEP 8, PEP 257): Ruff with the docstring (`D`) and annotation (`ANN`) rules, `pathlib`, pytest style, complexity at most 12 per function; mypy in strict mode on the application, the tests and the screenshot script. Docstring summaries say what a function gives (as in the Rust documentation); tests are named after what they check. A closed set of values is a `StrEnum` (`Phase`, `BootCheck`, `Priority`), module constants are `Final`; errors that are handled are logged through a module logger (`logging.getLogger(__name__)`, rules `LOG` and `G`), never swallowed silently; shared test setup is a pytest fixture in `tests/conftest.py` (`now`, `tz`, `snapshot`).
- **Nix** (nixpkgs conventions): `nixfmt`, `statix` (forms to avoid; `repeated_keys` left out, see `statix.toml`) and `deadnix` (unused code). Module options written with `mkOption` and named arguments, packages with `lib.mkPackageOption`; every option has a description, every setting an `example` that its type accepts, a computed default a `defaultText` (check `options`); `meta.maintainers` of the module and the packages from `nix/maintainers.nix`.

Layout: `daemon/` (daemon and `basculectl`, Rust), `bascule/` (application, Python), `po/` (translations), `nix/` (packages, NixOS module and NixOS test), `data/` (D-Bus, polkit, journal catalogs, icons), `tests/` (application, daemon integration on a fake bus, release scripts), `docs/` (specification, screenshots), `tools/` (release scripts, icon and screenshot generators); file by file in [`ARCHITECTURE.md`](ARCHITECTURE.md). The contract between the daemon and the application is the D-Bus interface `fr.giubai.Bascule1`.


Copyright and license of each file (REUSE specification, checked by `reuse lint` in CI): a new file of code starts with the header `SPDX-FileCopyrightText: 2026 Anthony Bailly` and `SPDX-License-Identifier: GPL-3.0-or-later` in a comment (`reuse annotate --copyright "Anthony Bailly" --license GPL-3.0-or-later <file>`); files that cannot carry a comment (images, JSON, data, translations, documentation) are covered by `REUSE.toml`.
## Translations

- Application: gettext catalogs in `po/` (domain `bascule`), compiled at build time into `share/locale`. English is used when no translation matches.
- `.desktop` files, AppStream metadata and polkit messages: English with French entries (`[fr]`, `xml:lang="fr"`).
- Journal catalog: `data/daemon/bascule.catalog` (English) and `data/daemon/bascule.fr.catalog` (French).

To add a language: copy `po/bascule.pot` to `po/<lang>.po`, translate it, add `<lang>` to `po/LINGUAS`. A source file that gets its first text goes into `po/POTFILES.in`. After a change of the texts: `xgettext` (command in [`docs/specification/application.md`](docs/specification/application.md), §4.7), then `msgmerge -U po/fr.po po/bascule.pot`. `tests/app/test_i18n.py` fails if a text has no French translation.

## Screenshots

The images of the README (`docs/screenshots/`) are made by the real application, in English, against a fake daemon, at a fixed date. After a visible change of the window or of the texts:

```sh
xvfb-run -a -s "-screen 0 1600x1200x24" dbus-run-session -- python3 tools/screenshots.py
```

It needs GTK 4, libadwaita 1.5 or later, PyGObject, the Adwaita icons with SVG support (librsvg) and the Inter font.

## Publishing

Repository settings (public repository): ruleset on `main` (pull request required, merge by squash only, linear history, required checks: the jobs of the CI, signed commits, no force push, no deletion), ruleset on `v*` tags (no update, no deletion), private vulnerability reporting, secret scanning with push protection, Dependabot alerts, code scanning (reports of `zizmor` and OpenSSF Scorecard, Security tab).

Signed commits: every commit of `main` is a squash commit made by GitHub when a pull request is merged, signed by GitHub (shown "Verified"); commits of a branch need no signature. Tags are signed by the maintainer.

Releases: each pull request adds its changes to the `[Unreleased]` section of `CHANGELOG.md`. To release, run the `Prepare release` workflow (Actions tab, "Run workflow") with the version (Semantic Versioning, from the `[Unreleased]` section) and the AppStream summary in English and French: it opens the pull request `Release X.Y.Z`, where `tools/prepare_release.py` has set the version in `daemon/Cargo.toml` (and `Cargo.lock`, `daemon/fuzz/Cargo.lock`, `pyproject.toml`, the `po/` headers), dated its section in `CHANGELOG.md` and added it to `data/app/fr.giubai.Bascule.metainfo.xml`, and starts the CI on it (the script also runs by hand: `python3 tools/prepare_release.py X.Y.Z --summary "…" --summary-fr "…"`). Review it and merge it (squash). Once merged, push a signed annotated tag on the squash commit (`git switch main && git pull --ff-only`, `git tag -s vX.Y.Z -m "Bascule X.Y.Z"`, `git push origin vX.Y.Z`; key declared on GitHub, SSH or GPG: `git config gpg.format ssh` and `user.signingkey` for an SSH key). The `Release` workflow then creates the release by itself: it checks that the tag is annotated with a valid signature and names a signed commit of `main`, the version and a non-empty section of the changelog; it creates a draft with the notes of that section, the source archive, `SHA256SUMS` and a provenance attestation signed with Sigstore (`.sigstore.json`; `gh attestation verify bascule-X.Y.Z.tar.gz --repo giubai-git/bascule`), then publishes it. "Immutable releases" stay on in the repository settings: files and tag are locked once published, which is why everything is added to the draft first. Do not create a release from the web form or with `gh release create`: published at once, it would be immutable without its files, and the workflow fails on it. If the workflow fails before publication, fix the cause and run it again (Actions, Re-run jobs): the draft it left is replaced. Systems that pin Bascule with npins pin the commit hash.

Commits written with an assistant carry a `Co-authored-by` trailer; say in the pull request whether an assistant was used. How the project itself is written: [`AI.md`](AI.md).
