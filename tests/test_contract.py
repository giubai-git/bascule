# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""The application only uses what the daemon publishes (data/fr.giubai.Bascule1.xml)."""

import xml.etree.ElementTree as ET
from pathlib import Path

import pytest

from bascule.common import contract

XML = Path(__file__).resolve().parent.parent / "data" / "fr.giubai.Bascule1.xml"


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
    assert contract.Snapshot().phase == contract.Phase.NONE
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
            "Release": {
                "version": "2026.12.12",
                "notes": ["A"],
                "items": [{"title": "A", "description": "", "category": "", "url": ""}],
                "security": True,
                "detailsUrl": "https://x/",
            },
            "Enforced": False,
            "BootCheck": "ok",
            "UiSettings": {"reminder-interval": 1800, "product-name": "MonOS", "always-show-icon": True},
        }
    )
    assert (s.pending, s.phase, s.reboot_at, s.active_hours, s.can_schedule) == (
        True,
        contract.Phase.URGENT,
        100,
        (8, 18),
        True,
    )
    assert (s.release.version, s.release.security, s.release.details_url) == ("2026.12.12", True, "https://x/")
    assert [n["title"] for n in s.release.notes] == ["A"]
    assert (s.enforced, s.reminder_interval, s.product_name, s.always_show_icon) == (False, 1800, "MonOS", True)
    # A reminder interval of 0 (daemon of an earlier version) keeps the default
    assert contract.Snapshot.from_properties({"UiSettings": {"reminder-interval": 0}}).reminder_interval == 3600


def test_unknown_values_from_a_newer_daemon(caplog: pytest.LogCaptureFixture) -> None:
    # A phase added later still means a pending restart; an unknown check state is "unknown"
    s = contract.Snapshot.from_properties({"Pending": True, "Phase": "paused", "BootCheck": "pending"})
    assert (s.phase, s.boot_check) == (contract.Phase.NORMAL, contract.BootCheck.UNKNOWN)
    assert "unknown Phase value 'paused'" in caplog.text


def test_values_match_the_daemon() -> None:
    # Texts published by the daemon (Phase::as_str, CheckState::as_str in daemon/src)
    root = Path(__file__).resolve().parent.parent / "daemon" / "src"
    daemon = (root / "policy.rs").read_text() + (root / "checks.rs").read_text()
    for kind in (contract.Phase, contract.BootCheck):
        for member in kind:
            assert f'=> "{member.value}"' in daemon, f"{kind.__name__}.{member.name}"


def test_active_hours_left_to_the_user() -> None:
    locked = contract.Snapshot.from_properties({"ActiveHours": (7, 19), "UiSettings": {"active-hours-user": False}})
    assert locked.active_hours == (7, 19)
    assert locked.user_hours is None
    ui = {
        "active-hours-user": True,
        "active-hours-default": (8, 18),
        "active-hours-max-length": 12,
        "active-hours-latest-end": 20,
    }
    s = contract.Snapshot.from_properties({"ActiveHours": (9, 17), "UiSettings": ui})
    limits = s.user_hours
    assert limits == contract.UserHours(default=(8, 18), max_length=12, latest_end=20)
    assert limits.allowed(8, 20)
    assert limits.allowed(0, 1)
    for start, end in [(8, 8), (18, 8), (7, 20), (9, 21)]:
        assert not limits.allowed(start, end), (start, end)
