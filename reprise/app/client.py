"""Daemon client (system bus): properties, actions, history."""

from __future__ import annotations

import os
from typing import Any, Callable

from gi.repository import Gio, GLib

from reprise.common import text
from reprise.common.contract import ERROR_PREFIX, IFACE, NAME, PATH, PROPERTIES


def _bus_type() -> Gio.BusType:
    return Gio.BusType.SESSION if os.environ.get("REPRISE_BUS") == "session" else Gio.BusType.SYSTEM


class Client:
    def __init__(self, on_change: Callable[[], None]):
        self.proxy = Gio.DBusProxy.new_for_bus_sync(_bus_type(), Gio.DBusProxyFlags.NONE, None, NAME, PATH, IFACE, None)
        self.proxy.connect("g-properties-changed", lambda *_: on_change())
        self.proxy.connect("notify::g-name-owner", lambda *_: on_change())

    @property
    def available(self) -> bool:
        return self.proxy.get_name_owner() is not None

    def get(self, name: str, default: Any = None) -> Any:
        v = self.proxy.get_cached_property(name)
        return default if v is None else v.unpack()

    def snapshot(self) -> dict[str, Any]:
        defaults: dict[str, Any] = {
            "Pending": False,
            "Phase": "none",
            "Release": {},
            "ActiveHours": (0, 0),
            "ScheduleWindow": (0, 0),
            "Enforced": True,
            "BootCheck": "unknown",
            "UiSettings": {},
        }
        return {n: self.get(n, defaults.get(n, 0)) for n in PROPERTIES}

    def _call(self, method: str, params: GLib.Variant | None, done: Callable[[str], None]) -> None:
        def finish(proxy: Gio.DBusProxy, res: Gio.AsyncResult) -> None:
            try:
                proxy.call_finish(res)
                done("")
            except GLib.Error as e:
                # Named daemon error: message in the session language; otherwise the raw message
                remote = Gio.DBusError.get_remote_error(e) or ""
                raw = e.message.split(": ", 2)[-1] if remote else e.message
                done(
                    text.daemon_error(remote.removeprefix(ERROR_PREFIX), raw)
                    if remote.startswith(ERROR_PREFIX)
                    else raw
                )

        self.proxy.call(method, params, Gio.DBusCallFlags.NONE, 10_000, None, finish)

    def schedule(self, when: int, done: Callable[[str], None]) -> None:
        self._call("Schedule", GLib.Variant("(t)", (when,)), done)

    def cancel_schedule(self, done: Callable[[str], None]) -> None:
        self._call("CancelSchedule", None, done)

    def history(self, done: Callable[[list[dict[str, Any]]], None]) -> None:
        """History (oldest first), delivered to `done` without blocking the interface; [] on error."""

        def finish(proxy: Gio.DBusProxy, res: Gio.AsyncResult) -> None:
            try:
                entries = [dict(e) for e in proxy.call_finish(res).unpack()[0]]
            except GLib.Error:
                entries = []
            done(entries)

        self.proxy.call("GetHistory", None, Gio.DBusCallFlags.NONE, 5000, None, finish)
