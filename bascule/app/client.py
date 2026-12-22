# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Daemon client (system bus): properties, actions, history."""

from __future__ import annotations

import logging
import os
from typing import Any, Callable

from gi.repository import Gio, GLib

from bascule.common import text
from bascule.common.contract import ERROR_PREFIX, IFACE, NAME, PATH, PROPERTIES, Snapshot

log = logging.getLogger(__name__)


def _bus_type() -> Gio.BusType:
    return Gio.BusType.SESSION if os.environ.get("BASCULE_BUS") == "session" else Gio.BusType.SYSTEM


def remote_message(message: str) -> str:
    """Message of a remote D-Bus error, without the "GDBus.Error:<name>: " prefix that GLib adds.

    Only that prefix goes: the message itself may hold ": " ("… range: 18 hours at most").
    """
    prefix, separator, rest = message.partition(": ")
    return rest if separator and prefix.startswith("GDBus.Error:") else message


class Client:
    """Proxy of the daemon on the system bus: properties, actions and history."""

    def __init__(self, on_change: Callable[[], None]) -> None:
        self.proxy = Gio.DBusProxy.new_for_bus_sync(_bus_type(), Gio.DBusProxyFlags.NONE, None, NAME, PATH, IFACE, None)
        self.proxy.connect("g-properties-changed", lambda *_: on_change())
        self.proxy.connect("notify::g-name-owner", lambda *_: on_change())

    @property
    def available(self) -> bool:
        """Whether the daemon is on the bus."""
        return self.proxy.get_name_owner() is not None

    def get(self, name: str, default: object = None) -> object:
        """Cached value of a property, `default` when missing."""
        v = self.proxy.get_cached_property(name)
        return default if v is None else v.unpack()

    def snapshot(self) -> Snapshot:
        """Published properties; daemon absent: nothing pending."""
        if not self.available:
            return Snapshot()
        return Snapshot.from_properties({n: v for n in PROPERTIES if (v := self.get(n)) is not None})

    def _call(self, method: str, params: GLib.Variant | None, done: Callable[[str], None]) -> None:
        hours = method == "SetActiveHours"

        def finish(proxy: Gio.DBusProxy, res: Gio.AsyncResult) -> None:
            try:
                proxy.call_finish(res)
                done("")
            except GLib.Error as e:
                log.info("%s refused: %s", method, e.message)
                remote = Gio.DBusError.get_remote_error(e) or ""
                message = remote_message(e.message) if remote else e.message
                # Named daemon error: message in the session language; otherwise the raw message
                if remote.startswith(ERROR_PREFIX):
                    message = text.daemon_error(remote.removeprefix(ERROR_PREFIX), message, hours=hours)
                done(message)

        self.proxy.call(method, params, Gio.DBusCallFlags.NONE, 10_000, None, finish)

    def schedule(self, when: int, done: Callable[[str], None]) -> None:
        """Ask the daemon to restart at `when` (real time); `done` gets the error, or ""."""
        self._call("Schedule", GLib.Variant("(t)", (when,)), done)

    def cancel_schedule(self, done: Callable[[str], None]) -> None:
        """Cancel the user schedule; `done` gets the error, or ""."""
        self._call("CancelSchedule", None, done)

    def set_active_hours(self, start: int, end: int, done: Callable[[str], None]) -> None:
        """Ask the daemon for these active hours (local hours); `done` gets the error, or ""."""
        self._call("SetActiveHours", GLib.Variant("(yy)", (start, end)), done)

    def history(self, done: Callable[[list[dict[str, Any]]], None]) -> None:
        """History (oldest first), delivered to `done` without blocking the interface; [] on error."""

        def finish(proxy: Gio.DBusProxy, res: Gio.AsyncResult) -> None:
            try:
                entries = [dict(e) for e in proxy.call_finish(res).unpack()[0]]
            except GLib.Error as e:
                log.warning("history unavailable: %s", e.message)
                entries = []
            done(entries)

        self.proxy.call("GetHistory", None, Gio.DBusCallFlags.NONE, 5000, None, finish)
