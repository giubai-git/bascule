# Typical configurations

Examples for the NixOS module `services.bascule`, to copy and adapt. Each one is a complete module; durations take seconds or strings such as `"7d"` or `"1h30min"`. Every option is described in the option documentation and in [the specification](specification/packaging.md#6-standalone-nixos-module-servicesbascule).

## Pilot: observe before enforcing

The daemon follows the updates and notifies the users, but never restarts: each restart it would have made is logged as a `would-reboot` event (`journalctl -u basculed`).

```nix
{
  services.bascule = {
    enable = true;
    reboot.enforce = false;
  };
}
```

On a GNOME desktop, the Updates application is installed too (`ui.enable` follows `services.desktopManager.gnome.enable`).

## Office desktops

Restart forced one week after the update, never during working hours; desktops are woken up so that they restart at night. The active hours are 8:00 – 18:00 until each user moves them from the Updates window, within 12 hours ending by 20:00 (desktops are then woken up at 20:00). The support team can extend a deadline by up to two weeks.

```nix
{
  services.bascule = {
    enable = true;
    reboot = {
      maxDeferral = "7d";
      warningDelay = "15min";
      activeHours = {
        userDefault = {
          start = 8;
          end = 18;
        };
        maxLength = 12;
        latestEnd = 20;
      };
      night = {
        randomDelay = "1h";
        wakeDesktops = true;
      };
    };
    support = {
      groups = [ "desktop-support" ];
      maxExtension = "14d";
    };
    ui = {
      alwaysShowIcon = true;
      lockNotifications = true;
    };
  };
}
```

## Kiosk with automatic login

The idle session of the kiosk account does not block the night restart; the opening hours are imposed as active hours, and no user can choose the restart time.

```nix
{
  services.bascule = {
    enable = true;
    reboot = {
      maxDeferral = "2d";
      allowUserSchedule = false;
      activeHours = {
        start = 7;
        end = 20;
      };
      night.kioskUser = "kiosk";
    };
  };
}
```

## Security update

Announce what's new and shorten the deadline. Each release adds a version at the top of `versions`; earlier versions can stay in the list: only those the computer has not booted yet are announced.

```nix
{
  services.bascule = {
    enable = true;
    release = {
      allowedUrlPrefixes = [ "https://intranet.example.org/updates/" ];
      versions = [
        {
          version = "2026.12.2";
          maxDeferral = "1d";
          detailsUrl = "https://intranet.example.org/updates/2026.12.2/";
          notes = [
            {
              title = "Browser security fix";
              description = "Fixes a flaw that a web page could use. Restart today.";
              category = "security";
            }
          ];
        }
        {
          version = "2026.12.1";
          notes = [ "New wallpaper." ];
        }
      ];
    };
  };
}
```

## Daemon only, no forced restart

For a computer without a desktop, or where the application is not wanted: restarts happen only at night or when an administrator asks (`basculectl reboot-soon`).

```nix
{
  services.bascule = {
    enable = true;
    ui.enable = false;
    reboot.maxDeferral = null;
    support.groups = [ "server-support" ];
  };
}
```

## Disk unlocked by the TPM

With lanzaboote and measured boot (`boot.lanzaboote.measuredBoot.enable`), the daemon checks the systemd-pcrlock policy before each restart (`boot.tpmCheck = "auto"`, the default). With systemd-boot and a disk bound to PCRs that change with each generation, there is no such check: keep `reboot.enforce = false`.
