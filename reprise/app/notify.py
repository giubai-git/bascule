"""Notification decisions (pure, testable without GTK; specification §4.3).

The application calls `plan()` on every daemon state change and on every timer; the
function returns the notifications to send or withdraw and the next wake-up time. One
notification per type, fixed identifiers (replaced, never stacked).
"""

from __future__ import annotations

import datetime as dt
from dataclasses import dataclass, field
from typing import Any

from ..common import text
from ..common.i18n import _

EARLY_INTERVAL = 4 * 3600  # reminders before the last 24 h
CLOSE = 24 * 3600  # switch to frequent reminders
LAST_MINUTE = 60

IDS = ("reboot-reminder", "reboot-scheduled", "reboot-grace", "reboot-urgent", "reboot-suspended", "up-to-date")
REBOOT_IDS = IDS[:4]  # reminders of a pending update (suspension and up-to-date apart)


@dataclass(frozen=True)
class Notice:
    id: str
    title: str
    body: str
    priority: str  # "normal" | "high" | "urgent"
    buttons: tuple[tuple[str, str], ...] = ()


@dataclass
class Memory:
    """What the application remembers between two calls (in memory)."""

    last_reminder: int = 0
    urgent_for: int = 0  # RebootAt for which the urgent notification was sent
    last_minute_for: int = 0
    scheduled_for: int = 0
    suspended_sent: bool = False
    known_version: str | None = None
    known_pending: bool = False


@dataclass
class Plan:
    send: list[Notice] = field(default_factory=list)
    withdraw: list[str] = field(default_factory=list)
    wake_at: int = 0


def _buttons(s: dict[str, Any], restart: bool = True, schedule: bool = True) -> tuple[tuple[str, str], ...]:
    out = []
    if restart:
        out.append((_("Restart"), "app.restart"))
    if schedule and tuple(s.get("ScheduleWindow", (0, 0))) != (0, 0):
        out.append((_("Schedule"), "app.schedule"))
    if s.get("Release", {}).get("detailsUrl"):
        out.append((_("Learn more"), "app.details"))
    return tuple(out)


def _title(s: dict[str, Any]) -> str:
    return text.title_security() if s.get("Release", {}).get("security") else text.title_pending()


def _urgent(s: dict[str, Any], seconds: int) -> Notice:
    return Notice(
        "reboot-urgent",
        _title(s),
        text.text_urgent(seconds),
        "urgent",
        ((_("Restart now"), "app.restart"),),
    )


def plan(s: dict[str, Any], mem: Memory, now: int, tz: dt.tzinfo) -> Plan:
    p = Plan()
    if not s.get("Pending"):
        p.withdraw += [*REBOOT_IDS, "reboot-suspended"]
        mem.__init__()  # type: ignore[misc]
        return p
    _plan_pending(s, mem, now, tz, p)
    mem.known_pending, mem.known_version = True, str(s.get("Release", {}).get("version", ""))
    return p


def _plan_pending(s: dict[str, Any], mem: Memory, now: int, tz: dt.tzinfo, p: Plan) -> None:
    phase = str(s.get("Phase", "none"))
    reboot_at, scheduled = int(s.get("RebootAt", 0)), int(s.get("Scheduled", 0))
    enforced = bool(s.get("Enforced", True))
    version = str(s.get("Release", {}).get("version", ""))
    reminder_interval = int(s.get("UiSettings", {}).get("reminder-interval", 3600) or 3600)

    if phase == "suspended":
        p.withdraw += REBOOT_IDS
        if s.get("BootCheck") == "target-boot-failed" and not mem.suspended_sent:
            p.send.append(Notice("reboot-suspended", text.title_suspended(), text.text_boot_failed(), "normal"))
        mem.suspended_sent = True
        return
    mem.suspended_sent = False

    new_update = not mem.known_pending or (mem.known_version is not None and version != mem.known_version)

    # Schedule: confirmed once; new update during a schedule
    if scheduled and scheduled != mem.scheduled_for:
        mem.scheduled_for = scheduled
        p.send.append(
            Notice(
                "reboot-scheduled",
                text.title_pending(),
                text.text_scheduled(scheduled, now, tz),
                "normal",
                ((_("Change"), "app.schedule"),),
            )
        )
    if not scheduled:
        mem.scheduled_for = 0

    # Urgent phase (never in observation mode)
    if enforced and phase == "urgent" and reboot_at:
        if mem.urgent_for and reboot_at > mem.urgent_for + 60:
            p.send.append(Notice("reboot-urgent", text.title_pending(), text.text_postponed(reboot_at, tz), "normal"))
            mem.urgent_for = reboot_at
        elif mem.urgent_for != reboot_at:
            mem.urgent_for = reboot_at
            p.send.append(_urgent(s, reboot_at - now))
        if now >= reboot_at - LAST_MINUTE and mem.last_minute_for != reboot_at:
            mem.last_minute_for = reboot_at
            p.send.append(_urgent(s, reboot_at - now))
        elif mem.last_minute_for != reboot_at:
            p.wake_at = reboot_at - LAST_MINUTE
        return

    # Progressive reminders
    if new_update and scheduled and mem.known_pending:
        body = text.text_new_update_scheduled(scheduled, now, tz)
        p.send.append(Notice("reboot-reminder", _title(s), body, "normal", ((_("Show"), "app.show"),)))
        mem.last_reminder = now
    else:
        interval = EARLY_INTERVAL if (not reboot_at or reboot_at - now > CLOSE) else reminder_interval
        if bool(s.get("GraceGranted")):
            interval = reminder_interval
        due = new_update or not mem.last_reminder or now >= mem.last_reminder + interval
        if due and not scheduled:
            if bool(s.get("GraceGranted")):
                n = Notice(
                    "reboot-grace",
                    text.title_overdue(),
                    f"{text.text_grace(reboot_at, now, tz)}\n{text.text_shutdown_hint_short()}",
                    "high",
                    _buttons(s),
                )
            else:
                body = (
                    text.text_deadline(reboot_at, now, tz, enforced, False)
                    if reboot_at
                    else text.text_restart_to_finish()
                )
                body = f"{body}\n{text.text_shutdown_hint_short()}"
                n = Notice("reboot-reminder", _title(s), body, "high", (*_buttons(s), (_("Later"), "app.later")))
            p.send.append(n)
            mem.last_reminder = now
        # The start of the urgent phase comes with a daemon property change
        p.wake_at = mem.last_reminder + interval


def up_to_date(entries: list[dict[str, Any]], last_announced: str | None) -> tuple[Notice | None, str | None]:
    """Notification "Your computer is up to date" at login (§4.5).

    Returns (notification or None, version to record or None if unchanged).
    """
    if not entries:
        return None, None
    current = entries[-1]
    version = str(current.get("version", ""))
    notes = list(current.get("notes", []))
    if last_announced is None:
        return None, version  # first start: recorded without notification
    if version == last_announced:
        return None, None
    if not notes:
        return None, version
    # Translators: "3 new features: note 1 · note 2 …"
    body = _("{count}: {notes}").format(
        count=text.whats_new_count(len(notes)), notes=" · ".join(notes[:2]) + (" …" if len(notes) > 2 else "")
    )
    return Notice("up-to-date", text.title_up_to_date(), body, "normal", ((_("Show what's new"), "app.show"),)), version
