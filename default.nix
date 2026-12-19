# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

# Entry point without flakes (npins, niv, fetchTarball): no flake evaluation and no
# download at evaluation time.
#
#   bascule = import sources.bascule;
#   imports = [ bascule.nixosModules.bascule ];
rec {
  nixosModules = rec {
    bascule = ./nix/module.nix;
    default = bascule;
  };

  # Packages and NixOS test for a given nixpkgs
  packagesFor = pkgs: {
    bascule = pkgs.callPackage ./nix/daemon.nix { };
    bascule-gtk = pkgs.callPackage ./nix/app.nix { };
  };
  testsFor = pkgs: {
    nixos = import ./nix/tests/nixos.nix { inherit pkgs; };
    # Bounds of the settings: module and daemon in step (no virtual machine)
    limits = import ./nix/tests/limits.nix { inherit pkgs; };
    # Options documented, examples accepted by their types (no virtual machine)
    options = import ./nix/tests/options.nix { inherit pkgs; };
  };

  overlays.default = final: _prev: packagesFor final;
}
