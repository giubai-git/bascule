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
}:

# Updates application (GNOME session).
python3Packages.buildPythonApplication {
  pname = "reprise-gtk";
  # Single version source: daemon/Cargo.toml (pyproject.toml checked by tests/test_version.py)
  version = (lib.importTOML ../daemon/Cargo.toml).package.version;
  pyproject = true;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../pyproject.toml
      ../README.md
      ../LICENSE
      ../reprise
      ../data
      ../daemon/Cargo.toml
      # Error names of the daemon, checked against the translations (tests/test_errors.py)
      ../daemon/src/iface.rs
      ../daemon/src/bin/reprisectl.rs
      # Phase and check state values of the daemon, checked against the application (tests/test_contract.py)
      ../daemon/src/policy.rs
      ../daemon/src/checks.rs
      ../po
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
  ];
  # All tests of tests/ but the D-Bus integration test, which needs dbus-daemon and a writable
  # store (run in the NixOS test)
  disabledTestPaths = [ "tests/test_daemon_dbus.py" ];

  dontWrapGApps = true;
  preFixup = ''
    makeWrapperArgs+=(
      "''${gappsWrapperArgs[@]}"
      --set PYTHONNOUSERSITE 1
      --set PYTHONSAFEPATH 1
      --set REPRISE_ICON_PATH "$out/share/icons"
    )
  '';

  postInstall = ''
    install -Dm644 data/fr.giubai.Reprise.desktop $out/share/applications/fr.giubai.Reprise.desktop
    install -Dm644 data/fr.giubai.Reprise-autostart.desktop $out/etc/xdg/autostart/fr.giubai.Reprise.desktop
    install -Dm644 data/fr.giubai.Reprise.metainfo.xml $out/share/metainfo/fr.giubai.Reprise.metainfo.xml
    install -Dm644 data/fr.giubai.Reprise.svg $out/share/icons/hicolor/scalable/apps/fr.giubai.Reprise.svg
    for icon in data/fr.giubai.Reprise*-symbolic.svg; do
      install -Dm644 "$icon" "$out/share/icons/hicolor/symbolic/apps/$(basename "$icon")"
    done
    install -Dm644 data/fr.giubai.Reprise.dbus-service $out/share/dbus-1/services/fr.giubai.Reprise.service
    substituteInPlace $out/share/dbus-1/services/fr.giubai.Reprise.service --replace-fail "@out@" "$out"
    install -Dm644 -t $out/share/doc/reprise-gtk LICENSE
    # Translations (found by reprise/common/i18n.py in $out/share/locale)
    for lang in $(cat po/LINGUAS); do
      mkdir -p $out/share/locale/$lang/LC_MESSAGES
      msgfmt --check -o $out/share/locale/$lang/LC_MESSAGES/reprise.mo po/$lang.po
    done
  '';

  # Installed files validated: .desktop and AppStream metadata (offline)
  postInstallCheck = ''
    desktop-file-validate $out/share/applications/*.desktop $out/etc/xdg/autostart/*.desktop
    appstreamcli validate --no-net $out/share/metainfo/*.metainfo.xml
  '';

  meta = {
    description = "Updates application (restart after an update, what's new)";
    homepage = "https://github.com/giubai-git/reprise";
    changelog = "https://github.com/giubai-git/reprise/blob/main/CHANGELOG.md";
    license = lib.licenses.mit;
    mainProgram = "reprise";
    platforms = lib.platforms.linux;
    maintainers = [ (import ./maintainers.nix).giubai-git ];
  };
}
