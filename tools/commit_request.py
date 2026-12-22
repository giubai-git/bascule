# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Print the GraphQL request that commits the staged changes on a branch, signed by GitHub.

The ruleset of main requires signed commits, and a commit made with git in a workflow is not
signed: the Prepare release workflow therefore sends the staged files to the GraphQL mutation
createCommitOnBranch, whose commits GitHub signs. From the root of the repository:

    python3 tools/commit_request.py OWNER/REPO BRANCH EXPECTED_HEAD "Headline" | gh api graphql --input -

Exit status 1, with a message, if nothing is staged.
"""

from __future__ import annotations

import base64
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

MUTATION = "mutation($input: CreateCommitOnBranchInput!) { createCommitOnBranch(input: $input) { commit { oid } } }"


def staged() -> list[tuple[str, str]]:
    """Staged changes: (status letter, path), renames seen as a deletion and an addition."""
    command = ["git", "diff", "--cached", "--name-status", "--no-renames", "-z"]
    out = subprocess.run(command, capture_output=True, check=True).stdout.decode()
    fields = out.split("\0")
    return list(zip(fields[0::2], fields[1::2], strict=False))


def request(repo: str, branch: str, head: str, headline: str, changes: list[tuple[str, str]]) -> dict[str, Any]:
    """Body of the GraphQL request: each added or changed file with its content, each deleted path."""
    additions = [
        {"path": path, "contents": base64.b64encode(Path(path).read_bytes()).decode()}
        for status, path in changes
        if status != "D"
    ]
    deletions = [{"path": path} for status, path in changes if status == "D"]
    return {
        "query": MUTATION,
        "variables": {
            "input": {
                "branch": {"repositoryNameWithOwner": repo, "branchName": branch},
                "message": {"headline": headline},
                "expectedHeadOid": head,
                "fileChanges": {"additions": additions, "deletions": deletions},
            }
        },
    }


def main(argv: list[str] | None = None) -> int:
    """Print the request for the staged changes, with the arguments of `argv` (default: the command line)."""
    args = sys.argv[1:] if argv is None else argv
    if len(args) != 4:
        print("usage: commit_request.py OWNER/REPO BRANCH EXPECTED_HEAD HEADLINE", file=sys.stderr)
        return 2
    changes = staged()
    if not changes:
        print("commit_request: no staged change", file=sys.stderr)
        return 1
    repo, branch, head, headline = args
    json.dump(request(repo, branch, head, headline, changes), sys.stdout)
    return 0


if __name__ == "__main__":
    sys.exit(main())
