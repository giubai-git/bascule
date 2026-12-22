# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""What's new: notes read from the daemon and grouped by category."""

from bascule.common import notes


def test_items() -> None:
    release = {
        "items": [
            {"title": "A", "description": "", "category": "", "url": ""},
            {"title": "B", "description": "Text.", "category": "fix", "url": "https://intranet.example.org/b"},
            {"title": "C", "description": "", "category": "unknown", "url": "http://intranet.example.org/c"},
            {"title": "", "description": "no title"},
        ],
    }
    got = notes.items(release)
    assert [n.title for n in got] == ["A", "B", "C"]
    assert got[1] == notes.Note("B", "Text.", "fix", "https://intranet.example.org/b")
    assert got[2] == notes.Note("C")  # unknown category and http link dropped
    # Titles alone (`notes`, no longer published by the daemon) are not read
    assert notes.items({"notes": ["A"]}) == []
    assert notes.items({}) == []


def test_grouped_by_category() -> None:
    n = notes.Note
    got = notes.grouped([n("x", category="fix"), n("a"), n("y", category="new"), n("z", category="fix"), n("b")])
    assert [(c, [e.title for e in entries]) for c, entries in got] == [
        ("", ["a", "b"]),
        ("new", ["y"]),
        ("fix", ["x", "z"]),
    ]
    assert notes.grouped([]) == []
