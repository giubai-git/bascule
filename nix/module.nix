{
  config,
  lib,
  pkgs,
  ...
}:

# Standalone NixOS module of Reprise: restart-after-update daemon (unprivileged system
# user, restart scheduled by logind) and the Updates application (GNOME). Depends on no
# module other than those of NixOS; lanzaboote is detected if imported. Supported boot
# loaders: systemd-boot (ESP only, no XBOOTLDR) and lanzaboote. Checked versions: systemd 262
# (logind, bootctl), libadwaita 1.5 or later; daemon in Rust (1.89 or later), application in
# Python (English, French translation).
#
#   imports = [ (import <reprise repository>).nixosModules.reprise ];   # or the flake input
#   services.reprise.enable = true;
#
# Specification: docs/specification.md (§6 for this module).

let
  cfg = config.services.reprise;

  inherit (lib)
    mkIf
    mkMerge
    mkOption
    optionalString
    types
    ;

  user = "reprise";
  # null (option unset) -> 0 in config.json (none)
  orZero = v: if v == null then 0 else v;
  # Packages of this repository, for the nixpkgs of the computer (options `package`)
  reprisePkgs = (import ../default.nix).packagesFor pkgs;

  # One entry of what's new: a plain string (title only), or a title with a description,
  # a category and a "Learn more" link (same limits as the daemon, release.rs)
  noteType = types.either (types.strMatching "^.{1,300}$") (
    types.submodule {
      options = {
        title = mkOption {
          type = types.strMatching "^.{1,300}$";
          description = "Title (plain text, 300 bytes, no link).";
        };
        description = mkOption {
          type = types.nullOr (types.strMatching "^.{1,1000}$");
          default = null;
          description = "Explanation shown under the title in the window (plain text, 1000 bytes, no link).";
        };
        category = mkOption {
          type = types.nullOr (
            types.enum [
              "new"
              "improvement"
              "fix"
              "security"
              "removed"
            ]
          );
          default = null;
          description = "Category; the window groups the notes by category.";
        };
        url = mkOption {
          type = types.nullOr (types.strMatching "^https://[^[:space:]]{1,504}$");
          default = null;
          description = "\"Learn more\" link of this note (an allowed prefix is required).";
        };
      };
    }
  );
  # Texts and links of the notes, whatever their form
  noteTexts =
    n:
    if builtins.isString n then
      [ n ]
    else
      [ n.title ] ++ lib.optional (n.description != null) n.description;
  noteUrls = lib.concatMap (
    n: lib.optional (!builtins.isString n && n.url != null) n.url
  ) cfg.release.notes;
  name = types.strMatching "^[a-z_][a-z0-9_-]{0,31}$";

  # Effective boot loader and TPM measurement ("auto": derived from the configuration)
  lanzaboote = config.boot.lanzaboote.enable or false;
  loader =
    if cfg.boot.loader != "auto" then
      cfg.boot.loader
    else if lanzaboote then
      "lanzaboote"
    else if config.boot.loader.systemd-boot.enable then
      "systemd-boot"
    else
      null;
  tpmCheck =
    if cfg.boot.tpmCheck != "auto" then
      cfg.boot.tpmCheck
    else if loader == "lanzaboote" && (config.boot.lanzaboote.measuredBoot.enable or false) then
      "pcrlock"
    else
      "none";

  json = pkgs.formats.json { };

  configJson = json.generate "reprise-config.json" {
    version = 1;
    daemon = {
      "max-deferral" = orZero cfg.reboot.maxDeferral;
      "warning-delay" = cfg.reboot.warningDelay;
      "active-hours-start" = orZero cfg.reboot.activeHours.start;
      "active-hours-end" = orZero cfg.reboot.activeHours.end;
      "allow-user-schedule" = cfg.reboot.allowUserSchedule;
      "opportunistic-enabled" = cfg.reboot.opportunistic.enable;
      "opportunistic-random-delay" = cfg.reboot.opportunistic.randomDelay;
      "absence-grace" = cfg.reboot.absenceGrace;
      "enforce" = cfg.reboot.enforce;
      "boot-check" = cfg.reboot.bootCheck;
      "max-extension" = cfg.support.maxExtension;
      "wake-desktops" = cfg.reboot.wakeDesktops;
      "kiosk-user" = cfg.reboot.kioskUser;
      "allowed-url-prefixes" = cfg.release.allowedUrlPrefixes;
    };
    ui = {
      "reminder-interval" = cfg.ui.reminderInterval;
      "product-name" = cfg.ui.productName;
      "always-show-icon" = cfg.ui.alwaysShowIcon;
    };
    # Derived from the computer configuration (not from the policy settings)
    system = {
      "esp-path" = cfg.boot.espPath;
      "boot-loader" = loader;
      "tpm-check" = tpmCheck;
    }
    // lib.optionalAttrs (tpmCheck == "pcrlock") {
      "pcrlock-dir" = toString config.boot.lanzaboote.measuredBoot.pcrlockDirectory;
      "pcrlock-policy" = toString config.boot.lanzaboote.measuredBoot.pcrlockPolicy;
      "pcrlock-unit" = cfg.boot.pcrlockUnit;
    };
  };

  releaseJson = json.generate "release.json" (
    lib.filterAttrs (_: v: v != null && v != [ ]) {
      inherit (cfg.release)
        version
        maxDeferral
        ;
      # learnMore = false: no link at all in the generation (version and notes)
      detailsUrl = if cfg.release.learnMore then cfg.release.detailsUrl else null;
      notes = map (
        n:
        if builtins.isString n then
          n
        else
          lib.filterAttrs (k: v: v != null && (cfg.release.learnMore || k != "url")) n
      ) cfg.release.notes;
    }
  );

  # Journal catalogs of the package (English, French)
  catalogs = [
    "reprise.catalog"
    "reprise.fr.catalog"
  ];
  # Same pattern as the daemon (release.rs, LINK_RE), case-insensitive
  linkPattern = ".*(([hH][tT][tT][pP][sS]?|[fF][tT][pP])://|[wW][wW][wW][0-9]{0,3}[.]|([a-zA-Z0-9-]+[.])+[a-zA-Z]{2,4}/).*";
  hasPrefixIn = url: lib.any (p: lib.hasPrefix p url) cfg.release.allowedUrlPrefixes;

  # Desktop wake-up at the end of active hours (20:00 without active hours)
  wakeHour =
    if
      cfg.reboot.activeHours.end == null || cfg.reboot.activeHours.end == cfg.reboot.activeHours.start
    then
      20
    else
      lib.mod cfg.reboot.activeHours.end 24;
  wakeEnabled = cfg.reboot.wakeDesktops && cfg.reboot.opportunistic.enable;
in

{
  meta.maintainers = [ (import ./maintainers.nix).giubai-git ];

  options.services.reprise = {
    enable = lib.mkEnableOption "the reprised daemon (restart after an update)";
    package = lib.mkPackageOption reprisePkgs "reprise" {
      pkgsText = "((import <reprise>).packagesFor pkgs)";
      extraDescription = "Daemon `reprised` and support tool `reprisectl`.";
    };
    gid = mkOption {
      type = types.ints.between 1 65535;
      default = 902;
      example = 990;
      description = "Fixed GID of the daemon group, used in the ESP mount: pick a free one (`getent group`). Checked at daemon start (`gid-shared`).";
    };

    boot = {
      loader = mkOption {
        type = types.enum [
          "auto"
          "lanzaboote"
          "systemd-boot"
        ];
        default = "auto";
        example = "systemd-boot";
        description = "Boot loader. `auto`: lanzaboote if enabled, otherwise systemd-boot. GRUB and XBOOTLDR are not supported.";
      };
      tpmCheck = mkOption {
        type = types.enum [
          "auto"
          "pcrlock"
          "none"
        ];
        default = "auto";
        example = "none";
        description = "TPM check before a restart. `auto`: `pcrlock` if `boot.lanzaboote.measuredBoot.enable`. systemd-boot: no check; disk bound to the TPM on generation-dependent PCRs -> keep `reboot.enforce = false`.";
      };
      pcrlockUnit = mkOption {
        type = types.strMatching "^[A-Za-z0-9@_.-]+\\.service$";
        default = "systemd-pcrlock-make-policy.service";
        description = "Unit that computes the pcrlock policy.";
      };
      espPath = mkOption {
        type = types.strMatching "^/[^[:space:]]*$";
        default = config.boot.loader.efi.efiSysMountPoint;
        defaultText = lib.literalExpression "config.boot.loader.efi.efiSysMountPoint";
        example = "/efi";
        description = "Mount point of the ESP.";
      };
      espAccess = mkOption {
        type = types.bool;
        default = true;
        description = "Adds `fmask=0137,dmask=0027,gid=<gid>` after the options of `fileSystems.<espPath>` (read-only for the daemon group). `fileSystems.<espPath>` must be declared; refused with `boot.initrd.secrets`.";
      };
    };

    reboot = {
      maxDeferral = mkOption {
        type = types.nullOr (types.ints.between 3600 (60 * 86400));
        default = 7 * 86400;
        defaultText = lib.literalExpression "7 * 86400";
        example = 3 * 86400;
        description = "Delay (s) before the forced restart, from the oldest pending generation, outside active hours. `null`: none.";
      };
      warningDelay = mkOption {
        type = types.ints.between 60 14400;
        default = 900;
        example = 1800;
        description = "Notice (s) before any restart decided by the daemon.";
      };
      activeHours = {
        start = mkOption {
          type = types.nullOr (types.ints.between 0 23);
          default = 8;
          example = 7;
          description = "Start of active hours (local time). `null` with `end`: none.";
        };
        end = mkOption {
          type = types.nullOr (types.ints.between 0 24);
          default = 18;
          example = 20;
          description = "End of active hours (excluded).";
        };
      };
      allowUserSchedule = mkOption {
        type = types.bool;
        default = true;
        description = "Scheduling by the user of the active local session.";
      };
      opportunistic = {
        enable = mkOption {
          type = types.bool;
          default = true;
          description = "Night restart of a computer without a session, outside active hours.";
        };
        randomDelay = mkOption {
          type = types.ints.between 0 14400;
          default = 1800;
          example = 3600;
          description = "Random spread (s) of the night restart and of the wake-up.";
        };
      };
      absenceGrace = mkOption {
        type = types.ints.between 0 86400;
        default = 14400;
        example = 0;
        description = "Grace period (s) after more than 24 h of sleep. 0: disabled.";
      };
      enforce = mkOption {
        type = types.bool;
        default = true;
        example = false;
        description = "False: observation mode, no restart decided by the daemon (`would-reboot` logged).";
      };
      bootCheck = mkOption {
        type = types.bool;
        default = true;
        description = "Bootability check before a restart (disable only for troubleshooting).";
      };
      wakeDesktops = mkOption {
        type = types.bool;
        default = true;
        description = "Wake desktops for the night restart; never laptops.";
      };
      kioskUser = mkOption {
        type = types.nullOr name;
        default = null;
        example = "kiosk";
        description = "Auto-login account of a kiosk (idle session: does not block at night).";
      };
    };

    support = {
      group = mkOption {
        type = types.nullOr name;
        default = null;
        example = "helpdesk";
        description = "Group allowed to run `reprisectl extend` and `reboot-soon`. `null`: nobody.";
      };
      maxExtension = mkOption {
        type = types.ints.between 0 (60 * 86400);
        default = 14 * 86400;
        defaultText = lib.literalExpression "14 * 86400";
        example = 7 * 86400;
        description = "Maximum extension (s) after the deadline.";
      };
    };

    ui = {
      enable = mkOption {
        type = types.bool;
        default = false;
        example = true;
        description = "Updates application in GNOME sessions.";
      };
      package = lib.mkPackageOption reprisePkgs "reprise-gtk" {
        pkgsText = "((import <reprise>).packagesFor pkgs)";
        extraDescription = "The Updates application.";
      };
      reminderInterval = mkOption {
        type = types.ints.between 300 86400;
        default = 3600;
        example = 7200;
        description = "Interval (s) of the reminders within 24 h and during the grace period.";
      };
      productName = mkOption {
        type = types.strMatching "^[[:print:]]{0,40}$";
        default = config.system.nixos.distroName;
        defaultText = lib.literalExpression "config.system.nixos.distroName";
        example = "MonOS";
        description = "Name shown before versions.";
      };
      alwaysShowIcon = mkOption {
        type = types.bool;
        default = false;
        example = true;
        description = "Keep the status icon in the panel when nothing is pending too (check icon, \"Your computer is up to date\"). False: the icon appears only while an update waits for a restart.";
      };
      lockNotifications = mkOption {
        type = types.bool;
        default = true;
        description = "Application notifications locked (dconf database of the `user` profile).";
      };
    };

    release = {
      version = mkOption {
        type = types.nullOr (types.strMatching "^[A-Za-z0-9.-]{1,32}$");
        default = null;
        example = "2026.12";
        description = "Displayed version; what's new is announced only when it changes (change it with `notes`).";
      };
      notes = mkOption {
        type = types.addCheck (types.listOf noteType) (l: builtins.length l <= 10);
        default = [ ];
        example = [
          "Firefox 140"
          {
            title = "New printer drivers";
            description = "The printers of the second floor work again.";
            category = "fix";
            url = "https://intranet.example.org/updates/2026.12";
          }
        ];
        description = "What's new (10 at most): plain strings, or attribute sets with `title`, `description`, `category` and `url`.";
      };
      detailsUrl = mkOption {
        type = types.nullOr (types.strMatching "^https://[^[:space:]]{1,504}$");
        default = null;
        example = "https://intranet.example.org/updates/2026.12";
        description = "\"Learn more\" link (an allowed prefix is required).";
      };
      learnMore = mkOption {
        type = types.bool;
        default = true;
        example = false;
        description = "Show the \"Learn more\" buttons (link of the version and of each note). False: no link is written in the generation, whatever `detailsUrl` and the `url` of the notes say.";
      };
      maxDeferral = mkOption {
        type = types.nullOr (types.ints.between 3600 (60 * 86400));
        default = null;
        example = 86400;
        description = "Shortened deadline (s) of a security update.";
      };
      allowedUrlPrefixes = mkOption {
        type = types.listOf (types.strMatching "^https://[^[:space:]]+/$");
        default = [ ];
        example = [ "https://intranet.example.org/updates/" ];
        description = "Allowed prefixes for `detailsUrl` and the links of the notes (also checked by the daemon).";
      };
    };
  };

  config = mkMerge [
    (mkIf cfg.enable (mkMerge [
      {
        # Time zone may be set outside Nix (timedatectl): warning, not refusal
        warnings =
          lib.optional (config.time.timeZone == null)
            "services.reprise: time.timeZone is not set; without /etc/localtime, active hours are computed in UTC (event tz-fallback).";
        assertions = [
          {
            assertion = loader != null;
            message = "services.reprise: unsupported boot loader (systemd-boot or lanzaboote required, detection by bootctl).";
          }
          {
            assertion = !cfg.boot.espAccess || config.boot.initrd.secrets == { };
            message = "services.reprise.boot.espAccess: an ESP readable by the daemon would expose the secrets of boot.initrd.secrets (added to the initrds on the ESP). Remove these secrets, or set boot.espAccess = false and make the ESP readable another way.";
          }
          {
            assertion =
              loader != "systemd-boot" || (config.boot.loader.systemd-boot.xbootldrMountPoint or null) == null;
            message = "services.reprise: systemd-boot with an XBOOTLDR partition is not supported (entries and kernels outside the ESP).";
          }
          {
            assertion = lib.versionAtLeast config.systemd.package.version "262";
            message = "services.reprise: systemd 262 or later required (logind behavior and bootctl JSON output checked on 262.2).";
          }
          {
            assertion = tpmCheck != "pcrlock" || loader == "lanzaboote";
            message = "services.reprise.boot.tpmCheck = \"pcrlock\" requires lanzaboote.";
          }
          {
            assertion = cfg.release.notes == [ ] || cfg.release.version != null;
            message = "services.reprise.release.version is required as soon as notes are declared (what's new is announced only when the version changes).";
          }
          {
            # GNOME Shell makes links in notification bodies clickable (Util.findUrls):
            # a link in a note would bypass the allowed prefixes
            assertion = lib.all (t: builtins.match linkPattern t == null) (
              lib.concatMap noteTexts cfg.release.notes
            );
            message = "services.reprise.release.notes: no link in the titles and descriptions (web address, www., domain/path); use the url of the note or release.detailsUrl.";
          }
          {
            assertion = !cfg.release.learnMore || lib.all hasPrefixIn noteUrls;
            message = "services.reprise.release.notes: the url of a note must start with one of the prefixes of release.allowedUrlPrefixes.";
          }
          {
            assertion =
              !cfg.release.learnMore || cfg.release.detailsUrl == null || hasPrefixIn cfg.release.detailsUrl;
            message = "services.reprise.release.detailsUrl must start with one of the prefixes of release.allowedUrlPrefixes.";
          }
          {
            assertion = cfg.release.maxDeferral == null || cfg.release.maxDeferral > cfg.reboot.warningDelay;
            message = "services.reprise.release.maxDeferral must be greater than reboot.warningDelay.";
          }
          {
            assertion = cfg.reboot.maxDeferral == null || cfg.reboot.warningDelay < cfg.reboot.maxDeferral;
            message = "services.reprise.reboot.warningDelay must be lower than maxDeferral.";
          }
          {
            assertion =
              (cfg.reboot.activeHours.start == null) == (cfg.reboot.activeHours.end == null)
              && (
                cfg.reboot.activeHours.start == null || cfg.reboot.activeHours.start <= cfg.reboot.activeHours.end
              );
            message = "services.reprise.reboot.activeHours: start and end together, start <= end (night hours not supported).";
          }
        ];

        # Release file of the generation (read by the daemon in the store)
        environment.etc."reprise/release.json".source = releaseJson;
        # Daemon settings: a single file, generated from the typed options
        environment.etc."reprise/config.json".source = configJson;

        environment.systemPackages = [ cfg.package ];
        services.dbus.packages = [ cfg.package ];
        security.polkit.enable = true;

        # Event catalogs, English and French (journalctl -x): the systemd of nixpkgs only reads its
        # own directory and /usr/local/lib/systemd/catalog (not /etc, checked in CI); links
        # created there, then the database is rebuilt.
        systemd.tmpfiles.rules = map (
          f: "L+ /usr/local/lib/systemd/catalog/${f} - - - - ${cfg.package}/lib/systemd/catalog/${f}"
        ) catalogs;
        systemd.services.reprise-catalog = {
          description = "Event catalog of Reprise (journalctl -x)";
          wantedBy = [ "multi-user.target" ];
          after = [
            "systemd-journald.service"
            "systemd-tmpfiles-setup.service"
            "systemd-tmpfiles-resetup.service"
          ];
          restartTriggers = map (f: "${cfg.package}/lib/systemd/catalog/${f}") catalogs;
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
            ExecStart = "${config.systemd.package}/bin/journalctl --update-catalog";
          };
        };

        users.groups.${user}.gid = cfg.gid;
        users.users.${user} = {
          isSystemUser = true;
          group = user;
          description = "Reprise daemon";
        };

        # ESP readable (never writable) by the daemon group, after the existing options
        fileSystems = mkIf cfg.boot.espAccess {
          ${cfg.boot.espPath} = {
            options = lib.mkAfter [
              "fmask=0137"
              "dmask=0027"
              "gid=${toString cfg.gid}"
            ];
            # ESP not declared: clear message instead of the NixOS one on fsType (lowest
            # priority, used only when no other module defines it)
            fsType = lib.mkOverride 1500 (
              throw "services.reprise.boot.espAccess: fileSystems.\"${cfg.boot.espPath}\" (the ESP) must be declared, or set boot.espAccess = false and make the ESP readable another way."
            );
          };
        };

        # Daemon permissions: restart, delay inhibitors, wake-up timer. Nothing else.
        # Support: the manage action is granted to the declared group only.
        security.polkit.extraConfig = ''
          polkit.addRule(function (action, subject) {
            if (subject.user != "${user}") {
              return polkit.Result.NOT_HANDLED;
            }
            if (action.id == "org.freedesktop.login1.reboot" ||
                action.id == "org.freedesktop.login1.reboot-multiple-sessions" ||
                action.id == "org.freedesktop.login1.inhibit-delay-sleep" ||
                action.id == "org.freedesktop.login1.inhibit-delay-shutdown") {
              return polkit.Result.YES;
            }
        ''
        + optionalString wakeEnabled ''
          // Wake-up timer only, start and stop verbs only
          if (action.id == "org.freedesktop.systemd1.manage-units" &&
              action.lookup("unit") == "reprise-wake.timer" &&
              (action.lookup("verb") == "start" || action.lookup("verb") == "stop")) {
            return polkit.Result.YES;
          }
        ''
        + ''
            return polkit.Result.NOT_HANDLED;
          });
        ''
        + optionalString (cfg.support.group != null) ''
          polkit.addRule(function (action, subject) {
            if (action.id == "fr.giubai.reprise.manage" &&
                subject.isInGroup(${builtins.toJSON cfg.support.group})) {
              return polkit.Result.YES;
            }
            return polkit.Result.NOT_HANDLED;
          });
        '';

        systemd.services.reprised = {
          description = "Restart after a system update";
          wantedBy = [ "multi-user.target" ];
          after = [
            "dbus.service"
            "systemd-logind.service"
          ];
          restartTriggers = [ configJson ];
          startLimitIntervalSec = 0;
          environment = {
            REPRISE_BOOTCTL = "${config.systemd.package}/bin/bootctl";
          };
          serviceConfig = {
            Type = "dbus";
            BusName = "fr.giubai.Reprise1";
            User = user;
            Group = user;
            ExecStart = "${cfg.package}/libexec/reprised";
            WorkingDirectory = "/";
            Restart = "always";
            RestartSec = 5;
            RestartSteps = 10;
            RestartMaxDelaySec = "10min";
            WatchdogSec = "2min";
            NotifyAccess = "main";

            StateDirectory = "reprise";
            StateDirectoryMode = "0700";
            UMask = "0077";

            ProtectSystem = "strict";
            ProtectHome = true;
            PrivateTmp = true;
            PrivateDevices = true;
            NoNewPrivileges = true;
            CapabilityBoundingSet = [ "" ];
            AmbientCapabilities = [ "" ];
            ProtectKernelTunables = true;
            ProtectKernelModules = true;
            ProtectKernelLogs = true;
            ProtectControlGroups = true;
            ProtectClock = true;
            ProtectHostname = true;
            RestrictNamespaces = true;
            RestrictRealtime = true;
            RestrictSUIDSGID = true;
            LockPersonality = true;
            MemoryDenyWriteExecute = true;
            RestrictAddressFamilies = [ "AF_UNIX" ];
            PrivateNetwork = true;
            ProtectProc = "invisible";
            PrivateIPC = true;
            RemoveIPC = true;
            SystemCallArchitectures = "native";
            # Filtered call: EPERM error handled by the daemon, instead of killing it
            SystemCallErrorNumber = "EPERM";
            # Checked in the NixOS test (asynchronous runtime included)
            SystemCallFilter = [
              "@system-service"
              "~@privileged @resources"
            ];
            MemoryMax = "64M";
            TasksMax = 32;
            SyslogIdentifier = "reprised";
          };
        };
      }

      # Static timer (no wantedBy), started and stopped by the daemon when an update is pending
      # on a desktop. It wakes the computer up; its service does nothing: the night restart is
      # decided by the daemon (§3.7, §3.13).
      (mkIf wakeEnabled {
        systemd.timers.reprise-wake = {
          description = "Desktop wake-up for the night restart after an update";
          timerConfig = {
            OnCalendar = "*-*-* ${lib.fixedWidthNumber 2 wakeHour}:00:00";
            RandomizedDelaySec = cfg.reboot.opportunistic.randomDelay;
            WakeSystem = true;
            Persistent = false;
            AccuracySec = "1min";
          };
        };
        systemd.services.reprise-wake = {
          description = "Desktop wake-up (no action)";
          serviceConfig = {
            Type = "oneshot";
            ExecStart = "${pkgs.coreutils}/bin/true";
            DynamicUser = true;
            PrivateNetwork = true;
          };
        };
      })
    ]))

    (mkIf cfg.ui.enable (mkMerge [
      {
        assertions = [
          {
            assertion = cfg.enable;
            message = "services.reprise.ui.enable requires services.reprise.enable.";
          }
          {
            assertion = lib.versionAtLeast pkgs.libadwaita.version "1.5";
            message = "services.reprise.ui: libadwaita 1.5 or later required (Adw.Dialog).";
          }
        ];
        environment.systemPackages = [ cfg.ui.package ];
        services.dbus.packages = [ cfg.ui.package ];
      }

      # Notifications that cannot be disabled. Path = canonical GNOME Shell identifier
      # (messageTray.js, _canonicalizeId).
      (mkIf cfg.ui.lockNotifications {
        programs.dconf = {
          enable = true;
          profiles.user.databases = [
            {
              lockAll = true;
              settings."org/gnome/desktop/notifications/application/fr-giubai-reprise" = {
                enable = true;
                show-banners = true;
              };
            }
          ];
        };
      })
    ]))
  ];
}
