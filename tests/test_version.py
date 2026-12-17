"""A single version: the one of daemon/Cargo.toml, reused by pyproject.toml and the Nix packages."""

import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def _load(*path):
    return tomllib.loads(ROOT.joinpath(*path).read_text())


def test_single_version():
    assert _load("pyproject.toml")["project"]["version"] == _load("daemon", "Cargo.toml")["package"]["version"]
