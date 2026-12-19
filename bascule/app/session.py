# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Class of the graphical session (logind) and local time zone."""

from __future__ import annotations

import functools
import logging
import os
import zoneinfo
from pathlib import Path
from typing import Any, Final

from gi.repository import Gio, GLib

log = logging.getLogger(__name__)

LOGIN1: Final = "org.freedesktop.login1"


def _property(bus: Gio.DBusConnection, path: str, iface: str, name: str) -> Any:  # noqa: ANN401 (D-Bus value: its type depends on the property)
    """One logind property (5 s at most)."""
    reply = bus.call_sync(
        LOGIN1,
        path,
        "org.freedesktop.DBus.Properties",
        "Get",
        GLib.Variant("(ss)", (iface, name)),
        GLib.VariantType("(v)"),
        Gio.DBusCallFlags.NONE,
        5000,
        None,
    )
    return reply.unpack()[0]


def graphical_session_class() -> str:
    """logind class of the user's graphical session ("user", "greeter"…); "" if unknown."""
    try:
        bus = Gio.bus_get_sync(Gio.BusType.SYSTEM, None)
        user = bus.call_sync(
            LOGIN1,
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "GetUser",
            GLib.Variant("(u)", (os.getuid(),)),
            GLib.VariantType("(o)"),
            Gio.DBusCallFlags.NONE,
            5000,
            None,
        ).unpack()[0]
        _sid, path = _property(bus, user, "org.freedesktop.login1.User", "Display")
        if not path or path == "/":
            return ""
        return str(_property(bus, path, "org.freedesktop.login1.Session", "Class"))
    except GLib.Error as e:
        log.warning("session class unknown (logind): %s", e.message)
        return ""


def local_tz() -> zoneinfo.ZoneInfo:
    """Local time zone from /etc/localtime; UTC if unreadable."""
    try:
        with Path("/etc/localtime").open("rb") as f:
            return zoneinfo.ZoneInfo.from_file(f)
    except (OSError, ValueError) as e:
        _report_tz_fallback(str(e))
        return zoneinfo.ZoneInfo("UTC")


@functools.cache
def _report_tz_fallback(reason: str) -> None:
    """Reports the fallback to UTC once per reason (the time zone is read on every change)."""
    log.warning("/etc/localtime unreadable, times shown in UTC: %s", reason)
