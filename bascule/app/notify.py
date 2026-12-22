# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Notification decisions (pure, testable without GTK; specification §4.3).

The application calls `plan()` on every daemon state change and on every timer; the
function returns the notifications to send or withdraw and the next wake-up time. One
notification per type, fixed identifiers (replaced, never stacked).
"""

from __future__ import annotations

import datetime as dt
from dataclasses import dataclass, field
from enum import StrEnum
from typing import Any, Final

from ..common import notes as whats_new
from ..common import text
from ..common.contract import CLOSE, BootCheck, Phase, Snapshot
from ..common.i18n import _

EARLY_INTERVAL: Final = 4 * 3600  # reminders before the last 24 h
LAST_MINUTE: Final = 60

IDS: Final = ("reboot-reminder", "reboot-scheduled", "reboot-grace", "reboot-urgent", "reboot-suspended", "up-to-date")
REBOOT_IDS: Final = IDS[:4]  # reminders of a pending update (suspension and up-to-date apart)


class Priority(StrEnum):
    """Priority of a notification."""

    NORMAL = "normal"
    HIGH = "high"
    URGENT = "urgent"


@dataclass(frozen=True)
class Notice:
    """A notification to send: fixed identifier, texts, priority, buttons (label, action)."""

    id: str
    title: str
    body: str
    priority: Priority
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

    def reset(self) -> None:
        """Forget everything (nothing is pending any more)."""
        vars(self).update(vars(Memory()))


@dataclass
class Plan:
    """What `plan` decided: notifications to send and withdraw, next wake-up."""

    send: list[Notice] = field(default_factory=list)
    withdraw: list[str] = field(default_factory=list)
    wake_at: int = 0


def _buttons(s: Snapshot, restart: bool = True, schedule: bool = True) -> tuple[tuple[str, str], ...]:
    out = []
    if restart:
        out.append((_("Restart"), "app.restart"))
    if schedule and s.can_schedule:
        out.append((_("Schedule"), "app.schedule"))
    if s.release.details_url:
        out.append((_("Learn more"), "app.details"))
    return tuple(out)


def _title(s: Snapshot) -> str:
    return text.title_security() if s.release.security else text.title_pending()


def _urgent(s: Snapshot, seconds: int) -> Notice:
    return Notice(
        "reboot-urgent",
        _title(s),
        text.text_urgent(seconds),
        Priority.URGENT,
        ((_("Restart now"), "app.restart"),),
    )


def plan(s: Snapshot, mem: Memory, now: int, tz: dt.tzinfo) -> Plan:
    """Decide the notifications for the daemon state `s` at `now`."""
    p = Plan()
    if not s.pending:
        p.withdraw += [*REBOOT_IDS, "reboot-suspended"]
        mem.reset()
        return p
    _plan_pending(s, mem, now, tz, p)
    mem.known_pending, mem.known_version = True, s.release.version
    return p


def _plan_pending(s: Snapshot, mem: Memory, now: int, tz: dt.tzinfo, p: Plan) -> None:
    """Decisions in order: suspension (alone), schedule, then urgent phase or reminders."""
    if s.phase == Phase.SUSPENDED:
        _suspended(s, mem, p)
        return
    mem.suspended_sent = False
    new_update = not mem.known_pending or (mem.known_version is not None and s.release.version != mem.known_version)
    _schedule(s, mem, now, tz, p)
    # Urgent phase: never in observation mode
    if s.enforced and s.phase == Phase.URGENT and s.reboot_at:
        _urgent_phase(s, mem, now, tz, p)
    else:
        _reminders(s, mem, now, tz, p, new_update)


def _suspended(s: Snapshot, mem: Memory, p: Plan) -> None:
    """Reminders withdrawn; a single notification when booting into the target failed."""
    p.withdraw += REBOOT_IDS
    if s.boot_check == BootCheck.TARGET_BOOT_FAILED and not mem.suspended_sent:
        p.send.append(Notice("reboot-suspended", text.title_suspended(), text.text_boot_failed(), Priority.NORMAL))
    mem.suspended_sent = True


def _schedule(s: Snapshot, mem: Memory, now: int, tz: dt.tzinfo, p: Plan) -> None:
    """A schedule is confirmed once."""
    if s.scheduled and s.scheduled != mem.scheduled_for:
        mem.scheduled_for = s.scheduled
        body = text.text_scheduled(s.scheduled, now, tz)
        p.send.append(
            Notice("reboot-scheduled", text.title_pending(), body, Priority.NORMAL, ((_("Change"), "app.schedule"),))
        )
    if not s.scheduled:
        mem.scheduled_for = 0


def _urgent_phase(s: Snapshot, mem: Memory, now: int, tz: dt.tzinfo, p: Plan) -> None:
    """Urgent notification once per time, again in the last minute; a later time: postponed."""
    reboot_at = s.reboot_at
    if mem.urgent_for and reboot_at > mem.urgent_for + 60:
        p.send.append(
            Notice("reboot-urgent", text.title_pending(), text.text_postponed(reboot_at, tz), Priority.NORMAL)
        )
        mem.urgent_for = reboot_at
    elif mem.urgent_for != reboot_at:
        mem.urgent_for = reboot_at
        p.send.append(_urgent(s, reboot_at - now))
    if now >= reboot_at - LAST_MINUTE and mem.last_minute_for != reboot_at:
        mem.last_minute_for = reboot_at
        p.send.append(_urgent(s, reboot_at - now))
    elif mem.last_minute_for != reboot_at:
        p.wake_at = reboot_at - LAST_MINUTE


def _reminders(s: Snapshot, mem: Memory, now: int, tz: dt.tzinfo, p: Plan, new_update: bool) -> None:
    """Every 4 h, then every reminder-interval in the last 24 h and during the grace period."""
    if new_update and s.scheduled and mem.known_pending:
        body = text.text_new_update_scheduled(s.scheduled, now, tz)
        p.send.append(Notice("reboot-reminder", _title(s), body, Priority.NORMAL, ((_("Show"), "app.show"),)))
        mem.last_reminder = now
        return
    interval = _interval(s, now)
    due = new_update or not mem.last_reminder or now >= mem.last_reminder + interval
    if due and not s.scheduled:
        p.send.append(_reminder(s, now, tz))
        mem.last_reminder = now
    # The start of the urgent phase comes with a daemon property change
    p.wake_at = mem.last_reminder + interval


def _interval(s: Snapshot, now: int) -> int:
    if s.grace_granted or (s.reboot_at and s.reboot_at - now <= CLOSE):
        return s.reminder_interval
    return EARLY_INTERVAL


def _reminder(s: Snapshot, now: int, tz: dt.tzinfo) -> Notice:
    hint = text.text_shutdown_hint_short()
    if s.grace_granted:
        body = f"{text.text_grace(s.reboot_at, now, tz)}\n{hint}"
        return Notice("reboot-grace", text.title_overdue(), body, Priority.HIGH, _buttons(s))
    main = text.text_deadline(s.reboot_at, now, tz, s.enforced, False) if s.reboot_at else text.text_restart_to_finish()
    return Notice(
        "reboot-reminder", _title(s), f"{main}\n{hint}", Priority.HIGH, (*_buttons(s), (_("Later"), "app.later"))
    )


def up_to_date(entries: list[dict[str, Any]], last_announced: str | None) -> tuple[Notice | None, str | None]:
    """Notification "Your computer is up to date" at login (§4.5).

    Returns (notification or None, version to record or None if unchanged).
    """
    if not entries:
        return None, None
    current = entries[-1]
    version = str(current.get("version", ""))
    titles = [n["title"] for n in whats_new.items(current)]
    if last_announced is None:
        return None, version  # first start: recorded without notification
    if version == last_announced:
        return None, None
    if not titles:
        return None, version
    # Translators: "3 new features: note 1 · note 2 …"
    body = _("{count}: {notes}").format(
        count=text.whats_new_count(len(titles)), notes=" · ".join(titles[:2]) + (" …" if len(titles) > 2 else "")
    )
    return Notice(
        "up-to-date", text.title_up_to_date(), body, Priority.NORMAL, ((_("Show what's new"), "app.show"),)
    ), version
