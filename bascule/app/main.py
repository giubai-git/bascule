# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Updates application: windowless session service, notifications, window."""

from __future__ import annotations

import logging
import os
import sys
import time
from pathlib import Path
from typing import Any, Final

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gio, GLib, Gtk  # noqa: E402

from ..common import text  # noqa: E402
from ..common.contract import Phase, Snapshot  # noqa: E402
from ..common.i18n import _  # noqa: E402
from . import notify, session  # noqa: E402
from .client import Client  # noqa: E402

log = logging.getLogger(__name__)

APP_ID: Final = "fr.giubai.Bascule"
STATE_FILE: Final = Path(GLib.get_user_state_dir()) / "bascule" / "last-version"
PRIORITIES: Final = {
    notify.Priority.NORMAL: Gio.NotificationPriority.NORMAL,
    notify.Priority.HIGH: Gio.NotificationPriority.HIGH,
    notify.Priority.URGENT: Gio.NotificationPriority.URGENT,
}


# The window and the status icon are imported where they are first used: a session where they
# are never needed does not load them (kept on purpose, not to be moved to the top).


class App(Adw.Application):
    """The Updates application: session service, notifications, status icon and window."""

    def __init__(self) -> None:
        super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.DEFAULT_FLAGS)
        self.client: Client | None = None
        self.window: Any = None
        self.tz = session.local_tz()
        self.memory = notify.Memory()
        self.timer = 0
        self.snapshot = Snapshot()
        self.booted_version = ""
        self.tray: Any = None
        self.tray_timer = 0
        for name, cb in (
            ("restart", self._restart),
            ("schedule", self._schedule),
            ("show", lambda *_args: self.present()),
            ("details", self._details),
            ("cancel-schedule", self._cancel),
            ("later", lambda *_args: None),
            ("about", self._about),
            ("active-hours", self._active_hours),
        ):
            action = Gio.SimpleAction.new(name, None)
            action.connect("activate", cb)
            self.add_action(action)

    # ------------------------------------------------------------ life cycle

    def do_startup(self) -> None:
        """Start the session service, unless the session is not a user one."""
        Adw.Application.do_startup(self)
        if os.environ.get("BASCULE_SKIP_SESSION_CHECK") != "1" and session.graphical_session_class() != "user":
            # Login screen or session without the "user" class: nothing to do
            GLib.idle_add(self.quit)
            return
        try:
            self.client = Client(self._on_change)
        except GLib.Error as e:
            log.warning("system bus unavailable, nothing to show: %s", e.message)
            self.client = None  # the application ends
            return
        self.hold()  # keeps running without a window (session service)
        try:
            from .tray import Tray

            self.tray = Tray(self._tray_action, os.environ.get("BASCULE_ICON_PATH", ""))
        except GLib.Error as e:
            log.info("no status icon (session bus unavailable), notifications only: %s", e.message)
            self.tray = None
        self._on_change()
        self._announce_up_to_date()

    def do_activate(self) -> None:
        """Show the window (launched from the menu, or a second time)."""
        self.present()

    def present(self) -> None:
        """Show the window, created on first use."""
        if self.client is None:
            return
        if self.window is None:
            from .window import MainWindow

            self.window = MainWindow(self)
            self.window.connect("close-request", self._on_close)
        self.window.refresh(self.snapshot, self.tz, self.booted_version)
        self.window.present()

    def _on_close(self, *_args: object) -> bool:
        self.window = None
        return False

    def window_toast(self, message: str) -> None:
        """Show a short message in the window, if it is open."""
        if self.window is not None:
            self.window.toast(message)

    # ------------------------------------------------------------ state and notifications

    def _on_change(self) -> None:
        assert self.client is not None
        self.tz = session.local_tz()
        self.snapshot = self.client.snapshot()
        if self.window is not None:
            self.window.refresh(self.snapshot, self.tz, self.booted_version)
        self._update_tray()
        self._run_plan()

    def _update_tray(self) -> bool:
        if self.tray is None:
            return False
        from .tray import tray_state

        self.tray.update(tray_state(self.snapshot, int(time.time()), self.tz))
        urgent = self.snapshot.phase == Phase.URGENT
        if urgent and not self.tray_timer:
            self.tray_timer = GLib.timeout_add_seconds(60, self._tray_tick)  # "in N min" tooltip
        return False

    def _tray_tick(self) -> bool:
        if self.snapshot.phase != Phase.URGENT:
            self.tray_timer = 0
            return False
        self._update_tray()
        return True

    def _tray_action(self, action: str) -> None:
        name = action.removeprefix("app.")
        if self.lookup_action(name) is not None:
            self.activate_action(name, None)

    def _run_plan(self) -> bool:
        if self.timer:
            GLib.source_remove(self.timer)
            self.timer = 0
        now = int(time.time())
        plan = notify.plan(self.snapshot, self.memory, now, self.tz)
        for nid in plan.withdraw:
            self.withdraw_notification(nid)
        for n in plan.send:
            self._send(n)
        if plan.wake_at and plan.wake_at > now:
            self.timer = GLib.timeout_add_seconds(min(plan.wake_at - now, 24 * 3600), self._on_timer)
        return False

    def _on_timer(self) -> bool:
        self.timer = 0
        self._run_plan()
        return False

    def _send(self, n: notify.Notice) -> None:
        note = Gio.Notification.new(n.title)
        note.set_body(n.body)
        note.set_priority(PRIORITIES[n.priority])
        note.set_default_action("app.show")
        for label, action in n.buttons:
            note.add_button(label, action)
        self.send_notification(n.id, note)

    def _announce_up_to_date(self) -> None:
        assert self.client is not None
        self.client.history(self._on_history)

    def _on_history(self, entries: list[dict[str, Any]]) -> None:
        if entries:
            self.booted_version = str(entries[-1].get("version", ""))
            if self.window is not None:
                self.window.refresh(self.snapshot, self.tz, self.booted_version)
        try:
            last: str | None = STATE_FILE.read_text().strip()
        except FileNotFoundError:
            last = None
        except OSError as e:
            log.warning("cannot read %s: %s", STATE_FILE, e)
            last = None
        notice, record = notify.up_to_date(entries, last)
        if notice is not None:
            self._send(notice)
        if record is not None:
            try:
                STATE_FILE.parent.mkdir(parents=True, exist_ok=True)
                STATE_FILE.write_text(record + "\n")
            except OSError as e:
                log.warning("cannot write %s: %s", STATE_FILE, e)

    # ------------------------------------------------------------ actions

    def _restart(self, *_args: object) -> None:
        def done(bus: Gio.DBusConnection, res: Gio.AsyncResult) -> None:
            try:
                bus.call_finish(res)
            except GLib.Error as e:
                log.warning("restart refused by the session manager: %s", e.message)
                self.window_toast(_("Restart failed: {error}").format(error=e.message))

        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        bus.call(
            "org.gnome.SessionManager",
            "/org/gnome/SessionManager",
            "org.gnome.SessionManager",
            "Reboot",
            None,
            None,
            Gio.DBusCallFlags.NONE,
            -1,
            None,
            done,
        )

    def _schedule(self, *_args: object) -> None:
        self.present()
        if not self.snapshot.can_schedule:
            return  # scheduling impossible: the window is enough
        from .window import ScheduleDialog

        _start, end = self.snapshot.active_hours
        ScheduleDialog(self, self.snapshot.schedule_window, end if end else 18).present(self.window)

    def _active_hours(self, *_args: object) -> None:
        self.present()
        limits = self.snapshot.user_hours
        if limits is None:
            return  # set by the administrator: the window shows them
        from .window import ActiveHoursDialog

        ActiveHoursDialog(self, self.snapshot.active_hours, limits).present(self.window)

    def _cancel(self, *_args: object) -> None:
        if self.client:
            self.client.cancel_schedule(lambda err: self.window_toast(err) if err else None)

    def _details(self, *_args: object) -> None:
        self.open_url(self.snapshot.release.details_url)

    def _about(self, *_args: object) -> None:
        """About window: version, copyright, license, absence of warranty (GPL v3, §0 and §5 d)."""
        about = Adw.AboutDialog(
            application_name=text.app_title(),
            application_icon="fr.giubai.Bascule",
            version=package_version(),
            developer_name="Anthony Bailly",
            copyright="© 2026 Anthony Bailly",
            license_type=Gtk.License.GPL_3_0,
            website="https://github.com/giubai-git/bascule",
            issue_url="https://github.com/giubai-git/bascule/issues",
            comments=_("Written by an AI, Claude (Anthropic), under the direction of Anthony Bailly."),
        )
        about.present(self.window)

    def open_url(self, url: str) -> None:
        """Open a link already checked by the daemon (https only)."""
        if url.startswith("https://"):  # already validated by the daemon (allowed prefixes)
            Gtk.UriLauncher.new(url).launch(self.window, None, None, None)


def package_version() -> str:
    """Version of the installed application (Python package metadata), or "" when not installed."""
    from importlib import metadata

    try:
        return metadata.version("bascule-gtk")
    except metadata.PackageNotFoundError:
        return ""


def main() -> int:
    """Run the application (entry point of `bascule`)."""
    # Messages go to standard error, hence to the journal of the user session
    logging.basicConfig(level=os.environ.get("BASCULE_LOG_LEVEL", "WARNING").upper(), format="%(name)s: %(message)s")
    GLib.set_application_name(text.app_title())
    return int(App().run(sys.argv))


if __name__ == "__main__":
    sys.exit(main())
