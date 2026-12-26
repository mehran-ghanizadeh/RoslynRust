#![cfg_attr(not(feature = "embedded-host"), allow(dead_code))]


//! Extraction of the self-contained RoslynRust.Core.Host archive embedded in
//! single-file Release builds (Cargo feature embedded-host).
//!
//! The archive is produced by publish-release.ps1 and embedded by build.rs
//! when ROSLYNRUST_EMBEDDED_HOST_ZIP points at it. It is extracted once into
//! %LOCALAPPDATA%\RoslynRust\bundled-host\<hash>\ (Windows) or
//! $XDG_CACHE_HOME/RoslynRust/bundled-host/<hash>/ (Linux) and reused afterwards.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[cfg(feature = "embedded-host")]
static EMBEDDED_HOST_ZIP: &[u8] = include_bytes!(env!("ROSLYNRUST_EMBEDDED_HOST_ZIP"));
#[cfg(feature = "embedded-host")]
const EMBEDDED_HOST_HASH: &str = env!("ROSLYNRUST_EMBEDDED_HOST_HASH");

const READY_MARKER: &str = ".ready";
/// Host executable file name: Windows adds the .exe suffix, Linux does not.
const HOST_EXE_NAME: &str = if cfg!(windows) {
    "RoslynRust.Core.Host.exe"
} else {
    "RoslynRust.Core.Host"
};
const HOST_REL: &str = if cfg!(windows) {
    "host/RoslynRust.Core.Host.exe"
} else {
    "host/RoslynRust.Core.Host"
};

/// Returns the embedded host executable, extracting the archive on first use.
pub fn embedded_host_executable() -> Option<PathBuf> {
    #[cfg(feature = "embedded-host")]
    {
        let root = bundled_host_root()?;
        match ensure_extracted(EMBEDDED_HOST_ZIP, EMBEDDED_HOST_HASH, &root) {
            Ok(p) => Some(p),
            Err(e) => {
                eprintln!("RoslynRust: failed to extract bundled host: {e}");
                None
            }
        }
    }
    #[cfg(not(feature = "embedded-host"))]
    {
        None
    }
}

#[cfg(feature = "embedded-host")]
fn bundled_host_root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local"))
            })?;
        Some(base.join("RoslynRust").join("bundled-host"))
    }
    #[cfg(not(windows))]
    {
        let non_empty = |v: Option<std::ffi::OsString>| v.filter(|s| !s.is_empty());
        let base = non_empty(std::env::var_os("XDG_CACHE_HOME"))
            .map(PathBuf::from)
            .or_else(|| non_empty(std::env::var_os("HOME")).map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(std::env::temp_dir);
        Some(base.join("RoslynRust").join("bundled-host"))
    }
}

fn is_ready(dir: &Path) -> bool {
    dir.join(READY_MARKER).is_file() && dir.join(HOST_REL).is_file()
}

/// Extracts zip_bytes into root/<hash>/ unless a complete extraction already
/// exists there. Returns the path of host/RoslynRust.Core.Host(.exe).
pub fn ensure_extracted(zip_bytes: &[u8], hash: &str, root: &Path) -> io::Result<PathBuf> {
    let dest = root.join(hash);
    if is_ready(&dest) {
        return Ok(dest.join(HOST_REL));
    }
    fs::create_dir_all(root)?;
    cleanup_stale_temp_dirs(root);

    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = root.join(format!(".tmp-{hash}-{}-{nonce}", std::process::id()));
    let result = (|| -> io::Result<()> {
        fs::create_dir_all(&tmp)?;
        extract_zip(zip_bytes, &tmp)?;
        if !tmp.join(HOST_REL).is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("embedded archive does not contain {HOST_REL}"),
            ));
        }
        fs::write(tmp.join(READY_MARKER), hash.as_bytes())?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }

    // Another instance may have completed the same extraction meanwhile.
    if is_ready(&dest) {
        let _ = fs::remove_dir_all(&tmp);
        return Ok(dest.join(HOST_REL));
    }
    if dest.exists() {
        // Leftover from an interrupted extraction (no .ready marker).
        let _ = fs::remove_dir_all(&dest);
    }
    if let Err(e) = fs::rename(&tmp, &dest) {
        if is_ready(&dest) {
            let _ = fs::remove_dir_all(&tmp);
            return Ok(dest.join(HOST_REL));
        }
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    Ok(dest.join(HOST_REL))
}

fn extract_zip(zip_bytes: &[u8], target: &Path) -> io::Result<()> {
    let reader = io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(reader)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        // enclosed_name rejects absolute paths and .. components (zip-slip).
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out = target.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::File::create(&out)?;
        io::copy(&mut entry, &mut file)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            drop(file);
            // Keep the mode stored in the archive when present; the host executable
            // (and shared libraries shipped with it) must always be readable/executable.
            let stored = entry.unix_mode().map(|m| m & 0o7777).filter(|m| *m != 0);
            let name = out.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let must_exec = name == HOST_EXE_NAME || name.ends_with(".so") || name.contains(".so.");
            let mode = match (stored, must_exec) {
                (Some(m), true) => Some(m | 0o755),
                (None, true) => Some(0o755),
                (Some(m), false) => Some(m),
                (None, false) => None,
            };
            if let Some(mode) = mode {
                fs::set_permissions(&out, fs::Permissions::from_mode(mode))?;
            }
        }
    }
    Ok(())
}

fn cleanup_stale_temp_dirs(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(".tmp-") {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .map(|age| age > Duration::from_secs(60 * 60))
            .unwrap_or(false);
        if stale {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn synthetic_archive() -> Vec<u8> {
        let mut buf = io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            w.start_file(HOST_REL, opts).unwrap();
            w.write_all(b"fake host").unwrap();
            w.start_file("host/coreclr.dll", opts).unwrap();
            w.write_all(b"fake coreclr").unwrap();
            w.start_file("Assets/northwind.db", opts).unwrap();
            w.write_all(b"fake db").unwrap();
            w.finish().unwrap();
        }
        buf.into_inner()
    }

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "rd-embedded-{name}-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn extracts_once_and_reuses_ready_cache() {
        let root = temp_root("reuse");
        let zip = synthetic_archive();
        let exe = ensure_extracted(&zip, "abc123", &root).expect("extract");
        assert_eq!(exe, root.join("abc123").join(HOST_REL));
        assert_eq!(fs::read(&exe).unwrap(), b"fake host");
        assert!(root.join("abc123").join(READY_MARKER).is_file());
        assert!(root.join("abc123").join("Assets/northwind.db").is_file());

        // Tamper with the extracted file: a ready cache must be reused, not re-extracted.
        fs::write(&exe, b"kept").unwrap();
        let again = ensure_extracted(&zip, "abc123", &root).expect("reuse");
        assert_eq!(again, exe);
        assert_eq!(fs::read(&exe).unwrap(), b"kept");

        // No temp directories are left behind.
        let leftovers: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".tmp-"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn incomplete_cache_without_ready_marker_is_replaced() {
        let root = temp_root("incomplete");
        let broken = root.join("abc123");
        fs::create_dir_all(broken.join("host")).unwrap();
        fs::write(broken.join(HOST_REL), b"partial").unwrap();
        let exe = ensure_extracted(&synthetic_archive(), "abc123", &root).expect("re-extract");
        assert_eq!(fs::read(&exe).unwrap(), b"fake host");
        assert!(broken.join(READY_MARKER).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn extracted_unix_host_is_executable() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp_root("unixmode");
        let exe = ensure_extracted(&synthetic_archive(), "abc123", &root).expect("extract");
        let mode = fs::metadata(&exe).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "host must be executable, mode {mode:o}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_without_host_exe_fails_cleanly() {
        let root = temp_root("nohost");
        let mut buf = io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            w.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"nothing").unwrap();
            w.finish().unwrap();
        }
        assert!(ensure_extracted(&buf.into_inner(), "zzz", &root).is_err());
        assert!(!root.join("zzz").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
