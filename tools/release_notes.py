# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Print the notes of a version, its section of CHANGELOG.md without the heading.

Read by the Release workflow (notes of the release) and the Prepare release workflow (body of the
pull request), from the root of the repository:

    python3 tools/release_notes.py 0.6.0

Exit status 1, with a message, if the section is missing or empty.
"""

from __future__ import annotations

import sys
from pathlib import Path

from prepare_release import ReleaseError, notes


def main(argv: list[str] | None = None) -> int:
    """Print the notes of the version given in `argv` (default: the command line)."""
    args = sys.argv[1:] if argv is None else argv
    if len(args) != 1:
        print("usage: release_notes.py X.Y.Z", file=sys.stderr)
        return 2
    try:
        print(notes(Path("CHANGELOG.md").read_text(), args[0]), end="")
    except ReleaseError as err:
        print(f"release_notes: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
