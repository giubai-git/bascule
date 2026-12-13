# Entry point without flakes (npins, niv, fetchTarball): no flake evaluation and no
# download at evaluation time.
#
#   reprise = import sources.reprise;
#   imports = [ reprise.nixosModules.reprise ];
{
  nixosModules = rec {
    reprise = ./nixos/module.nix;
    default = reprise;
  };

  overlays.default = final: _prev: {
    reprise = final.callPackage ./daemon.nix { };
    reprise-gtk = final.callPackage ./app.nix { };
  };

  # Packages and NixOS test for a given nixpkgs
  packagesFor = pkgs: {
    reprise = pkgs.callPackage ./daemon.nix { };
    reprise-gtk = pkgs.callPackage ./app.nix { };
  };
  testsFor = pkgs: {
    nixos = import ./tests/nixos.nix { inherit pkgs; };
  };
}
