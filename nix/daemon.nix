# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

{
  lib,
  rustPlatform,
  libxml2,
}:

# basculed daemon and basculectl tool (Rust, no GTK, no Python).
rustPlatform.buildRustPackage {
  pname = "bascule";
  version = (lib.importTOML ../daemon/Cargo.toml).package.version;

  src = lib.fileset.toSource {
    root = ../.;
    # Sources only (never daemon/target of a local build)
    fileset = lib.fileset.unions [
      ../daemon/Cargo.toml
      ../daemon/Cargo.lock
      ../daemon/src
      ../daemon/tests
      # Read by a test of daemon/src/state.rs (include_str!)
      ../daemon/fuzz/seeds/state_files/state.json
      ../data/daemon
      ../LICENSE
      ../THIRD-PARTY-LICENSES
    ];
  };
  cargoRoot = "daemon";
  buildAndTestSubdir = "daemon";
  # Dependencies checked by the Cargo.lock checksums (no global hash to maintain)
  cargoLock.lockFile = ../daemon/Cargo.lock;

  # cargo test: computation (tables and properties), state, detection, release file, fake daemon
  doCheck = true;
  # D-Bus and polkit policies, interface contract: well-formed XML
  nativeCheckInputs = [ libxml2 ];
  postCheck = ''
    xmllint --noout data/daemon/*.policy data/daemon/*.conf data/daemon/*.xml
  '';

  postInstall = ''
    mkdir -p $out/libexec
    mv $out/bin/basculed $out/libexec/basculed
    install -Dm644 data/daemon/fr.giubai.Bascule1.conf $out/share/dbus-1/system.d/fr.giubai.Bascule1.conf
    install -Dm644 data/daemon/fr.giubai.Bascule1.service $out/share/dbus-1/system-services/fr.giubai.Bascule1.service
    install -Dm644 data/daemon/fr.giubai.Bascule1.xml $out/share/dbus-1/interfaces/fr.giubai.Bascule1.xml
    install -Dm644 data/daemon/fr.giubai.bascule.policy $out/share/polkit-1/actions/fr.giubai.bascule.policy
    install -Dm644 data/daemon/bascule.catalog $out/lib/systemd/catalog/bascule.catalog
    install -Dm644 data/daemon/bascule.fr.catalog $out/lib/systemd/catalog/bascule.fr.catalog
    # License and notices of the Rust crates built into the binaries
    install -Dm644 -t $out/share/doc/bascule LICENSE THIRD-PARTY-LICENSES
  '';

  meta = {
    description = "Restart-after-update daemon for NixOS";
    homepage = "https://github.com/giubai-git/bascule";
    changelog = "https://github.com/giubai-git/bascule/blob/main/CHANGELOG.md";
    license = lib.licenses.gpl3Plus;
    mainProgram = "basculectl";
    platforms = lib.platforms.linux;
    maintainers = [ (import ./maintainers.nix).giubai-git ];
  };
}
