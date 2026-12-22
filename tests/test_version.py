# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""A single version: the one of daemon/Cargo.toml, repeated where it appears (tools/prepare_release.py)."""

import re
import tomllib
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent


def _load(*path: str) -> dict[str, Any]:
    return tomllib.loads(ROOT.joinpath(*path).read_text())


def _version() -> str:
    return str(_load("daemon", "Cargo.toml")["package"]["version"])


def test_single_version() -> None:
    assert _load("pyproject.toml")["project"]["version"] == _version()


def test_translation_headers() -> None:
    for name in ("bascule.pot", "fr.po"):
        assert f'"Project-Id-Version: bascule {_version()}\\n"' in ROOT.joinpath("po", name).read_text()


def test_newest_appstream_release() -> None:
    text = ROOT.joinpath("data", "app", "fr.giubai.Bascule.metainfo.xml").read_text()
    newest = re.search(r'<release version="([^"]+)"', text)
    assert newest is not None
    assert newest.group(1) == _version()
