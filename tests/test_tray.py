# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Status icon: computed state (pure) and StatusNotifierItem / dbusmenu publication on a private bus."""

import os
import subprocess
import sys
import textwrap
import time
from collections.abc import Callable
from pathlib import Path
from zoneinfo import ZoneInfo

import pytest

from bascule.app import tray
from bascule.common.contract import Snapshot


def test_states(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    assert tray.tray_state(Snapshot(), now, tz).status == "Passive"
    st = tray.tray_state(snapshot(), now, tz)
    assert (st.status, st.icon) == ("Active", tray.ICON_NORMAL)
    assert st.tooltip.startswith("Automatic restart")
    st = tray.tray_state(snapshot(RebootAt=now + 3600), now, tz)
    assert (st.status, st.icon) == ("NeedsAttention", tray.ICON_SOON)
    st = tray.tray_state(snapshot(Phase="urgent", RebootAt=now + 840), now, tz)
    assert st.icon == tray.ICON_URGENT
    assert st.tooltip == "Restart in 14 minutes"
    st = tray.tray_state(snapshot(Phase="suspended", BootCheck="target-boot-failed", RebootAt=0), now, tz)
    assert st.icon == tray.ICON_PAUSED
    assert all(i.action != "app.restart" for i in st.items)
    assert all(i.action != "app.schedule" for i in st.items)
    st = tray.tray_state(snapshot(Phase="suspended", BootCheck="failed", RebootAt=0), now, tz)
    assert any(i.action == "app.restart" for i in st.items)
    st = tray.tray_state(snapshot(ScheduleWindow=(0, 0)), now, tz)
    assert all(i.action != "app.schedule" for i in st.items)
    assert tray.tray_state(snapshot(Enforced=False), now, tz).tooltip.startswith("Restart recommended")


def test_icon_always_shown(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    """Option ui.alwaysShowIcon: nothing pending, the icon stays with the check and "up to date"."""
    st = tray.tray_state(snapshot(Pending=False, Phase="none", UiSettings={"always-show-icon": True}), now, tz)
    assert (st.status, st.icon, st.tooltip) == ("Active", tray.ICON_UP_TO_DATE, "Your computer is up to date")
    assert [i.action for i in st.items if i.action] == ["app.show"]
    # Pending update: the option changes nothing
    pending = tray.tray_state(snapshot(UiSettings={"always-show-icon": True}), now, tz)
    assert (pending.status, pending.icon) == ("Active", tray.ICON_NORMAL)


def test_state_icons(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    """One icon per state, shared by the status icon and the window; every icon file exists."""
    icon = tray.state_icon
    assert icon(Snapshot(), now) == tray.ICON_UP_TO_DATE
    assert icon(snapshot(), now) == tray.ICON_NORMAL
    assert icon(snapshot(Scheduled=now + 7200), now) == tray.ICON_SCHEDULED
    st = tray.tray_state(snapshot(Scheduled=now + 2 * 86400), now, tz)
    assert (st.status, st.icon) == ("Active", tray.ICON_SCHEDULED)
    # Less than 24 h, or grace period: the dot wins over the clock
    assert icon(snapshot(Scheduled=now + 3600, RebootAt=now + 3600), now) == tray.ICON_SOON
    assert icon(snapshot(GraceGranted=True), now) == tray.ICON_SOON
    assert icon(snapshot(Phase="urgent", RebootAt=now + 600, Scheduled=now + 600), now) == tray.ICON_URGENT
    assert icon(snapshot(Phase="suspended", RebootAt=0), now) == tray.ICON_PAUSED
    data = Path(__file__).resolve().parent.parent / "data" / "app" / "icons"
    for name in (
        tray.ICON_UP_TO_DATE,
        tray.ICON_NORMAL,
        tray.ICON_SCHEDULED,
        tray.ICON_SOON,
        tray.ICON_URGENT,
        tray.ICON_PAUSED,
    ):
        assert (data / f"{name}.svg").is_file(), name


HELPER = textwrap.dedent("""
    import sys, time
    sys.path.insert(0, sys.argv[1])
    from gi.repository import GLib
    from bascule.app import tray
    from bascule.common.contract import Snapshot
    t = tray.Tray(lambda a: print("ACTION", a, flush=True))
    s = Snapshot(pending=True, phase="urgent", reboot_at=int(time.time()) + 840)
    st = tray.tray_state(s, int(time.time()), __import__("zoneinfo").ZoneInfo("UTC"))
    t.update(st)
    print("READY", t.name, flush=True)
    GLib.MainLoop().run()
""")


pytest.importorskip("dbusmock")
import dbusmock  # noqa: E402


class TestTrayBus(dbusmock.DBusTestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.start_session_bus()
        cls.dbus_con = cls.get_dbus(system_bus=False)

    def test_publication_and_menu(self) -> None:
        import dbus

        watcher = self.spawn_server(
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
            system_bus=False,
            stdout=subprocess.DEVNULL,
        )
        wobj = self.dbus_con.get_object("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher")
        wmock = dbus.Interface(wobj, dbusmock.MOCK_IFACE)
        wmock.AddMethod("", "RegisterStatusNotifierItem", "s", "", "")
        pkg = str(Path(__file__).resolve().parent.parent)
        proc = subprocess.Popen(
            [sys.executable, "-c", HELPER, pkg], stdout=subprocess.PIPE, text=True, env=dict(os.environ, LANGUAGE="en")
        )
        assert proc.stdout is not None
        try:
            line = proc.stdout.readline().split()
            assert line[0] == "READY"
            name = line[1]
            time.sleep(0.5)
            calls = wmock.GetCalls()
            assert any(c[1] == "RegisterStatusNotifierItem" and c[2][0] == name for c in calls)
            item = self.dbus_con.get_object(name, "/StatusNotifierItem")
            props = dbus.Interface(item, "org.freedesktop.DBus.Properties")
            assert props.Get("org.kde.StatusNotifierItem", "Status") == "NeedsAttention"
            assert props.Get("org.kde.StatusNotifierItem", "IconName") == tray.ICON_URGENT
            menu = dbus.Interface(self.dbus_con.get_object(name, "/MenuBar"), "com.canonical.dbusmenu")
            _rev, layout = menu.GetLayout(0, -1, [])
            labels = [str(child[1].get("label", "")) for child in layout[2]]
            assert labels[0].startswith("Restart in")
            assert "Restart now" in labels
            assert "Schedule…" not in labels
            menu.Event(3, "clicked", dbus.String("", variant_level=1), 0)
            assert proc.stdout.readline().strip() == "ACTION app.restart"
        finally:
            proc.terminate()
            proc.wait()
            watcher.terminate()
            watcher.wait()
