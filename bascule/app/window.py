# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Updates window and scheduling dialog (GTK 4, libadwaita >= 1.5)."""

from __future__ import annotations

import datetime as dt
import time
from typing import TYPE_CHECKING, Any

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gio, Gtk  # noqa: E402

from ..common import notes as whats_new  # noqa: E402
from ..common import text  # noqa: E402
from ..common.contract import BootCheck, Phase, Snapshot, UserHours  # noqa: E402
from ..common.i18n import _  # noqa: E402
from .tray import ICON_SOON, ICON_URGENT, state_icon  # noqa: E402

if TYPE_CHECKING:
    from .main import App


def _label(markup_free: str, css: str = "", wrap: bool = True) -> Gtk.Label:
    lbl = Gtk.Label(label=markup_free, wrap=wrap, xalign=0, use_markup=False)
    if css:
        lbl.add_css_class(css)
    return lbl


class MainWindow(Adw.ApplicationWindow):
    """Updates window: state, actions, what's new, active hours, history."""

    def __init__(self, app: App) -> None:  # noqa: PLR0915 (widget tree built in one place, in display order)
        super().__init__(application=app, title=text.app_title(), default_width=640, default_height=640)
        self.app = app
        self.toasts = Adw.ToastOverlay()
        self.nav = Adw.NavigationView()
        self.toasts.set_child(self.nav)
        self.set_content(self.toasts)

        toolbar = Adw.ToolbarView()
        header = Adw.HeaderBar()
        menu = Gio.Menu()
        menu.append(_("About Updates"), "app.about")
        header.pack_end(
            Gtk.MenuButton(icon_name="open-menu-symbolic", menu_model=menu, primary=True, tooltip_text=_("Main Menu"))
        )
        toolbar.add_top_bar(header)
        scroll = Gtk.ScrolledWindow(vexpand=True)
        clamp = Adw.Clamp(maximum_size=560)
        self.box = Gtk.Box(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=18,
            margin_top=24,
            margin_bottom=24,
            margin_start=12,
            margin_end=12,
        )
        clamp.set_child(self.box)
        scroll.set_child(clamp)
        toolbar.set_content(scroll)
        self.nav.add(Adw.NavigationPage(title=text.app_title(), child=toolbar, tag="main"))

        # Header (no Adw.StatusPage: its inner scrolled area would hide the buttons)
        head = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        # Decorative: the title next to it says the same (hidden from screen readers)
        self.icon = Gtk.Image(
            icon_name=state_icon(Snapshot(), 0),
            pixel_size=64,
            accessible_role=Gtk.AccessibleRole.PRESENTATION,
        )
        self.icon.add_css_class("dim-label")
        self.title = Gtk.Label(wrap=True, justify=Gtk.Justification.CENTER)
        self.title.add_css_class("title-1")
        self.description = Gtk.Label(wrap=True, justify=Gtk.Justification.CENTER, use_markup=False)
        head.append(self.icon)
        head.append(self.title)
        head.append(self.description)
        # "Shutting down is enough": the update also applies at the next start
        self.hint = Gtk.Label(
            label=text.text_shutdown_hint(), wrap=True, justify=Gtk.Justification.CENTER, use_markup=False
        )
        self.hint.add_css_class("dim-label")
        self.hint.set_visible(False)
        head.append(self.hint)
        self.buttons = Gtk.Box(spacing=12, halign=Gtk.Align.CENTER)
        self.restart = Gtk.Button(label=_("Restart now"), action_name="app.restart")
        self.restart.add_css_class("suggested-action")
        self.restart.add_css_class("pill")
        self.schedule = Gtk.Button(label=_("Schedule…"), action_name="app.schedule")
        self.schedule.add_css_class("pill")
        self.cancel = Gtk.Button(label=_("Cancel schedule"), action_name="app.cancel-schedule")
        self.cancel.add_css_class("pill")
        for b in (self.restart, self.schedule, self.cancel):
            self.buttons.append(b)
        self.buttons.set_margin_top(6)
        head.append(self.buttons)
        self.box.append(head)

        # What's new: heading, then the notes without a category and one group per category
        # (groups rebuilt at each refresh)
        self.notes = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        heading = Gtk.Box(spacing=12)
        heading.append(_label(_("What's new"), "title-4", wrap=False))
        heading.get_first_child().set_hexpand(True)
        self.details = Gtk.Button(label=_("Learn more"), action_name="app.details", valign=Gtk.Align.CENTER)
        self.details.add_css_class("flat")
        heading.append(self.details)
        self.notes.append(heading)
        self.box.append(self.notes)
        self._note_groups: list[Gtk.Widget] = []

        info = Adw.PreferencesGroup()
        self.hours = Adw.ActionRow(title=_("Active hours"), subtitle=_("Set by the IT department"))
        self.hours_value = _label("", "dim-label", wrap=False)
        self.hours.add_suffix(self.hours_value)
        # Shown when the user may change them (row activatable)
        self.hours_next = Gtk.Image(icon_name="go-next-symbolic", accessible_role=Gtk.AccessibleRole.PRESENTATION)
        self.hours.add_suffix(self.hours_next)
        self.hours.connect("activated", lambda *_: self.app.activate_action("active-hours", None))
        info.add(self.hours)
        history = Adw.ActionRow(title=_("Update history"), activatable=True)
        history.add_suffix(Gtk.Image(icon_name="go-next-symbolic", accessible_role=Gtk.AccessibleRole.PRESENTATION))
        history.connect("activated", lambda *_: self.show_history())
        info.add(history)
        self.box.append(info)

    # ------------------------------------------------------------ state

    def refresh(self, s: Snapshot, tz: dt.tzinfo, booted_version: str) -> None:
        """Show the daemon state `s`."""
        now = int(time.time())
        rel = s.release

        # Not in the urgent phase (no time left) nor suspended (booting into the target failed)
        self.hint.set_visible(s.pending and s.phase == Phase.NORMAL)
        # Same icon as the status icon: arrow and badge of the state; dimmed, except when the
        # restart is close (dot, red disc with "!"), so that it stands out
        icon = state_icon(s, now)
        self.icon.set_from_icon_name(icon)
        self.icon.set_css_classes([] if icon in (ICON_SOON, ICON_URGENT) else ["dim-label"])
        if not s.pending:
            self.title.set_label(text.title_up_to_date())
            self.description.set_label(text.product_version(s.product_name, booted_version) if booted_version else "")
            self.buttons.set_visible(False)
        elif s.phase == Phase.SUSPENDED:
            self.title.set_label(text.title_suspended())
            self.description.set_label(text.text_suspended())
            self.buttons.set_visible(True)
            self.restart.set_visible(s.boot_check != BootCheck.TARGET_BOOT_FAILED)
            self.schedule.set_visible(False)
            self.cancel.set_visible(False)
        else:
            self.title.set_label(text.title_security() if rel.security else text.title_pending())
            first = text.text_installed(rel.version, rel.announce, s.product_name)
            second = (
                text.text_deadline(s.reboot_at, now, tz, s.enforced, bool(s.scheduled))
                if s.reboot_at
                else text.text_restart_to_finish()
            )
            self.description.set_label(f"{first}\n{second}")
            self.buttons.set_visible(True)
            self.restart.set_visible(True)
            self.schedule.set_visible(s.can_schedule)
            self.cancel.set_visible(bool(s.scheduled))

        shown = list(rel.notes) if s.pending and s.phase != Phase.SUSPENDED else []
        for group in self._note_groups:
            self.notes.remove(group)
        self._note_groups = []
        groups = whats_new.grouped(shown)
        for category, entries in groups:
            group = Adw.PreferencesGroup(title=text.category_title(category) if category else "")
            for note in entries:
                group.add(self.note_row(note))
            self.notes.append(group)
            self._note_groups.append(group)
        self.notes.set_visible(bool(groups))
        self.details.set_visible(bool(rel.details_url))
        self.hours_value.set_label(text.active_hours(*s.active_hours))
        editable = s.user_hours is not None
        self.hours.set_activatable(editable)
        self.hours_next.set_visible(editable)
        self.hours.set_subtitle(_("You can change them") if editable else _("Set by the IT department"))

    def note_row(self, note: whats_new.Note) -> Adw.ActionRow:
        """Title, description under it, "Learn more" button of the note."""
        row = Adw.ActionRow(
            title=note["title"], subtitle=note["description"], use_markup=False, title_lines=0, subtitle_lines=0
        )
        if note["url"]:
            button = Gtk.Button(
                icon_name="adw-external-link-symbolic", valign=Gtk.Align.CENTER, tooltip_text=_("Learn more")
            )
            button.add_css_class("flat")
            # Translators: accessible name of the link button of one note
            label = _("Learn more: {title}").format(title=note["title"])
            button.update_property([Gtk.AccessibleProperty.LABEL], [label])
            button.connect("clicked", lambda _b, url=note["url"]: self.app.open_url(url))
            row.add_suffix(button)
        return row

    def toast(self, message: str) -> None:
        """Show a short message."""
        self.toasts.add_toast(Adw.Toast(title=message, use_markup=False))

    # ------------------------------------------------------------ history

    def show_history(self) -> None:
        """Open the history page (read from the daemon without blocking)."""
        if self.app.client is not None:
            self.app.client.history(self._show_history)

    def _show_history(self, oldest_first: list[dict[str, Any]]) -> None:
        tz = self.app.tz
        page_box = Adw.PreferencesPage()
        group = Adw.PreferencesGroup()
        page_box.add(group)
        entries = list(reversed(oldest_first))
        if not entries:
            group.add(Adw.ActionRow(title=_("No update recorded")))
        for e in entries:
            date = text.date_time(int(e.get("time", 0)), tz)
            title = text.product_version(self.app.snapshot.product_name, str(e.get("version") or "—"))
            subtitle = f"{date} · {text.history_reason(str(e.get('reason')))}"
            notes = whats_new.items(e)
            if not notes:  # nothing to expand (§4.2)
                group.add(Adw.ActionRow(title=title, subtitle=subtitle, use_markup=False))
                continue
            row = Adw.ExpanderRow(title=title, subtitle=subtitle, use_markup=False)
            for note in notes:
                row.add_row(self.note_row(note))
            group.add(row)
        toolbar = Adw.ToolbarView()
        toolbar.add_top_bar(Adw.HeaderBar())
        toolbar.set_content(page_box)
        self.nav.push(Adw.NavigationPage(title=_("Update history"), child=toolbar))


class ScheduleDialog(Adw.Dialog):
    """Shortcuts + day and time (15-minute steps), bounded by ScheduleWindow."""

    def __init__(self, app: App, window: tuple[int, int], active_end: int) -> None:
        super().__init__(title=_("Schedule the restart"), content_width=420)
        self.app = app
        self.low, self.high = window
        tz = app.tz
        now = int(time.time())
        box = Gtk.Box(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=18,
            margin_top=12,
            margin_bottom=24,
            margin_start=24,
            margin_end=24,
        )
        box.append(_label(_("At the latest {when}.").format(when=text.when(self.high, now, tz)), "dim-label"))

        shortcuts = Gtk.Box(spacing=8, homogeneous=True)
        for label, ts in self._shortcuts(now, tz, active_end):
            b = Gtk.Button(label=label)
            b.connect("clicked", lambda _b, t=ts: self._set(t))
            shortcuts.append(b)
        box.append(shortcuts)

        self.days: list[dt.date] = []
        d = dt.datetime.fromtimestamp(max(self.low, now), tz).date()
        last = dt.datetime.fromtimestamp(self.high, tz).date()
        while d <= last and len(self.days) < 15:
            self.days.append(d)
            d += dt.timedelta(days=1)
        names = [
            text.day(int(dt.datetime(x.year, x.month, x.day, 12, tzinfo=tz).timestamp()), now, tz).capitalize()
            for x in self.days
        ]
        self.day = Gtk.DropDown.new_from_strings(names or ["—"])
        self.day.set_hexpand(True)
        self.hour = Gtk.SpinButton.new_with_range(0, 23, 1)
        self.minute = Gtk.SpinButton.new_with_range(0, 45, 15)
        # Accessible names: the visible "Day" and "Time" captions are not linked to the fields
        for widget, name in ((self.day, _("Day")), (self.hour, _("Hour")), (self.minute, _("Minutes"))):
            widget.update_property([Gtk.AccessibleProperty.LABEL], [name])
        self.hour.set_activates_default(True)
        self.minute.set_activates_default(True)
        grid = Gtk.Grid(column_spacing=12, row_spacing=6)
        grid.attach(_label(_("Day"), "caption-heading"), 0, 0, 1, 1)
        grid.attach(_label(_("Time"), "caption-heading"), 1, 0, 2, 1)
        grid.attach(self.day, 0, 1, 1, 1)
        grid.attach(self.hour, 1, 1, 1, 1)
        grid.attach(self.minute, 2, 1, 1, 1)
        box.append(grid)

        actions = Gtk.Box(spacing=12, homogeneous=True)
        cancel = Gtk.Button(label=_("Cancel"))
        cancel.connect("clicked", lambda *_: self.close())
        ok = Gtk.Button(label=_("Schedule"))
        ok.add_css_class("suggested-action")
        ok.connect("clicked", lambda *_: self._confirm())
        actions.append(cancel)
        actions.append(ok)
        box.append(actions)

        toolbar = Adw.ToolbarView()
        toolbar.add_top_bar(Adw.HeaderBar())
        toolbar.set_content(box)
        self.set_child(toolbar)
        self.set_default_widget(ok)  # Enter schedules
        self._set(self._round(max(self.low, now + 3600)))

    def _round(self, ts: int) -> int:
        return ts + (-ts) % 900

    def _shortcuts(self, now: int, tz: dt.tzinfo, active_end: int) -> list[tuple[str, int]]:
        today = dt.datetime.fromtimestamp(now, tz).date()
        tomorrow = today + dt.timedelta(days=1)
        evening = int(dt.datetime(today.year, today.month, today.day, min(active_end, 23), tzinfo=tz).timestamp())
        noon = int(dt.datetime(tomorrow.year, tomorrow.month, tomorrow.day, 12, 30, tzinfo=tz).timestamp())
        out = [
            (_("In 1 hour"), self._round(now + 3600)),
            (_("Tonight {time}").format(time=text.clock(evening, tz)), evening),
            (_("Tomorrow 12:30"), noon),
        ]
        return [(label, ts) for label, ts in out if self.low <= ts <= self.high]

    def _set(self, ts: int) -> None:
        local = dt.datetime.fromtimestamp(ts, self.app.tz)
        if local.date() in self.days:
            self.day.set_selected(self.days.index(local.date()))
        self.hour.set_value(local.hour)
        self.minute.set_value(local.minute - local.minute % 15)

    def _confirm(self) -> None:
        if not self.days:
            return
        d = self.days[self.day.get_selected()]
        local = dt.datetime(
            d.year, d.month, d.day, int(self.hour.get_value()), int(self.minute.get_value()), tzinfo=self.app.tz
        )
        when = int(local.timestamp())
        if self.app.client is not None:
            self.app.client.schedule(when, self._done)

    def _done(self, error: str) -> None:
        if error:
            self.app.window_toast(error)
        else:
            self.close()


class ActiveHoursDialog(Adw.Dialog):
    """Active hours chosen by the user (§4.2): start and end, within the limits of the daemon."""

    def __init__(self, app: App, current: tuple[int, int], limits: UserHours) -> None:
        super().__init__(title=_("Active hours"), content_width=420)
        self.app = app
        self.limits = limits
        box = Gtk.Box(
            orientation=Gtk.Orientation.VERTICAL,
            spacing=18,
            margin_top=12,
            margin_bottom=24,
            margin_start=24,
            margin_end=24,
        )
        never = _("The computer never restarts automatically during these hours.")
        limit = _("At most {length} hours, ending at {latest}:00 at the latest.")
        explanation = never + " " + limit.format(length=limits.max_length, latest=limits.latest_end)
        box.append(_label(explanation, "dim-label"))
        hour = _("{hour}:00")
        self.start = Gtk.DropDown.new_from_strings([hour.format(hour=h) for h in range(24)])
        self.end = Gtk.DropDown.new_from_strings([hour.format(hour=h) for h in range(1, limits.latest_end + 1)])
        grid = Gtk.Grid(column_spacing=12, row_spacing=6, column_homogeneous=True)
        for column, (caption, widget) in enumerate(((_("Start"), self.start), (_("End"), self.end))):
            # Accessible name: the visible caption is not linked to the field
            widget.update_property([Gtk.AccessibleProperty.LABEL], [caption])
            grid.attach(_label(caption, "caption-heading"), column, 0, 1, 1)
            grid.attach(widget, column, 1, 1, 1)
        box.append(grid)
        self.problem = _label("", "error")
        box.append(self.problem)

        default = Gtk.Button(label=_("Restore the default ({hours})").format(hours=text.active_hours(*limits.default)))
        default.add_css_class("flat")
        default.connect("clicked", lambda *_: self._set(limits.default))
        box.append(default)
        actions = Gtk.Box(spacing=12, homogeneous=True)
        cancel = Gtk.Button(label=_("Cancel"))
        cancel.connect("clicked", lambda *_: self.close())
        self.ok = Gtk.Button(label=_("Save"))
        self.ok.add_css_class("suggested-action")
        self.ok.connect("clicked", lambda *_: self._confirm())
        actions.append(cancel)
        actions.append(self.ok)
        box.append(actions)

        toolbar = Adw.ToolbarView()
        toolbar.add_top_bar(Adw.HeaderBar())
        toolbar.set_content(box)
        self.set_child(toolbar)
        self.set_default_widget(self.ok)
        self.start.connect("notify::selected", lambda *_: self._check())
        self.end.connect("notify::selected", lambda *_: self._check())
        self._set(current if limits.allowed(*current) else limits.default)

    def chosen(self) -> tuple[int, int]:
        """Hours selected in the dialog (start, end)."""
        return int(self.start.get_selected()), int(self.end.get_selected()) + 1

    def _set(self, hours: tuple[int, int]) -> None:
        start, end = hours
        self.start.set_selected(min(max(start, 0), 23))
        self.end.set_selected(min(max(end, 1), self.limits.latest_end) - 1)
        self._check()

    def _check(self) -> None:
        """Save only hours the daemon accepts; say why otherwise."""
        start, end = self.chosen()
        if end <= start:
            problem = _("The end must be after the start.")
        elif end - start > self.limits.max_length:
            problem = _("At most {length} hours.").format(length=self.limits.max_length)
        else:
            problem = ""
        self.problem.set_label(problem)
        self.problem.set_visible(bool(problem))
        self.ok.set_sensitive(not problem)

    def _confirm(self) -> None:
        start, end = self.chosen()
        if self.limits.allowed(start, end) and self.app.client is not None:
            self.app.client.set_active_hours(start, end, self._done)

    def _done(self, error: str) -> None:
        if error:
            self.app.window_toast(error)
        else:
            self.close()
