from zoneinfo import ZoneInfo

from reprise.app import notify
from reprise.common import text
from reprise.common.contract import Snapshot

TZ = ZoneInfo("Europe/Paris")
NOW = 1_797_000_000


def snap(**kw: object) -> Snapshot:
    s = {
        "Pending": True,
        "Phase": "normal",
        "RebootAt": NOW + 3 * 86400,
        "Scheduled": 0,
        "Enforced": True,
        "Release": {"version": "2026.12.12", "notes": ["A"], "announce": True, "security": False, "detailsUrl": ""},
        "ScheduleWindow": (NOW + 900, NOW + 3 * 86400),
        "UiSettings": {"reminder-interval": 3600},
        "BootCheck": "ok",
        "GraceGranted": False,
    }
    s.update(kw)
    return Snapshot.from_properties(s)


def ids(plan: notify.Plan) -> list[str]:
    return [n.id for n in plan.send]


def test_new_pending_then_spaced_reminders() -> None:
    m = notify.Memory()
    p = notify.plan(snap(), m, NOW, TZ)
    assert ids(p) == ["reboot-reminder"]
    assert p.send[0].priority == "high"
    assert p.wake_at == NOW + notify.EARLY_INTERVAL
    assert ids(notify.plan(snap(), m, NOW + 600, TZ)) == []
    assert ids(notify.plan(snap(), m, NOW + notify.EARLY_INTERVAL, TZ)) == ["reboot-reminder"]


def test_frequent_reminders_within_24h() -> None:
    m = notify.Memory()
    s = snap(RebootAt=NOW + 10 * 3600)
    notify.plan(s, m, NOW, TZ)
    assert notify.plan(s, m, NOW + 1, TZ).wake_at == NOW + 3600


def test_urgent_then_last_minute_then_postponed() -> None:
    m = notify.Memory()
    s = snap(Phase="urgent", RebootAt=NOW + 900)
    p = notify.plan(s, m, NOW, TZ)
    assert ids(p) == ["reboot-urgent"]
    assert p.send[0].priority == "urgent"
    assert p.wake_at == NOW + 840
    assert ids(notify.plan(s, m, NOW + 845, TZ)) == ["reboot-urgent"]
    p = notify.plan(snap(Phase="urgent", RebootAt=NOW + 900 + 1800), m, NOW + 850, TZ)
    assert ids(p) == ["reboot-urgent"]
    assert "postponed" in p.send[0].body
    assert p.send[0].priority == "normal"


def test_observation_without_urgent() -> None:
    m = notify.Memory()
    p = notify.plan(snap(Phase="urgent", Enforced=False, RebootAt=NOW + 600), m, NOW, TZ)
    assert ids(p) == ["reboot-reminder"]
    assert "recommended" in p.send[0].body


def test_suspended_single_notification_no_reminder() -> None:
    m = notify.Memory()
    s = snap(Phase="suspended", BootCheck="target-boot-failed", RebootAt=0)
    p = notify.plan(s, m, NOW, TZ)
    assert ids(p) == ["reboot-suspended"]
    assert p.send[0].body == text.text_boot_failed()
    assert "reboot-reminder" in p.withdraw
    assert notify.plan(s, m, NOW + 86400, TZ).send == []


def test_schedule_and_new_update() -> None:
    m = notify.Memory()
    notify.plan(snap(), m, NOW, TZ)
    sched = NOW + 7200
    p = notify.plan(snap(Scheduled=sched, RebootAt=sched), m, NOW + 10, TZ)
    assert ids(p) == ["reboot-scheduled"]
    p = notify.plan(
        snap(Scheduled=sched, RebootAt=sched, Release={"version": "2026.12.20", "notes": []}), m, NOW + 20, TZ
    )
    assert ids(p) == ["reboot-reminder"]
    assert "new update" in p.send[0].body


def test_nothing_pending_withdraws_all() -> None:
    m = notify.Memory()
    notify.plan(snap(), m, NOW, TZ)
    p = notify.plan(Snapshot(), m, NOW + 5, TZ)
    assert set(p.withdraw) >= {"reboot-reminder", "reboot-urgent"}
    assert p.send == []


def test_security_and_link() -> None:
    p = notify.plan(
        snap(Release={"version": "1", "notes": [], "security": True, "detailsUrl": "https://intranet.example.org/x"}),
        notify.Memory(),
        NOW,
        TZ,
    )
    n = p.send[0]
    assert n.title == text.title_security()
    assert ("Learn more", "app.details") in n.buttons


def test_up_to_date_by_version() -> None:
    entries = [{"version": "2026.12.12", "notes": ["A", "B", "C"]}]
    n, rec = notify.up_to_date(entries, "2026.12.01")
    assert n is not None
    assert n.body.startswith("3 new features")
    assert rec == "2026.12.12"
    assert notify.up_to_date(entries, "2026.12.12") == (None, None)  # technical generation
    assert notify.up_to_date(entries, None) == (None, "2026.12.12")  # first start
    assert notify.up_to_date([{"version": "v2", "notes": []}], "v1") == (None, "v2")


def test_shutdown_hint_in_reminders_only() -> None:
    """Ordinary and grace reminders mention shutting down; never in the urgent phase nor when suspended."""
    p = notify.plan(snap(), notify.Memory(), NOW, TZ)
    assert p.send[0].body.endswith(text.text_shutdown_hint_short())
    p = notify.plan(snap(GraceGranted=True, RebootAt=NOW + 4 * 3600), notify.Memory(), NOW, TZ)
    assert p.send[0].id == "reboot-grace"
    assert text.text_shutdown_hint_short() in p.send[0].body
    p = notify.plan(snap(Phase="urgent", RebootAt=NOW + 600), notify.Memory(), NOW, TZ)
    assert all(text.text_shutdown_hint_short() not in n.body for n in p.send)
    p = notify.plan(snap(Phase="suspended", RebootAt=0, BootCheck="target-boot-failed"), notify.Memory(), NOW, TZ)
    assert all(text.text_shutdown_hint_short() not in n.body for n in p.send)
