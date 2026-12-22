# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Request of the signed commit of the Prepare release workflow (tools/commit_request.py)."""

from __future__ import annotations

import base64
import importlib.util
import json
import subprocess
import sys
from pathlib import Path
from types import ModuleType

import pytest

ROOT = Path(__file__).resolve().parent.parent


def _load() -> ModuleType:
    spec = importlib.util.spec_from_file_location("commit_request", ROOT / "tools" / "commit_request.py")
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


cr = _load()


def _git(repo: Path, *args: str) -> None:
    subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True)


def test_staged_additions_changes_and_deletions(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    _git(tmp_path, "init", "-q")
    (tmp_path / "kept.txt").write_text("before\n")
    (tmp_path / "gone.txt").write_text("old\n")
    _git(tmp_path, "add", ".")
    _git(tmp_path, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "base")
    (tmp_path / "kept.txt").write_text("after\n")
    (tmp_path / "new dir").mkdir()
    (tmp_path / "new dir" / "added.txt").write_text("new\n")
    (tmp_path / "gone.txt").unlink()
    _git(tmp_path, "add", "-A")
    monkeypatch.chdir(tmp_path)

    changes = cr.staged()
    assert sorted(changes) == [("A", "new dir/added.txt"), ("D", "gone.txt"), ("M", "kept.txt")]
    body = cr.request("o/r", "release/v1.0.0", "abc", "Release 1.0.0", changes)
    request = body["variables"]["input"]
    assert request["branch"] == {"repositoryNameWithOwner": "o/r", "branchName": "release/v1.0.0"}
    assert (request["message"], request["expectedHeadOid"]) == ({"headline": "Release 1.0.0"}, "abc")
    files = {a["path"]: base64.b64decode(a["contents"]) for a in request["fileChanges"]["additions"]}
    assert files == {"new dir/added.txt": b"new\n", "kept.txt": b"after\n"}
    assert request["fileChanges"]["deletions"] == [{"path": "gone.txt"}]


def test_nothing_staged_is_refused(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    _git(tmp_path, "init", "-q")
    monkeypatch.chdir(tmp_path)
    assert cr.main(["o/r", "b", "abc", "h"]) == 1
    assert "no staged change" in capsys.readouterr().err
    assert cr.main(["too", "few"]) == 2


def test_command_prints_the_request(tmp_path: Path) -> None:
    _git(tmp_path, "init", "-q")
    (tmp_path / "f").write_text("x")
    _git(tmp_path, "add", "f")
    run = subprocess.run(
        [sys.executable, ROOT / "tools" / "commit_request.py", "o/r", "b", "abc", "h"],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        check=True,
    )
    body = json.loads(run.stdout)
    assert "createCommitOnBranch" in body["query"]
    assert body["variables"]["input"]["fileChanges"]["additions"] == [{"path": "f", "contents": "eA=="}]
