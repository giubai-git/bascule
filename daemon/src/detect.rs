// SPDX-FileCopyrightText: 2026 Anthony Bailly
//
// SPDX-License-Identifier: GPL-3.0-or-later

//! Target detection (default boot loader entry) and bounded reading of images (§3.2, §3.10).
//!
//! `bootctl` is started by the loop (asynchronous subprocess); this module only does
//! bounded parsing, testable on real data.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

/// Nix store: every generation lives there.
pub(crate) const STORE: &str = "/nix/store";
/// Larger images are refused without reading.
pub(crate) const MAX_IMAGE_BYTES: u64 = 512 * 1024 * 1024;
/// Largest section read from an image.
pub(crate) const MAX_SECTION_BYTES: u64 = 64 * 1024;

static INIT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|\s)init=(/nix/store/[0-9a-z]{32}-nixos-system-[^/\s]+/init)(?:\s|$)").expect("pattern")
});
static SYSTEM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/nix/store/[0-9a-z]{32}-nixos-system-[^/]+$").expect("pattern"));
// Name of the lanzaboote images (rust/tool/systemd/src/install.rs, stub_name()).
static IMAGE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^nixos-generation-(\d+)(?:-specialisation-([^/]+?))?-[0-9a-z]+(?:\+\d+(?:-\d+)?)?\.efi$")
        .expect("pattern")
});

// Sections of the lanzaboote boot stub (rust/tool/shared/src/pe.rs): UTF-8 paths of the
// kernel and the initrd, relative to the ESP, in UEFI form ("\EFI\nixos\….efi").
/// Section of the lanzaboote stub holding the kernel path.
pub(crate) const LANZABOOTE_KERNEL_SECTION: &str = ".linux";
/// Section of the lanzaboote stub holding the initrd path.
pub(crate) const LANZABOOTE_INITRD_SECTION: &str = ".initrd";
// pcrlock components (rust/tool/systemd/src/pcrlock.rs).
/// Directory of the pcrlock components written by lanzaboote.
pub(crate) const PCRLOCK_SUBDIR: &str = "635-lanzaboote.pcrlock.d";

/// Missing or invalid boot loader information (event detect-failed / invalid-target).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DetectError(String);

impl std::fmt::Display for DetectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DetectError {}

fn err<T>(msg: impl Into<String>) -> Result<T, DetectError> {
    Err(DetectError(msg.into()))
}

/// Generation of the default boot entry and the files it boots.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BootTarget {
    /// Generation identifier: path of the system in the store.
    pub(crate) system: String,
    /// Path of the image (lanzaboote) or of the entry file (systemd-boot) on the ESP.
    pub(crate) image: String,
    /// systemd-boot (type 1 entry): kernel, path relative to the ESP.
    pub(crate) linux: String,
    /// systemd-boot (type 1 entry): initrd, paths relative to the ESP.
    pub(crate) initrd: Vec<String>,
}

/// Generation booted by a kernel command line (`init=`).
///
/// # Errors
///
/// `init=` missing from the command line.
pub(crate) fn system_from_cmdline(cmdline: &str) -> Result<String, DetectError> {
    let Some(m) = INIT_RE.captures(cmdline) else {
        return err("init= missing");
    };
    let init = &m[1];
    Ok(init[..init.len() - "/init".len()].to_owned())
}

/// The system must exist and its real path stay under the store.
///
/// # Errors
///
/// Path refused, or not a generation in the store.
pub(crate) fn validate_system(path: &str, root: &str) -> Result<String, DetectError> {
    if !SYSTEM_RE.is_match(path) {
        return err(format!("path refused: {path:?}"));
    }
    let real = std::fs::canonicalize(format!("{root}{path}"));
    match real {
        Ok(r) if r.starts_with(format!("{root}{STORE}")) && r.is_dir() => Ok(path.to_owned()),
        _ => err(format!("generation missing or outside the store: {path:?}")),
    }
}

/// Default entry in the output of `bootctl list --json=short`.
///
/// # Errors
///
/// Unreadable output, or not exactly one default entry.
pub(crate) fn parse_bootctl(output: &str) -> Result<Map<String, Value>, DetectError> {
    let entries: Value =
        serde_json::from_str(output).map_err(|e| DetectError(format!("unreadable bootctl output: {e}")))?;
    let Value::Array(entries) = entries else {
        return err("unexpected bootctl output");
    };
    let mut defaults: Vec<Map<String, Value>> = entries
        .into_iter()
        .filter_map(|e| match e {
            Value::Object(m) if m.get("isDefault") == Some(&Value::Bool(true)) => Some(m),
            _ => None,
        })
        .collect();
    if defaults.len() != 1 {
        return err(format!("{} default entries", defaults.len()));
    }
    Ok(defaults.remove(0))
}

fn str_field<'a>(entry: &'a Map<String, Value>, key: &str) -> &'a str {
    entry.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Generation and files of a `bootctl` entry, image path checked before any read.
///
/// # Errors
///
/// Image outside the ESP, unreadable command line, or invalid generation.
pub(crate) fn target_from_entry(entry: &Map<String, Value>, esp: &str, root: &str) -> Result<BootTarget, DetectError> {
    let image = str_field(entry, "path").to_owned();
    if !image.is_empty() {
        check_image_path(&image, esp, root)?; // before any read of the image
    }
    let mut options = str_field(entry, "options").to_owned();
    if !options.contains("init=") && !image.is_empty() {
        // Unified image without stored options: command line read from the image
        let sections = read_pe_sections(&format!("{root}{image}"), &[".cmdline"])?;
        options = decode_section(sections.get(".cmdline").map(Vec::as_slice).unwrap_or_default());
    }
    let system = validate_system(&system_from_cmdline(&options)?, root)?;
    let initrd = match entry.get("initrd") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    Ok(BootTarget { system, image, linux: str_field(entry, "linux").to_owned(), initrd })
}

/// Image of the entry under the ESP: absolute path without `.` or `..` components, and real
/// path (links resolved) still under the ESP. A missing image passes: the bootability check
/// reports it afterwards.
///
/// # Errors
///
/// Image outside the ESP, or ESP unreadable.
pub(crate) fn check_image_path(image: &str, esp: &str, root: &str) -> Result<(), DetectError> {
    let outside = || err(format!("image outside the ESP: {image:?}"));
    let Some(rel) = image.strip_prefix(&format!("{esp}/")) else {
        return outside();
    };
    if rel.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return outside();
    }
    if let Ok(real) = std::fs::canonicalize(format!("{root}{image}")) {
        let esp_real =
            std::fs::canonicalize(format!("{root}{esp}")).map_err(|_| DetectError("unreadable ESP".into()))?;
        if !real.starts_with(&esp_real) {
            return outside();
        }
    }
    Ok(())
}

/// Content of a file of a generation (`relative` to the system path), at most `limit` bytes.
///
/// Read only if its real path (links resolved) is a regular file in the store (§3.2): a link
/// leaving the store, a directory, a FIFO or a device is never opened, so that a generation
/// cannot make the loop read elsewhere or wait on a pipe.
#[must_use]
pub(crate) fn read_store_file(system: &str, relative: &str, limit: u64, root: &str) -> Option<Vec<u8>> {
    let real = std::fs::canonicalize(format!("{root}{system}/{relative}")).ok()?;
    if !real.starts_with(format!("{root}{STORE}")) || !real.is_file() {
        return None;
    }
    crate::state::read_bytes(real, limit)
}

/// Booted generation, from `/run/booted-system`.
///
/// # Errors
///
/// The booted system is not a generation in the store.
pub(crate) fn booted_system(path: &str) -> Result<String, DetectError> {
    let real = std::fs::canonicalize(path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    if !SYSTEM_RE.is_match(&real) {
        return err(format!("unexpected booted system: {real:?}"));
    }
    Ok(real)
}

// ---------------------------------------------------------------- bounded PE reading

fn u16_at(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Content of a few sections of a PE image (read only, bounded).
///
/// Only the header, the section table and the requested sections (64 KiB at most each)
/// are read; an image larger than 512 MiB is refused without reading.
///
/// # Errors
///
/// Image missing, too large or malformed.
pub(crate) fn read_pe_sections(path: &str, names: &[&str]) -> Result<HashMap<String, Vec<u8>>, DetectError> {
    let size = std::fs::metadata(path).map_err(|_| DetectError(format!("missing image: {path}")))?.len();
    if size > MAX_IMAGE_BYTES {
        return err("image too large");
    }
    let f = File::open(path).map_err(|_| DetectError(format!("missing image: {path}")))?;
    pe_sections(f, size, names)
}

/// Sections `names` of a PE image of `size` bytes read from `f` (file, or bytes for the fuzzer).
///
/// # Errors
///
/// Not a PE image, or a truncated or inconsistent one.
pub(crate) fn pe_sections(
    mut f: impl Read + Seek,
    size: u64,
    names: &[&str],
) -> Result<HashMap<String, Vec<u8>>, DetectError> {
    let invalid = |what: &str| DetectError(format!("invalid PE image ({what})"));
    let mut read_at = |off: u64, len: usize| -> Result<Vec<u8>, DetectError> {
        let mut buf = vec![0u8; len];
        f.seek(SeekFrom::Start(off)).and_then(|_| f.read_exact(&mut buf)).map_err(|_| invalid("truncated"))?;
        Ok(buf)
    };
    let dos = read_at(0, 64)?;
    if &dos[..2] != b"MZ" {
        return Err(invalid("MZ"));
    }
    let pe_off = u64::from(u32_at(&dos, 0x3C));
    if pe_off > 4096 {
        return Err(invalid("offset"));
    }
    let hdr = read_at(pe_off, 24)?;
    if &hdr[..4] != b"PE\0\0" {
        return Err(invalid("PE"));
    }
    let nsections = usize::from(u16_at(&hdr, 6));
    let opt_size = u64::from(u16_at(&hdr, 20));
    if nsections > 96 {
        return Err(invalid("sections"));
    }
    let table = read_at(pe_off + 24 + opt_size, 40 * nsections)?;
    let mut out = HashMap::new();
    for raw in table.as_chunks::<40>().0 {
        let name_len = raw[..8].iter().position(|&b| b == 0).unwrap_or(8);
        let Ok(name) = std::str::from_utf8(&raw[..name_len]) else {
            continue;
        };
        if !names.contains(&name) {
            continue;
        }
        let (vsize, rsize, rptr) = (u64::from(u32_at(raw, 8)), u64::from(u32_at(raw, 16)), u64::from(u32_at(raw, 20)));
        let length = if vsize == 0 { rsize } else { vsize }.min(rsize);
        if length > MAX_SECTION_BYTES || rptr + length > size {
            return err(format!("invalid section {name:?}"));
        }
        let length = usize::try_from(length).map_err(|_| invalid("size"))?;
        out.insert(name.to_owned(), read_at(rptr, length)?);
    }
    Ok(out)
}

/// Text of a section: UTF-8, or UTF-16 LE (UEFI strings), without trailing NULs.
#[must_use]
pub(crate) fn decode_section(data: &[u8]) -> String {
    let text = if data.len() >= 2 && data[1] == 0 && data[0] != 0 {
        let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(data).into_owned()
    };
    text.split('\0').next().unwrap_or("").trim().to_owned()
}

/// "\EFI\nixos\x.efi" -> "/boot/EFI/nixos/x.efi", never leaving the ESP.
///
/// # Errors
///
/// Path empty or leaving the ESP.
pub(crate) fn esp_path_from_uefi(path: &str, esp: &str) -> Result<String, DetectError> {
    let rel = path.replace('\\', "/");
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() || parts.iter().any(|p| *p == "." || *p == "..") {
        return err(format!("invalid ESP path: {path:?}"));
    }
    Ok(format!("{esp}/{}", parts.join("/")))
}

/// Paths of the kernel and initrd referenced by the lanzaboote stub.
///
/// # Errors
///
/// Image unreadable or without the two sections.
pub(crate) fn lanzaboote_files(image: &str, esp: &str, root: &str) -> Result<Vec<String>, DetectError> {
    let sections =
        read_pe_sections(&format!("{root}{image}"), &[LANZABOOTE_KERNEL_SECTION, LANZABOOTE_INITRD_SECTION])?;
    [LANZABOOTE_KERNEL_SECTION, LANZABOOTE_INITRD_SECTION]
        .iter()
        .map(|name| match sections.get(*name) {
            Some(data) => esp_path_from_uefi(&decode_section(data), esp),
            None => err(format!("section {name} missing from the image")),
        })
        .collect()
}

/// Kernel and initrd of a systemd-boot type 1 entry (paths from the bootctl output).
///
/// # Errors
///
/// Entry without a kernel, or a path leaving the ESP.
pub(crate) fn systemd_boot_files(target: &BootTarget, esp: &str) -> Result<Vec<String>, DetectError> {
    if target.linux.is_empty() {
        return err("kernel missing from the entry");
    }
    std::iter::once(&target.linux).chain(&target.initrd).map(|p| esp_path_from_uefi(p, esp)).collect()
}

/// pcrlock component written by lanzaboote for the image of a generation.
///
/// # Errors
///
/// Image name not written by lanzaboote.
pub(crate) fn pcrlock_component(image: &str, pcrlock_dir: &str) -> Result<String, DetectError> {
    let base = Path::new(image).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(m) = IMAGE_RE.captures(&base) else {
        return err(format!("unexpected image name: {base:?}"));
    };
    let tag = match m.get(2) {
        Some(spec) => format!("{}-{}", &m[1], spec.as_str()),
        None => m[1].to_owned(),
    };
    Ok(format!("{pcrlock_dir}/{PCRLOCK_SUBDIR}/{tag}.pcrlock"))
}

/// Helpers shared with the tests of other modules.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Fake generation used by the tests.
    pub(crate) const SYS: &str = "/nix/store/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa-nixos-system-test-26.11";

    /// Minimal PE image with the given sections.
    // Small test image: every size fits in the PE fields
    /// # Panics
    ///
    /// On a write error (test helper).
    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn make_pe(path: &Path, sections: &[(&str, &[u8])]) {
        let pe_off = 64usize;
        let table_off = pe_off + 24;
        let mut data_off = table_off + 40 * sections.len();
        let mut out = vec![0u8; data_off];
        out[..2].copy_from_slice(b"MZ");
        out[0x3C..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
        out[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
        out[pe_off + 6..pe_off + 8].copy_from_slice(&(sections.len() as u16).to_le_bytes());
        for (k, (name, content)) in sections.iter().enumerate() {
            let e = table_off + 40 * k;
            out[e..e + name.len()].copy_from_slice(name.as_bytes());
            out[e + 8..e + 12].copy_from_slice(&(content.len() as u32).to_le_bytes());
            out[e + 16..e + 20].copy_from_slice(&(content.len() as u32).to_le_bytes());
            out[e + 20..e + 24].copy_from_slice(&(data_off as u32).to_le_bytes());
            data_off += content.len();
        }
        for (_, content) in sections {
            out.extend_from_slice(content);
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn image_outside_esp_refused_before_reading() {
        let root = root_with_system();
        let r = root.path().to_str().unwrap();
        std::fs::create_dir_all(format!("{r}/boot/EFI/Linux")).unwrap();
        std::fs::create_dir_all(format!("{r}/etc")).unwrap();
        std::fs::write(format!("{r}/etc/secret"), b"MZ").unwrap();
        for bad in ["/boot/../etc/secret", "/boot/EFI/./x.efi", "/boot//x.efi", "/etc/secret", "/bootx/a.efi"] {
            assert!(check_image_path(bad, "/boot", r).is_err(), "{bad}");
        }
        // Symbolic link from the ESP to the outside: refused
        std::os::unix::fs::symlink(format!("{r}/etc/secret"), format!("{r}/boot/EFI/Linux/lien.efi")).unwrap();
        assert!(check_image_path("/boot/EFI/Linux/lien.efi", "/boot", r).is_err());
        // Without init=: no read of an image outside the ESP
        let entry = serde_json::json!({"isDefault": true, "path": "/boot/../etc/secret", "options": ""});
        let e = target_from_entry(entry.as_object().unwrap(), "/boot", r).unwrap_err();
        assert!(e.0.contains("outside the ESP"), "{}", e.0);
        // Missing image under the ESP: accepted (the bootability check reports it)
        assert!(check_image_path("/boot/EFI/Linux/missing.efi", "/boot", r).is_ok());
    }

    fn root_with_system() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(format!("{}{SYS}", root.path().display())).unwrap();
        root
    }

    #[test]
    fn store_files_read_only_inside_the_store() {
        let root = root_with_system();
        let r = root.path().to_str().unwrap();
        let etc = format!("{r}{SYS}/etc");
        std::fs::create_dir_all(format!("{etc}/bascule")).unwrap();
        std::fs::create_dir_all(format!("{r}/etc")).unwrap();
        std::fs::write(format!("{etc}/bascule/release.json"), b"{}").unwrap();
        assert_eq!(read_store_file(SYS, "etc/bascule/release.json", 1024, r).as_deref(), Some(&b"{}"[..]));
        assert_eq!(read_store_file(SYS, "etc/bascule/release.json", 1, r), None); // beyond the limit
        // Link leaving the store, directory, missing file: never read
        std::fs::write(format!("{r}/etc/secret"), b"{}").unwrap();
        std::os::unix::fs::symlink(format!("{r}/etc/secret"), format!("{etc}/outside.json")).unwrap();
        for relative in ["etc/outside.json", "etc/bascule", "etc/missing.json"] {
            assert_eq!(read_store_file(SYS, relative, 1024, r), None, "{relative}");
        }
        // Link to another file of the store: read (generations are links into the store)
        std::os::unix::fs::symlink(format!("{etc}/bascule/release.json"), format!("{etc}/inside.json")).unwrap();
        assert!(read_store_file(SYS, "etc/inside.json", 1024, r).is_some());
    }

    #[test]
    fn default_entry_and_validation() {
        let root = root_with_system();
        let r = root.path().to_str().unwrap();
        let out = serde_json::json!([
            {"isDefault": false, "options": "init=/nix/store/x/init"},
            {"isDefault": true, "id": "g2", "path": "/boot/EFI/Linux/g2.efi", "options": format!("quiet init={SYS}/init")},
        ])
        .to_string();
        let t = target_from_entry(&parse_bootctl(&out).unwrap(), "/boot", r).unwrap();
        assert_eq!(t.system, SYS);
        assert!(parse_bootctl("[]").is_err());
        assert!(parse_bootctl("not json").is_err());
        assert!(system_from_cmdline("init=/nix/store/court-nixos-system-x/init").is_err());
        let ailleurs =
            serde_json::json!({"isDefault": true, "path": "/autre/x.efi", "options": format!("init={SYS}/init")});
        assert!(target_from_entry(ailleurs.as_object().unwrap(), "/boot", r).is_err());
        let absent = "init=/nix/store/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-nixos-system-x/init";
        assert!(target_from_entry(serde_json::json!({"options": absent}).as_object().unwrap(), "/boot", r).is_err());
    }

    #[test]
    fn command_line_read_from_image() {
        let root = root_with_system();
        let esp = root.path().join("boot/EFI/Linux");
        std::fs::create_dir_all(&esp).unwrap();
        let cmdline: Vec<u8> = format!("init={SYS}/init quiet\0").encode_utf16().flat_map(u16::to_le_bytes).collect();
        make_pe(&esp.join("g.efi"), &[(".cmdline", &cmdline)]);
        let entry = serde_json::json!({"isDefault": true, "path": "/boot/EFI/Linux/g.efi"});
        let t = target_from_entry(entry.as_object().unwrap(), "/boot", root.path().to_str().unwrap()).unwrap();
        assert_eq!(t.system, SYS);
    }

    #[test]
    fn lanzaboote_sections_and_paths() {
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("nixos-generation-12-abc.efi");
        make_pe(&img, &[(".linux", b"\\EFI\\nixos\\k.efi\0"), (".initrd", b"\\EFI\\nixos\\i.efi")]);
        let files = lanzaboote_files(img.to_str().unwrap(), "/boot", "").unwrap();
        assert_eq!(files, ["/boot/EFI/nixos/k.efi", "/boot/EFI/nixos/i.efi"]);
        make_pe(&img, &[(".linux", b"\\EFI\\..\\..\\etc\\shadow"), (".initrd", b"x")]);
        assert!(lanzaboote_files(img.to_str().unwrap(), "/boot", "").is_err());
        make_pe(&img, &[(".linux", b"x")]);
        assert!(lanzaboote_files(img.to_str().unwrap(), "/boot", "").is_err());
        std::fs::write(&img, b"not an image").unwrap();
        assert!(read_pe_sections(img.to_str().unwrap(), &[".linux"]).is_err());
    }

    #[test]
    fn pcrlock_component_name() {
        assert_eq!(
            pcrlock_component("/boot/EFI/Linux/nixos-generation-12-abc123.efi", "/p").unwrap(),
            "/p/635-lanzaboote.pcrlock.d/12.pcrlock"
        );
        assert_eq!(
            pcrlock_component("/boot/EFI/Linux/nixos-generation-3-specialisation-jour-abc.efi", "/p").unwrap(),
            "/p/635-lanzaboote.pcrlock.d/3-jour.pcrlock"
        );
        assert!(pcrlock_component("/boot/other.efi", "/p").is_err());
    }

    #[test]
    fn systemd_boot_entry() {
        let root = root_with_system();
        let entry = serde_json::json!({"isDefault": true, "id": "nixos-generation-7.conf", "type": "type1",
            "path": "/boot/loader/entries/nixos-generation-7.conf", "options": format!("init={SYS}/init quiet"),
            "linux": "/EFI/nixos/k-bzImage.efi", "initrd": ["/EFI/nixos/i-initrd.efi"]});
        let t = target_from_entry(entry.as_object().unwrap(), "/boot", root.path().to_str().unwrap()).unwrap();
        assert_eq!(t.linux, "/EFI/nixos/k-bzImage.efi");
        assert_eq!(
            systemd_boot_files(&t, "/boot").unwrap(),
            ["/boot/EFI/nixos/k-bzImage.efi", "/boot/EFI/nixos/i-initrd.efi"]
        );
        let bad = BootTarget { linux: "/../etc/shadow".into(), ..t.clone() };
        assert!(systemd_boot_files(&bad, "/boot").is_err());
        assert!(systemd_boot_files(&BootTarget { linux: String::new(), ..t }, "/boot").is_err());
    }
}
