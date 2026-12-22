# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Status icon: StatusNotifierItem and dbusmenu menu on the session bus (§4.6).

Shown by the GNOME Shell AppIndicator extension. Without a watcher
(no org.kde.StatusNotifierWatcher), the application works without an icon.
"""

from __future__ import annotations

import contextlib
import datetime as dt
import os
from dataclasses import dataclass
from typing import Callable, Final, NamedTuple

from gi.repository import Gio, GLib

from ..common import text
from ..common.contract import CLOSE, BootCheck, Phase, Snapshot
from ..common.i18n import _

WATCHER: Final = "org.kde.StatusNotifierWatcher"
ITEM_PATH: Final = "/StatusNotifierItem"
MENU_PATH: Final = "/MenuBar"

# State icons (data/app/icons/): restart arrow, and a badge whose shape, not only its color, tells the
# state (star, check, clock, dot, disc with "!", pause), colored by the theme palette
ICON_UP_TO_DATE: Final = "fr.giubai.Bascule-uptodate-symbolic"
ICON_NORMAL: Final = "fr.giubai.Bascule-symbolic"
ICON_SCHEDULED: Final = "fr.giubai.Bascule-scheduled-symbolic"
ICON_SOON: Final = "fr.giubai.Bascule-soon-symbolic"
ICON_URGENT: Final = "fr.giubai.Bascule-urgent-symbolic"
ICON_PAUSED: Final = "fr.giubai.Bascule-paused-symbolic"

SNI_XML: Final = """
<node>
  <interface name="org.kde.StatusNotifierItem">
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="WindowId" type="i" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconThemePath" type="s" access="read"/>
    <property name="AttentionIconName" type="s" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <method name="Activate"><arg name="x" type="i" direction="in"/><arg name="y" type="i" direction="in"/></method>
    <method name="SecondaryActivate"><arg name="x" type="i" direction="in"/><arg name="y" type="i" direction="in"/></method>
    <method name="ContextMenu"><arg name="x" type="i" direction="in"/><arg name="y" type="i" direction="in"/></method>
    <method name="Scroll"><arg name="delta" type="i" direction="in"/><arg name="orientation" type="s" direction="in"/></method>
    <signal name="NewTitle"/>
    <signal name="NewIcon"/>
    <signal name="NewAttentionIcon"/>
    <signal name="NewToolTip"/>
    <signal name="NewStatus"><arg name="status" type="s"/></signal>
  </interface>
</node>
"""

MENU_XML: Final = """
<node>
  <interface name="com.canonical.dbusmenu">
    <property name="Version" type="u" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
    <method name="GetLayout">
      <arg type="i" name="parentId" direction="in"/>
      <arg type="i" name="recursionDepth" direction="in"/>
      <arg type="as" name="propertyNames" direction="in"/>
      <arg type="u" name="revision" direction="out"/>
      <arg type="(ia{sv}av)" name="layout" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg type="ai" name="ids" direction="in"/>
      <arg type="as" name="propertyNames" direction="in"/>
      <arg type="a(ia{sv})" name="properties" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg type="i" name="id" direction="in"/>
      <arg type="s" name="name" direction="in"/>
      <arg type="v" name="value" direction="out"/>
    </method>
    <method name="Event">
      <arg type="i" name="id" direction="in"/>
      <arg type="s" name="eventId" direction="in"/>
      <arg type="v" name="data" direction="in"/>
      <arg type="u" name="timestamp" direction="in"/>
    </method>
    <method name="EventGroup">
      <arg type="a(isvu)" name="events" direction="in"/>
      <arg type="ai" name="idErrors" direction="out"/>
    </method>
    <method name="AboutToShow">
      <arg type="i" name="id" direction="in"/>
      <arg type="b" name="needUpdate" direction="out"/>
    </method>
    <method name="AboutToShowGroup">
      <arg type="ai" name="ids" direction="in"/>
      <arg type="ai" name="updatesNeeded" direction="out"/>
      <arg type="ai" name="idErrors" direction="out"/>
    </method>
    <signal name="ItemsPropertiesUpdated">
      <arg type="a(ia{sv})" name="updatedProps"/>
      <arg type="a(ia{s})" name="removedProps"/>
    </signal>
    <signal name="LayoutUpdated">
      <arg type="u" name="revision"/>
      <arg type="i" name="parent"/>
    </signal>
  </interface>
</node>
"""


class MenuItem(NamedTuple):
    """Entry of the status icon menu."""

    id: int
    label: str  # "-": separator
    action: str = ""
    enabled: bool = False


SEPARATOR: Final = MenuItem(2, "-")


@dataclass(frozen=True)
class TrayState:
    """What the status icon shows: status, icon, tooltip, menu."""

    status: str  # Passive | Active | NeedsAttention
    icon: str
    tooltip: str
    items: tuple[MenuItem, ...]


def _nothing_pending(s: Snapshot) -> bool:
    return not s.pending or s.phase == Phase.NONE


def state_icon(s: Snapshot, now: int) -> str:
    """Icon of the update state, for the status icon and the window (pure, testable)."""
    if _nothing_pending(s):
        return ICON_UP_TO_DATE
    if s.phase == Phase.SUSPENDED:
        return ICON_PAUSED
    if s.phase == Phase.URGENT and s.reboot_at:
        return ICON_URGENT
    if s.grace_granted or (s.reboot_at and s.reboot_at - now < CLOSE):
        return ICON_SOON
    if s.scheduled:
        return ICON_SCHEDULED
    return ICON_NORMAL


def _tooltip(s: Snapshot, icon: str, now: int, tz: dt.tzinfo) -> str:
    if not s.enforced and s.reboot_at:
        return text.tooltip_recommended(s.reboot_at, now, tz)
    if icon == ICON_URGENT:
        return text.tooltip_urgent(s.reboot_at - now)
    if s.grace_granted:
        return text.tooltip_grace(s.reboot_at, tz)
    if s.reboot_at:
        return text.tooltip_deadline(s.reboot_at, now, tz, bool(s.scheduled))
    return text.title_pending()


def tray_state(s: Snapshot, now: int, tz: dt.tzinfo) -> TrayState:
    """Icon state from the daemon properties (pure, testable)."""
    open_item = MenuItem(5, _("Open Updates"), "app.show", True)
    if _nothing_pending(s):
        if not s.always_show_icon:
            return TrayState("Passive", ICON_NORMAL, "", ())
        up_to_date = text.title_up_to_date()
        return TrayState("Active", ICON_UP_TO_DATE, up_to_date, (MenuItem(1, up_to_date), SEPARATOR, open_item))
    restart = MenuItem(3, _("Restart now"), "app.restart", True)
    if s.phase == Phase.SUSPENDED:
        paused = _("Update suspended")
        items = [MenuItem(1, paused), SEPARATOR]
        if s.boot_check != BootCheck.TARGET_BOOT_FAILED:
            items.append(restart)
        return TrayState("Active", ICON_PAUSED, paused, (*items, open_item))
    icon = state_icon(s, now)
    status = "NeedsAttention" if icon in (ICON_URGENT, ICON_SOON) else "Active"
    tip = _tooltip(s, icon, now, tz)
    items = [MenuItem(1, tip), SEPARATOR, restart]
    if s.can_schedule:
        items.append(MenuItem(4, _("Schedule…"), "app.schedule", True))
    return TrayState(status, icon, tip, (*items, open_item))


class Tray:
    """Publishes the indicator and its menu; `activate(action)` is called on a menu click."""

    def __init__(self, activate: Callable[[str], None], icon_theme_path: str = "") -> None:
        self.activate = activate
        self.theme_path = icon_theme_path
        self.state = TrayState("Passive", ICON_NORMAL, "", ())
        self.revision = 1
        self.conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        self.name = f"org.kde.StatusNotifierItem-{os.getpid()}-1"
        sni = Gio.DBusNodeInfo.new_for_xml(SNI_XML).interfaces[0]
        menu = Gio.DBusNodeInfo.new_for_xml(MENU_XML).interfaces[0]
        self.conn.register_object(ITEM_PATH, sni, self._sni_call, self._sni_get, None)
        self.conn.register_object(MENU_PATH, menu, self._menu_call, self._menu_get, None)
        Gio.bus_own_name_on_connection(self.conn, self.name, Gio.BusNameOwnerFlags.NONE, None, None)
        Gio.bus_watch_name_on_connection(self.conn, WATCHER, Gio.BusNameWatcherFlags.NONE, self._on_watcher, None)

    # --- registration with the watcher (and again if it restarts)
    def _on_watcher(self, conn: Gio.DBusConnection, _name: str, _owner: str) -> None:
        conn.call(
            WATCHER,
            "/StatusNotifierWatcher",
            WATCHER,
            "RegisterStatusNotifierItem",
            GLib.Variant("(s)", (self.name,)),
            None,
            Gio.DBusCallFlags.NONE,
            5000,
            None,
            None,
        )

    def update(self, state: TrayState) -> None:
        """Publish a new state; signals only what changed."""
        old, self.state = self.state, state
        if old.status != state.status:
            self._emit(ITEM_PATH, "org.kde.StatusNotifierItem", "NewStatus", GLib.Variant("(s)", (state.status,)))
        if old.icon != state.icon:
            self._emit(ITEM_PATH, "org.kde.StatusNotifierItem", "NewIcon", None)
            self._emit(ITEM_PATH, "org.kde.StatusNotifierItem", "NewAttentionIcon", None)
        if old.tooltip != state.tooltip:
            self._emit(ITEM_PATH, "org.kde.StatusNotifierItem", "NewToolTip", None)
        if old.items != state.items:
            self.revision += 1
            self._emit(MENU_PATH, "com.canonical.dbusmenu", "LayoutUpdated", GLib.Variant("(ui)", (self.revision, 0)))

    def _emit(self, path: str, iface: str, signal: str, params: GLib.Variant | None) -> None:
        with contextlib.suppress(GLib.Error):
            self.conn.emit_signal(None, path, iface, signal, params)

    # --- StatusNotifierItem
    def _sni_get(self, _c: Gio.DBusConnection, _s: str, _p: str, _i: str, prop: str) -> GLib.Variant | None:
        st = self.state
        values = {
            "Category": GLib.Variant("s", "SystemServices"),
            "Id": GLib.Variant("s", "fr.giubai.Bascule"),
            "Title": GLib.Variant("s", text.app_title()),
            "Status": GLib.Variant("s", st.status),
            "WindowId": GLib.Variant("i", 0),
            "IconName": GLib.Variant("s", st.icon),
            "IconThemePath": GLib.Variant("s", self.theme_path),
            "AttentionIconName": GLib.Variant("s", st.icon),
            "ToolTip": GLib.Variant("(sa(iiay)ss)", (st.icon, [], text.app_title(), st.tooltip)),
            "ItemIsMenu": GLib.Variant("b", False),
            "Menu": GLib.Variant("o", MENU_PATH),
        }
        return values.get(prop)

    def _sni_call(
        self,
        _c: Gio.DBusConnection,
        _s: str,
        _p: str,
        _i: str,
        method: str,
        _params: GLib.Variant,
        invocation: Gio.DBusMethodInvocation,
    ) -> None:
        if method == "Activate":
            self._later("app.show")
        invocation.return_value(None)

    # --- dbusmenu
    def _menu_get(self, _c: Gio.DBusConnection, _s: str, _p: str, _i: str, prop: str) -> GLib.Variant | None:
        return {
            "Version": GLib.Variant("u", 3),
            "TextDirection": GLib.Variant("s", "ltr"),
            "Status": GLib.Variant("s", "normal"),
            "IconThemePath": GLib.Variant("as", [self.theme_path] if self.theme_path else []),
        }.get(prop)

    def _item_props(self, item: MenuItem) -> dict[str, GLib.Variant]:
        if item.label == "-":
            return {"type": GLib.Variant("s", "separator")}
        return {
            "label": GLib.Variant("s", item.label.replace("_", "__")),
            "enabled": GLib.Variant("b", item.enabled),
            "visible": GLib.Variant("b", True),
        }

    def _layout(self) -> GLib.Variant:
        children = [GLib.Variant("(ia{sv}av)", (i.id, self._item_props(i), [])) for i in self.state.items]
        return GLib.Variant(
            "(u(ia{sv}av))", (self.revision, (0, {"children-display": GLib.Variant("s", "submenu")}, children))
        )

    def _menu_call(
        self,
        _c: Gio.DBusConnection,
        _s: str,
        _p: str,
        _i: str,
        method: str,
        params: GLib.Variant,
        invocation: Gio.DBusMethodInvocation,
    ) -> None:
        if method == "GetLayout":
            invocation.return_value(self._layout())
        elif method == "GetGroupProperties":
            ids, _names = params.unpack()
            found = [(i.id, self._item_props(i)) for i in self.state.items if not ids or i.id in ids]
            invocation.return_value(GLib.Variant("(a(ia{sv}))", (found,)))
        elif method == "GetProperty":
            item_id, name = params.unpack()
            props = next((self._item_props(i) for i in self.state.items if i.id == item_id), {})
            invocation.return_value(GLib.Variant("(v)", (props.get(name, GLib.Variant("s", "")),)))
        elif method == "Event":
            item_id, event, _data, _ts = params.unpack()
            self._clicked(item_id, event)
            invocation.return_value(None)
        elif method == "EventGroup":
            events = params.unpack()[0]
            for item_id, event, _data, _ts in events:
                self._clicked(item_id, event)
            invocation.return_value(GLib.Variant("(ai)", ([],)))
        elif method == "AboutToShow":
            invocation.return_value(GLib.Variant("(b)", (False,)))
        elif method == "AboutToShowGroup":
            invocation.return_value(GLib.Variant("(aiai)", ([], [])))
        else:
            invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", method)

    def _clicked(self, item_id: int, event: str) -> None:
        if event != "clicked":
            return
        action = next((i.action for i in self.state.items if i.id == item_id and i.enabled), "")
        if action:
            self._later(action)

    def _later(self, action: str) -> None:
        def run() -> bool:
            self.activate(action)
            return False

        GLib.idle_add(run)
