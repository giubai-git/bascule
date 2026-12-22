# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Common test setup.

Texts in English (source strings), whatever the machine locale; a fixed time, time zone and
daemon state for the decisions of the application.
"""

from __future__ import annotations

import ast
import os
import struct
from collections.abc import Callable, Iterator
from pathlib import Path
from zoneinfo import ZoneInfo

import pytest

from bascule.common import i18n
from bascule.common.contract import Snapshot

PO_DIR = Path(__file__).resolve().parent.parent / "po"


def parse_po(path: Path) -> dict[str, str]:
    r"""Minimal .po reader (our own files): msgid (with "\0" + plural) -> msgstr (forms joined by "\0")."""
    entries: dict[str, str] = {}
    key: str | None = None
    current: dict[str, str] = {}

    def flush() -> None:
        if "msgid" in current:
            mid = current["msgid"] + ("\0" + current["msgid_plural"] if "msgid_plural" in current else "")
            forms = [current[k] for k in sorted(current) if k.startswith("msgstr")]
            entries[mid] = "\0".join(forms)
        current.clear()

    for raw in [*path.read_text(encoding="utf-8").splitlines(), ""]:
        line = raw.strip()
        if not line:
            flush()
            key = None
        elif line.startswith("#"):
            continue
        elif line.startswith('"'):
            assert key is not None
            current[key] += ast.literal_eval(line)
        else:
            key, _, value = line.partition(" ")
            key = key.replace("[", "_").replace("]", "")
            current[key] = ast.literal_eval(value)
    return entries


def write_mo(entries: dict[str, str], path: Path) -> None:
    """Writes a GNU .mo catalog (no hash table), enough for gettext."""
    keys = sorted(entries)
    ids = [k.encode() for k in keys]
    strs = [entries[k].encode() for k in keys]
    n = len(keys)
    start = 7 * 4 + 16 * n
    offsets, blob = [], b""
    for b in ids:
        offsets.append((len(b), start + len(blob)))
        blob += b + b"\0"
    trans = []
    for b in strs:
        trans.append((len(b), start + len(blob)))
        blob += b + b"\0"
    header = struct.pack("<7I", 0x950412DE, 0, n, 7 * 4, 7 * 4 + 8 * n, 0, 0)
    table = b"".join(struct.pack("<2I", *o) for o in offsets) + b"".join(struct.pack("<2I", *t) for t in trans)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(header + table + blob)


@pytest.fixture(scope="session")
def localedir(tmp_path_factory: pytest.TempPathFactory) -> str:
    """Catalogs of po/ compiled into a temporary locale directory."""
    root = tmp_path_factory.mktemp("locale")
    for lang in (PO_DIR / "LINGUAS").read_text().split():
        write_mo(parse_po(PO_DIR / f"{lang}.po"), root / lang / "LC_MESSAGES" / f"{i18n.DOMAIN}.mo")
    return str(root)


@pytest.fixture(autouse=True)
def english() -> Iterator[None]:
    i18n.use(["en"], localedir=os.devnull)
    yield
    i18n.use(["en"], localedir=os.devnull)


@pytest.fixture
def now() -> int:
    """Fixed time of the decision tests (December 2026)."""
    return 1_797_000_000


@pytest.fixture
def tz() -> ZoneInfo:
    """Time zone of the decision tests (with daylight saving time)."""
    return ZoneInfo("Europe/Paris")


@pytest.fixture
def snapshot(now: int) -> Callable[..., Snapshot]:
    """Daemon state with an update pending (restart in 3 days); keyword arguments replace properties."""

    def make(**properties: object) -> Snapshot:
        base: dict[str, object] = {
            "Pending": True,
            "Phase": "normal",
            "RebootAt": now + 3 * 86400,
            "Scheduled": 0,
            "Enforced": True,
            "Release": {
                "version": "2026.12.12",
                "notes": ["A"],
                "items": [{"title": "A", "description": "", "category": "", "url": ""}],
                "announce": True,
                "security": False,
                "detailsUrl": "",
            },
            "ScheduleWindow": (now + 900, now + 3 * 86400),
            "UiSettings": {"reminder-interval": 3600},
            "BootCheck": "ok",
            "GraceGranted": False,
        }
        return Snapshot.from_properties(base | properties)

    return make
