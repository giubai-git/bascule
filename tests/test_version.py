"""A single version: the one of daemon/Cargo.toml, reused by pyproject.toml and the Nix packages."""

import os
import tomllib

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def _load(*path):
    with open(os.path.join(ROOT, *path), "rb") as f:
        return tomllib.load(f)


def test_single_version():
    assert _load("pyproject.toml")["project"]["version"] == _load("daemon", "Cargo.toml")["package"]["version"]
