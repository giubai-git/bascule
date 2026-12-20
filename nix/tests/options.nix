# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

# Documentation of the module options, as nixpkgs expects it: every option has a description,
# and every example is a value its option accepts (checked by the option type).
#
#   nix build .#checks.x86_64-linux.options    (flake)
#   nix-build nix/tests/options.nix            (system nixpkgs, or --arg pkgs …)
{
  pkgs ? import <nixpkgs> { },
}:

let
  inherit (pkgs) lib;
  # Options only: no NixOS system is built
  options =
    (lib.evalModules {
      modules = [
        ../module.nix
        { _module.check = false; }
      ];
      specialArgs = { inherit pkgs; };
    }).options.services.bascule;
  all = lib.collect lib.isOption options;
  problems =
    map (o: "${o}: no description") (
      map (o: lib.showOption o.loc) (lib.filter (o: (o.description or "") == "") all)
    )
    ++ map (o: "${lib.showOption o.loc}: example refused by the type ${o.type.description}") (
      lib.filter (o: o ? example && !(o.example ? _type) && !(o.type.check o.example)) all
    );
in
assert lib.assertMsg (problems == [ ]) (lib.concatStringsSep "\n" problems);
pkgs.runCommand "bascule-options" { } ''
  echo "${toString (builtins.length all)} options documented, examples accepted by their types" > $out
''
