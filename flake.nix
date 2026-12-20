# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

{
  description = "Bascule: restart after an update for NixOS (system daemon and GNOME application)";

  # Exact version pinned in flake.lock (updated by hand once a month: `nix flake update`; Dependabot
  # only updates Cargo.lock and the GitHub actions)
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { nixpkgs, ... }:
    let
      entry = import ./default.nix;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      inherit (entry) nixosModules overlays;

      packages = forAll (pkgs: entry.packagesFor pkgs // { default = (entry.packagesFor pkgs).bascule; });

      # Build (cargo test, pytest, validators) and NixOS test
      checks = forAll (pkgs: entry.packagesFor pkgs // entry.testsFor pkgs);

      # Development and CI tools, at the versions of the locked nixpkgs
      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = [
            pkgs.cargo
            pkgs.rustc
            pkgs.clippy
            pkgs.rustfmt
            pkgs.cargo-deny
            pkgs.cargo-about
            pkgs.reuse
            pkgs.cargo-llvm-cov
            pkgs.cargo-mutants
            pkgs.actionlint
            pkgs.shellcheck
            pkgs.zizmor
            pkgs.ruff
            pkgs.nixfmt
            pkgs.statix
            pkgs.deadnix
            pkgs.desktop-file-utils
            pkgs.appstream
            pkgs.libxml2
            pkgs.dbus
            (pkgs.python3.withPackages (p: [
              p.pytest
              p.mypy
              p.pygobject3
              p.dbus-python
              p.python-dbusmock
            ]))
          ];
          # Git hooks of the repository (.githooks): a reminder until they are enabled. On standard
          # error: the output of `nix develop -c` (reports, SARIF) must stay what the command wrote.
          shellHook = ''
            if [ -z "$(git config --get core.hooksPath 2>/dev/null)" ]; then
              echo "Git hooks not enabled: git config core.hooksPath .githooks (CONTRIBUTING.md)" >&2
            fi
          '';
          # cargo llvm-cov: the LLVM tools of the LLVM that rustc was built with
          env = {
            LLVM_COV = "${pkgs.rustc.llvmPackages.llvm}/bin/llvm-cov";
            LLVM_PROFDATA = "${pkgs.rustc.llvmPackages.llvm}/bin/llvm-profdata";
          };
        };
      });

      formatter = forAll (pkgs: pkgs.nixfmt);
    };
}
