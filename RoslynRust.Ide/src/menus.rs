use crate::settings::{PaneDock, TabsMode};


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuId {
    File,
    Edit,
    Build,
    Tools,
    View,
    Window,
    Help,
}

impl MenuId {
    pub const ALL: &'static [(MenuId, &'static str)] = &[
        (MenuId::File, "File"),
        (MenuId::Edit, "Edit"),
        (MenuId::View, "View"),
        (MenuId::Build, "Build"),
        (MenuId::Tools, "Tools"),
        (MenuId::Window, "Window"),
        (MenuId::Help, "Help"),
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    // File
    NewTab,
    Open,
    Save,
    SaveAs,
    SaveAll,
    OpenRecent(String),
    CloseTab,
    Exit,
    // Edit
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteJsonAsCSharp,
    PasteXmlAsCSharp,
    OpenFind,
    OpenReplace,
    OpenGoToLine,
    DuplicateLine,
    ToggleComment,
    SelectAll,
    DeleteSelection,
    ToggleWordWrap,
    ShowIntelliSense,
    FormatDocument,
    // Build
    Run,
    CancelRun,
    DebugContinue,
    DebugStop,
    ToggleBreakpoint,
    CleanNuGetCache,
    // Tools
    OpenNuGetBrowser,
    OpenImports,
    CreateGuid,
    ExportOutputCsv,
    ExportOutputXlsx,
    OpenOptions,
    // View
    SetTheme(&'static str),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SetPaneDock(PaneDock),
    ClearOutput,
    CopyOutput,
    ToggleLineNumbers,
    TogglePaneVisible,
    ToggleFullScreen,
    SetTabsMode(TabsMode),
    SaveOutput,
    LoadInput,
    PasteInput,
    ClearInput,
    // Window
    DuplicateTab,
    CloseAllTabs,
    UndoCloseTab,
    SwitchTab(usize),
    // Help
    SampleStarting,
    SampleNorthwind,
    SampleAnalogClock,
    OpenAbout,
}

#[derive(Debug, Clone)]
pub enum MenuEntry {
    Item {
        label: String,
        shortcut: &'static str,
        action: MenuAction,
    },
    Separator,
    Header(String),
    /// Opens a fly-out submenu (Themes / Input-Output Position in Tools, Tabs in View).
    Submenu(SubmenuId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmenuId {
    Themes,
    Tabs,
    PanePosition,
}

/// View-menu state used to draw check marks.
#[derive(Debug, Clone, Copy)]
pub struct ViewMenuState {
    pub show_line_numbers: bool,
    pub show_pane: bool,
}

/// Documents listed in the Window menu: (title, dirty, active).
pub type WindowDoc = (String, bool, bool);

fn check(on: bool, label: &str) -> String {
    if on {
        format!("\u{2713} {label}")
    } else {
        label.to_string()
    }
}

/// Window menu: tab commands followed by the list of open documents.
pub fn build_window_entries(docs: &[WindowDoc], can_undo_close: bool) -> Vec<MenuEntry> {
    let mut items = vec![
        item("Duplicate Tab", "", MenuAction::DuplicateTab),
        item("Close Tab", "Ctrl+W", MenuAction::CloseTab),
        item("Close All Tabs", "", MenuAction::CloseAllTabs),
    ];
    if can_undo_close {
        items.push(item("Undo Close Tab", "", MenuAction::UndoCloseTab));
    }
    items.push(MenuEntry::Separator);
    for (i, (title, dirty, active)) in docs.iter().enumerate() {
        let dot = if *dirty { " \u{25CF}" } else { "" };
        items.push(MenuEntry::Item {
            label: check(*active, &format!("{title}{dot}")),
            shortcut: "",
            action: MenuAction::SwitchTab(i),
        });
    }
    items
}

pub fn build_menu_entries(
    menu: MenuId,
    recent_files: &[String],
    _current_theme: &str,
    word_wrap: bool,
    _pane_dock: PaneDock,
    view: ViewMenuState,
) -> Vec<MenuEntry> {
    match menu {
        MenuId::File => {
            let mut items = vec![
                item("New", "Ctrl+N", MenuAction::NewTab),
                item("Open…", "Ctrl+O", MenuAction::Open),
                MenuEntry::Separator,
                item("Save", "Ctrl+S", MenuAction::Save),
                item("Save As…", "Ctrl+Shift+S", MenuAction::SaveAs),
                item("Save All", "Ctrl+Shift+A", MenuAction::SaveAll),
                MenuEntry::Separator,
            ];
            if !recent_files.is_empty() {
                items.push(MenuEntry::Header("Recent Files".into()));
                for path in recent_files.iter().take(6) {
                    let short = std::path::Path::new(path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.clone());
                    items.push(MenuEntry::Item {
                        label: format!("  {short}"),
                        shortcut: "",
                        action: MenuAction::OpenRecent(path.clone()),
                    });
                }
                items.push(MenuEntry::Separator);
            }
            items.push(item("Close Tab", "Ctrl+W", MenuAction::CloseTab));
            items.push(item("Exit", "Alt+F4", MenuAction::Exit));
            items
        }
        MenuId::Edit => vec![
            item("Undo", "Ctrl+Z", MenuAction::Undo),
            item("Redo", "Ctrl+Y", MenuAction::Redo),
            MenuEntry::Separator,
            item("Cut", "Ctrl+X", MenuAction::Cut),
            item("Copy", "Ctrl+C", MenuAction::Copy),
            item("Paste", "Ctrl+V", MenuAction::Paste),
            item("Paste JSON as C#", "", MenuAction::PasteJsonAsCSharp),
            item("Paste XML as C#", "", MenuAction::PasteXmlAsCSharp),
            MenuEntry::Separator,
            item("Find…", "Ctrl+F", MenuAction::OpenFind),
            item("Replace…", "Ctrl+H", MenuAction::OpenReplace),
            item("Go to Line…", "Ctrl+G", MenuAction::OpenGoToLine),
            MenuEntry::Separator,
            item("Duplicate Line", "Ctrl+D", MenuAction::DuplicateLine),
            item("Toggle Comment", "Ctrl+/", MenuAction::ToggleComment),
            item("Select All", "Ctrl+A", MenuAction::SelectAll),
            item("Delete", "Delete", MenuAction::DeleteSelection),
            item(
                if word_wrap { "✓ Word Wrap" } else { "Word Wrap" },
                "Alt+Z",
                MenuAction::ToggleWordWrap,
            ),
            MenuEntry::Separator,
            item("Show IntelliSense", "Ctrl+Space", MenuAction::ShowIntelliSense),
            item("Format Document", "Shift+Alt+F", MenuAction::FormatDocument),
        ],
        MenuId::Build => vec![
            item("Run", "F5", MenuAction::Run),
            item("Cancel Build / Run", "Shift+F5", MenuAction::CancelRun),
            MenuEntry::Separator,
            item("Debug Continue", "F5", MenuAction::DebugContinue),
            item("Debug Stop", "", MenuAction::DebugStop),
            item("Toggle Breakpoint", "F9", MenuAction::ToggleBreakpoint),
            MenuEntry::Separator,
            item("Clean NuGet Cache", "", MenuAction::CleanNuGetCache),
        ],
        MenuId::Tools => vec![
            item("NuGet Package Browser…", "Ctrl+Shift+N", MenuAction::OpenNuGetBrowser),
            item("Imports & References…", "", MenuAction::OpenImports),
            MenuEntry::Separator,
            item("Create GUID", "", MenuAction::CreateGuid),
            item("Export Output Tables (CSV)…", "", MenuAction::ExportOutputCsv),
            item("Export Output to Excel (.xlsx)…", "", MenuAction::ExportOutputXlsx),
            MenuEntry::Separator,
            MenuEntry::Submenu(SubmenuId::PanePosition),
            MenuEntry::Submenu(SubmenuId::Themes),
            item("Options…", "", MenuAction::OpenOptions),
        ],
        MenuId::View => vec![
            item(
                &check(view.show_line_numbers, "Show Line Numbers"),
                "",
                MenuAction::ToggleLineNumbers,
            ),
            item(
                &check(view.show_pane, "Show Input/Output Pane"),
                "Ctrl+J",
                MenuAction::TogglePaneVisible,
            ),
            item("Full Screen", "Alt+Enter", MenuAction::ToggleFullScreen),
            MenuEntry::Separator,
            item("Go to Line…", "Ctrl+G", MenuAction::OpenGoToLine),
            MenuEntry::Separator,
            item("Zoom In", "Ctrl+=", MenuAction::ZoomIn),
            item("Zoom Out", "Ctrl+-", MenuAction::ZoomOut),
            item("Reset Zoom", "Ctrl+0", MenuAction::ZoomReset),
            MenuEntry::Separator,
            MenuEntry::Submenu(SubmenuId::Tabs),
        ],
        MenuId::Window => Vec::new(),
        // Help menu order: About, separator, samples.
        MenuId::Help => vec![
            item("About", "F1", MenuAction::OpenAbout),
            MenuEntry::Separator,
            item("Starting Sample", "", MenuAction::SampleStarting),
            item("Northwind LINQ Sample", "", MenuAction::SampleNorthwind),
            item("Analog Clock Sample", "", MenuAction::SampleAnalogClock),
        ],
    }
}

fn item(label: &str, shortcut: &'static str, action: MenuAction) -> MenuEntry {
    MenuEntry::Item {
        label: label.to_string(),
        shortcut,
        action,
    }
}

#[cfg(test)]
mod menu_order_tests {
    use super::*;

    #[test]
    fn top_level_menu_order_is_file_edit_view_build_tools_window_help() {
        let titles: Vec<&str> = MenuId::ALL.iter().map(|(_, t)| *t).collect();
        assert_eq!(titles, vec!["File", "Edit", "View", "Build", "Tools", "Window", "Help"]);
    }

    #[test]
    fn help_menu_order_is_about_then_samples() {
        let view = ViewMenuState { show_line_numbers: true, show_pane: true };
        let entries = build_menu_entries(MenuId::Help, &[], "", false, PaneDock::Right, view);
        let labels: Vec<String> = entries
            .iter()
            .map(|e| match e {
                MenuEntry::Item { label, .. } => label.clone(),
                MenuEntry::Separator => "---".to_string(),
                MenuEntry::Header(h) => h.clone(),
                MenuEntry::Submenu(_) => ">".to_string(),
            })
            .collect();
        assert_eq!(
            labels,
            vec!["About", "---", "Starting Sample", "Northwind LINQ Sample", "Analog Clock Sample"]
        );
    }
}
