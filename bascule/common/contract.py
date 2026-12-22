# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Part of the fr.giubai.Bascule1 interface used by the application.

Checked against data/daemon/fr.giubai.Bascule1.xml (tests/app/test_contract.py), itself checked against
the daemon (the daemon's "introspection" test): a rename on either side fails the tests.
"""

from __future__ import annotations

import logging
from collections.abc import Mapping
from dataclasses import dataclass, field
from enum import StrEnum
from typing import Any, Final, TypeVar

from . import notes
from .notes import Note

log = logging.getLogger(__name__)

NAME: Final = "fr.giubai.Bascule1"
PATH: Final = "/fr/giubai/Bascule1"
IFACE: Final = "fr.giubai.Bascule1"
ERROR_PREFIX: Final = IFACE + ".Error."

# Property -> D-Bus type
PROPERTIES: Final = {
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
METHODS: Final = {
    "Schedule": ("t", ""),
    "CancelSchedule": ("", ""),
    "GetHistory": ("", "aa{sv}"),
    "SetActiveHours": ("yy", ""),
}

# Restart less than this away: frequent reminders, "soon" icon (seconds)
CLOSE: Final = 24 * 3600


class Phase(StrEnum):
    """Value of the `Phase` property."""

    NONE = "none"
    NORMAL = "normal"
    URGENT = "urgent"
    SUSPENDED = "suspended"


class BootCheck(StrEnum):
    """Value of the `BootCheck` property."""

    UNKNOWN = "unknown"
    OK = "ok"
    FAILED = "failed"
    TARGET_BOOT_FAILED = "target-boot-failed"


E = TypeVar("E", bound=StrEnum)


def _member(kind: type[E], value: object, default: E) -> E:
    """Member of `kind` named by `value`; `default` for a value unknown to this version."""
    try:
        return kind(str(value))
    except ValueError:
        log.warning("unknown %s value %r from the daemon, read as %r", kind.__name__, value, default.value)
        return default


@dataclass(frozen=True)
class Release:
    """Release property: what is announced for the pending update."""

    version: str = ""
    announce: bool = False
    notes: tuple[Note, ...] = ()
    details_url: str = ""
    security: bool = False


@dataclass(frozen=True)
class UserHours:
    """Active hours left to the user (`UiSettings`): default value and limits of a choice."""

    default: tuple[int, int] = (8, 18)
    max_length: int = 18
    latest_end: int = 22

    def allowed(self, start: int, end: int) -> bool:
        """Same rule as the daemon: start before end, `max_length` hours at most, ending by `latest_end`."""
        return 0 <= start < end and end - start <= self.max_length and end <= self.latest_end


@dataclass(frozen=True)
class Snapshot:
    """Daemon properties read by the application.

    Missing values are the daemon's when nothing is pending (`View::default`). Built once, from the
    D-Bus properties: every other module reads typed fields instead of looking keys up.
    """

    pending: bool = False
    phase: Phase = Phase.NONE
    grace_granted: bool = False
    reboot_at: int = 0
    scheduled: int = 0
    active_hours: tuple[int, int] = (0, 0)
    schedule_window: tuple[int, int] = (0, 0)
    release: Release = field(default_factory=Release)
    enforced: bool = True
    boot_check: BootCheck = BootCheck.UNKNOWN
    reminder_interval: int = 3600
    product_name: str = ""
    always_show_icon: bool = False
    # None: active hours set by the administrator
    user_hours: UserHours | None = None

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
        user_hours = None
        if ui.get("active-hours-user"):
            u = UserHours()
            default = tuple(int(h) for h in ui.get("active-hours-default", u.default))
            user_hours = UserHours(
                default=(default[0], default[1]) if len(default) == 2 else u.default,
                max_length=int(ui.get("active-hours-max-length", u.max_length)),
                latest_end=int(ui.get("active-hours-latest-end", u.latest_end)),
            )
        return cls(
            pending=bool(props.get("Pending", d.pending)),
            # A phase added by a newer daemon still means a pending restart
            phase=_member(Phase, props.get("Phase", d.phase), Phase.NORMAL),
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
            boot_check=_member(BootCheck, props.get("BootCheck", d.boot_check), BootCheck.UNKNOWN),
            reminder_interval=int(ui.get("reminder-interval") or d.reminder_interval),
            product_name=str(ui.get("product-name", d.product_name)),
            always_show_icon=bool(ui.get("always-show-icon", d.always_show_icon)),
            user_hours=user_hours,
        )
