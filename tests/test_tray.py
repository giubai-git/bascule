"""Status icon: computed state (pure) and StatusNotifierItem / dbusmenu publication on a private bus."""

import os
import subprocess
import sys
import textwrap
import time
from zoneinfo import ZoneInfo

import pytest

from reprise.app import tray

TZ = ZoneInfo("Europe/Paris")
NOW = 1_797_000_000


def s(**kw):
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
    return base


def test_states():
    assert tray.tray_state({"Pending": False}, NOW, TZ).status == "Passive"
    st = tray.tray_state(s(), NOW, TZ)
    assert (st.status, st.icon) == ("Active", tray.ICON_NORMAL) and st.tooltip.startswith("Automatic restart")
    st = tray.tray_state(s(RebootAt=NOW + 3600), NOW, TZ)
    assert (st.status, st.icon) == ("NeedsAttention", tray.ICON_SOON)
    st = tray.tray_state(s(Phase="urgent", RebootAt=NOW + 840), NOW, TZ)
    assert st.icon == tray.ICON_URGENT and st.tooltip == "Restart in 14 minutes"
    st = tray.tray_state(s(Phase="suspended", BootCheck="target-boot-failed", RebootAt=0), NOW, TZ)
    assert st.icon == tray.ICON_PAUSED and all(i[2] != "app.restart" for i in st.items)
    assert all(i[2] != "app.schedule" for i in st.items)
    st = tray.tray_state(s(Phase="suspended", BootCheck="failed", RebootAt=0), NOW, TZ)
    assert any(i[2] == "app.restart" for i in st.items)
    st = tray.tray_state(s(ScheduleWindow=(0, 0)), NOW, TZ)
    assert all(i[2] != "app.schedule" for i in st.items)
    assert tray.tray_state(s(Enforced=False), NOW, TZ).tooltip.startswith("Restart recommended")


HELPER = textwrap.dedent("""
    import sys, time
    sys.path.insert(0, sys.argv[1])
    from gi.repository import GLib
    from reprise.app import tray
    t = tray.Tray(lambda a: print("ACTION", a, flush=True))
    st = tray.tray_state({"Pending": True, "Phase": "urgent", "RebootAt": int(time.time()) + 840, "Enforced": True,
                          "ScheduleWindow": (0, 0)}, int(time.time()), __import__("zoneinfo").ZoneInfo("UTC"))
    t.update(st)
    print("READY", t.name, flush=True)
    GLib.MainLoop().run()
""")


dbusmock = pytest.importorskip("dbusmock")


class TestTrayBus(dbusmock.DBusTestCase):
    @classmethod
    def setUpClass(cls):
        cls.start_session_bus()
        cls.dbus_con = cls.get_dbus(system_bus=False)

    def test_publication_and_menu(self):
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
        pkg = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        proc = subprocess.Popen(
            [sys.executable, "-c", HELPER, pkg], stdout=subprocess.PIPE, text=True, env=dict(os.environ, LANGUAGE="en")
        )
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
            assert labels[0].startswith("Restart in") and "Restart now" in labels
            assert "Schedule…" not in labels
            menu.Event(3, "clicked", dbus.String("", variant_level=1), 0)
            assert proc.stdout.readline().strip() == "ACTION app.restart"
        finally:
            proc.terminate()
            proc.wait()
            watcher.terminate()
            watcher.wait()
