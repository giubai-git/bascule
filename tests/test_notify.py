# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

from collections.abc import Callable
from zoneinfo import ZoneInfo

from bascule.app import notify
from bascule.common import text
from bascule.common.contract import Snapshot


def ids(plan: notify.Plan) -> list[str]:
    return [n.id for n in plan.send]


def test_new_pending_then_spaced_reminders(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    m = notify.Memory()
    p = notify.plan(snapshot(), m, now, tz)
    assert ids(p) == ["reboot-reminder"]
    assert p.send[0].priority == notify.Priority.HIGH
    assert p.wake_at == now + notify.EARLY_INTERVAL
    assert ids(notify.plan(snapshot(), m, now + 600, tz)) == []
    assert ids(notify.plan(snapshot(), m, now + notify.EARLY_INTERVAL, tz)) == ["reboot-reminder"]


def test_frequent_reminders_within_24h(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    m = notify.Memory()
    s = snapshot(RebootAt=now + 10 * 3600)
    notify.plan(s, m, now, tz)
    assert notify.plan(s, m, now + 1, tz).wake_at == now + 3600


def test_urgent_then_last_minute_then_postponed(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    m = notify.Memory()
    s = snapshot(Phase="urgent", RebootAt=now + 900)
    p = notify.plan(s, m, now, tz)
    assert ids(p) == ["reboot-urgent"]
    assert p.send[0].priority == notify.Priority.URGENT
    assert p.wake_at == now + 840
    assert ids(notify.plan(s, m, now + 845, tz)) == ["reboot-urgent"]
    p = notify.plan(snapshot(Phase="urgent", RebootAt=now + 900 + 1800), m, now + 850, tz)
    assert ids(p) == ["reboot-urgent"]
    assert "postponed" in p.send[0].body
    assert p.send[0].priority == notify.Priority.NORMAL


def test_observation_without_urgent(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    m = notify.Memory()
    p = notify.plan(snapshot(Phase="urgent", Enforced=False, RebootAt=now + 600), m, now, tz)
    assert ids(p) == ["reboot-reminder"]
    assert "recommended" in p.send[0].body


def test_suspended_single_notification_no_reminder(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    m = notify.Memory()
    s = snapshot(Phase="suspended", BootCheck="target-boot-failed", RebootAt=0)
    p = notify.plan(s, m, now, tz)
    assert ids(p) == ["reboot-suspended"]
    assert p.send[0].body == text.text_boot_failed()
    assert "reboot-reminder" in p.withdraw
    assert notify.plan(s, m, now + 86400, tz).send == []


def test_schedule_and_new_update(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    m = notify.Memory()
    notify.plan(snapshot(), m, now, tz)
    sched = now + 7200
    p = notify.plan(snapshot(Scheduled=sched, RebootAt=sched), m, now + 10, tz)
    assert ids(p) == ["reboot-scheduled"]
    p = notify.plan(
        snapshot(Scheduled=sched, RebootAt=sched, Release={"version": "2026.12.20", "items": []}), m, now + 20, tz
    )
    assert ids(p) == ["reboot-reminder"]
    assert "new update" in p.send[0].body


def test_nothing_pending_withdraws_all(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    m = notify.Memory()
    notify.plan(snapshot(), m, now, tz)
    p = notify.plan(Snapshot(), m, now + 5, tz)
    assert set(p.withdraw) >= {"reboot-reminder", "reboot-urgent"}
    assert p.send == []


def test_security_and_link(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    p = notify.plan(
        snapshot(
            Release={"version": "1", "items": [], "security": True, "detailsUrl": "https://intranet.example.org/x"}
        ),
        notify.Memory(),
        now,
        tz,
    )
    n = p.send[0]
    assert n.title == text.title_security()
    assert ("Learn more", "app.details") in n.buttons


def _items(*titles: str) -> list[dict[str, str]]:
    return [{"title": t, "description": "", "category": "", "url": ""} for t in titles]


def test_up_to_date_by_version() -> None:
    entries = [{"version": "2026.12.12", "items": _items("A", "B", "C")}]
    n, rec = notify.up_to_date(entries, "2026.12.01")
    assert n is not None
    assert n.body.startswith("3 new features")
    assert rec == "2026.12.12"
    assert notify.up_to_date(entries, "2026.12.12") == (None, None)  # technical generation
    assert notify.up_to_date(entries, None) == (None, "2026.12.12")  # first start
    assert notify.up_to_date([{"version": "v2", "items": []}], "v1") == (None, "v2")


def test_shutdown_hint_in_reminders_only(snapshot: Callable[..., Snapshot], now: int, tz: ZoneInfo) -> None:
    """Ordinary and grace reminders mention shutting down; never in the urgent phase nor when suspended."""
    p = notify.plan(snapshot(), notify.Memory(), now, tz)
    assert p.send[0].body.endswith(text.text_shutdown_hint_short())
    p = notify.plan(snapshot(GraceGranted=True, RebootAt=now + 4 * 3600), notify.Memory(), now, tz)
    assert p.send[0].id == "reboot-grace"
    assert text.text_shutdown_hint_short() in p.send[0].body
    p = notify.plan(snapshot(Phase="urgent", RebootAt=now + 600), notify.Memory(), now, tz)
    assert all(text.text_shutdown_hint_short() not in n.body for n in p.send)
    p = notify.plan(snapshot(Phase="suspended", RebootAt=0, BootCheck="target-boot-failed"), notify.Memory(), now, tz)
    assert all(text.text_shutdown_hint_short() not in n.body for n in p.send)
