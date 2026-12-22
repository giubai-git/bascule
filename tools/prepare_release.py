# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Prepare a release: write the new version wherever it appears, date the changelog, add the AppStream entry.

Run by the Prepare release workflow (or by hand, from the root of the repository):

    python3 tools/prepare_release.py 0.6.0 --summary "Short summary" --summary-fr "Résumé court"

Changes, from the current version (the one of daemon/Cargo.toml):
- the version of daemon/Cargo.toml, of the bascule package in daemon/Cargo.lock and
  daemon/fuzz/Cargo.lock, of pyproject.toml, of the headers of po/, of the xgettext command of the
  specification;
- CHANGELOG.md: the content of [Unreleased] becomes the section of the version, dated, under an empty
  [Unreleased]; the comparison links follow;
- data/app/fr.giubai.Bascule.metainfo.xml: a <release> entry with the two summaries (English, French).

Refused, without changing anything: a version that is not X.Y.Z or not greater than the current one,
an empty [Unreleased] section, an empty summary.
"""

from __future__ import annotations

import argparse
import datetime as dt
import re
import sys
from dataclasses import dataclass
from pathlib import Path
from xml.sax.saxutils import escape

REPO = "https://github.com/giubai-git/bascule"
_VERSION = re.compile(r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$")


class ReleaseError(Exception):
    """The release cannot be prepared (nothing is written)."""


@dataclass(frozen=True)
class Release:
    """What the release writes: version, date, AppStream summaries."""

    version: str
    date: str
    summary: str
    summary_fr: str


def _key(version: str) -> tuple[int, ...]:
    match = _VERSION.match(version)
    if match is None:
        raise ReleaseError(f"{version!r} is not a version X.Y.Z")
    return tuple(int(part) for part in match.groups())


def _replace_once(text: str, pattern: str, replacement: str, where: str) -> str:
    """`text` with the single match of `pattern` replaced; error if it is not found exactly once."""
    found = re.findall(pattern, text, flags=re.MULTILINE)
    if len(found) != 1:
        raise ReleaseError(f"{where}: {len(found)} matches of {pattern!r} (1 expected)")
    return re.sub(pattern, replacement, text, count=1, flags=re.MULTILINE)


def current_version(cargo_toml: str) -> str:
    """Version of the [package] section of daemon/Cargo.toml."""
    match = re.search(r'^\[package\]\n(?:.*\n)*?version = "([^"]+)"$', cargo_toml, flags=re.MULTILINE)
    if match is None:
        raise ReleaseError("daemon/Cargo.toml: no version in [package]")
    return match.group(1)


def changelog(text: str, old: str, new: str, date: str) -> str:
    """CHANGELOG.md with [Unreleased] moved to the dated section of `new`."""
    match = re.search(r"^## \[Unreleased\]\n(.*?)(?=^## \[)", text, flags=re.MULTILINE | re.DOTALL)
    if match is None:
        raise ReleaseError("CHANGELOG.md: no [Unreleased] section followed by a version")
    if not match.group(1).strip():
        raise ReleaseError("CHANGELOG.md: the [Unreleased] section is empty")
    text = (
        text[: match.start()]
        + f"## [Unreleased]\n\n## [{new}] — {date}\n\n{match.group(1).lstrip()}"
        + text[match.end() :]
    )
    return _replace_once(
        text,
        r"^\[Unreleased\]: .*$",
        f"[Unreleased]: {REPO}/compare/v{new}...HEAD\n[{new}]: {REPO}/compare/v{old}...v{new}",
        "CHANGELOG.md",
    )


def notes(text: str, version: str) -> str:
    """Section of `version` in CHANGELOG.md, without its heading; error if it is missing or empty."""
    pattern = rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## \[|\Z)"
    match = re.search(pattern, text, flags=re.MULTILINE | re.DOTALL)
    if match is None or not match.group(1).strip():
        raise ReleaseError(f"CHANGELOG.md: no section {version}, or an empty one")
    return match.group(1).strip() + "\n"


def metainfo(text: str, release: Release) -> str:
    """AppStream file with the entry of the release first in <releases>."""
    if not release.summary.strip() or not release.summary_fr.strip():
        raise ReleaseError("the English and the French summaries are both required")
    entry = (
        f'  <releases>\n    <release version="{release.version}" date="{release.date}">\n'
        "      <description>\n"
        f"        <p>{escape(release.summary.strip())}</p>\n"
        f'        <p xml:lang="fr">{escape(release.summary_fr.strip())}</p>\n'
        "      </description>\n"
        f'      <url type="details">{REPO}/blob/main/CHANGELOG.md</url>\n'
        "    </release>\n"
    )
    return _replace_once(text, r"^  <releases>\n", entry.replace("\\", "\\\\"), "metainfo")


def prepare(root: Path, release: Release) -> list[Path]:
    """Write the release in the files of `root`; returns the files changed. Nothing is written on error."""
    files = {
        name: root / name
        for name in (
            "daemon/Cargo.toml",
            "daemon/Cargo.lock",
            "daemon/fuzz/Cargo.lock",
            "pyproject.toml",
            "po/bascule.pot",
            "po/fr.po",
            "docs/specification/application.md",
            "CHANGELOG.md",
            "data/app/fr.giubai.Bascule.metainfo.xml",
        )
    }
    text = {name: path.read_text() for name, path in files.items()}
    old, new = current_version(text["daemon/Cargo.toml"]), release.version
    try:
        dt.date.fromisoformat(release.date)
    except ValueError:
        raise ReleaseError(f"{release.date!r} is not a date YYYY-MM-DD") from None
    if _key(new) <= _key(old):
        raise ReleaseError(f"{new} is not greater than the current version {old}")
    v_old, v_new = re.escape(old), new
    rules = {
        "daemon/Cargo.toml": (r'^(\[package\]\n(?:.*\n)*?)version = "' + v_old + '"$', rf'\g<1>version = "{v_new}"'),
        "daemon/Cargo.lock": (r'^(name = "bascule"\n)version = "' + v_old + '"$', rf'\g<1>version = "{v_new}"'),
        "daemon/fuzz/Cargo.lock": (r'^(name = "bascule"\n)version = "' + v_old + '"$', rf'\g<1>version = "{v_new}"'),
        "pyproject.toml": (r'^(\[project\]\n(?:.*\n)*?)version = "' + v_old + '"$', rf'\g<1>version = "{v_new}"'),
        "po/bascule.pot": (r'^"Project-Id-Version: bascule [^\\"]+\\n"$', rf'"Project-Id-Version: bascule {v_new}\\n"'),
        "po/fr.po": (r'^"Project-Id-Version: bascule [^\\"]+\\n"$', rf'"Project-Id-Version: bascule {v_new}\\n"'),
        "docs/specification/application.md": (r"--package-version=\S+", f"--package-version={v_new}"),
    }
    out = {name: _replace_once(text[name], pattern, repl, name) for name, (pattern, repl) in rules.items()}
    out["CHANGELOG.md"] = changelog(text["CHANGELOG.md"], old, new, release.date)
    out["data/app/fr.giubai.Bascule.metainfo.xml"] = metainfo(text["data/app/fr.giubai.Bascule.metainfo.xml"], release)
    changed = [files[name] for name in files if out.get(name, text[name]) != text[name]]
    for name, content in out.items():
        files[name].write_text(content)
    return changed


def main(argv: list[str] | None = None) -> int:
    """Prepare the release in the current directory; exit status 1 if it is refused."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("version", help="new version, X.Y.Z")
    parser.add_argument("--summary", required=True, help="AppStream summary of the release, in English")
    parser.add_argument("--summary-fr", required=True, help="the same summary, in French")
    parser.add_argument(
        "--date", default=dt.datetime.now(dt.UTC).date().isoformat(), help="YYYY-MM-DD (default: today, UTC)"
    )
    args = parser.parse_args(argv)
    try:
        changed = prepare(Path.cwd(), Release(args.version, args.date, args.summary, args.summary_fr))
    except ReleaseError as err:
        print(f"prepare_release: {err}", file=sys.stderr)
        return 1
    for path in changed:
        print(path.relative_to(Path.cwd()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
