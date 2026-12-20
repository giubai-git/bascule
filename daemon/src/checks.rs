// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Bootability check (§3.10) and check of the daemon GID (§3.1).

use std::path::Path;

use crate::detect::{self, BootTarget};
use crate::settings::{BootLoader, Settings};

/// Result of the bootability check of the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BootCheck {
    /// The target can boot.
    pub(crate) ok: bool,
    /// Why it cannot (empty when it can), as logged in `boot-check-failed`.
    pub(crate) reason: String,
}

/// State of the check published on D-Bus (`BootCheck` property).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckState {
    /// Nothing pending.
    Unknown,
    /// The target can boot.
    Ok,
    /// The bootability check failed (restart suspended until it passes).
    Failed,
    /// Booting into the target failed after a restart by the daemon: restart suspended.
    TargetBootFailed,
}

impl CheckState {
    /// Value of the `BootCheck` property.
    #[must_use]
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            CheckState::Unknown => "unknown",
            CheckState::Ok => "ok",
            CheckState::Failed => "failed",
            CheckState::TargetBootFailed => "target-boot-failed",
        }
    }
}

impl BootCheck {
    /// Check passed.
    #[must_use]
    pub(crate) fn ok() -> Self {
        BootCheck { ok: true, reason: String::new() }
    }
    /// Check failed for `reason`.
    pub(crate) fn failed(reason: impl Into<String>) -> Self {
        BootCheck { ok: false, reason: reason.into() }
    }
}

/// Other local groups holding the daemon GID (empty if none).
///
/// The GID is used in the ESP mount options: another group with this GID could read the
/// ESP. Only `/etc/group` is read (no NSS enumeration); the check does not apply if the
/// daemon group is not listed there with this GID (tests, other installation).
#[must_use]
pub(crate) fn gid_shared(gid: u32, name: &str, group_file: &str) -> Vec<String> {
    let Ok(text) = std::fs::read(group_file) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&text);
    let mut same: Vec<String> = text
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .filter(|f| f.len() >= 4 && f[2].trim() == gid.to_string())
        .map(|f| f[0].to_owned())
        .collect();
    if !same.iter().any(|n| n == name) {
        return Vec::new();
    }
    same.retain(|n| n != name);
    same.sort();
    same.dedup();
    same
}

fn mtime(path: &str) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Image or entry, kernel and initrd present; TPM policy up to date.
///
/// Kernel and initrd read from the image (lanzaboote) or from the type 1 entry (systemd-boot).
/// `unit_result`: result of the last run of the unit that computes the pcrlock policy.
#[must_use]
pub(crate) fn boot_check(target: &BootTarget, s: &Settings, unit_result: &str) -> BootCheck {
    if target.image.is_empty() || !Path::new(&target.image).is_file() {
        return BootCheck::failed("image");
    }
    let files = match s.boot_loader {
        BootLoader::Lanzaboote => detect::lanzaboote_files(&target.image, &s.esp_path, ""),
        BootLoader::SystemdBoot => detect::systemd_boot_files(target, &s.esp_path),
    };
    match files {
        Ok(files) if files.iter().all(|f| Path::new(f).is_file()) => {}
        Ok(_) => return BootCheck::failed("kernel-initrd"),
        Err(e) => return BootCheck::failed(format!("kernel-initrd: {e}")),
    }
    if s.pcrlock_check() {
        let found = match detect::pcrlock_component(&target.image, &s.pcrlock_dir) {
            Ok(f) => f,
            Err(e) => return BootCheck::failed(format!("tpm-policy: {e}")),
        };
        let Some(component) = mtime(&found).filter(|_| Path::new(&found).is_file()) else {
            return BootCheck::failed("tpm-policy: missing component");
        };
        match mtime(&s.pcrlock_policy) {
            None => return BootCheck::failed("tpm-policy: missing policy"),
            Some(policy) if policy < component => {
                return BootCheck::failed("tpm-policy: policy older than the component");
            }
            Some(_) => {}
        }
        if unit_result != "success" {
            return BootCheck::failed("tpm-policy: policy computation failed");
        }
    }
    BootCheck::ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::tests::{SYS, make_pe};
    use crate::settings::TpmCheck;

    fn entry(esp: &Path, linux: &str) -> BootTarget {
        let e = esp.join("loader/entries/nixos-generation-3.conf");
        std::fs::create_dir_all(e.parent().unwrap()).unwrap();
        std::fs::write(&e, "title NixOS\n").unwrap();
        BootTarget {
            system: SYS.into(),
            image: e.to_string_lossy().into(),
            linux: linux.into(),
            initrd: vec!["/EFI/nixos/i.efi".into()],
        }
    }

    fn settings(esp: &Path, boot_loader: BootLoader, tpm_check: TpmCheck) -> Settings {
        Settings { esp_path: esp.to_string_lossy().into(), boot_loader, tpm_check, ..Settings::default() }
    }

    fn check(t: &BootTarget, esp: &Path, tpm: TpmCheck) -> BootCheck {
        boot_check(t, &settings(esp, BootLoader::SystemdBoot, tpm), "success")
    }

    #[test]
    fn systemd_boot() {
        let dir = tempfile::tempdir().unwrap();
        let esp = dir.path().join("boot");
        std::fs::create_dir_all(esp.join("EFI/nixos")).unwrap();
        std::fs::write(esp.join("EFI/nixos/k.efi"), b"k").unwrap();
        assert_eq!(check(&entry(&esp, "/EFI/nixos/k.efi"), &esp, TpmCheck::None), BootCheck::failed("kernel-initrd"));
        std::fs::write(esp.join("EFI/nixos/i.efi"), b"i").unwrap();
        assert!(check(&entry(&esp, "/EFI/nixos/k.efi"), &esp, TpmCheck::None).ok);
        // pcrlock ignored with systemd-boot (components written by lanzaboote only)
        assert!(check(&entry(&esp, "/EFI/nixos/k.efi"), &esp, TpmCheck::Pcrlock).ok);
        assert!(check(&entry(&esp, ""), &esp, TpmCheck::None).reason.starts_with("kernel-initrd"));
        let absent =
            BootTarget { image: esp.join("loader/entries/missing.conf").to_string_lossy().into(), ..entry(&esp, "/k") };
        assert_eq!(check(&absent, &esp, TpmCheck::None), BootCheck::failed("image"));
    }

    #[test]
    fn lanzaboote_and_pcrlock() {
        let dir = tempfile::tempdir().unwrap();
        let esp = dir.path().join("boot");
        std::fs::create_dir_all(esp.join("EFI/Linux")).unwrap();
        std::fs::create_dir_all(esp.join("EFI/nixos")).unwrap();
        let img = esp.join("EFI/Linux/nixos-generation-12-abc.efi");
        make_pe(&img, &[(".linux", b"\\EFI\\nixos\\k.efi"), (".initrd", b"\\EFI\\nixos\\i.efi")]);
        std::fs::write(esp.join("EFI/nixos/k.efi"), b"k").unwrap();
        std::fs::write(esp.join("EFI/nixos/i.efi"), b"i").unwrap();
        let t = BootTarget { system: SYS.into(), image: img.to_string_lossy().into(), ..Default::default() };
        let pdir = dir.path().join("pcrlock.d");
        let policy = dir.path().join("pcrlock.json");
        let pcrlock = Settings {
            pcrlock_dir: pdir.to_string_lossy().into(),
            pcrlock_policy: policy.to_string_lossy().into(),
            ..settings(&esp, BootLoader::Lanzaboote, TpmCheck::Pcrlock)
        };
        let run = |result: &str| boot_check(&t, &pcrlock, result);
        assert!(boot_check(&t, &settings(&esp, BootLoader::Lanzaboote, TpmCheck::None), "").ok);
        assert_eq!(run("success"), BootCheck::failed("tpm-policy: missing component"));
        std::fs::create_dir_all(pdir.join(detect::PCRLOCK_SUBDIR)).unwrap();
        std::fs::write(pdir.join(detect::PCRLOCK_SUBDIR).join("12.pcrlock"), b"{}").unwrap();
        assert_eq!(run("success"), BootCheck::failed("tpm-policy: missing policy"));
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&policy, b"{}").unwrap();
        assert!(run("success").ok);
        assert_eq!(run("failed"), BootCheck::failed("tpm-policy: policy computation failed"));
    }

    #[test]
    fn shared_gid() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("group");
        std::fs::write(&f, "root:x:0:\nbascule:x:902:\nother:x:902:\nwheel:x:1:\n").unwrap();
        assert_eq!(gid_shared(902, "bascule", f.to_str().unwrap()), ["other"]);
        std::fs::write(&f, "root:x:0:\nbascule:x:902:\n").unwrap();
        assert_eq!(gid_shared(902, "bascule", f.to_str().unwrap()), Vec::<String>::new());
        // daemon group not listed with this GID (tests, other installation): does not apply
        assert_eq!(gid_shared(0, "bascule", f.to_str().unwrap()), Vec::<String>::new());
    }
}
