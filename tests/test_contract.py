"""The application only uses what the daemon publishes (data/fr.giubai.Reprise1.xml)."""

import xml.etree.ElementTree as ET
from pathlib import Path

from reprise.common import contract

XML = Path(__file__).resolve().parent.parent / "data" / "fr.giubai.Reprise1.xml"


def _iface() -> ET.Element:
    root = ET.parse(XML).getroot()
    assert root.get("name") == contract.PATH
    (iface,) = [i for i in root.findall("interface") if i.get("name") == contract.IFACE]
    return iface


def test_properties() -> None:
    published = {p.get("name"): p.get("type") for p in _iface().findall("property")}
    for name, sig in contract.PROPERTIES.items():
        assert published.get(name) == sig, f"property {name}: application {sig}, daemon {published.get(name)}"


def test_methods() -> None:
    published = {}
    for m in _iface().findall("method"):
        args = m.findall("arg")
        published[m.get("name")] = (
            "".join(a.get("type", "") for a in args if a.get("direction", "in") == "in"),
            "".join(a.get("type", "") for a in args if a.get("direction") == "out"),
        )
    for name, sig in contract.METHODS.items():
        assert published.get(name) == sig, f"method {name}: application {sig}, daemon {published.get(name)}"


def test_snapshot_from_properties() -> None:
    # Daemon absent or nothing published: the daemon's values when nothing is pending
    assert contract.Snapshot.from_properties({}) == contract.Snapshot()
    assert contract.Snapshot().phase == contract.PHASE_NONE
    assert contract.Snapshot().enforced
    s = contract.Snapshot.from_properties(
        {
            "Pending": True,
            "Phase": "urgent",
            "GraceGranted": False,
            "RebootAt": 100,
            "Scheduled": 0,
            "ActiveHours": (8, 18),
            "ScheduleWindow": (10, 90),
            "Release": {"version": "2026.12.12", "notes": ["A"], "security": True, "detailsUrl": "https://x/"},
            "Enforced": False,
            "BootCheck": "ok",
            "UiSettings": {"reminder-interval": 1800, "product-name": "MonOS"},
        }
    )
    assert (s.pending, s.phase, s.reboot_at, s.active_hours, s.can_schedule) == (True, "urgent", 100, (8, 18), True)
    assert (s.release.version, s.release.security, s.release.details_url) == ("2026.12.12", True, "https://x/")
    assert [n["title"] for n in s.release.notes] == ["A"]
    assert (s.enforced, s.reminder_interval, s.product_name) == (False, 1800, "MonOS")
    # A reminder interval of 0 (daemon of an earlier version) keeps the default
    assert contract.Snapshot.from_properties({"UiSettings": {"reminder-interval": 0}}).reminder_interval == 3600
