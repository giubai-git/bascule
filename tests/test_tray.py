"""Status icon: computed state (pure) and StatusNotifierItem / dbusmenu publication on a private bus."""

import os
import subprocess
import sys
import textwrap
import time
from pathlib import Path
from zoneinfo import ZoneInfo

import pytest

from reprise.app import tray
from reprise.common.contract import Snapshot

TZ = ZoneInfo("Europe/Paris")
NOW = 1_797_000_000


def s(**kw: object) -> Snapshot:
    base = {
        "Pending": True,
        "Phase": "normal",
        "RebootAt": NOW + 3 * 86400,
        "Scheduled": 0,
        "Enforced": True,
        "ScheduleWindow": (NOW + 900, NOW + 3 * 86400),
        "BootCheck": "ok",
    }
    base.update(kw)
    return Snapshot.from_properties(base)


def test_states() -> None:
    assert tray.tray_state(Snapshot(), NOW, TZ).status == "Passive"
    st = tray.tray_state(s(), NOW, TZ)
    assert (st.status, st.icon) == ("Active", tray.ICON_NORMAL)
    assert st.tooltip.startswith("Automatic restart")
    st = tray.tray_state(s(RebootAt=NOW + 3600), NOW, TZ)
    assert (st.status, st.icon) == ("NeedsAttention", tray.ICON_SOON)
    st = tray.tray_state(s(Phase="urgent", RebootAt=NOW + 840), NOW, TZ)
    assert st.icon == tray.ICON_URGENT
    assert st.tooltip == "Restart in 14 minutes"
    st = tray.tray_state(s(Phase="suspended", BootCheck="target-boot-failed", RebootAt=0), NOW, TZ)
    assert st.icon == tray.ICON_PAUSED
    assert all(i.action != "app.restart" for i in st.items)
    assert all(i.action != "app.schedule" for i in st.items)
    st = tray.tray_state(s(Phase="suspended", BootCheck="failed", RebootAt=0), NOW, TZ)
    assert any(i.action == "app.restart" for i in st.items)
    st = tray.tray_state(s(ScheduleWindow=(0, 0)), NOW, TZ)
    assert all(i.action != "app.schedule" for i in st.items)
    assert tray.tray_state(s(Enforced=False), NOW, TZ).tooltip.startswith("Restart recommended")


def test_state_icons() -> None:
    """One icon per state, shared by the status icon and the window; every icon file exists."""
    icon = tray.state_icon
    assert icon(Snapshot(), NOW) == tray.ICON_UP_TO_DATE
    assert icon(s(), NOW) == tray.ICON_NORMAL
    assert icon(s(Scheduled=NOW + 7200), NOW) == tray.ICON_SCHEDULED
    st = tray.tray_state(s(Scheduled=NOW + 2 * 86400), NOW, TZ)
    assert (st.status, st.icon) == ("Active", tray.ICON_SCHEDULED)
    # Less than 24 h, or grace period: the dot wins over the clock
    assert icon(s(Scheduled=NOW + 3600, RebootAt=NOW + 3600), NOW) == tray.ICON_SOON
    assert icon(s(GraceGranted=True), NOW) == tray.ICON_SOON
    assert icon(s(Phase="urgent", RebootAt=NOW + 600, Scheduled=NOW + 600), NOW) == tray.ICON_URGENT
    assert icon(s(Phase="suspended", RebootAt=0), NOW) == tray.ICON_PAUSED
    data = Path(__file__).resolve().parent.parent / "data"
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
    from reprise.app import tray
    from reprise.common.contract import Snapshot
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
