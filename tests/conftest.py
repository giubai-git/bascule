"""Common test setup: texts in English (source strings), whatever the machine locale."""

from __future__ import annotations

import ast
import os
import struct
from collections.abc import Iterator
from pathlib import Path

import pytest

from reprise.common import i18n

PO_DIR = Path(__file__).resolve().parent.parent / "po"


def parse_po(path: Path) -> dict[str, str]:
    """Minimal .po reader (our own files): msgid (with "\\0" + plural) -> msgstr (forms joined by "\\0")."""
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
