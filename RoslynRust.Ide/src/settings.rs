use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const UI_FONT_FAMILIES: &[&str] = &[
    "Segoe UI",
    "Inter",
    "Tahoma",
    "Calibri",
    "Arial",
    "Consolas",
];

pub const EDITOR_FONT_FAMILIES: &[&str] = &[
    "Cascadia Code",
    "Consolas",
    "JetBrains Mono",
    "Fira Code",
    "Courier New",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaneDock {
    Right,
    Bottom,
}

/// How the document-tab strip is displayed (View > Tabs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TabsMode {
    Hidden,
    #[default]
    Scrollable,
    Wrapped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_theme")]
    pub theme_name: String,
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_editor_font_family")]
    pub editor_font_family: String,
    #[serde(default = "default_ui_font_family")]
    pub ui_font_family: String,
    #[serde(default = "default_ui_font_size")]
    pub ui_font_size: f32,
    #[serde(default = "default_tab_size")]
    pub tab_size: usize,
    #[serde(default)]
    pub word_wrap: bool,
    #[serde(default = "default_pane_dock")]
    pub pane_dock: PaneDock,
    /// Render the main menu (File, Edit, ...) inline on the custom title bar.
    #[serde(default)]
    pub menu_in_titlebar: bool,
    /// Width (px) of the Input/Output pane when docked right (drag-resizable splitter).
    #[serde(default = "default_pane_width")]
    pub pane_width: f32,
    /// Height (px) of the Input/Output pane when docked at the bottom (drag-resizable splitter).
    #[serde(default = "default_pane_height")]
    pub pane_height: f32,
    /// View > Show Input/Output Pane.
    #[serde(default = "default_true")]
    pub show_pane: bool,
    /// View > Show Line Numbers.
    #[serde(default = "default_true")]
    pub show_line_numbers: bool,
    /// View > Tabs.
    #[serde(default)]
    pub tabs_mode: TabsMode,
    #[serde(default)]
    pub recent_files: Vec<String>,
    #[serde(default = "default_imports")]
    pub imported_namespaces: Vec<String>,
}

fn default_theme() -> String {
    "VS Dark+".into()
}
fn default_font_size() -> f32 {
    13.0
}
fn default_editor_font_family() -> String {
    "Cascadia Code".into()
}
fn default_ui_font_family() -> String {
    "Segoe UI".into()
}
fn default_ui_font_size() -> f32 {
    13.0
}
fn default_tab_size() -> usize {
    4
}
fn default_pane_width() -> f32 {
    520.0
}
fn default_pane_height() -> f32 {
    280.0
}
fn default_true() -> bool {
    true
}
fn default_pane_dock() -> PaneDock {
    PaneDock::Right
}
pub fn default_imports() -> Vec<String> {
    vec![
        "System".into(),
        "System.Collections.Generic".into(),
        "System.Linq".into(),
        "System.Text".into(),
        "System.Threading.Tasks".into(),
        "System.IO".into(),
        "Microsoft.EntityFrameworkCore".into(),
        "Microsoft.Data.Sqlite".into(),
    ]
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme_name: default_theme(),
            font_size: default_font_size(),
            editor_font_family: default_editor_font_family(),
            ui_font_family: default_ui_font_family(),
            ui_font_size: default_ui_font_size(),
            tab_size: default_tab_size(),
            word_wrap: false,
            pane_dock: default_pane_dock(),
            menu_in_titlebar: false,
            pane_width: default_pane_width(),
            pane_height: default_pane_height(),
            show_pane: true,
            show_line_numbers: true,
            tabs_mode: TabsMode::Scrollable,
            recent_files: Vec::new(),
            imported_namespaces: default_imports(),
        }
    }
}

impl AppSettings {
    pub fn settings_path() -> PathBuf {
        // Linux: keep settings in the per-user config directory, because the binary
        // may live in a read-only location (e.g. /usr/local/bin).
        #[cfg(not(windows))]
        {
            let non_empty = |v: Option<std::ffi::OsString>| v.filter(|s| !s.is_empty());
            let base = non_empty(std::env::var_os("XDG_CONFIG_HOME"))
                .map(PathBuf::from)
                .or_else(|| {
                    non_empty(std::env::var_os("HOME")).map(|h| PathBuf::from(h).join(".config"))
                });
            if let Some(base) = base {
                return base.join("RoslynRust").join("roslynrust-ide.settings.json");
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.join("roslynrust-ide.settings.json");
            }
        }
        PathBuf::from("roslynrust-ide.settings.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::settings_path())
    }

    pub fn load_from(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<AppSettings>(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        self.save_to(&Self::settings_path());
    }

    pub fn save_to(&self, path: &std::path::Path) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, json);
        }
    }

    pub fn add_recent(&mut self, path: String) {
        self.recent_files.retain(|p| !p.eq_ignore_ascii_case(&path));
        self.recent_files.insert(0, path);
        self.recent_files.truncate(10);
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_json() {
        let tmp = std::env::temp_dir().join(format!(
            "rd_test_settings_{}.json",
            uuid::Uuid::new_v4()
        ));
        let mut s = AppSettings::default();
        s.theme_name = "VS Blue".into();
        s.font_size = 15.0;
        s.editor_font_family = "JetBrains Mono".into();
        s.ui_font_family = "Tahoma".into();
        s.ui_font_size = 14.0;
        s.word_wrap = true;
        s.tab_size = 2;
        s.pane_dock = PaneDock::Bottom;
        s.recent_files = vec!["D:\\test.csx".into()];
        s.save_to(&tmp);

        let loaded = AppSettings::load_from(&tmp);
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(loaded.theme_name, "VS Blue");
        assert_eq!(loaded.font_size, 15.0);
        assert_eq!(loaded.editor_font_family, "JetBrains Mono");
        assert_eq!(loaded.ui_font_family, "Tahoma");
        assert_eq!(loaded.ui_font_size, 14.0);
        assert!(loaded.word_wrap);
        assert_eq!(loaded.tab_size, 2);
        assert_eq!(loaded.pane_dock, PaneDock::Bottom);
        assert!(!loaded.menu_in_titlebar);
        assert_eq!(loaded.recent_files, vec!["D:\\test.csx"]);
        assert_eq!(loaded.pane_width, 520.0);
        assert_eq!(loaded.pane_height, 280.0);
        assert!(loaded.show_pane && loaded.show_line_numbers);
    }

    #[test]
    fn old_settings_without_pane_size_get_defaults() {
        let s: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.pane_width, 520.0);
        assert_eq!(s.pane_height, 280.0);
        let s: AppSettings =
            serde_json::from_str(r#"{"paneWidth": 333.0, "paneHeight": 150.0, "tabsMode": "wrapped"}"#)
                .unwrap();
        assert_eq!(s.pane_width, 333.0);
        assert_eq!(s.pane_height, 150.0);
        assert_eq!(s.tabs_mode, TabsMode::Wrapped);
    }
}
