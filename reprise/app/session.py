"""Class of the graphical session (logind) and local time zone."""

from __future__ import annotations

import os
import zoneinfo

from gi.repository import Gio, GLib


def graphical_session_class() -> str:
    """logind class of the user's graphical session ("user", "greeter"…); "" if unknown."""
    try:
        bus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)
        user = bus.call_sync(
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "GetUser",
            GLib.Variant("(u)", (os.getuid(),)),
            GLib.VariantType("(o)"),
            Gio.DBusCallFlags.NONE,
            5000,
            None,
        ).unpack()[0]
        display = bus.call_sync(
            "org.freedesktop.login1",
            user,
            "org.freedesktop.DBus.Properties",
            "Get",
            GLib.Variant("(ss)", ("org.freedesktop.login1.User", "Display")),
            GLib.VariantType("(v)"),
            Gio.DBusCallFlags.NONE,
            5000,
            None,
        ).unpack()[0]
        _sid, path = display
        if not path or path == "/":
            return ""
        cls = bus.call_sync(
            "org.freedesktop.login1",
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            GLib.Variant("(ss)", ("org.freedesktop.login1.Session", "Class")),
            GLib.VariantType("(v)"),
            Gio.DBusCallFlags.NONE,
            5000,
            None,
        ).unpack()[0]
        return str(cls)
    except GLib.Error:
        return ""


def local_tz() -> zoneinfo.ZoneInfo:
    try:
        with open("/etc/localtime", "rb") as f:
            return zoneinfo.ZoneInfo.from_file(f)
    except (OSError, ValueError):
        return zoneinfo.ZoneInfo("UTC")
