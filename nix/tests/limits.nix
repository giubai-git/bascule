# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

# The daemon accepts every number the module can write in config.json: same upper bound, and a
# lower bound of the module at least that of the daemon (null is written as 0). The bounds are
# written twice on purpose (defense in depth); this check keeps the two copies in step.
#
#   nix build .#checks.x86_64-linux.limits    (flake)
#   nix-build nix/tests/limits.nix            (system nixpkgs, or --arg pkgs …)
{
  pkgs ? import <nixpkgs> { },
}:

let
  inherit (pkgs) lib;
  # Options only: no NixOS system is built (no value of the configuration is read)
  o =
    (lib.evalModules {
      modules = [
        ../module.nix
        { _module.check = false; }
      ];
      specialArgs = { inherit pkgs; };
    }).options.services.bascule;
  # Key of config.json -> option of the module that writes it
  options = {
    max-deferral = o.reboot.maxDeferral;
    warning-delay = o.reboot.warningDelay;
    active-hours-start = o.reboot.activeHours.start;
    active-hours-end = o.reboot.activeHours.end;
    active-hours-max-length = o.reboot.activeHours.maxLength;
    active-hours-latest-end = o.reboot.activeHours.latestEnd;
    opportunistic-random-delay = o.reboot.night.randomDelay;
    absence-grace = o.reboot.absenceGrace;
    max-extension = o.support.maxExtension;
    reminder-interval = o.ui.reminderInterval;
  };
in
pkgs.runCommand "bascule-limits"
  {
    nativeBuildInputs = [ pkgs.python3 ];
    module = builtins.toJSON (lib.mapAttrs (_: opt: opt.type.description) options);
    passAsFile = [ "module" ];
  }
  ''
    python3 ${./limits.py} "$modulePath" ${../../daemon/src/settings.rs}
    touch $out
  ''
