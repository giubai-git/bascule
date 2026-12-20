# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""What's new: notes read from the daemon and grouped by category (no GTK)."""

from __future__ import annotations

from typing import Any, Final

# Same values and order as the daemon (release.rs, CATEGORIES)
CATEGORIES: Final = ("new", "improvement", "fix", "security", "removed")

Note = dict[str, str]


def items(d: dict[str, Any]) -> list[Note]:
    """Notes of the Release property or of a history entry: title, description, category, url.

    Reads `items`; without it (daemon of an earlier version), the titles of `notes`.
    """
    raw = d.get("items")
    if not raw:
        return [{"title": str(t), "description": "", "category": "", "url": ""} for t in d.get("notes", []) if t]
    out: list[Note] = []
    for entry in raw:
        e = dict(entry)
        title = str(e.get("title", ""))
        if not title:
            continue
        category = str(e.get("category", ""))
        url = str(e.get("url", ""))
        out.append(
            {
                "title": title,
                "description": str(e.get("description", "")),
                "category": category if category in CATEGORIES else "",
                "url": url if url.startswith("https://") else "",  # already checked by the daemon
            }
        )
    return out


def grouped(notes: list[Note]) -> list[tuple[str, list[Note]]]:
    """Notes grouped by category.

    Notes without a category come first (category ""), then one group per category in the order
    of CATEGORIES; the order of the administrator is kept inside a group.
    """
    order = ("", *CATEGORIES)
    return [(c, [n for n in notes if n["category"] == c]) for c in order if any(n["category"] == c for n in notes)]
