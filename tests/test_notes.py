# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""What's new: notes read from the daemon and grouped by category."""

from bascule.common import notes


def test_items_and_earlier_daemon() -> None:
    release = {
        "notes": ["A", "B", "C"],
        "items": [
            {"title": "A", "description": "", "category": "", "url": ""},
            {"title": "B", "description": "Text.", "category": "fix", "url": "https://intranet.example.org/b"},
            {"title": "C", "description": "", "category": "unknown", "url": "http://intranet.example.org/c"},
            {"title": "", "description": "no title"},
        ],
    }
    got = notes.items(release)
    assert [n["title"] for n in got] == ["A", "B", "C"]
    assert got[1] == {"title": "B", "description": "Text.", "category": "fix", "url": "https://intranet.example.org/b"}
    assert got[2]["category"] == ""
    assert got[2]["url"] == ""
    # Daemon of an earlier version: titles only
    assert notes.items({"notes": ["A", ""]}) == [{"title": "A", "description": "", "category": "", "url": ""}]
    assert notes.items({}) == []


def test_grouped_by_category() -> None:
    def n(title: str, category: str = "") -> dict[str, str]:
        return {"title": title, "description": "", "category": category, "url": ""}

    got = notes.grouped([n("x", "fix"), n("a"), n("y", "new"), n("z", "fix"), n("b")])
    assert [(c, [e["title"] for e in entries]) for c, entries in got] == [
        ("", ["a", "b"]),
        ("new", ["y"]),
        ("fix", ["x", "z"]),
    ]
    assert notes.grouped([]) == []
