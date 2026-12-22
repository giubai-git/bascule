# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Preparation of a release (tools/prepare_release.py), on a small copy of the files it changes."""

from __future__ import annotations

import importlib.util
import subprocess
import sys
from pathlib import Path
from types import ModuleType

import pytest

ROOT = Path(__file__).resolve().parent.parent


def _load() -> ModuleType:
    spec = importlib.util.spec_from_file_location("prepare_release", ROOT / "tools" / "prepare_release.py")
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules["prepare_release"] = module
    spec.loader.exec_module(module)
    return module


pr = _load()

LOCK = '[[package]]\nname = "bascule"\nversion = "0.5.1"\ndependencies = [\n "clap",\n]\n'
PO = 'msgid ""\nmsgstr ""\n"Project-Id-Version: bascule 0.5.1\\n"\n"Language: fr\\n"\n'
FILES = {
    "daemon/Cargo.toml": '[package]\nname = "bascule"\nversion = "0.5.1"\n\n[dependencies]\nclap = { version = "4.6.10" }\n',
    "daemon/Cargo.lock": '[[package]]\nname = "anstream"\nversion = "0.5.1"\n\n' + LOCK,
    "daemon/fuzz/Cargo.lock": LOCK,
    "pyproject.toml": '[build-system]\nrequires = ["setuptools>=77"]\n\n[project]\nname = "bascule-gtk"\nversion = "0.5.1"\n',
    "po/bascule.pot": PO,
    "po/fr.po": PO,
    "docs/specification/application.md": "  --package-name=bascule --package-version=0.2.1 \\\n",
    "CHANGELOG.md": (
        "# Changelog\n\n## [Unreleased]\n\n### Fixed\n\n- An icon.\n\n## [0.5.1] — 2026-12-21\n\n- Old.\n\n"
        "[Unreleased]: https://github.com/giubai-git/bascule/compare/v0.5.1...HEAD\n"
        "[0.5.1]: https://github.com/giubai-git/bascule/compare/v0.5.0...v0.5.1\n"
    ),
    "data/app/fr.giubai.Bascule.metainfo.xml": (
        '<component>\n  <releases>\n    <release version="0.5.1" date="2026-12-21"/>\n  </releases>\n</component>\n'
    ),
}


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    for name, content in FILES.items():
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
    return tmp_path


def _release(version: str = "0.6.0", summary: str = "Icon fixed & more", summary_fr: str = "Icône corrigée") -> object:
    return pr.Release(version, "2026-12-22", summary, summary_fr)


def test_every_file_follows(repo: Path) -> None:
    changed = pr.prepare(repo, _release())
    assert len(changed) == len(FILES)
    assert 'version = "0.6.0"' in (repo / "daemon/Cargo.toml").read_text()
    assert 'clap = { version = "4.6.10" }' in (repo / "daemon/Cargo.toml").read_text()
    lock = (repo / "daemon/Cargo.lock").read_text()
    assert 'name = "anstream"\nversion = "0.5.1"' in lock
    assert 'name = "bascule"\nversion = "0.6.0"' in lock
    assert 'version = "0.6.0"' in (repo / "pyproject.toml").read_text()
    assert '"Project-Id-Version: bascule 0.6.0\\n"' in (repo / "po/fr.po").read_text()
    assert "--package-version=0.6.0" in (repo / "docs/specification/application.md").read_text()


def test_changelog_section_and_links(repo: Path) -> None:
    pr.prepare(repo, _release())
    text = (repo / "CHANGELOG.md").read_text()
    assert "## [Unreleased]\n\n## [0.6.0] — 2026-12-22\n\n### Fixed\n\n- An icon.\n\n## [0.5.1]" in text
    assert "[Unreleased]: https://github.com/giubai-git/bascule/compare/v0.6.0...HEAD\n" in text
    assert "[0.6.0]: https://github.com/giubai-git/bascule/compare/v0.5.1...v0.6.0\n" in text


def test_appstream_entry_first_and_escaped(repo: Path) -> None:
    pr.prepare(repo, _release())
    text = (repo / "data/app/fr.giubai.Bascule.metainfo.xml").read_text()
    assert text.index('version="0.6.0" date="2026-12-22"') < text.index('version="0.5.1"')
    assert "<p>Icon fixed &amp; more</p>" in text
    assert '<p xml:lang="fr">Icône corrigée</p>' in text


@pytest.mark.parametrize(
    ("release", "message"),
    [
        (_release("0.5.1"), "not greater"),
        (_release("0.4.9"), "not greater"),
        (_release("v0.6.0"), "not a version"),
        (_release("0.6"), "not a version"),
        (_release(summary_fr=" "), "summaries"),
    ],
)
def test_refusals_write_nothing(repo: Path, release: object, message: str) -> None:
    with pytest.raises(pr.ReleaseError, match=message):
        pr.prepare(repo, release)
    for name, content in FILES.items():
        assert (repo / name).read_text() == content


def test_empty_unreleased_is_refused(repo: Path) -> None:
    (repo / "CHANGELOG.md").write_text(FILES["CHANGELOG.md"].replace("### Fixed\n\n- An icon.\n\n", ""))
    with pytest.raises(pr.ReleaseError, match="empty"):
        pr.prepare(repo, _release())
    assert (repo / "daemon/Cargo.toml").read_text() == FILES["daemon/Cargo.toml"]


NOTES = "# Changelog\n\n## [Unreleased]\n\n## [0.6.0] — 2026-12-22\n\n### Fixed\n\n- An icon.\n\n## [0.5.1] — 2026-12-21\n\n- Old.\n"


def test_notes_of_a_version() -> None:
    assert pr.notes(NOTES, "0.6.0") == "### Fixed\n\n- An icon.\n"
    assert pr.notes(NOTES, "0.5.1") == "- Old.\n"
    # 0.6 is not 0.6.0; [Unreleased] is empty
    for missing in ("0.6", "0.5.2", "Unreleased"):
        with pytest.raises(pr.ReleaseError, match=f"no section {missing}"):
            pr.notes(NOTES, missing)


def test_release_notes_command(tmp_path: Path) -> None:
    (tmp_path / "CHANGELOG.md").write_text(NOTES)
    script = ROOT / "tools" / "release_notes.py"
    run = subprocess.run([sys.executable, script, "0.6.0"], cwd=tmp_path, capture_output=True, text=True, check=False)
    assert (run.returncode, run.stdout, run.stderr) == (0, "### Fixed\n\n- An icon.\n", "")
    run = subprocess.run([sys.executable, script, "0.7.0"], cwd=tmp_path, capture_output=True, text=True, check=False)
    assert run.returncode == 1
    assert "no section 0.7.0" in run.stderr
