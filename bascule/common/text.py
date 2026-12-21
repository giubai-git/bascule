# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Displayed texts: dates, durations and interface messages (translated, see i18n).

Every text shown to the user is built here. Functions are evaluated at call time, so the
language follows the current catalog; the current time and the time zone are parameters,
which keeps them testable.
"""

from __future__ import annotations

import datetime as dt

from .i18n import _, ngettext


def _weekday(i: int) -> str:
    return (_("Monday"), _("Tuesday"), _("Wednesday"), _("Thursday"), _("Friday"), _("Saturday"), _("Sunday"))[i]


def _month(i: int) -> str:
    return (
        _("January"),
        _("February"),
        _("March"),
        _("April"),
        _("May"),
        _("June"),
        _("July"),
        _("August"),
        _("September"),
        _("October"),
        _("November"),
        _("December"),
    )[i - 1]


def _local(ts: int, tz: dt.tzinfo) -> dt.datetime:
    return dt.datetime.fromtimestamp(ts, tz)


def clock(ts: int, tz: dt.tzinfo) -> str:
    """Clock time, e.g. "18:00" (24-hour clock in both languages)."""
    return _local(ts, tz).strftime("%H:%M")


def day(ts: int, now: int, tz: dt.tzinfo) -> str:
    """Day: "today", "tomorrow" or "Thursday, December 18"."""
    d = _local(ts, tz).date()
    today = _local(now, tz).date()
    if d == today:
        return _("today")
    if d == today + dt.timedelta(days=1):
        return _("tomorrow")
    # Translators: weekday, day number and month, e.g. "Thursday, December 18"
    return _("{weekday}, {month} {day}").format(weekday=_weekday(d.weekday()), month=_month(d.month), day=d.day)


def when(ts: int, now: int, tz: dt.tzinfo) -> str:
    """Day and time: "today at 18:00", "Thursday, December 18 at 18:00"."""
    return _("{day} at {time}").format(day=day(ts, now, tz), time=clock(ts, tz))


def duration(seconds: int) -> str:
    """Rounded, readable duration: "3 days", "5 hours", "14 minutes"."""
    seconds = max(0, int(seconds))
    if seconds >= 2 * 86400:
        n = round(seconds / 86400)
        return ngettext("{n} day", "{n} days", n).format(n=n)
    if seconds >= 3600:
        n = round(seconds / 3600) if seconds >= 2 * 3600 else 1
        return ngettext("{n} hour", "{n} hours", n).format(n=n)
    n = max(1, round(seconds / 60))
    return ngettext("{n} minute", "{n} minutes", n).format(n=n)


def whats_new_count(n: int) -> str:
    """Number of new features, e.g. "3 new features"."""
    return ngettext("{n} new feature", "{n} new features", n).format(n=n)


def date_time(ts: int, tz: dt.tzinfo) -> str:
    """Date and time of a history entry."""
    # Translators: strftime format of a history entry
    return _local(ts, tz).strftime(_("%Y-%m-%d %H:%M"))


def active_hours(start: int, end: int) -> str:
    # Translators: active hours range, e.g. "8:00 – 18:00"
    """Active hours, e.g. "8:00 – 18:00", or "None"."""
    return _("{start}:00 – {end}:00").format(start=start, end=end) if start != end else _("None")


# Fixed messages (specification §4)
def app_title() -> str:
    """Name of the application."""
    return _("Updates")


def title_pending() -> str:
    """Title while a restart is needed."""
    return _("Restart required")


def title_security() -> str:
    """Title of a security update."""
    return _("Security update")


def title_up_to_date() -> str:
    """Title when nothing is pending."""
    return _("Your computer is up to date")


def title_suspended() -> str:
    """Title of a suspended restart."""
    return _("Automatic restart suspended")


def title_overdue() -> str:
    """Title during the grace period."""
    return _("Overdue update")


def text_suspended() -> str:
    """Text of a suspended restart."""
    return _("The update is waiting for an intervention. Contact support.")


def text_boot_failed() -> str:
    """Text when booting into the new version failed."""
    return _("Restarting into the new version failed. Contact support.")


def text_technical_update() -> str:
    """Text of an update without an announced version."""
    return _("An update is installed.")


def text_restart_to_finish() -> str:
    """Text when no restart time is known."""
    return _("Restart your computer to finish the update.")


def text_urgent(seconds: int) -> str:
    """Text of the urgent phase: restart in `seconds`."""
    return _("Restart in {duration}. Save your work.").format(duration=duration(max(1, seconds)))


def text_postponed(ts: int, tz: dt.tzinfo) -> str:
    """Text of a restart postponed to `ts`."""
    return _("Restart postponed to {time}.").format(time=clock(ts, tz))


def text_scheduled(ts: int, now: int, tz: dt.tzinfo) -> str:
    """Confirmation of a schedule at `ts`."""
    return _("Restart scheduled {when}.").format(when=when(ts, now, tz))


def text_new_update_scheduled(ts: int, now: int, tz: dt.tzinfo) -> str:
    """New update arriving while a restart is scheduled at `ts`."""
    return _("A new update will be applied at the restart scheduled {when}.").format(when=when(ts, now, tz))


def text_grace(ts: int, now: int, tz: dt.tzinfo) -> str:
    """Restart time during the grace period."""
    return _("Your computer will restart {when}.").format(when=when(ts, now, tz))


def category_title(category: str) -> str:
    """Title of a group of notes in the window."""
    return {
        "new": _("New features"),
        "improvement": _("Improvements"),
        "fix": _("Fixes"),
        "security": _("Security"),
        "removed": _("Removed"),
    }.get(category, "")


# The pending generation is the default boot entry: shutting down and starting again applies it.
def text_shutdown_hint() -> str:
    """Hint of the window: shutting down applies the update too."""
    return _("You can also shut down your computer at the end of the day: the update will apply at the next start.")


def text_shutdown_hint_short() -> str:
    """Short hint of the reminders: shutting down applies the update too."""
    return _("Shutting down at the end of the day also works.")


def product_version(product: str, version: str) -> str:
    """Product and version, e.g. "NixOS 2026.12.12"; the product name comes from the settings (ui.product-name)."""
    return " ".join(x for x in (product, version) if x)


def text_installed(version: str, announce: bool, product: str = "") -> str:
    """First sentence of the window: the installed version, or a technical update."""
    if announce and version:
        return _("{product_version} is installed.").format(product_version=product_version(product, version))
    return text_technical_update()


def text_deadline(reboot_at: int, now: int, tz: dt.tzinfo, enforced: bool, scheduled: bool) -> str:
    """Main sentence of the window and of the reminders."""
    w = when(reboot_at, now, tz)
    if not enforced:
        return _("Restart recommended before {when}.").format(when=w)
    if scheduled:
        return _("Restart scheduled {when}.").format(when=w)
    return _("Automatic restart {when} (in {duration}).").format(when=w, duration=duration(reboot_at - now))


def tooltip_deadline(reboot_at: int, now: int, tz: dt.tzinfo, scheduled: bool) -> str:
    """Tooltip of a planned restart."""
    w = when(reboot_at, now, tz)
    return (_("Restart scheduled {when}") if scheduled else _("Automatic restart {when}")).format(when=w)


def tooltip_recommended(reboot_at: int, now: int, tz: dt.tzinfo) -> str:
    """Tooltip in observation mode."""
    return _("Restart recommended before {when}").format(when=when(reboot_at, now, tz))


def tooltip_urgent(seconds: int) -> str:
    """Tooltip of the urgent phase."""
    return _("Restart in {duration}").format(duration=duration(seconds))


def tooltip_grace(ts: int, tz: dt.tzinfo) -> str:
    """Tooltip during the grace period."""
    return _("Overdue update: restart at {time}").format(time=clock(ts, tz))


def history_reason(reason: str) -> str:
    """Why a generation was booted, as shown in the history."""
    return {
        "user": _("manual restart"),
        "deadline": _("deadline"),
        "schedule": _("scheduled"),
        "opportunistic": _("night restart"),
        "reboot-soon": _("support"),
    }.get(reason, reason)


def daemon_error(name: str, fallback: str, *, hours: bool = False) -> str:
    """Message of a named daemon error (fr.giubai.Bascule1.Error.<name>), in the session language.

    `hours`: answer to a change of the active hours, whose refusals have their own wording.
    """
    if hours:
        about_hours = {
            "Disabled": _("Active hours are set by the IT department."),
            "NotAuthorized": _("Active hours can only be changed from the active local session."),
            "OutOfWindow": _("These active hours are not allowed."),
        }
        if name in about_hours:
            return about_hours[name]
    messages = {
        "TooManyRequests": _("Too many requests: try again in a minute."),
        "Disabled": _("Scheduling is disabled on this computer."),
        "NotAuthorized": _("Scheduling is reserved for the active local session."),
        "OtherSessions": _("Another session is open on this computer."),
        "NothingPending": _("No pending update."),
        "OutOfWindow": _("Time outside the allowed range."),
    }
    return messages.get(name, fallback)
