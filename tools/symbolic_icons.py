# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Writes the state icons of data/app/icons/ in the symbolic icon format of GTK.

GTK 4.20 and later read symbolic icons with a parser of their own: <path>, <circle> and <rect>
only, colored by their class (none: foreground; warning, error, success), and no <mask>, <defs>,
<polygon> or stroke paint (https://docs.gtk.org/gtk4/icon-format.html). Each icon is therefore
made of filled paths: the strokes are turned into outlines, and the cut-outs (badge out of the
arrow, "!" out of the disc) are computed here, with skia-pathops.

Colors tell a level, not a hue: the theme chooses the hue of each class (GNOME Shell draws the
top bar with the palette of St, whose warning is orange; GTK uses an amber). The badges therefore
rise from the foreground (restart needed) to warning (less than 24 h) then error (urgent), and
each state has a shape of its own, so that no state depends on a given hue.

    nix-shell -p 'python3.withPackages (p: [ p.skia-pathops ])' --run 'python3 tools/symbolic_icons.py'
"""

from __future__ import annotations

import math
from pathlib import Path

import pathops

ICON_DIR = Path(__file__).resolve().parent.parent / "data" / "app" / "icons"
ROUND = (pathops.LineCap.ROUND_CAP, pathops.LineJoin.ROUND_JOIN)
# Colors of the palette, for viewers that do not recolor (GTK sets its own)
FG, WARNING, ERROR, SUCCESS = "#222222", "#e5a50a", "#c01c28", "#26a269"
BADGE = (12.3, 12.3)  # center of the badge, at the bottom right


def circle(cx: float, cy: float, r: float) -> pathops.Path:
    """Disc, as four cubic arcs."""
    k = 0.5522847498 * r
    p = pathops.Path()
    p.moveTo(cx + r, cy)
    p.cubicTo(cx + r, cy + k, cx + k, cy + r, cx, cy + r)
    p.cubicTo(cx - k, cy + r, cx - r, cy + k, cx - r, cy)
    p.cubicTo(cx - r, cy - k, cx - k, cy - r, cx, cy - r)
    p.cubicTo(cx + k, cy - r, cx + r, cy - k, cx + r, cy)
    p.close()
    return p


def arc(cx: float, cy: float, r: float, start: float, end: float) -> pathops.Path:
    """Open arc (angles in degrees, y downwards as in SVG), in steps of 45 degrees at most."""
    p = pathops.Path()
    steps = math.ceil(abs(end - start) / 45)
    a0 = math.radians(start)
    p.moveTo(cx + r * math.cos(a0), cy + r * math.sin(a0))
    for i in range(steps):
        a = math.radians(start + (end - start) * i / steps)
        b = math.radians(start + (end - start) * (i + 1) / steps)
        k = 4 / 3 * math.tan((b - a) / 4) * r
        p.cubicTo(
            cx + r * math.cos(a) - k * math.sin(a),
            cy + r * math.sin(a) + k * math.cos(a),
            cx + r * math.cos(b) + k * math.sin(b),
            cy + r * math.sin(b) - k * math.cos(b),
            cx + r * math.cos(b),
            cy + r * math.sin(b),
        )
    return p


def polyline(*points: tuple[float, float], closed: bool = False) -> pathops.Path:
    """Path through the points."""
    p = pathops.Path()
    p.moveTo(*points[0])
    for pt in points[1:]:
        p.lineTo(*pt)
    if closed:
        p.close()
    return p


def stroked(p: pathops.Path, width: float) -> pathops.Path:
    """Outline of a stroke with round caps and joins."""
    out = pathops.Path()
    out.addPath(p)
    out.stroke(width, *ROUND, 4)
    out.convertConicsToQuads()  # round caps come as conics
    return pathops.simplify(out)


def union(*paths: pathops.Path) -> pathops.Path:
    """Union of filled paths."""
    out = paths[0]
    for p in paths[1:]:
        out = pathops.op(out, p, pathops.PathOp.UNION)
    return out


def minus(a: pathops.Path, b: pathops.Path) -> pathops.Path:
    """a without b."""
    return pathops.op(a, b, pathops.PathOp.DIFFERENCE)


def svg_d(p: pathops.Path) -> str:
    """SVG path data, two decimals."""
    out = []
    for verb, pts in p:
        coords = " ".join(f"{x:.2f} {y:.2f}".replace(".00", "") for x, y in pts)
        letter = {
            pathops.PathVerb.MOVE: "M",
            pathops.PathVerb.LINE: "L",
            pathops.PathVerb.QUAD: "Q",
            pathops.PathVerb.CUBIC: "C",
            pathops.PathVerb.CLOSE: "Z",
        }[verb]
        out.append(letter + coords)
    return "".join(out)


def arrow(gap: float) -> pathops.Path:
    """Restart arrow (circle of radius 5.5, arrowhead at the top right), minus the badge area."""
    body = union(stroked(arc(8, 8, 5.5, 0, 315), 1.6), stroked(polyline((12.3, 1.6), (12.3, 4.4), (9.5, 4.4)), 1.6))
    return minus(body, circle(*BADGE, gap))


def star() -> pathops.Path:
    """Eight-pointed star of the badge."""
    pts = []
    for i in range(16):
        r = 3.63 if i % 2 == 0 else 1.75  # outer and inner radius (the former outline included)
        a = math.radians(-90 + 22.5 * i)
        pts.append((BADGE[0] - 0.05 + r * math.cos(a), BADGE[1] - 0.05 + r * math.sin(a)))
    return polyline(*pts, closed=True)


def bang() -> pathops.Path:
    """Exclamation mark of the urgent badge."""
    return union(stroked(polyline((12.3, 10.35), (12.3, 12.75)), 1.25), circle(12.3, 14.15, 0.68))


ICONS = {
    "fr.giubai.Bascule-symbolic": (
        "Restart needed: eight-pointed star (foreground: no alert yet)",
        [("", arrow(5.6)), ("", star())],
    ),
    "fr.giubai.Bascule-scheduled-symbolic": (
        "Restart scheduled by the user: clock (success)",
        [
            ("", arrow(5.6)),
            (
                "success",
                union(
                    minus(circle(*BADGE, 3.275), circle(*BADGE, 2.125)),
                    stroked(polyline((12.3, 11), (12.3, 12.5), (13.3, 13.25)), 1.05),
                ),
            ),
        ],
    ),
    "fr.giubai.Bascule-soon-symbolic": (
        "Less than 24 h: dot (warning)",
        [("", arrow(5.6)), ("warning", circle(*BADGE, 3.1))],
    ),
    "fr.giubai.Bascule-urgent-symbolic": (
        'Urgent: red disc with "!" cut out (error)',
        [("", arrow(5.6)), ("error", minus(circle(*BADGE, 3.55), bang()))],
    ),
    "fr.giubai.Bascule-paused-symbolic": (
        "Automatic restart suspended: pause (foreground)",
        [
            (
                "",
                union(
                    arrow(5.6),
                    stroked(polyline((11.1, 10.4), (11.1, 14.4)), 1.5),
                    stroked(polyline((13.5, 10.4), (13.5, 14.4)), 1.5),
                ),
            )
        ],
    ),
    "fr.giubai.Bascule-uptodate-symbolic": (
        "Up to date: check cut out of a disc (success)",
        [
            ("", arrow(5.6)),
            ("success", minus(circle(*BADGE, 3.3), stroked(polyline((10.5, 12.4), (11.7, 13.6), (14.1, 11)), 1.3))),
        ],
    ),
}
COLORS = {"": FG, "warning": WARNING, "error": ERROR, "success": SUCCESS}


def write(name: str, comment: str, parts: list[tuple[str, pathops.Path]]) -> None:
    """One SVG file of filled paths."""
    lines = [
        '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16">',
        f"  <!-- {comment}; generated by tools/symbolic_icons.py -->",
    ]
    for cls, path in parts:
        attrs = f' class="{cls}"' if cls else ""
        lines.append(f'  <path{attrs} d="{svg_d(path)}" fill="{COLORS[cls]}"/>')
    lines.append("</svg>")
    (ICON_DIR / f"{name}.svg").write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    for icon_name, (text, shapes) in ICONS.items():
        write(icon_name, text, shapes)
