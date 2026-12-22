# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

"""Integration test of the daemon (Rust binary) on a private session bus (fake logind and polkit).

Independent of the daemon language: only the D-Bus contract and the state files are checked.
Needs python-dbusmock, dbus-daemon, the `basculed` binary (BASCULE_DAEMON, otherwise
daemon/target/debug/basculed) and the right to create directories under /nix/store (disposable
test machine); otherwise the test is skipped, except with BASCULE_DBUS_TEST_REQUIRED=1 (NixOS
test), where it fails.
"""

import json
import os
import shutil
import subprocess
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any, TypeVar

import pytest

pytest.importorskip("dbusmock")
import struct

import dbus
import dbusmock

T = TypeVar("T")


def make_pe(path: Path, sections: dict[str, bytes]) -> None:
    """Minimal PE image with the given sections (fake lanzaboote stub)."""
    pe_off, table_off = 64, 64 + 24
    data_off = table_off + 40 * len(sections)
    out = bytearray(data_off)
    out[:2] = b"MZ"
    struct.pack_into("<I", out, 0x3C, pe_off)
    out[pe_off : pe_off + 4] = b"PE\0\0"
    struct.pack_into("<H", out, pe_off + 6, len(sections))
    body = b""
    for k, (name, content) in enumerate(sections.items()):
        e = table_off + 40 * k
        out[e : e + len(name)] = name.encode()
        struct.pack_into("<IIII", out, e + 8, len(content), 0, len(content), data_off + len(body))
        body += content
    path.write_bytes(bytes(out) + body)


HERE = Path(__file__).resolve().parent
DAEMON = Path(os.environ.get("BASCULE_DAEMON") or HERE.parent / "daemon" / "target" / "debug" / "basculed")
CTL = Path(os.environ.get("BASCULE_CTL") or DAEMON.parent / "basculectl")
MANAGER = "org.freedesktop.login1.Manager"
G1 = "/nix/store/" + "1" * 32 + "-nixos-system-test-g1"
G2 = "/nix/store/" + "2" * 32 + "-nixos-system-test-g2"


def _make_system(path: str, versions: list[tuple[str, list[object]]]) -> None:
    """Generation with a version log, newest first: (version, notes)."""
    release = Path(path, "etc/bascule/release.json")
    release.parent.mkdir(parents=True, exist_ok=True)
    log = [{"version": v, "notes": notes} for v, notes in versions]
    release.write_text(json.dumps({"format": 1, "versions": log}))


def test_basculectl_closed_output() -> None:
    """basculectl ends quietly when its standard output is closed (`| grep -q`, `| head`)."""
    if not CTL.exists():
        pytest.skip(f"basculectl missing: {CTL}")
    read, write = os.pipe()
    os.close(read)
    try:
        r = subprocess.run(
            [CTL, "config", "--json"],
            env=dict(os.environ, LANGUAGE="en"),
            stdout=write,
            stderr=subprocess.PIPE,
            text=True,
            timeout=30,
        )
    finally:
        os.close(write)
    assert (r.returncode, r.stderr) == (0, ""), r


class Proxy:
    """Properties and methods of fr.giubai.Bascule1 (dbus-python, no cache)."""

    def __init__(self) -> None:
        obj = dbus.SessionBus().get_object("fr.giubai.Bascule1", "/fr/giubai/Bascule1")
        self._props = dbus.Interface(obj, "org.freedesktop.DBus.Properties")
        self._iface = dbus.Interface(obj, "fr.giubai.Bascule1")

    def __getattr__(self, name: str) -> Any:  # noqa: ANN401 (D-Bus value or method of dbus-python)
        if name[0].isupper() and name not in (
            "Schedule",
            "CancelSchedule",
            "GetHistory",
            "Extend",
            "RebootSoon",
            "SetActiveHours",
        ):
            return self._props.Get("fr.giubai.Bascule1", name)
        return getattr(self._iface, name)


def check_error(excinfo: pytest.ExceptionInfo[dbus.exceptions.DBusException], error: str) -> None:
    assert excinfo.value.get_dbus_name() == f"fr.giubai.Bascule1.Error.{error}", excinfo.value.get_dbus_name()


@pytest.fixture(scope="module")
def env(tmp_path_factory: pytest.TempPathFactory) -> Iterator[dict[str, Path]]:
    stop = pytest.fail if os.environ.get("BASCULE_DBUS_TEST_REQUIRED") == "1" else pytest.skip
    if not DAEMON.exists():
        stop(f"daemon missing: {DAEMON}")
    if not CTL.exists():
        stop(f"basculectl missing: {CTL}")
    if not os.access("/nix/store", os.W_OK):
        stop("/nix/store not writable")
    tmp = tmp_path_factory.mktemp("bascule")
    old: tuple[str, list[object]] = ("2026.12.01", ["Ancienne"])
    _make_system(G1, [old])
    new: list[object] = [
        "Teams: direct links",
        {
            "title": "New wallpaper",
            "description": "Chosen by the staff.",
            "category": "new",
            "url": "https://intranet.example.org/wallpaper",
        },
        {"title": "Trap", "url": "https://elsewhere.example/x"},
    ]
    # The version already booted (G1) is in the log of G2: only 2026.12.12 is announced
    _make_system(G2, [("2026.12.12", new), old])
    esp = tmp / "esp"
    (esp / "EFI/Linux").mkdir(parents=True)
    (esp / "EFI/nixos").mkdir(parents=True)
    (esp / "EFI/nixos/k.efi").write_bytes(b"k")
    (esp / "EFI/nixos/i.efi").write_bytes(b"i")
    make_pe(esp / "EFI/Linux/g2.efi", {".linux": b"\\EFI\\nixos\\k.efi", ".initrd": b"\\EFI\\nixos\\i.efi"})
    bootctl = tmp / "bootctl"
    out = json.dumps([{"id": "g2", "isDefault": True, "path": f"{esp}/EFI/Linux/g2.efi", "options": f"init={G2}/init"}])
    bootctl.write_text(f"#!/bin/sh\n{shutil.which('cat')} <<'EOF'\n{out}\nEOF\n")
    bootctl.chmod(0o755)
    booted = tmp / "booted-system"
    booted.symlink_to(G1)
    config = tmp / "updates.json"
    config.write_text(
        json.dumps(
            {
                "version": 1,
                "daemon": {
                    "max-deferral": 3600,
                    "warning-delay": 60,
                    "active-hours-start": 0,
                    "active-hours-end": 0,
                    "allowed-url-prefixes": ["https://intranet.example.org/"],
                },
                "ui": {"reminder-interval": 1800},
                "system": {"esp-path": str(esp), "boot-loader": "lanzaboote", "tpm-check": "none"},
            }
        )
    )
    state = tmp / "state"
    state.mkdir()
    yield {"tmp": tmp, "bootctl": bootctl, "booted": booted, "config": config, "state": state, "esp": esp}
    for p in (G1, G2):
        shutil.rmtree(p, ignore_errors=True)


class TestDaemon(dbusmock.DBusTestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.start_session_bus()
        cls.dbus_con = cls.get_dbus(system_bus=False)

    @pytest.fixture(autouse=True)
    def _env(self, env: dict[str, Path]) -> None:
        self.env = env

    def setUp(self) -> None:
        self.logind, self.logind_obj = self.spawn_server_template(
            "logind", {}, stdout=subprocess.DEVNULL, system_bus=False
        )
        self.logind_mock = dbus.Interface(self.logind_obj, dbusmock.MOCK_IFACE)
        self.logind_mock.AddProperty(MANAGER, "ScheduledShutdown", dbus.Struct(("", dbus.UInt64(0)), signature="st"))
        self.logind_mock.AddMethod(
            MANAGER,
            "ScheduleShutdown",
            "st",
            "",
            "self.Set('%s', 'ScheduledShutdown', dbus.Struct((args[0], args[1]), signature='st'))" % MANAGER,
        )
        self.logind_mock.AddMethod(
            MANAGER,
            "CancelScheduledShutdown",
            "",
            "b",
            "self.Set('%s', 'ScheduledShutdown', dbus.Struct(('', dbus.UInt64(0)), signature='st')); ret = True"
            % MANAGER,
        )
        self.polkit, self.polkit_obj = self.spawn_server_template(
            "polkitd", {}, stdout=subprocess.DEVNULL, system_bus=False
        )
        dbus.Interface(self.polkit_obj, dbusmock.MOCK_IFACE).SetAllowed(["fr.giubai.bascule.schedule"])
        self.daemon: subprocess.Popen[str] | None = None

    def tearDown(self) -> None:
        self.stop_daemon()
        for p in (self.logind, self.polkit):
            p.terminate()
            p.wait()

    def start_daemon(self) -> None:
        env = dict(
            os.environ,
            BASCULE_BUS="session",
            BASCULE_CONFIG=str(self.env["config"]),
            BASCULE_STATE_DIR=str(self.env["state"]),
            BASCULE_BOOTCTL=str(self.env["bootctl"]),
            BASCULE_BOOTED_SYSTEM=str(self.env["booted"]),
            BASCULE_JOURNAL="stdout",
        )
        # Under systemd (run from the NixOS test), the daemon would ignore the test variables
        env.pop("INVOCATION_ID", None)
        self.daemon = subprocess.Popen([DAEMON], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

    def proxy(self) -> Proxy:
        return Proxy()

    def ctl(self, *args: str) -> tuple[int, str]:
        """basculectl on the private bus, English output: (exit code, standard output)."""
        env = dict(os.environ, BASCULE_BUS="session", LANGUAGE="en")
        env.pop("INVOCATION_ID", None)
        r = subprocess.run([CTL, *args], env=env, capture_output=True, text=True, timeout=30)
        return r.returncode, r.stdout

    def wait_for(self, predicate: Callable[[], T], timeout: float = 15) -> T:
        end = time.time() + timeout
        last: object = None
        while time.time() < end:
            try:
                last = predicate()
                if last:
                    return last
            except Exception as e:
                last = e
            time.sleep(0.3)
        raise AssertionError(f"timed out: {last!r}\n{self.stop_daemon()}")

    def stop_daemon(self) -> str:
        """Stop the daemon if it runs; its output (journal on standard output)."""
        daemon, self.daemon = self.daemon, None
        if daemon is None:
            return ""
        if daemon.poll() is None:
            daemon.terminate()
            daemon.wait(5)
        return daemon.stdout.read() if daemon.stdout else ""

    def scheduled(self) -> tuple[str, int]:
        props = dbus.Interface(self.logind_obj, "org.freedesktop.DBus.Properties")
        kind, usec = props.Get(MANAGER, "ScheduledShutdown")
        return str(kind), int(usec)

    def test_full_cycle(self) -> None:
        """One scenario, step by step: each step starts from the state the previous one left."""
        self.start_daemon()
        p, release = self._detection_published()
        self._basculectl_reads_the_same_state(p, release)
        when = self._user_schedule(p)
        self._sleep_and_confirmed_shutdown(when)
        self._next_boot_into_the_old_generation()

    def _detection_published(self) -> tuple[Proxy, dict[str, Any]]:
        """Pending update published with its notes; restart scheduled with logind."""
        p = self.wait_for(lambda: (pr := self.proxy()) and pr.Pending and pr)
        now = time.time()
        assert p.Phase == "normal"
        assert abs(p.RebootAt - (now + 3600)) < 30
        release = dict(p.Release)
        assert release["version"] == "2026.12.12"
        assert release["announce"]
        assert "notes" not in release  # titles alone: no longer published
        items = [dict(i) for i in release["items"]]
        assert [i["title"] for i in items] == ["Teams: direct links", "New wallpaper", "Trap"]
        assert items[0] == {"title": "Teams: direct links", "description": "", "category": "", "url": ""}
        assert items[1] == {
            "title": "New wallpaper",
            "description": "Chosen by the staff.",
            "category": "new",
            "url": "https://intranet.example.org/wallpaper",
        }
        assert items[2]["url"] == ""  # outside the allowed prefixes: link dropped, note kept
        assert p.BootCheck == "ok"
        assert p.Enforced
        assert (p.UiSettings["reminder-interval"], p.UiSettings["always-show-icon"]) == (1800, False)
        self.wait_for(lambda: self.scheduled()[0])
        kind, usec = self.scheduled()
        assert kind == "reboot"
        assert abs(usec / 1e6 - p.RebootAt) <= 1
        return p, release

    def _basculectl_reads_the_same_state(self, p: Proxy, release: dict[str, Any]) -> None:
        """basculectl reads the same state (asynchronous D-Bus client)."""
        code, out = self.ctl("status", "--json")
        status = json.loads(out)
        assert code == 0
        assert status["Pending"] is True
        assert status["RebootAt"] == p.RebootAt
        # Every property of the interface, read in one call (GetAll)
        assert {"ScheduleWindow", "UiSettings", "ExtendedUntil", "GraceGranted"} <= status.keys()
        assert status["Release"]["version"] == "2026.12.12"
        assert status["Release"]["items"] == [dict(i) for i in release["items"]]
        code, out = self.ctl("history", "--json")
        entries = json.loads(out)
        assert code == 0
        assert entries[-1]["items"] == [{"title": "Ancienne", "description": "", "category": "", "url": ""}]
        assert status["Release"]["items"][1]["description"] == "Chosen by the staff."
        code, out = self.ctl("history")
        assert code == 0, out
        assert "• Ancienne" in out, out

    def _user_schedule(self, p: Proxy) -> int:
        """Scheduling by the user (active local session faked by polkit); refusals."""
        when = int(time.time() + 75)
        p.Schedule(dbus.UInt64(when))
        self.wait_for(lambda: abs(self.proxy().Scheduled - when) <= 1)
        self.wait_for(lambda: abs(self.scheduled()[1] / 1e6 - when) <= 1)

        # Outside the window: refused; support not authorized
        with pytest.raises(dbus.exceptions.DBusException) as e:
            p.Schedule(dbus.UInt64(int(time.time() + 10)))
        check_error(e, "OutOfWindow")
        with pytest.raises(dbus.exceptions.DBusException) as e:
            p.RebootSoon("INC-123456")
        check_error(e, "NotAuthorized")
        assert self.ctl("reboot-soon", "--reason", "INC-123456")[0] == 2  # authorization refused

        hist = json.loads((self.env["state"] / "history.json").read_text())
        assert hist["in_progress"]["target"] == G2
        assert hist["in_progress"]["reason"] == "schedule"
        assert hist["in_progress"]["confirmed"] is False
        return when

    def _sleep_and_confirmed_shutdown(self, when: int) -> None:
        """Sleep: the guard cancels the daemon's schedule (scheduled again on resume); shutdown confirmed."""
        self.logind_mock.EmitSignal(MANAGER, "PrepareForSleep", "b", [True])
        self.wait_for(lambda: self.scheduled()[0] == "")
        self.logind_mock.EmitSignal(MANAGER, "PrepareForSleep", "b", [False])
        self.wait_for(lambda: self.scheduled()[0] == "reboot" and abs(self.scheduled()[1] / 1e6 - when) <= 1)

        # Shutdown decided by the daemon: PrepareForShutdown at the scheduled time (within 1 min);
        # the guard records the confirmation (read at the next start)
        confirmed = self.env["state"] / "shutdown-confirmed"
        in_progress_time = json.loads((self.env["state"] / "history.json").read_text())["in_progress"]["time"]
        time.sleep(max(0, when - 55 - time.time()))
        self.logind_mock.EmitSignal(MANAGER, "PrepareForShutdown", "b", [True])
        self.wait_for(lambda: confirmed.exists() and json.loads(confirmed.read_text())["time"] == in_progress_time)
        # Shutdown cancelled: confirmation withdrawn; then the shutdown happens after all
        self.logind_mock.EmitSignal(MANAGER, "PrepareForShutdown", "b", [False])
        self.wait_for(lambda: not confirmed.exists())
        self.logind_mock.EmitSignal(MANAGER, "PrepareForShutdown", "b", [True])
        self.wait_for(confirmed.exists)

    def _next_boot_into_the_old_generation(self) -> None:
        """Restart: the user goes back to G1 in the menu -> target-boot-failed suspension."""
        self.stop_daemon()
        state = json.loads((self.env["state"] / "state.json").read_text())
        state["boot"]["boot_id"] = "autre-demarrage"
        (self.env["state"] / "state.json").write_text(json.dumps(state))
        dbus.Interface(self.logind_obj, "org.freedesktop.DBus.Properties").Set(
            MANAGER, "ScheduledShutdown", dbus.Struct(("", dbus.UInt64(0)), signature="st")
        )
        self.start_daemon()
        p = self.wait_for(lambda: (pr := self.proxy()) and pr.Phase == "suspended" and pr)
        assert p.BootCheck == "target-boot-failed"
        assert p.RebootAt == 0
        assert self.scheduled() == ("", 0)
        entries = [dict(e) for e in p.GetHistory()]
        assert entries == [] or all(e["id"] != G2 for e in entries)

    def test_observation_and_support(self) -> None:
        tmp = self.env["tmp"]
        config = tmp / "updates-observation.json"
        config.write_text(
            json.dumps(
                {
                    "version": 1,
                    "daemon": {
                        "max-deferral": 3600,
                        "warning-delay": 60,
                        "enforce": False,
                        "active-hours-start": 0,
                        "active-hours-end": 0,
                    },
                    "system": {"esp-path": str(self.env["esp"]), "boot-loader": "lanzaboote", "tpm-check": "none"},
                }
            )
        )
        state = tmp / "state-observation"
        state.mkdir(exist_ok=True)
        self.env = dict(self.env, config=config, state=state)
        dbus.Interface(self.polkit_obj, dbusmock.MOCK_IFACE).SetAllowed(
            ["fr.giubai.bascule.schedule", "fr.giubai.bascule.manage"]
        )
        self.start_daemon()
        p = self.wait_for(lambda: (pr := self.proxy()) and pr.Pending and pr)
        assert not p.Enforced
        assert p.RebootAt
        time.sleep(1)
        assert self.scheduled() == ("", 0)  # observation mode: nothing scheduled in logind

        with pytest.raises(dbus.exceptions.DBusException) as e:
            p.RebootSoon("John Doe asked")
        check_error(e, "InvalidReason")
        p.RebootSoon("INC-123456")
        self.wait_for(lambda: self.scheduled()[0])
        kind, usec = self.scheduled()
        assert kind == "reboot"
        assert abs(usec / 1e6 - (time.time() + 60)) < 10
        assert self.proxy().Enforced == True  # noqa: E712
        with pytest.raises(dbus.exceptions.DBusException) as e:
            p.RebootSoon("INC-123457")  # once per hour
        check_error(e, "TooManyRequests")

        # Refusals of the support logged (support-refused), without the refused free-text reason
        journal = self.stop_daemon()
        refused = [line for line in journal.splitlines() if line.startswith("[support-refused]")]
        assert any("action=reboot-soon" in r and "reason=InvalidReason" in r for r in refused), journal
        assert any("reason=TooManyRequests" in r for r in refused), journal
        assert "John Doe" not in journal

    def test_active_hours_chosen_by_the_user(self) -> None:
        """Active hours left to the user: default 8-18, choice within the limits, kept on restart."""
        tmp = self.env["tmp"]
        config = tmp / "updates-hours.json"
        daemon = {"active-hours-start": 8, "active-hours-end": 18, "active-hours-user": True}
        system = {"esp-path": str(self.env["esp"]), "boot-loader": "lanzaboote", "tpm-check": "none"}
        config.write_text(json.dumps({"version": 1, "daemon": daemon, "system": system}))
        state = tmp / "state-hours"
        state.mkdir(exist_ok=True)
        self.env = dict(self.env, config=config, state=state)
        self.start_daemon()
        self.wait_for(lambda: tuple(self.proxy().ActiveHours) == (8, 18))
        p = self.proxy()
        ui = dict(p.UiSettings)
        assert ui["active-hours-user"] == True  # noqa: E712
        assert tuple(ui["active-hours-default"]) == (8, 18)
        assert (ui["active-hours-max-length"], ui["active-hours-latest-end"]) == (18, 22)

        with pytest.raises(dbus.exceptions.DBusException) as e:
            p.SetActiveHours(dbus.Byte(7), dbus.Byte(17))
        check_error(e, "NotAuthorized")  # polkit: active local session only
        dbus.Interface(self.polkit_obj, dbusmock.MOCK_IFACE).SetAllowed(["fr.giubai.bascule.active-hours"])
        p.SetActiveHours(dbus.Byte(7), dbus.Byte(17))
        self.wait_for(lambda: tuple(self.proxy().ActiveHours) == (7, 17))
        with pytest.raises(dbus.exceptions.DBusException) as e:
            p.SetActiveHours(dbus.Byte(3), dbus.Byte(22))  # 19 hours
        check_error(e, "OutOfWindow")

        journal = self.stop_daemon()
        assert any(line.startswith("[active-hours-changed]") and "start=7" in line for line in journal.splitlines())
        assert any(line.startswith("[active-hours-refused]") and "OutOfWindow" in line for line in journal.splitlines())
        self.start_daemon()  # kept across a restart of the daemon
        self.wait_for(lambda: tuple(self.proxy().ActiveHours) == (7, 17))
