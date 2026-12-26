use crate::editor::EditorState;
use std::path::PathBuf;

pub const STARTER_SCRIPT: &str = "";

#[derive(Debug, Clone)]
pub struct TabDoc {
    pub id: usize,
    pub uri: String,
    pub title: String,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub editor: EditorState,
}

impl TabDoc {
    pub fn base_dir(&self) -> Option<String> {
        self.path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| p.to_string_lossy().to_string())
    }
}

pub struct WorkspaceState {
    pub tabs: Vec<TabDoc>,
    pub active: usize,
    next_id: usize,
}

impl WorkspaceState {
    pub fn new() -> Self {
        let welcome = TabDoc {
            id: 1,
            uri: "untitled:///Welcome.csx".into(),
            title: "Welcome.csx".into(),
            path: None,
            dirty: false,
            editor: EditorState::new(STARTER_SCRIPT),
        };
        Self {
            tabs: vec![welcome],
            active: 0,
            next_id: 2,
        }
    }

    pub fn active_tab(&self) -> &TabDoc {
        &self.tabs[self.active]
    }

    pub fn active_tab_mut(&mut self) -> &mut TabDoc {
        &mut self.tabs[self.active]
    }

    pub fn new_tab(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let title = format!("Script{id}.csx");
        self.tabs.push(TabDoc {
            id,
            uri: format!("untitled:///{title}"),
            title,
            path: None,
            dirty: false,
            editor: EditorState::new("Console.WriteLine(\"Hello!\");\n"),
        });
        self.active = self.tabs.len() - 1;
        self.active
    }

    pub fn load_sample(&mut self, title: &str, code: &str) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(TabDoc {
            id,
            uri: format!("untitled:///{title}_{id}.csx"),
            title: title.to_string(),
            path: None,
            dirty: false,
            editor: EditorState::new(code),
        });
        self.active = self.tabs.len() - 1;
        self.active
    }

    pub fn insert_nuget_directive(&mut self, package_id: &str, version: &str) {
        let directive = if version.is_empty() || version == "(latest)" {
            format!("#r \"nuget: {package_id}\"\n")
        } else {
            format!("#r \"nuget: {package_id}, {version}\"\n")
        };
        let tab = self.active_tab_mut();
        let updated = format!("{directive}{}", tab.editor.text);
        tab.editor.set_text_preserve_cursor(updated);
        tab.dirty = true;
    }


    /// Removes a tab and returns it (for Undo Close Tab). Closing the last tab
    /// leaves a fresh empty document.
    pub fn take_tab(&mut self, index: usize) -> Option<TabDoc> {
        if index >= self.tabs.len() {
            return None;
        }
        let removed = if self.tabs.len() <= 1 {
            let mut fresh = self.tabs[0].clone();
            let old = std::mem::replace(&mut self.tabs[0], {
                fresh.id = self.next_id;
                self.next_id += 1;
                fresh.title = "Untitled.csx".into();
                fresh.uri = "untitled:///Untitled.csx".into();
                fresh.path = None;
                fresh.dirty = false;
                fresh.editor = EditorState::new("");
                fresh
            });
            old
        } else {
            let t = self.tabs.remove(index);
            if self.active >= self.tabs.len() {
                self.active = self.tabs.len() - 1;
            } else if self.active > index {
                self.active -= 1;
            }
            t
        };
        Some(removed)
    }

    /// Restores a previously closed tab.
    pub fn restore_tab(&mut self, mut tab: TabDoc) {
        tab.id = self.next_id;
        self.next_id += 1;
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
    }

    /// Opens an untitled copy of the active document (Window > Duplicate Tab).
    pub fn duplicate_active(&mut self) {
        let src = self.active_tab().clone();
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(TabDoc {
            id,
            uri: format!("untitled:///Copy of {}", src.title),
            title: format!("Copy of {}", src.title),
            path: None,
            dirty: true,
            editor: src.editor,
        });
        self.active = self.tabs.len() - 1;
    }

    pub fn open_path(&mut self, path: PathBuf) -> Result<usize, String> {
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("Failed to open {}: {e}", path.display()))?;
        let content = decode_script_bytes(&bytes);
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Script.csx".into());
        let id = self.next_id;
        self.next_id += 1;
        let uri = format!("file:///{}", path.to_string_lossy().replace('\\', "/"));
        self.tabs.push(TabDoc {
            id,
            uri,
            title,
            path: Some(path),
            dirty: false,
            editor: EditorState::new(content),
        });
        self.active = self.tabs.len() - 1;
        Ok(self.active)
    }

    /// Shows the Open dialog and loads the chosen file. Returns Ok(None) if cancelled.
    pub fn open_file_dialog(&mut self) -> Result<Option<PathBuf>, String> {
        let Some(path) = pick_open_path() else {
            return Ok(None);
        };
        self.open_path(path.clone())?;
        Ok(Some(path))
    }

    pub fn save_active(&mut self, save_as: bool) -> Result<Option<PathBuf>, String> {
        let target = if save_as || self.active_tab().path.is_none() {
            let default_name = self.active_tab().title.clone();
            let Some(p) = pick_save_path(
                &default_name,
                &[("C# Script", &["csx"]), ("C# Source", &["cs"])],
            )
            else {
                return Ok(None);
            };
            p
        } else {
            self.active_tab().path.clone().unwrap()
        };

        let text = self.active_tab().editor.text.clone();
        std::fs::write(&target, text).map_err(|e| format!("Save failed: {e}"))?;

        let tab = self.active_tab_mut();
        tab.title = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| tab.title.clone());
        tab.uri = format!("file:///{}", target.to_string_lossy().replace('\\', "/"));
        tab.path = Some(target.clone());
        tab.dirty = false;
        Ok(Some(target))
    }

    pub fn save_all(&mut self) -> usize {
        let mut saved = 0usize;
        for tab in &mut self.tabs {
            if tab.dirty {
                if let Some(path) = &tab.path {
                    if std::fs::write(path, &tab.editor.text).is_ok() {
                        tab.dirty = false;
                        saved += 1;
                    }
                }
            }
        }
        saved
    }
}

/// Decodes script file bytes without ever failing: UTF-8 (with or without BOM),
/// UTF-16 LE/BE with BOM, otherwise lossy UTF-8. Line endings are kept as-is
/// (the editor normalizes them).
pub fn decode_script_bytes(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Runs a native file dialog on its own STA thread.
///
/// Showing rfd's dialog from inside a GPUI event handler runs the dialog's nested
/// Win32 message loop on the UI thread while GPUI is mid-update. Messages dispatched
/// there re-enter GPUI and abort the process (fail-fast 0xc0000409; the crash dump
/// shows rusty file-dialog + user32 dispatch frames). A separate thread keeps the
/// dialog's message loop away from GPUI. The UI thread waits, as it did while the
/// modal dialog was open.
fn run_dialog_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::Builder::new()
        .name("file-dialog".into())
        .spawn(move || {
            #[cfg(windows)]
            {
                #[link(name = "ole32")]
                unsafe extern "system" {
                    fn CoInitializeEx(reserved: *mut std::ffi::c_void, coinit: u32) -> i32;
                    fn CoUninitialize();
                }
                const COINIT_APARTMENTTHREADED: u32 = 0x2;
                // SAFETY: called once on a fresh thread owned by this closure.
                let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
                let result = f();
                if hr >= 0 {
                    unsafe { CoUninitialize() };
                }
                result
            }
            #[cfg(not(windows))]
            {
                f()
            }
        })
        .ok()?
        .join()
        .ok()
}

/// Native Open dialog (runs off the GPUI thread). None when cancelled.
pub fn pick_open_path() -> Option<PathBuf> {
    run_dialog_thread(|| {
        rfd::FileDialog::new()
            .set_title("Open")
            .add_filter("C# Scripts", &["csx", "cs"])
            .add_filter("All Files", &["*"])
            .pick_file()
    })
    .flatten()
}

/// Native Save dialog (runs off the GPUI thread). None when cancelled.
pub fn pick_save_path(default_name: &str, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
    let default_name = default_name.to_string();
    let filters: Vec<(String, Vec<String>)> = filters
        .iter()
        .map(|(n, exts)| (n.to_string(), exts.iter().map(|e| e.to_string()).collect()))
        .collect();
    run_dialog_thread(move || {
        let mut d = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .set_title("Save As");
        for (name, exts) in &filters {
            let exts: Vec<&str> = exts.iter().map(|s| s.as_str()).collect();
            d = d.add_filter(name, &exts);
        }
        d.save_file()
    })
    .flatten()
}

#[cfg(test)]
mod file_load_tests {
    use super::*;

    #[test]
    fn decodes_utf8_bom_crlf_and_empty() {
        assert_eq!(decode_script_bytes(b""), "");
        assert_eq!(
            decode_script_bytes(b"\xEF\xBB\xBFusing System;\r\n"),
            "using System;\r\n"
        );
        assert_eq!(
            decode_script_bytes("var s = \"\u{0633}\";".as_bytes()),
            "var s = \"\u{0633}\";"
        );
        assert_eq!(decode_script_bytes(&[0xFF, 0xFE, b'a', 0, b'b', 0]), "ab");
        assert_eq!(decode_script_bytes(&[0xFE, 0xFF, 0, b'a']), "a");
        // Invalid UTF-8 never fails or panics.
        assert!(decode_script_bytes(&[0x61, 0xFF, 0x62]).starts_with('a'));
    }

    #[test]
    fn open_path_loads_bom_crlf_and_empty_files() {
        let dir = std::env::temp_dir();
        let bom = dir.join(format!("rd_open_bom_{}.csx", std::process::id()));
        std::fs::write(&bom, b"\xEF\xBB\xBFvar x = 1;\r\nvar y = 2;\r\n").unwrap();
        let empty = dir.join(format!("rd_open_empty_{}.csx", std::process::id()));
        std::fs::write(&empty, b"").unwrap();
        let latin = dir.join(format!("rd_open_latin_{}.csx", std::process::id()));
        std::fs::write(&latin, [b'/', b'/', 0xE9]).unwrap();

        let mut ws = WorkspaceState::new();
        ws.open_path(bom.clone()).expect("open bom");
        let text = ws.active_tab().editor.text.clone();
        ws.open_path(empty.clone()).expect("open empty");
        let empty_text = ws.active_tab().editor.text.clone();
        ws.open_path(latin.clone()).expect("open non-utf8");
        for p in [bom, empty, latin] {
            let _ = std::fs::remove_file(p);
        }
        assert!(!text.starts_with('\u{feff}'), "BOM must be stripped");
        assert_eq!(text, "var x = 1;\nvar y = 2;\n");
        assert_eq!(empty_text, "");
    }
}
