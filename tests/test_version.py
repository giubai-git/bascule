# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""A single version: the one of daemon/Cargo.toml, reused by pyproject.toml and the Nix packages."""

import tomllib
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent


def _load(*path: str) -> dict[str, Any]:
    return tomllib.loads(ROOT.joinpath(*path).read_text())


def test_single_version() -> None:
    assert _load("pyproject.toml")["project"]["version"] == _load("daemon", "Cargo.toml")["package"]["version"]
