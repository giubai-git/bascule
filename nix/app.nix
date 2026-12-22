# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

{
  lib,
  python3Packages,
  wrapGAppsHook4,
  gobject-introspection,
  glib,
  gtk4,
  libadwaita,
  desktop-file-utils,
  appstream,
  gettext,
  gitMinimal,
}:

# Updates application (GNOME session).
python3Packages.buildPythonApplication {
  pname = "bascule-gtk";
  # Single version source: daemon/Cargo.toml (pyproject.toml checked by tests/tools/test_version.py)
  version = (lib.importTOML ../daemon/Cargo.toml).package.version;
  pyproject = true;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../pyproject.toml
      ../README.md
      ../LICENSE
      ../bascule
      ../data
      ../daemon/Cargo.toml
      # Error names of the daemon, checked against the translations (tests/app/test_errors.py)
      ../daemon/src/dbus.rs
      ../daemon/src/bin/basculectl.rs
      # Phase and check state values of the daemon, checked against the application (tests/app/test_contract.py)
      ../daemon/src/policy.rs
      ../daemon/src/checks.rs
      ../po
      # Scripts of the release workflows (tests/tools/test_prepare_release.py, tests/tools/test_commit_request.py)
      ../tools/prepare_release.py
      ../tools/release_notes.py
      ../tools/commit_request.py
      # Every Python test: a new test file is run without being listed here
      (lib.fileset.fileFilter (f: f.hasExt "py") ../tests)
    ];
  };

  build-system = [ python3Packages.setuptools ];

  nativeBuildInputs = [
    wrapGAppsHook4
    gobject-introspection
    gettext
  ];
  buildInputs = [
    glib
    gtk4
    libadwaita
  ];

  dependencies = with python3Packages; [ pygobject3 ];

  nativeCheckInputs = [
    python3Packages.pytestCheckHook
    desktop-file-utils
    appstream
    gitMinimal # temporary repositories of tests/tools/test_commit_request.py
  ];
  # All tests of tests/ but the D-Bus integration test, which needs dbus-daemon and a writable
  # store (run in the NixOS test)
  disabledTestPaths = [ "tests/integration/test_daemon_dbus.py" ];

  dontWrapGApps = true;
  preFixup = ''
    makeWrapperArgs+=(
      "''${gappsWrapperArgs[@]}"
      --set PYTHONNOUSERSITE 1
      --set PYTHONSAFEPATH 1
      --set BASCULE_ICON_PATH "$out/share/bascule/icons"
    )
  '';

  postInstall = ''
    install -Dm644 data/app/fr.giubai.Bascule.desktop $out/share/applications/fr.giubai.Bascule.desktop
    install -Dm644 data/app/fr.giubai.Bascule-autostart.desktop $out/etc/xdg/autostart/fr.giubai.Bascule.desktop
    install -Dm644 data/app/fr.giubai.Bascule.metainfo.xml $out/share/metainfo/fr.giubai.Bascule.metainfo.xml
    install -Dm644 data/app/icons/fr.giubai.Bascule.svg $out/share/icons/hicolor/scalable/apps/fr.giubai.Bascule.svg
    for icon in data/app/icons/fr.giubai.Bascule*-symbolic.svg; do
      install -Dm644 "$icon" "$out/share/icons/hicolor/symbolic/apps/$(basename "$icon")"
    done
    # IconThemePath of the status icon: a theme of its own with an index.theme. The AppIndicator
    # extension of GNOME Shell searches only this folder, and without index.theme it falls back to
    # a built-in hicolor list that has no symbolic/apps: no icon found, "…" placeholder shown
    mkdir -p $out/share/bascule/icons/hicolor
    cat > $out/share/bascule/icons/hicolor/index.theme <<'EOF'
    [Icon Theme]
    Name=Bascule
    Comment=State icons of the status icon
    Hidden=true
    Directories=symbolic/apps

    [symbolic/apps]
    Size=16
    MinSize=8
    MaxSize=512
    Type=Scalable
    EOF
    ln -s $out/share/icons/hicolor/symbolic $out/share/bascule/icons/hicolor/symbolic
    install -Dm644 data/app/fr.giubai.Bascule.service.in $out/share/dbus-1/services/fr.giubai.Bascule.service
    substituteInPlace $out/share/dbus-1/services/fr.giubai.Bascule.service --replace-fail "@out@" "$out"
    install -Dm644 -t $out/share/doc/bascule-gtk LICENSE
    # Translations (found by bascule/common/i18n.py in $out/share/locale)
    for lang in $(cat po/LINGUAS); do
      mkdir -p $out/share/locale/$lang/LC_MESSAGES
      msgfmt --check -o $out/share/locale/$lang/LC_MESSAGES/bascule.mo po/$lang.po
    done
  '';

  # Installed files validated: .desktop and AppStream metadata (offline)
  postInstallCheck = ''
    desktop-file-validate $out/share/applications/*.desktop $out/etc/xdg/autostart/*.desktop
    appstreamcli validate --no-net $out/share/metainfo/*.metainfo.xml
  '';

  meta = {
    description = "Updates application (restart after an update, what's new)";
    homepage = "https://github.com/giubai-git/bascule";
    changelog = "https://github.com/giubai-git/bascule/blob/main/CHANGELOG.md";
    license = lib.licenses.gpl3Plus;
    mainProgram = "bascule";
    platforms = lib.platforms.linux;
    maintainers = [ (import ./maintainers.nix).giubai-git ];
  };
}
