"""Part of the fr.giubai.Reprise1 interface used by the application.

Checked against data/fr.giubai.Reprise1.xml (tests/test_contract.py), itself checked against
the daemon (the daemon's "introspection" test): a rename on either side fails the tests.
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass, field
from typing import Any

from . import notes
from .notes import Note

NAME = "fr.giubai.Reprise1"
PATH = "/fr/giubai/Reprise1"
IFACE = "fr.giubai.Reprise1"
ERROR_PREFIX = IFACE + ".Error."

# Property -> D-Bus type
PROPERTIES = {
    "Pending": "b",
    "Phase": "s",
    "GraceGranted": "b",
    "PendingSince": "t",
    "RebootAt": "t",
    "Deadline": "t",
    "Scheduled": "t",
    "ActiveHours": "(yy)",
    "ScheduleWindow": "(tt)",
    "Release": "a{sv}",
    "Enforced": "b",
    "BootCheck": "s",
    "UiSettings": "a{sv}",
}

# Method -> (input types, output types)
METHODS = {"Schedule": ("t", ""), "CancelSchedule": ("", ""), "GetHistory": ("", "aa{sv}")}

# Restart less than this away: frequent reminders, "soon" icon (seconds)
CLOSE = 24 * 3600

# Values of the Phase and BootCheck properties used by the application
PHASE_NONE = "none"
PHASE_NORMAL = "normal"
PHASE_URGENT = "urgent"
PHASE_SUSPENDED = "suspended"
TARGET_BOOT_FAILED = "target-boot-failed"


@dataclass(frozen=True)
class Release:
    """Release property: what is announced for the pending update."""

    version: str = ""
    announce: bool = False
    notes: tuple[Note, ...] = ()
    details_url: str = ""
    security: bool = False


@dataclass(frozen=True)
class Snapshot:
    """Daemon properties read by the application.

    Missing values are the daemon's when nothing is pending (`View::default`). Built once, from the
    D-Bus properties: every other module reads typed fields instead of looking keys up.
    """

    pending: bool = False
    phase: str = PHASE_NONE
    grace_granted: bool = False
    reboot_at: int = 0
    scheduled: int = 0
    active_hours: tuple[int, int] = (0, 0)
    schedule_window: tuple[int, int] = (0, 0)
    release: Release = field(default_factory=Release)
    enforced: bool = True
    boot_check: str = "unknown"
    reminder_interval: int = 3600
    product_name: str = ""

    @property
    def can_schedule(self) -> bool:
        """Whether the user may schedule (the window is not empty)."""
        return self.schedule_window != (0, 0)

    @classmethod
    def from_properties(cls, props: Mapping[str, Any]) -> Snapshot:
        """From D-Bus properties (name -> unpacked value); a missing property keeps its default."""
        d = cls()
        rel = dict(props.get("Release") or {})
        ui = dict(props.get("UiSettings") or {})
        start, end = props.get("ActiveHours", d.active_hours)
        low, high = props.get("ScheduleWindow", d.schedule_window)
        return cls(
            pending=bool(props.get("Pending", d.pending)),
            phase=str(props.get("Phase", d.phase)),
            grace_granted=bool(props.get("GraceGranted", d.grace_granted)),
            reboot_at=int(props.get("RebootAt", d.reboot_at)),
            scheduled=int(props.get("Scheduled", d.scheduled)),
            active_hours=(int(start), int(end)),
            schedule_window=(int(low), int(high)),
            release=Release(
                version=str(rel.get("version", "")),
                announce=bool(rel.get("announce", False)),
                notes=tuple(notes.items(rel)),
                details_url=str(rel.get("detailsUrl", "")),
                security=bool(rel.get("security", False)),
            ),
            enforced=bool(props.get("Enforced", d.enforced)),
            boot_check=str(props.get("BootCheck", d.boot_check)),
            reminder_interval=int(ui.get("reminder-interval") or d.reminder_interval),
            product_name=str(ui.get("product-name", d.product_name)),
        )
