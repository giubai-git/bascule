# SPDX-FileCopyrightText: 2026 Anthony Bailly
#
# SPDX-License-Identifier: GPL-3.0-or-later

{
  config,
  lib,
  pkgs,
  ...
}:

# Standalone NixOS module of Bascule: restart-after-update daemon (unprivileged system
# user, restart scheduled by logind) and the Updates application (GNOME). Depends on no
# module other than those of NixOS; lanzaboote is detected if imported. Supported boot
# loaders: systemd-boot (ESP only, no XBOOTLDR) and lanzaboote. Checked versions: systemd 262
# (logind, bootctl), libadwaita 1.5 or later; daemon in Rust (1.89 or later), application in
# Python (English, French translation).
#
#   imports = [ (import <bascule repository>).nixosModules.bascule ];   # or the flake input
#   services.bascule.enable = true;
#
# Specification: docs/specification.md (§6 for this module).

let
  cfg = config.services.bascule;

  inherit (lib)
    mkIf
    mkMerge
    mkOption
    optionalString
    types
    ;

  user = "bascule";
  # Durations: seconds, or a string such as "7d", "4h", "1h30min" (s, min, h, d, w)
  durationUnits = {
    s = 1;
    min = 60;
    h = 3600;
    d = 86400;
    w = 604800;
  };
  durationString = types.strMatching "[0-9]+ ?(s|min|h|d|w)( ?[0-9]+ ?(s|min|h|d|w))*" // {
    description = "duration such as \"7d\", \"4h\" or \"1h30min\"";
  };
  toSeconds =
    text:
    lib.foldl' (
      total: part: total + lib.toIntBase10 (lib.head part) * durationUnits.${lib.last part}
    ) 0 (lib.filter lib.isList (builtins.split "([0-9]+) ?(s|min|h|d|w)" text));
  duration = low: high: types.coercedTo durationString toSeconds (types.ints.between low high);
  # null (option unset) -> 0 in config.json (none)
  orZero = v: if v == null then 0 else v;
  # Packages of this repository, for the nixpkgs of the computer (options `package`)
  basculePkgs = (import ../default.nix).packagesFor pkgs;

  # One entry of what's new: a plain string (title only), or a title with a description,
  # a category and a "Learn more" link (same limits as the daemon, release.rs)
  noteType = types.either (types.strMatching "^.{1,300}$") (
    types.submodule {
      options = {
        title = mkOption {
          type = types.strMatching "^.{1,300}$";
          description = "Title of the note, shown in the notification and the window. Plain text, 300 bytes at most, without any link (use `url`).";
        };
        description = mkOption {
          type = types.nullOr (types.strMatching "^.{1,1000}$");
          default = null;
          description = "Explanation shown under the title, in the window only. Plain text, 1000 bytes at most, without any link. `null`: title only.";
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
          description = "Category of the note: the window groups the notes by category, in this order. `null`: no category (listed last).";
        };
        url = mkOption {
          type = types.nullOr (types.strMatching "^https://[^[:space:]]{1,504}$");
          default = null;
          description = "\"Learn more\" link of this note. Must start with one of {option}`services.bascule.release.allowedUrlPrefixes`; ignored when {option}`services.bascule.release.learnMore` is false.";
        };
      };
    }
  );
  # One version of the log (same limits as the daemon, release.rs)
  versionType = types.submodule {
    options = {
      version = mkOption {
        type = types.strMatching "^[A-Za-z0-9.-]{1,32}$";
        example = "2026.12.21";
        description = "Version shown to the users after the product name, as in \"NixOS 2026.12.21\": letters, digits, `.` and `-`, 32 characters at most, different from the other versions of the log.";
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
        description = "What's new in this version, 10 notes at most: each a plain string (title only), or an attribute set with `title`, `description`, `category` and `url`.";
      };
      detailsUrl = mkOption {
        type = types.nullOr (types.strMatching "^https://[^[:space:]]{1,504}$");
        default = null;
        example = "https://intranet.example.org/updates/2026.12";
        description = "\"Learn more\" link of the version. Must start with one of {option}`services.bascule.release.allowedUrlPrefixes`.";
      };
      maxDeferral = mkOption {
        type = types.nullOr (duration 3600 (60 * 86400));
        default = null;
        example = "1d";
        description = "Shorter delay before the forced restart for this version: set it on a security update. Replaces {option}`services.bascule.reboot.maxDeferral` when it is shorter, and stays in force if a version without it follows before the restart. `null`: the usual delay.";
      };
    };
  };
  # Versions written in the generation, at most (same limit as the daemon, release.rs)
  maxVersions = 10;
  versions = cfg.release.versions;
  allNotes = lib.concatMap (v: v.notes) versions;
  # Texts and links of the notes, whatever their form
  noteTexts =
    n:
    if builtins.isString n then
      [ n ]
    else
      [ n.title ] ++ lib.optional (n.description != null) n.description;
  noteUrls = lib.concatMap (n: lib.optional (!builtins.isString n && n.url != null) n.url) allNotes;
  detailsUrls = lib.filter (u: u != null) (map (v: v.detailsUrl) versions);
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

  configJson = json.generate "bascule-config.json" {
    version = 1;
    daemon = {
      "max-deferral" = orZero cfg.reboot.maxDeferral;
      "warning-delay" = cfg.reboot.warningDelay;
      "active-hours-start" = hoursStart;
      "active-hours-end" = hoursEnd;
      "active-hours-user" = hoursUser;
      "active-hours-max-length" = hours.maxLength;
      "active-hours-latest-end" = hours.latestEnd;
      "allow-user-schedule" = cfg.reboot.allowUserSchedule;
      "opportunistic-enabled" = cfg.reboot.night.enable;
      "opportunistic-random-delay" = cfg.reboot.night.randomDelay;
      "absence-grace" = cfg.reboot.absenceGrace;
      "enforce" = cfg.reboot.enforce;
      "boot-check" = cfg.boot.checkBeforeRestart;
      "max-extension" = cfg.support.maxExtension;
      "wake-desktops" = cfg.reboot.night.wakeDesktops;
      "kiosk-user" = cfg.reboot.night.kioskUser;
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

  # Version log of the generation: the most recent versions, newest first
  releaseJson = json.generate "release.json" {
    format = 1;
    versions = map (
      v:
      lib.filterAttrs (_: x: x != null && x != [ ]) {
        inherit (v) version maxDeferral;
        # learnMore = false: no link at all in the generation (versions and notes)
        detailsUrl = if cfg.release.learnMore then v.detailsUrl else null;
        notes = map (
          n:
          if builtins.isString n then
            n
          else
            lib.filterAttrs (k: x: x != null && (cfg.release.learnMore || k != "url")) n
        ) v.notes;
      }
    ) (lib.take maxVersions versions);
  };

  # Journal catalogs of the package (English, French)
  catalogs = [
    "bascule.catalog"
    "bascule.fr.catalog"
  ];
  # Same pattern as the daemon (release.rs, LINK_RE), case-insensitive
  linkPattern = ".*(([hH][tT][tT][pP][sS]?|[fF][tT][pP])://|[wW][wW][wW][0-9]{0,3}[.]|([a-zA-Z0-9-]+[.])+[a-zA-Z]{2,4}/).*";
  hasPrefixIn = url: lib.any (p: lib.hasPrefix p url) cfg.release.allowedUrlPrefixes;

  # Active hours: set by the administrator (start and end), or chosen by the user of the active
  # local session from userDefault (start and end left to null), or none (enable = false)
  hours = cfg.reboot.activeHours;
  hoursFixed = hours.start != null;
  hoursUser = hours.enable && !hoursFixed;
  hoursStart =
    if !hours.enable then
      0
    else if hoursFixed then
      hours.start
    else
      hours.userDefault.start;
  hoursEnd =
    if !hours.enable then
      0
    else if hoursFixed then
      orZero hours.end # null: refused by the assertions
    else
      hours.userDefault.end;
  # Desktop wake-up at the end of active hours, at the latest end a user may choose when they
  # can change them (never inside their hours), 20:00 without active hours
  wakeHour =
    if !hours.enable then 20 else lib.mod (if hoursUser then hours.latestEnd else hoursEnd) 24;
  wakeEnabled = cfg.reboot.night.wakeDesktops && cfg.reboot.night.enable;
in

{
  meta.maintainers = [ (import ./maintainers.nix).giubai-git ];

  options.services.bascule = {
    enable = lib.mkEnableOption "the basculed daemon (restart after an update)";
    package = lib.mkPackageOption basculePkgs "bascule" {
      pkgsText = "((import <bascule>).packagesFor pkgs)";
      extraDescription = "Daemon `basculed` and support tool `basculectl`.";
    };
    gid = mkOption {
      type = types.ints.between 1 65535;
      default = 902;
      example = 990;
      description = "GID of the `bascule` group, fixed because it is written in the mount options of the ESP (see {option}`services.bascule.boot.espAccess`). Pick a GID that no other group uses (`getent group <gid>`); the daemon logs `gid-shared` at start if another group has it.";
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
        description = "Boot loader whose default entry the daemon reads. `auto`: lanzaboote if `boot.lanzaboote.enable` is set, otherwise systemd-boot. GRUB and an XBOOTLDR partition are not supported.";
      };
      tpmCheck = mkOption {
        type = types.enum [
          "auto"
          "pcrlock"
          "none"
        ];
        default = "auto";
        example = "none";
        description = "Check, before any restart, that the TPM will still unlock the disk with the new generation. `auto`: `pcrlock` when lanzaboote measured boot is enabled (`boot.lanzaboote.measuredBoot.enable`), otherwise `none`. With systemd-boot there is no check: if the disk is bound to PCRs that change with the generation, keep {option}`services.bascule.reboot.enforce` false.";
      };
      pcrlockUnit = mkOption {
        type = types.strMatching "^[A-Za-z0-9@_.-]+\\.service$";
        default = "systemd-pcrlock-make-policy.service";
        description = "Unit that computes the systemd-pcrlock policy. With `tpmCheck = \"pcrlock\"`, the daemon reads its last result before a restart: a failed computation stops the restart.";
      };
      espPath = mkOption {
        type = types.strMatching "^/[^[:space:]]*$";
        default = config.boot.loader.efi.efiSysMountPoint;
        defaultText = lib.literalExpression "config.boot.loader.efi.efiSysMountPoint";
        example = "/efi";
        description = "Mount point of the EFI system partition, where the daemon reads the boot entries.";
      };
      checkBeforeRestart = mkOption {
        type = types.bool;
        default = true;
        description = "Check, before a restart, that the new generation can boot (kernel and initrd on the ESP, boot entry valid). Disable only for troubleshooting.";
      };
      espAccess = mkOption {
        type = types.bool;
        default = true;
        description = "Make the ESP readable (never writable) by the daemon: adds `fmask=0137,dmask=0027,gid=<gid>` after the mount options of `fileSystems.<espPath>`, which must be declared. Refused with `boot.initrd.secrets`, whose secrets would become readable. False: make the ESP readable by the `bascule` group another way.";
      };
    };

    reboot = {
      maxDeferral = mkOption {
        type = types.nullOr (duration 3600 (60 * 86400));
        default = "7d";
        example = "3d";
        description = "Delay after which an update is applied by a forced restart, counted from the first time the oldest pending generation was seen; the restart then waits for the end of active hours. `null`: never forced (only the night restart and the user's choice remain).";
      };
      warningDelay = mkOption {
        type = duration 60 14400;
        default = "15min";
        example = "30min";
        description = "Notice given to the user before any restart decided by the daemon (urgent notification with a countdown).";
      };
      activeHours = {
        enable = mkOption {
          type = types.bool;
          default = true;
          example = false;
          description = "Active hours: hours of the day during which the daemon never restarts the computer; the forced restart and the night restart wait for their end. False: none, the daemon may restart at any time once the deadline is reached (`start` and `end` must then stay `null`).";
        };
        start = mkOption {
          type = types.nullOr (types.ints.between 0 23);
          default = null;
          example = 7;
          description = "First hour (0 to 23, local time) of the active hours, set by the administrator: users cannot change them. `null` (default), together with `end`: the user of the active local session chooses them in the Updates window, starting from {option}`services.bascule.reboot.activeHours.userDefault`, within `maxLength` and `latestEnd`.";
        };
        end = mkOption {
          type = types.nullOr (types.ints.between 0 24);
          default = null;
          example = 20;
          description = "Hour (1 to 24, local time) at which the active hours set by the administrator end; the hour itself is outside them. Must be after `start` (night hours are not supported). `null` (default): see `start`.";
        };
        userDefault = {
          start = mkOption {
            type = types.ints.between 0 23;
            default = 8;
            example = 7;
            description = "First hour of the active hours until a user chooses others (when `start` and `end` are `null`); also the value restored by \"Restore the default\" in the window.";
          };
          end = mkOption {
            type = types.ints.between 1 24;
            default = 18;
            example = 19;
            description = "End of the active hours until a user chooses others (when `start` and `end` are `null`).";
          };
        };
        maxLength = mkOption {
          type = types.ints.between 1 23;
          default = 18;
          example = 12;
          description = "Longest active hours, in hours, that a user may choose, so that a restart window always remains (Windows Update uses the same limit).";
        };
        latestEnd = mkOption {
          type = types.ints.between 1 24;
          default = 22;
          example = 20;
          description = "Latest end of the active hours (hour, local time) that a user may choose. Desktops are woken up at this hour for the night restart ({option}`services.bascule.reboot.night.wakeDesktops`), so that they are never woken up inside the active hours.";
        };
      };
      allowUserSchedule = mkOption {
        type = types.bool;
        default = true;
        description = "Let the user of the active local session choose the restart time, between the end of the notice and the deadline.";
      };
      night = {
        enable = mkOption {
          type = types.bool;
          default = true;
          description = "Restart a computer at night, outside active hours, when no session blocks it (no open session, or only an idle kiosk session).";
        };
        randomDelay = mkOption {
          type = duration 0 14400;
          default = "30min";
          example = "1h";
          description = "Random delay drawn for each computer before its night restart and its wake-up, so that the computers of a fleet do not restart at the same time.";
        };
        wakeDesktops = mkOption {
          type = types.bool;
          default = true;
          description = "Wake desktops at the end of active hours when an update is pending, so that they can restart at night. Laptops are never woken up.";
        };
        kioskUser = mkOption {
          type = types.nullOr name;
          default = null;
          example = "kiosk";
          description = "Name of the auto-login account of a kiosk: an idle session of this account does not block the night restart. `null`: every session blocks it.";
        };
      };
      absenceGrace = mkOption {
        type = duration 0 86400;
        default = "4h";
        example = 0;
        description = "Grace period given after more than 24 h of sleep when the restart was already due, so that the computer does not restart as soon as the user comes back. `0`: no grace period.";
      };
      enforce = mkOption {
        type = types.bool;
        default = true;
        example = false;
        description = "Let the daemon restart the computer. False: observation mode, nothing is restarted and every restart the daemon would have made is logged (`would-reboot` event); notifications are shown as usual.";
      };
    };

    support = {
      groups = mkOption {
        type = types.listOf name;
        default = [ ];
        example = [
          "desktop-support"
          "helpdesk"
        ];
        description = "Groups whose members may extend a deadline (`basculectl extend`) and ask for a restart soon (`basculectl reboot-soon`), without a password, over SSH too. Membership of any one of them is enough; groups are resolved by NSS (local or from the directory). Prefer groups dedicated to support: a group as wide as `wheel` lets every administrator, or a compromised account, delay the fixes of the computers or restart them. Empty: nobody, not even root.";
      };
      maxExtension = mkOption {
        type = duration 0 (60 * 86400);
        default = "14d";
        example = "7d";
        description = "Longest extension after the deadline that the support may grant with `basculectl extend`.";
      };
    };

    ui = {
      enable = mkOption {
        type = types.bool;
        default = cfg.enable && config.services.desktopManager.gnome.enable;
        defaultText = lib.literalExpression "config.services.bascule.enable && config.services.desktopManager.gnome.enable";
        example = false;
        description = "Install the Updates application: notifications, status icon and window in the user sessions. Enabled by default with the daemon on a GNOME desktop. Requires {option}`services.bascule.enable`.";
      };
      package = lib.mkPackageOption basculePkgs "bascule-gtk" {
        pkgsText = "((import <bascule>).packagesFor pkgs)";
        extraDescription = "The Updates application.";
      };
      reminderInterval = mkOption {
        type = duration 300 86400;
        default = "1h";
        example = "2h";
        description = "Interval between the reminders of the last 24 hours before the restart and of the grace period.";
      };
      productName = mkOption {
        type = types.strMatching "^[[:print:]]{0,40}$";
        default = config.system.nixos.distroName;
        defaultText = lib.literalExpression "config.system.nixos.distroName";
        example = "MonOS";
        description = "Name of the system shown before its version in the window and the notifications, as in \"NixOS 2026.12\".";
      };
      alwaysShowIcon = mkOption {
        type = types.bool;
        default = false;
        example = true;
        description = "Keep the status icon in the panel when nothing is pending, with a check and \"Your computer is up to date\". False: the icon appears only while an update waits for a restart.";
      };
      lockNotifications = mkOption {
        type = types.bool;
        default = true;
        description = "Prevent users from disabling the notifications of the application (locked setting in a dconf database of the `user` profile).";
      };
    };

    release = {
      versions = mkOption {
        type = types.listOf versionType;
        default = [ ];
        example = [
          {
            version = "2026.12.21";
            notes = [
              {
                title = "Browser security fix";
                category = "security";
              }
            ];
            maxDeferral = "1d";
          }
          {
            version = "2026.12.12";
            notes = [ "Firefox 140" ];
          }
        ];
        description = "Version log of the system, newest first. To announce what's new, add a version at the top of the list: a generation built without changing the list (fix, technical update) announces nothing. The whole log may stay in the configuration: only the ${toString maxVersions} most recent versions are written in the generation. Empty: no version, the application shows the build date.";
      };
      learnMore = mkOption {
        type = types.bool;
        default = true;
        example = false;
        description = "Show the \"Learn more\" buttons. False: no link at all is written in the generation, whatever the `detailsUrl` of the versions and the `url` of the notes say.";
      };
      allowedUrlPrefixes = mkOption {
        type = types.listOf (types.strMatching "^https://[^[:space:]]+/$");
        default = [ ];
        example = [ "https://intranet.example.org/updates/" ];
        description = "Only links starting with one of these prefixes may be shown (`detailsUrl` of the versions and `url` of the notes), each an `https://` address ending with `/`. Checked here and again by the daemon. Empty: no link is allowed.";
      };
    };
  };

  config = mkMerge [
    (mkIf cfg.enable (mkMerge [
      {
        # Time zone may be set outside Nix (timedatectl): warning, not refusal
        warnings =
          lib.optional (config.time.timeZone == null)
            "services.bascule: time.timeZone is not set; without /etc/localtime, active hours are computed in UTC (event tz-fallback).";
        assertions = [
          {
            assertion = loader != null;
            message = "services.bascule: unsupported boot loader (systemd-boot or lanzaboote required, detection by bootctl).";
          }
          {
            assertion = !cfg.boot.espAccess || config.boot.initrd.secrets == { };
            message = "services.bascule.boot.espAccess: an ESP readable by the daemon would expose the secrets of boot.initrd.secrets (added to the initrds on the ESP). Remove these secrets, or set boot.espAccess = false and make the ESP readable another way.";
          }
          {
            assertion =
              loader != "systemd-boot" || (config.boot.loader.systemd-boot.xbootldrMountPoint or null) == null;
            message = "services.bascule: systemd-boot with an XBOOTLDR partition is not supported (entries and kernels outside the ESP).";
          }
          {
            assertion = lib.versionAtLeast config.systemd.package.version "262";
            message = "services.bascule: systemd 262 or later required (logind behavior and bootctl JSON output checked on 262.2).";
          }
          {
            assertion = tpmCheck != "pcrlock" || loader == "lanzaboote";
            message = "services.bascule.boot.tpmCheck = \"pcrlock\" requires lanzaboote.";
          }
          {
            assertion = lib.allUnique (map (v: v.version) versions);
            message = "services.bascule.release.versions: each version must appear once in the log.";
          }
          {
            # GNOME Shell makes links in notification bodies clickable (Util.findUrls):
            # a link in a note would bypass the allowed prefixes
            assertion = lib.all (t: builtins.match linkPattern t == null) (lib.concatMap noteTexts allNotes);
            message = "services.bascule.release.versions: no link in the titles and descriptions of the notes (web address, www., domain/path); use the url of the note or the detailsUrl of the version.";
          }
          {
            assertion = !cfg.release.learnMore || lib.all hasPrefixIn noteUrls;
            message = "services.bascule.release.versions: the url of a note must start with one of the prefixes of release.allowedUrlPrefixes.";
          }
          {
            assertion = !cfg.release.learnMore || lib.all hasPrefixIn detailsUrls;
            message = "services.bascule.release.versions: the detailsUrl of a version must start with one of the prefixes of release.allowedUrlPrefixes.";
          }
          {
            assertion = lib.all (v: v.maxDeferral == null || v.maxDeferral > cfg.reboot.warningDelay) versions;
            message = "services.bascule.release.versions: the maxDeferral of a version must be greater than reboot.warningDelay.";
          }
          {
            assertion = cfg.reboot.maxDeferral == null || cfg.reboot.warningDelay < cfg.reboot.maxDeferral;
            message = "services.bascule.reboot.warningDelay must be lower than maxDeferral.";
          }
          {
            assertion =
              (hours.start == null) == (hours.end == null) && (!hoursFixed || hours.start < hours.end);
            message = "services.bascule.reboot.activeHours: start and end together, start < end (night hours not supported).";
          }
          {
            assertion = hours.enable || !hoursFixed;
            message = "services.bascule.reboot.activeHours: start and end must stay null when enable is false.";
          }
          {
            assertion =
              !hoursUser
              || (
                hours.userDefault.start < hours.userDefault.end
                && hours.userDefault.end - hours.userDefault.start <= hours.maxLength
                && hours.userDefault.end <= hours.latestEnd
              );
            message = "services.bascule.reboot.activeHours.userDefault: start before end, at most maxLength hours, ending at latestEnd at the latest.";
          }
        ];

        # Release file of the generation (read by the daemon in the store)
        environment.etc."bascule/release.json".source = releaseJson;
        # Daemon settings: a single file, generated from the typed options
        environment.etc."bascule/config.json".source = configJson;

        environment.systemPackages = [ cfg.package ];
        services.dbus.packages = [ cfg.package ];
        security.polkit.enable = true;

        # Event catalogs, English and French (journalctl -x): the systemd of nixpkgs only reads its
        # own directory and /usr/local/lib/systemd/catalog (not /etc, checked in CI); links
        # created there, then the database is rebuilt.
        systemd.tmpfiles.rules = map (
          f: "L+ /usr/local/lib/systemd/catalog/${f} - - - - ${cfg.package}/lib/systemd/catalog/${f}"
        ) catalogs;
        systemd.services.bascule-catalog = {
          description = "Event catalog of Bascule (journalctl -x)";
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
          description = "Bascule daemon";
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
              throw "services.bascule.boot.espAccess: fileSystems.\"${cfg.boot.espPath}\" (the ESP) must be declared, or set boot.espAccess = false and make the ESP readable another way."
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
                        action.lookup("unit") == "bascule-wake.timer" &&
                        (action.lookup("verb") == "start" || action.lookup("verb") == "stop")) {
                      return polkit.Result.YES;
                    }
        ''
        + ''
          
                      return polkit.Result.NOT_HANDLED;
                    });
        ''
        + optionalString (cfg.support.groups != [ ]) ''
          
                    polkit.addRule(function (action, subject) {
                      if (action.id == "fr.giubai.bascule.manage" &&
                          ${builtins.toJSON cfg.support.groups}.some(function (group) {
                            return subject.isInGroup(group);
                          })) {
                        return polkit.Result.YES;
                      }
                      return polkit.Result.NOT_HANDLED;
                    });
        '';

        systemd.services.basculed = {
          description = "Restart after a system update";
          wantedBy = [ "multi-user.target" ];
          after = [
            "dbus.service"
            "systemd-logind.service"
          ];
          restartTriggers = [ configJson ];
          startLimitIntervalSec = 0;
          environment = {
            BASCULE_BOOTCTL = "${config.systemd.package}/bin/bootctl";
          };
          serviceConfig = {
            Type = "dbus";
            BusName = "fr.giubai.Bascule1";
            User = user;
            Group = user;
            ExecStart = "${cfg.package}/libexec/basculed";
            WorkingDirectory = "/";
            Restart = "always";
            RestartSec = 5;
            RestartSteps = 10;
            RestartMaxDelaySec = "10min";
            WatchdogSec = "2min";
            NotifyAccess = "main";

            StateDirectory = "bascule";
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
            SyslogIdentifier = "basculed";
          };
        };
      }

      # Static timer (no wantedBy), started and stopped by the daemon when an update is pending
      # on a desktop. It wakes the computer up; its service does nothing: the night restart is
      # decided by the daemon (§3.7, §3.13).
      (mkIf wakeEnabled {
        systemd.timers.bascule-wake = {
          description = "Desktop wake-up for the night restart after an update";
          timerConfig = {
            OnCalendar = "*-*-* ${lib.fixedWidthNumber 2 wakeHour}:00:00";
            RandomizedDelaySec = cfg.reboot.night.randomDelay;
            WakeSystem = true;
            Persistent = false;
            AccuracySec = "1min";
          };
        };
        systemd.services.bascule-wake = {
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
            message = "services.bascule.ui.enable requires services.bascule.enable.";
          }
          {
            assertion = lib.versionAtLeast pkgs.libadwaita.version "1.5";
            message = "services.bascule.ui: libadwaita 1.5 or later required (Adw.Dialog).";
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
              settings."org/gnome/desktop/notifications/application/fr-giubai-bascule" = {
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
