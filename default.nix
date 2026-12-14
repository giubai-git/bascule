# Entry point without flakes (npins, niv, fetchTarball): no flake evaluation and no
# download at evaluation time.
#
#   reprise = import sources.reprise;
#   imports = [ reprise.nixosModules.reprise ];
{
  nixosModules = rec {
    reprise = ./nix/module.nix;
    default = reprise;
  };

  overlays.default = final: _prev: {
    reprise = final.callPackage ./nix/daemon.nix { };
    reprise-gtk = final.callPackage ./nix/app.nix { };
  };

  # Packages and NixOS test for a given nixpkgs
  packagesFor = pkgs: {
    reprise = pkgs.callPackage ./nix/daemon.nix { };
    reprise-gtk = pkgs.callPackage ./nix/app.nix { };
  };
  testsFor = pkgs: {
    nixos = import ./nix/tests/nixos.nix { inherit pkgs; };
  };
}
