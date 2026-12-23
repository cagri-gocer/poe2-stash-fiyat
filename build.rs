//! Exe'nin Windows özelliklerinde görünen adı ve sürümü.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The newest resource compiler of the Windows SDK.
fn rc() -> Option<PathBuf> {
    let kits = std::env::var_os("ProgramFiles(x86)")?;
    let all = std::fs::read_dir(Path::new(&kits).join(r"Windows Kits\10\bin")).ok()?;
    let version = |p: &Path| -> Vec<u32> { p.file_name().unwrap_or_default().to_string_lossy().split('.').filter_map(|n| n.parse().ok()).collect() };
    let mut found: Vec<PathBuf> = all.flatten().map(|e| e.path()).filter(|p| p.join(r"x64\rc.exe").is_file()).collect();
    found.sort_by_key(|p| version(p));
    Some(found.pop()?.join(r"x64\rc.exe"))
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets it");
    let part = |n: &str| std::env::var(format!("CARGO_PKG_VERSION_{n}")).unwrap_or_default();
    let numbers = format!("{},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"));
    let text = format!(
        r#"1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "PoE 2 Hermes"
      VALUE "ProductName", "PoE 2 Hermes"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "InternalName", "poe2-hermes"
      VALUE "OriginalFilename", "poe2-hermes.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it"));
    let (source, made) = (out.join("surum.rc"), out.join("surum.res"));
    std::fs::write(&source, text).expect("OUT_DIR is writable");
    // The program works without it, so a missing tool must not keep anyone from building.
    let done = rc().and_then(|rc| Command::new(rc).arg("/nologo").arg("/fo").arg(&made).arg(&source).status().ok());
    if done.is_some_and(|s| s.success()) {
        println!("cargo:rustc-link-arg-bins={}", made.display());
    } else {
        println!("cargo:warning=rc.exe could not be used, the exe gets no version information");
    }
}
