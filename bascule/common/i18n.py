# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Translations (gettext domain "bascule"): English source strings, French in po/fr.po.

The language follows the session locale (LANGUAGE, LC_ALL, LC_MESSAGES, LANG). Catalogs are
looked up in BASCULE_LOCALEDIR, then in <prefix>/share/locale next to the installed package.
"""

from __future__ import annotations

import gettext
import os
from pathlib import Path
from typing import Final

DOMAIN: Final = "bascule"


def _localedir() -> str | None:
    env = os.environ.get("BASCULE_LOCALEDIR")
    if env:
        return env
    # <prefix>/lib/pythonX.Y/site-packages/bascule/common/i18n.py -> <prefix>/share/locale
    parents = Path(__file__).resolve().parents
    if len(parents) > 5:
        candidate = parents[5] / "share" / "locale"
        if candidate.is_dir():
            return str(candidate)
    return None


_catalog: gettext.NullTranslations = gettext.translation(DOMAIN, _localedir(), fallback=True)


def use(languages: list[str] | None = None, localedir: str | None = None) -> None:
    """Select the catalog again (tests, or after a locale change)."""
    global _catalog
    _catalog = gettext.translation(DOMAIN, localedir or _localedir(), languages=languages, fallback=True)


def _(message: str) -> str:
    return _catalog.gettext(message)


def ngettext(singular: str, plural: str, n: int) -> str:
    """Translate a message with a singular and a plural form."""
    return _catalog.ngettext(singular, plural, n)
