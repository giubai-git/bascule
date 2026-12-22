# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Every named error of the daemon has its message in the language of the user.

The daemon answers in English (iface.rs, BasculeError). The application translates the errors of
Schedule and CancelSchedule (text.daemon_error, gettext); basculectl translates the errors of
the support actions into French (french_error). A new error must be put in one of the two lists
below, and then translated where it can arrive.
"""

import re
from pathlib import Path

from bascule.common import text

DAEMON = Path(__file__).resolve().parent.parent / "daemon" / "src"
# Errors of Schedule and CancelSchedule (application)
APPLICATION = {"TooManyRequests", "Disabled", "NotAuthorized", "OtherSessions", "NothingPending", "OutOfWindow"}
# Errors of Extend and RebootSoon (basculectl)
SUPPORT = {"TooManyRequests", "NotAuthorized", "InvalidReason", "NothingPending", "OutOfWindow", "AlreadyExtended"}


def _daemon_errors() -> set[str]:
    source = (DAEMON / "iface.rs").read_text()
    body = source[source.index("pub enum BasculeError {") : source.index("}", source.index("pub enum BasculeError {"))]
    return set(re.findall(r"^\s+(\w+)\(String\),", body, re.M))


def test_every_error_classified() -> None:
    assert _daemon_errors() == APPLICATION | SUPPORT


def test_application_messages() -> None:
    for name in APPLICATION:
        assert text.daemon_error(name, "<raw>") != "<raw>", name


def test_basculectl_french_messages() -> None:
    source = (DAEMON / "bin" / "basculectl.rs").read_text()
    body = source[source.index("fn french_error(") : source.index("_ => return None")]
    assert set(re.findall(r'"(\w+)" =>', body)) >= SUPPORT
