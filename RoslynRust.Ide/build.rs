//! Embeds the RoslynRust app icon (resource id 1) into the Windows executable.
//! GPUI's Windows platform loads icon resource #1 for the window class, so the
//! window, taskbar and Alt-Tab show it. Uses the Windows SDK rc.exe directly.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    prepare_embedded_host();
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = manifest.join("assets").join("app.ico");
    let rc_file = out.join("app-icon.rc");
    let res_file = out.join("app-icon.res");
    let ico_escaped = ico.display().to_string().replace('\\', "\\\\");
    std::fs::write(&rc_file, format!("1 ICON \"{ico_escaped}\"\r\n")).expect("write rc");

    let rc = find_rc().expect("rc.exe from the Windows SDK was not found");
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .expect("run rc.exe");
    assert!(status.success(), "rc.exe failed to compile the icon resource");
    println!("cargo:rustc-link-arg-bins={}", res_file.display());
}

/// Single-file Release: when the embedded-host feature is enabled, records the
/// archive path and a short content hash so the app can embed it with include_bytes!.
fn prepare_embedded_host() {
    println!("cargo:rerun-if-env-changed=ROSLYNRUST_EMBEDDED_HOST_ZIP");
    if std::env::var_os("CARGO_FEATURE_EMBEDDED_HOST").is_none() {
        return;
    }
    let zip = std::env::var("ROSLYNRUST_EMBEDDED_HOST_ZIP")
        .expect("feature embedded-host requires ROSLYNRUST_EMBEDDED_HOST_ZIP to point at the host archive");
    let zip = PathBuf::from(zip);
    let zip = if zip.is_absolute() {
        zip
    } else {
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join(zip)
    };
    println!("cargo:rerun-if-changed={}", zip.display());
    let bytes = std::fs::read(&zip).expect("read embedded host archive");
    // FNV-1a 64-bit content hash, stable across builds.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in &bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    println!("cargo:rustc-env=ROSLYNRUST_EMBEDDED_HOST_ZIP={}", zip.display());
    println!("cargo:rustc-env=ROSLYNRUST_EMBEDDED_HOST_HASH={h:016x}");
}

fn find_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let mut roots = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(p) = std::env::var(var) {
            roots.push(PathBuf::from(p).join("Windows Kits").join("10").join("bin"));
        }
    }
    let mut candidates = Vec::new();
    for root in roots {
        if let Ok(entries) = std::fs::read_dir(&root) {
            for e in entries.flatten() {
                let p = e.path().join("x64").join("rc.exe");
                if p.is_file() {
                    candidates.push(p);
                }
            }
        }
    }
    candidates.sort();
    candidates.pop()
}
