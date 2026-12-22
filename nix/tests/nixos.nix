# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

# NixOS test of the bascule module on an ordinary NixOS machine (KVM required).
# Run by the continuous integration (GitHub Actions, KVM).
#
#   nix build .#checks.x86_64-linux.nixos    (flake)
#   nix-build nix/tests/nixos.nix                 (system nixpkgs, or --arg pkgs …)
{
  pkgs ? import <nixpkgs> { },
}:

let
  daemon = pkgs.callPackage ../daemon.nix { };
  # D-Bus integration test (contract between the Rust daemon and the application): private
  # bus, fake logind and polkit; needs a writable /nix/store, hence its run inside the VM
  python = pkgs.python3.withPackages (p: [
    p.pytest
    p.python-dbusmock
    p.dbus-python
    p.pygobject3 # imported by the logind template of python-dbusmock
  ]);
in
pkgs.testers.runNixOSTest {
  name = "bascule";

  nodes.machine =
    { lib, ... }:
    {
      imports = [ ../module.nix ];
      users.users.agent = {
        isNormalUser = true;
        password = "agent";
      };
      services.bascule = {
        enable = true;
        reboot.enforce = false;
        # Test machine without an installed boot loader or ESP: explicit choice, ESP not mounted
        boot.loader = "systemd-boot";
        boot.espAccess = false;
      };
      # The D-Bus test creates fake generations in /nix/store: store writable, and not bind-mounted
      # read-only by NixOS (boot.nixStoreMountOpts contains "ro" by default)
      virtualisation.writableStore = true;
      boot.nixStoreMountOpts = lib.mkForce [
        "x-initrd.mount"
        "nodev"
        "nosuid"
      ];
      time.timeZone = "Europe/Paris";
      # Fake secret: the daemon must not be able to read it
      systemd.tmpfiles.rules = [
        "d /var/lib/sops-nix 0700 root root -"
        "f /var/lib/sops-nix/key.txt 0600 root root - secret"
      ];
    };

  testScript = ''
    import re

    machine.wait_for_unit("basculed.service")

    # Commands run under pipefail: `grep -q` would quit at the first match and the writer could
    # then fail on a closed pipe (SIGPIPE, EPIPE), so grep reads everything and its output is dropped.

    with subtest("D-Bus interface published"):
        machine.succeed("busctl get-property fr.giubai.Bascule1 /fr/giubai/Bascule1 fr.giubai.Bascule1 Phase")
        machine.succeed("busctl call fr.giubai.Bascule1 /fr/giubai/Bascule1 fr.giubai.Bascule1 GetHistory")

    with subtest("D-Bus policy: property change refused"):
        machine.fail("busctl set-property fr.giubai.Bascule1 /fr/giubai/Bascule1 fr.giubai.Bascule1 Phase s urgent")

    with subtest("Scheduling refused outside the active local session"):
        machine.fail("su - agent -c 'busctl call fr.giubai.Bascule1 /fr/giubai/Bascule1 fr.giubai.Bascule1 Schedule t 4102444800'")

    with subtest("Active hours: default 8-18, changed only from the active local session"):
        machine.succeed("busctl get-property fr.giubai.Bascule1 /fr/giubai/Bascule1 fr.giubai.Bascule1 ActiveHours | grep -x '(yy) 8 18' >/dev/null")
        machine.succeed("pkaction --action-id fr.giubai.bascule.active-hours")
        # Allowed by the D-Bus policy, refused by polkit (agent has no active local session)
        out = machine.fail("su - agent -c 'busctl call fr.giubai.Bascule1 /fr/giubai/Bascule1 fr.giubai.Bascule1 SetActiveHours yy 7 17 2>&1'")
        assert "active local session" in out, out
        machine.succeed("basculectl config --json | grep '\"active-hours-user\": true' >/dev/null")

    with subtest("Support refused without group"):
        machine.fail("basculectl reboot-soon --reason INC-123456")

    with subtest("Daemon permissions"):
        uid = machine.succeed("id -u bascule").strip()
        machine.fail(f"setpriv --reuid={uid} --regid=902 --clear-groups cat /var/lib/sops-nix/key.txt")
        machine.succeed("stat -c %a /var/lib/bascule | grep -x 700")
        # Random seed of systemd-boot hidden, even where the ESP is readable by the daemon group
        machine.succeed("systemctl show -p InaccessiblePaths basculed.service | grep -F -- '-/boot/loader/random-seed' >/dev/null")

    with subtest("Hardening"):
        # Exposure measured at 0.5 (SAFE) on 14/12/2026: any loss of hardening fails the test
        out = machine.succeed("systemd-analyze security basculed.service | tail -1")
        print(out)
        # Line "→ Overall exposure level for basculed.service: 0.5 SAFE :-}"
        found = re.search(r"basculed\.service: ([0-9.]+)", out)
        assert found is not None, out
        score = float(found.group(1))
        assert score <= 1.0, f"systemd-analyze exposure {score} > 1.0"

    with subtest("Settings"):
        machine.succeed("basculectl config --json | grep '\"enforce\": false' >/dev/null")
        machine.succeed("test -f /etc/bascule/config.json && test -f /etc/bascule/release.json")

    with subtest("Journal catalogs"):
        machine.wait_for_unit("bascule-catalog.service")
        machine.succeed("journalctl --list-catalog | grep 'Bascule: Settings loaded' >/dev/null")
        machine.succeed("grep -q '^-- 4f6c1a2e8b3d4c51a9e07d2f6b1c8a30 fr$' /usr/local/lib/systemd/catalog/bascule.fr.catalog")
        machine.succeed("journalctl --dump-catalog 4f6c1a2e8b3d4c51a9e07d2f6b1c8a30 | grep 'Bascule: Settings loaded' >/dev/null")

    with subtest("D-Bus contract (python-dbusmock, basculed binary)"):
        # pytest output shown in the CI log, also on failure
        status, out = machine.execute(
            "cp -r ${../../tests} /tmp/tests && cd /tmp && "
            "PATH=${pkgs.dbus}/bin:$PATH BASCULE_DBUS_TEST_REQUIRED=1 "
            "BASCULE_DAEMON=${daemon}/libexec/basculed BASCULE_CTL=${daemon}/bin/basculectl "
            "${python}/bin/python -m pytest -q -p no:cacheprovider --noconftest -rA /tmp/tests/integration/test_daemon_dbus.py 2>&1"
        )
        print(out)
        assert status == 0, "D-Bus contract test failed"

    with subtest("GID owned by the daemon"):
        machine.succeed("test \"$(getent group 902 | cut -d: -f1)\" = bascule")
        machine.succeed("test $(awk -F: '$3 == 902' /etc/group | wc -l) -eq 1")
  '';
}
