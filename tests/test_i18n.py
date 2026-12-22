# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Translations: every displayed string has a French translation, with the same placeholders."""

from __future__ import annotations

import datetime as dt
import re
import string
from pathlib import Path
from zoneinfo import ZoneInfo

from bascule.app import notify
from bascule.common import i18n, text

from .conftest import PO_DIR, parse_po

SOURCES = Path(__file__).resolve().parent.parent / "bascule"
CALL = re.compile(r'\b(?:_|ngettext)\(\s*"((?:[^"\\]|\\.)*)"(?:\s*,\s*"((?:[^"\\]|\\.)*)")?')
TZ = ZoneInfo("Europe/Paris")
NOW = int(dt.datetime(2026, 12, 10, 16, 0, tzinfo=TZ).timestamp())  # Thursday
LATER = int(dt.datetime(2026, 12, 18, 18, 0, tzinfo=TZ).timestamp())  # Friday


def _strings(path: Path) -> set[str]:
    calls = CALL.finditer(path.read_text(encoding="utf-8"))
    return {m.group(1) + ("\0" + m.group(2) if m.group(2) else "") for m in calls}


def _source_strings() -> set[str]:
    return {s for path in SOURCES.rglob("*.py") for s in _strings(path)}


def _fields(s: str) -> set[str]:
    return {f for _, f, _, _ in string.Formatter().parse(s) if f}


def test_every_string_translated_in_french() -> None:
    po = parse_po(PO_DIR / "fr.po")
    for msgid in _source_strings():
        assert po.get(msgid), f"not translated: {msgid!r}"
        for form in po[msgid].split("\0"):
            assert _fields(form) == _fields(msgid.split("\0")[0]), f"placeholders differ: {msgid!r}"


def test_no_obsolete_translation() -> None:
    assert set(parse_po(PO_DIR / "fr.po")) - {""} <= _source_strings()


def test_potfiles_lists_every_file_with_texts() -> None:
    listed = (PO_DIR / "POTFILES.in").read_text(encoding="utf-8").splitlines()
    assert listed == sorted(str(p.relative_to(SOURCES.parent)) for p in SOURCES.rglob("*.py") if _strings(p))


def test_french_texts(localedir: str) -> None:
    i18n.use(["fr"], localedir)
    assert text.when(LATER, NOW, TZ) == "vendredi 18 décembre à 18:00"
    assert text.when(NOW + 3600, NOW, TZ) == "aujourd'hui à 17:00"
    # Non-breaking space between the number and the unit (French typography)
    assert text.duration(3 * 86400) == "3\u00a0jours"
    assert text.duration(60) == "1\u00a0minute"
    assert text.whats_new_count(1) == "1 nouveauté"
    assert text.whats_new_count(3) == "3 nouveautés"
    assert text.active_hours(8, 18) == "8 h – 18 h"
    items = [{"title": t, "description": "", "category": "", "url": ""} for t in ("A", "B", "C")]
    n, _ = notify.up_to_date([{"version": "v2", "items": items}], "v1")
    assert n is not None
    assert n.body == "3 nouveautés : A · B …"
    assert n.title == "Votre poste est à jour"
    assert text.daemon_error("OutOfWindow", "x") == "Heure en dehors de la plage autorisée."


def test_english_texts() -> None:
    assert text.when(LATER, NOW, TZ) == "Friday, December 18 at 18:00"
    assert text.duration(3600) == "1 hour"
    assert text.duration(5 * 3600) == "5 hours"
    assert text.daemon_error("Unknown", "raw message") == "raw message"
