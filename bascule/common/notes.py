# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""What's new: notes read from the daemon and grouped by category (no GTK)."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Final

# Same values and order as the daemon (release.rs, CATEGORIES)
CATEGORIES: Final = ("new", "improvement", "fix", "security", "removed")


@dataclass(frozen=True)
class Note:
    """One entry of what's new, as passed on by the daemon: plain text, never markup."""

    title: str
    description: str = ""
    category: str = ""  # one of CATEGORIES, or ""
    url: str = ""  # "Learn more" link, https and already checked by the daemon, or ""


def items(d: dict[str, Any]) -> list[Note]:
    """Notes of the Release property or of a history entry (its `items`); a note without a title is skipped."""
    out: list[Note] = []
    for entry in d.get("items", []):
        e = dict(entry)
        title = str(e.get("title", ""))
        if not title:
            continue
        category = str(e.get("category", ""))
        url = str(e.get("url", ""))
        out.append(
            Note(
                title=title,
                description=str(e.get("description", "")),
                category=category if category in CATEGORIES else "",
                url=url if url.startswith("https://") else "",  # already checked by the daemon
            )
        )
    return out


def grouped(notes: list[Note]) -> list[tuple[str, list[Note]]]:
    """Notes grouped by category.

    Notes without a category come first (category ""), then one group per category in the order
    of CATEGORIES; the order of the administrator is kept inside a group.
    """
    order = ("", *CATEGORIES)
    return [(c, [n for n in notes if n.category == c]) for c in order if any(n.category == c for n in notes)]
