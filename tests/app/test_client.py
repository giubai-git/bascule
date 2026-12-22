# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Daemon client: what is kept of a remote D-Bus error."""

from bascule.app.client import remote_message


def test_remote_message_keeps_the_whole_text() -> None:
    raw = "GDBus.Error:fr.giubai.Bascule1.Error.OutOfWindow: Active hours outside the allowed range: 18 hours at most."
    assert remote_message(raw) == "Active hours outside the allowed range: 18 hours at most."


def test_local_message_unchanged() -> None:
    assert remote_message("Timeout was reached") == "Timeout was reached"
    assert remote_message("Error: not remote") == "Error: not remote"
