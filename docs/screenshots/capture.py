# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Screenshots of the Updates application for the README.

The application runs against a fake daemon (same D-Bus interface, values chosen per scene) at a
fixed date, and each window is rendered to a PNG file by GTK itself. Run from the repository root:

    msgfmt po/fr.po -o /tmp/locale/fr/LC_MESSAGES/bascule.mo
    BASCULE_LOCALEDIR=/tmp/locale xvfb-run -s "-screen 0 1600x1200x24" \
        dbus-run-session -- python3 docs/screenshots/capture.py

Needs GTK 4, libadwaita 1.5 or later, PyGObject, the Adwaita icons and the Inter font.
"""

from __future__ import annotations

import datetime as dt
import os
import subprocess
import sys
import zoneinfo
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
TZ = zoneinfo.ZoneInfo("Europe/Paris")
NOW = int(dt.datetime(2026, 12, 14, 10, 12, tzinfo=TZ).timestamp())  # Monday morning
FRIDAY_18 = int(dt.datetime(2026, 12, 18, 18, 0, tzinfo=TZ).timestamp())
SCALE = 2
SCENES = ("pending", "schedule", "urgent", "history", "hours")
NOTES = {  # title, description, category, url
    "en": [
        (
            "Teams meeting links",
            "A meeting link received by e-mail now opens in Teams, without going through the browser.",
            "improvement",
            "https://intranet.example.org/whats-new/teams",
        ),
        ("Faster start-up", "The computer is ready about ten seconds earlier.", "improvement", ""),
        ("New wallpaper", "", "new", ""),
        ("Printing on the floor printers", "Documents no longer stay stuck in the queue.", "fix", ""),
    ],
    "fr": [
        (
            "Liens de réunion Teams",
            "Un lien de réunion reçu par courriel s'ouvre maintenant dans Teams, sans passer par le navigateur.",
            "improvement",
            "https://intranet.example.org/nouveautes/teams",
        ),
        ("Démarrage plus rapide", "Le poste est prêt une dizaine de secondes plus tôt.", "improvement", ""),
        ("Nouveau fond d'écran", "", "new", ""),
        ("Impression sur les imprimantes d'étage", "Les documents ne restent plus bloqués dans la file.", "fix", ""),
    ],
}


# ---------------------------------------------------------------- fake daemon (child process)


def fake_daemon(scene: str, lang: str) -> None:
    """Serve the daemon interface with the values of a scene, until killed."""
    from gi.repository import Gio, GLib

    urgent = scene == "urgent"

    def items(notes: list[tuple[str, str, str, str]]) -> GLib.Variant:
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
                "version": GLib.Variant("s", "2026.12"),
                "announce": GLib.Variant("b", True),
                "security": GLib.Variant("b", False),
                "notes": GLib.Variant("as", [n[0] for n in NOTES[lang]]),
                "items": items(NOTES[lang]),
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
    history = [  # oldest first, as sent by the daemon; 2026.12 is still pending
        (NOW - 97 * 86400, "2026.09", "user", []),
        (NOW - 62 * 86400, "2026.10", "opportunistic", NOTES[lang][2:]),
        (NOW - 34 * 86400, "2026.11", "schedule", NOTES[lang][1:2]),
    ]

    def entry(t: int, version: str, reason: str, notes: list[tuple[str, str, str, str]]) -> dict[str, GLib.Variant]:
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
        win.set_default_size(560, 940 if scene != "history" else 420)
        app.present()
        if scene == "schedule":
            app.activate_action("schedule", None)
        elif scene == "hours":
            app.activate_action("active-hours", None)
        elif scene == "history":
            win.show_history()
        GLib.timeout_add(1500, render, win)
        return False

    app.connect("startup", lambda *_: GLib.idle_add(ready))
    app.run([])


# ---------------------------------------------------------------- driver


def main() -> None:
    """Render every scene in both languages."""
    if len(sys.argv) == 4 and sys.argv[1] == "--daemon":
        return fake_daemon(sys.argv[2], sys.argv[3])
    if len(sys.argv) == 4 and sys.argv[1] == "--app":
        return application(sys.argv[2], sys.argv[3])
    for lang in ("en", "fr"):
        env = dict(
            os.environ,
            LANGUAGE=lang,
            LANG="fr_FR.UTF-8" if lang == "fr" else "en_US.UTF-8",
            BASCULE_BUS="session",
            BASCULE_SKIP_SESSION_CHECK="1",
            GTK_A11Y="none",
        )
        for scene in SCENES:
            daemon = subprocess.Popen(
                [sys.executable, __file__, "--daemon", scene, lang], stdout=subprocess.PIPE, text=True
            )
            assert daemon.stdout is not None
            assert daemon.stdout.readline().strip() == "ready"
            out = HERE / f"{scene}.{lang}.png"
            subprocess.run([sys.executable, __file__, "--app", scene, out], env=env, check=True, timeout=60)
            daemon.terminate()
            daemon.wait()
            print(out)


if __name__ == "__main__":
    main()
