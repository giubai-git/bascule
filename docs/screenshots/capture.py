# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Screenshots of the Updates application for the README.

The application runs against a fake daemon (same D-Bus interface, values chosen per scene) at a
fixed date, and each window is rendered to a PNG file by GTK itself. Run from the repository root:

    xvfb-run -s "-screen 0 1600x1200x24" dbus-run-session -- python3 docs/screenshots/capture.py

Needs GTK 4, libadwaita 1.5 or later, PyGObject, the Adwaita icons and the Inter font.
"""

from __future__ import annotations

import datetime as dt
import os
import subprocess
import sys
import zoneinfo
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
TZ = zoneinfo.ZoneInfo("Europe/Paris")
NOW = int(dt.datetime(2026, 12, 14, 10, 12, tzinfo=TZ).timestamp())  # Monday morning
FRIDAY_18 = int(dt.datetime(2026, 12, 18, 18, 0, tzinfo=TZ).timestamp())
SCALE = 2
SCENES = ("pending", "schedule", "urgent", "history", "hours")
Note = tuple[str, str, str, str]  # title, description, category, url
# Version log of the pending generation, newest first (option release.versions)
LOG: list[tuple[str, list[Note]]] = [
    (
        "2026.12.2",
        [
            (
                "Teams meeting links",
                "A meeting link received by e-mail now opens in Teams, without going through the browser.",
                "improvement",
                "https://intranet.example.org/whats-new/teams",
            ),
            ("Printing on the floor printers", "Documents no longer stay stuck in the queue.", "fix", ""),
        ],
    ),
    # Never booted: announced with 2026.12.2
    ("2026.12.1", [("Faster start-up", "The computer is ready about ten seconds earlier.", "improvement", "")]),
    ("2026.11.2", [("New wallpaper", "Chosen by the staff.", "new", "")]),  # booted
    (
        "2026.11",
        [
            (
                "LibreOffice 25.8",
                "Documents from the city hall open with the right fonts.",
                "new",
                "https://intranet.example.org/whats-new/libreoffice",
            ),
            ("Wi-Fi at the reception desk", "The connection no longer drops every hour.", "fix", ""),
        ],
    ),
    ("2026.10", [("Firefox 140", "", "new", "")]),
]
BOOTED = "2026.11.2"
# History, oldest first: one entry per version (2026.09 is no longer in the log: no notes)
HISTORY = [
    (NOW - 97 * 86400, "2026.09", "user"),
    (NOW - 62 * 86400, "2026.10", "opportunistic"),
    (NOW - 20 * 86400, "2026.11.2", "schedule"),  # 2026.11 was never booted
]


def log_notes(versions: list[tuple[str, list[Note]]]) -> list[Note]:
    """Notes of several versions, newest first, without duplicates by title, 10 at most."""
    notes: list[Note] = []
    for n in (n for _, ns in versions for n in ns):
        if n[0] not in [m[0] for m in notes]:
            notes.append(n)
    return notes[:10]


def announced() -> list[tuple[str, list[Note]]]:
    """Versions announced by the pending generation: those before the booted version (§3.12)."""
    names = [v for v, _ in LOG]
    return LOG[: names.index(BOOTED)]


def history_notes(version: str, previous: str | None) -> list[Note]:
    """Notes of a history entry, read from the booted log (§3.6)."""
    booted = LOG[[v for v, _ in LOG].index(BOOTED) :]
    names = [v for v, _ in booted]
    if version not in names:
        return []
    at = names.index(version)
    if previous in names:
        prev = names.index(previous)
        return log_notes(booted[at:prev]) if prev > at else []
    return log_notes(booted[at : at + 1])


# ---------------------------------------------------------------- fake daemon (child process)


def fake_daemon(scene: str) -> None:
    """Serve the daemon interface with the values of a scene, until killed."""
    from gi.repository import Gio, GLib

    urgent = scene == "urgent"

    def items(notes: list[Note]) -> GLib.Variant:
        keys = ("title", "description", "category", "url")
        return GLib.Variant("aa{sv}", [{k: GLib.Variant("s", v) for k, v in zip(keys, n, strict=True)} for n in notes])

    props = {
        "Pending": GLib.Variant("b", True),
        "Phase": GLib.Variant("s", "urgent" if urgent else "normal"),
        "GraceGranted": GLib.Variant("b", False),
        "PendingSince": GLib.Variant("t", NOW - 3 * 86400),
        "RebootAt": GLib.Variant("t", NOW + 10 * 60 if urgent else FRIDAY_18),
        "Deadline": GLib.Variant("t", FRIDAY_18),
        "Scheduled": GLib.Variant("t", 0),
        "ExtendedUntil": GLib.Variant("t", 0),
        "ActiveHours": GLib.Variant("(yy)", (8, 18)),
        "ScheduleWindow": GLib.Variant("(tt)", (0, 0) if urgent else (NOW + 300, FRIDAY_18)),
        "Release": GLib.Variant(
            "a{sv}",
            {
                "version": GLib.Variant("s", LOG[0][0]),
                "announce": GLib.Variant("b", bool(announced())),
                "security": GLib.Variant("b", False),
                "notes": GLib.Variant("as", [n[0] for n in log_notes(announced())]),
                "items": items(log_notes(announced())),
                "detailsUrl": GLib.Variant("s", "https://intranet.example.org/whats-new"),
            },
        ),
        "Enforced": GLib.Variant("b", True),
        "BootCheck": GLib.Variant("s", "ok"),
        "UiSettings": GLib.Variant(
            "a{sv}",
            {
                "reminder-interval": GLib.Variant("u", 1800),
                "product-name": GLib.Variant("s", "NixOS"),
                # Default of the module: active hours left to the user
                "active-hours-user": GLib.Variant("b", True),
                "active-hours-default": GLib.Variant("(yy)", (8, 18)),
                "active-hours-max-length": GLib.Variant("y", 18),
                "active-hours-latest-end": GLib.Variant("y", 22),
            },
        ),
    }
    history = [  # oldest first, as sent by the daemon, with the notes it computes
        (t, version, reason, history_notes(version, HISTORY[k - 1][1] if k else None))
        for k, (t, version, reason) in enumerate(HISTORY)
    ]

    def entry(t: int, version: str, reason: str, notes: list[Note]) -> dict[str, GLib.Variant]:
        return {
            "time": GLib.Variant("t", t),
            "version": GLib.Variant("s", version),
            "reason": GLib.Variant("s", reason),
            "notes": GLib.Variant("as", [n[0] for n in notes]),
            "items": items(notes),
        }

    with (ROOT / "data" / "fr.giubai.Bascule1.xml").open() as f:
        iface = Gio.DBusNodeInfo.new_for_xml(f.read()).interfaces[0]

    def call(
        _c: Gio.DBusConnection,
        _s: str,
        _p: str,
        _i: str,
        method: str,
        _params: GLib.Variant,
        invocation: Gio.DBusMethodInvocation,
    ) -> None:
        if method == "GetHistory":
            invocation.return_value(GLib.Variant("(aa{sv})", ([entry(*h) for h in history],)))
        else:
            invocation.return_dbus_error("fr.giubai.Bascule1.Error.NotAuthorized", "screenshots")

    def get(_c: Gio.DBusConnection, _s: str, _p: str, _i: str, name: str) -> GLib.Variant | None:
        return props.get(name)

    def acquired(conn: Gio.DBusConnection, _name: str) -> None:
        conn.register_object("/fr/giubai/Bascule1", iface, call, get, None)

    def owned(_conn: Gio.DBusConnection, _name: str) -> None:
        print("ready", flush=True)

    Gio.bus_own_name(Gio.BusType.SESSION, "fr.giubai.Bascule1", Gio.BusNameOwnerFlags.NONE, acquired, owned, None)
    GLib.MainLoop().run()


# ---------------------------------------------------------------- application (child process)


def expand_latest(widget: Any) -> bool:  # noqa: ANN401 (Gtk.Widget, imported late)
    """Opens the most recent history entry, to show the notes it brought."""
    from gi.repository import Adw

    stack = [widget]
    while stack:
        w = stack.pop(0)
        if isinstance(w, Adw.ExpanderRow):
            w.set_expanded(True)
            return False
        child = w.get_first_child()
        while child is not None:
            stack.append(child)
            child = child.get_next_sibling()
    return False


def application(scene: str, out: str) -> None:
    """Start the application on the scene and save its window to `out`."""
    import time

    time.time = lambda: float(NOW)  # fixed date for reproducible texts
    sys.path.insert(0, str(ROOT))
    import gi

    gi.require_version("Gtk", "4.0")
    gi.require_version("Adw", "1")
    gi.require_version("Graphene", "1.0")
    from gi.repository import Gdk, GLib, Graphene, Gtk

    from bascule.app import main as app_main
    from bascule.app import session

    session.local_tz = lambda: TZ

    class App(app_main.App):
        """The application without notifications (no GNOME Shell here)."""

        def _run_plan(self) -> bool:
            return False

        def _announce_up_to_date(self) -> None:
            pass

    app = App()

    def render(widget: Gtk.Widget) -> bool:
        w, h = widget.get_width(), widget.get_height()
        print("size", w, h, file=sys.stderr)
        snap = Gtk.Snapshot()
        snap.scale(SCALE, SCALE)  # sharp on high-density screens
        Gtk.WidgetPaintable.new(widget).snapshot(snap, w, h)
        bounds = Graphene.Rect().init(0, 0, w * SCALE, h * SCALE)
        texture = widget.get_native().get_renderer().render_texture(snap.to_node(), bounds)
        texture.save_to_png(out)
        app.quit()
        return False

    def ready() -> bool:
        settings = Gtk.Settings.get_default()
        settings.set_property("gtk-font-name", "Inter 11")
        settings.set_property("gtk-icon-theme-name", "Adwaita")
        # State icons of the application, as installed by the package
        Gtk.IconTheme.get_for_display(Gdk.Display.get_default()).add_search_path(str(ROOT / "data"))
        from bascule.app.window import MainWindow

        win = app.window = MainWindow(app)
        win.connect("close-request", app._on_close)
        win.set_default_size(560, 940 if scene != "history" else 640)
        app.present()
        if scene == "schedule":
            app.activate_action("schedule", None)
        elif scene == "hours":
            app.activate_action("active-hours", None)
        elif scene == "history":
            win.show_history()
            GLib.timeout_add(500, expand_latest, win)
        GLib.timeout_add(1500, render, win)
        return False

    app.connect("startup", lambda *_: GLib.idle_add(ready))
    app.run([])


# ---------------------------------------------------------------- driver


def main() -> None:
    """Render every scene, in English."""
    if len(sys.argv) == 3 and sys.argv[1] == "--daemon":
        return fake_daemon(sys.argv[2])
    if len(sys.argv) == 4 and sys.argv[1] == "--app":
        return application(sys.argv[2], sys.argv[3])
    env = dict(
        os.environ,
        LANGUAGE="en",
        LANG="en_US.UTF-8",
        BASCULE_BUS="session",
        BASCULE_SKIP_SESSION_CHECK="1",
        GTK_A11Y="none",
    )
    for scene in SCENES:
        daemon = subprocess.Popen([sys.executable, __file__, "--daemon", scene], stdout=subprocess.PIPE, text=True)
        assert daemon.stdout is not None
        assert daemon.stdout.readline().strip() == "ready"
        out = HERE / f"{scene}.en.png"  # name kept: the AppStream file links to these images
        subprocess.run([sys.executable, __file__, "--app", scene, out], env=env, check=True, timeout=60)
        daemon.terminate()
        daemon.wait()
        print(out)


if __name__ == "__main__":
    main()
