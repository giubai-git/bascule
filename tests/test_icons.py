# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Symbolic icons in the format GTK 4.20 and later read for icons of a theme."""

from __future__ import annotations

import xml.etree.ElementTree as ET
from pathlib import Path

import pytest

ICONS = Path(__file__).resolve().parent.parent / "data" / "app" / "icons"
SVG = "{http://www.w3.org/2000/svg}"
# https://docs.gtk.org/gtk4/icon-format.html: other elements and attributes are ignored by GTK,
# so a mask, a <polygon> or a stroke paint would be lost in the window and the status icon
ELEMENTS = {"svg", "path", "circle", "rect", "g"}
CLASSES = {"warning", "error", "success"}


@pytest.mark.parametrize("icon", sorted(ICONS.glob("*-symbolic.svg")), ids=lambda p: p.name)
def test_symbolic_format(icon: Path) -> None:
    """Filled paths only, colored by class; no mask, no stroke."""
    root = ET.parse(icon).getroot()
    for element in root.iter():
        tag = element.tag.removeprefix(SVG)
        assert tag in ELEMENTS, f"<{tag}> is ignored by GTK"
        assert not {"mask", "stroke", "stroke-width", "opacity"} & element.attrib.keys(), element.attrib
        assert set(element.get("class", "").split()) <= CLASSES
    assert any(e.tag == f"{SVG}path" and "class" not in e.attrib for e in root.iter()), "no foreground"


# Level of each state, never a hue: the theme chooses the hues (orange warning in GNOME Shell)
LEVELS = {
    "fr.giubai.Bascule-symbolic": set(),
    "fr.giubai.Bascule-paused-symbolic": set(),
    "fr.giubai.Bascule-soon-symbolic": {"warning"},
    "fr.giubai.Bascule-urgent-symbolic": {"error"},
    "fr.giubai.Bascule-scheduled-symbolic": {"success"},
    "fr.giubai.Bascule-uptodate-symbolic": {"success"},
}


@pytest.mark.parametrize(("name", "classes"), sorted(LEVELS.items()))
def test_badge_level(name: str, classes: set[str]) -> None:
    """One color class per state at most, and no blend of classes (fill-opacity) to fake a hue."""
    root = ET.parse(ICONS / f"{name}.svg").getroot()
    assert {e.get("class") for e in root.iter() if e.get("class")} == classes
    assert not any("fill-opacity" in e.attrib for e in root.iter())
