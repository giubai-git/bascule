# Entry point without flakes (npins, niv, fetchTarball): no flake evaluation and no
# download at evaluation time.
#
#   reprise = import sources.reprise;
#   imports = [ reprise.nixosModules.reprise ];
rec {
  nixosModules = rec {
    reprise = ./nix/module.nix;
    default = reprise;
  };

  # Packages and NixOS test for a given nixpkgs
  packagesFor = pkgs: {
    reprise = pkgs.callPackage ./nix/daemon.nix { };
    reprise-gtk = pkgs.callPackage ./nix/app.nix { };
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
