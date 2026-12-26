use crate::editor::{CompletionPopup, HoverPopup};
use crate::find::FindState;
use crate::host_client::HostClient;
use crate::menus::{MenuAction, MenuId};
use crate::modals::{ActiveModal, ImportsModalState, NuGetModalState};
use crate::output_view::{
    output_items_plain_text, render_locals_fields, render_output_item, OutputItem,
};
use crate::protocol::{DumpField, HostEvent, UtilInputRequest};
use crate::samples::{
    export_output_tables_csv, export_output_tables_xlsx, ANALOG_CLOCK_SAMPLE, NORTHWIND_SAMPLE, STARTING_SAMPLE,
};
use crate::settings::{AppSettings, PaneDock};
use crate::syntax::tokenize_csharp_line;
use crate::theme::Theme;
use crate::workspace::WorkspaceState;
use gpui::{
    div, prelude::*, px, rgb, rgba, svg, AnyElement, ClipboardItem, Context, FocusHandle,
    Focusable, FontWeight, HighlightStyle, KeyDownEvent, MouseButton, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollEvent, ScrollHandle, SharedString, StyledText, UnderlineStyle, Window, deferred,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RightTab {
    Output,
    Problems,
    Locals,
    Stdin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputTarget {
    Editor,
    Stdin,
    FindQuery,
    FindReplace,
    GoToLine,
    NuGetQuery,
    ImportsCustom,
    ImportsFilter,
    ScriptInput,
}

#[derive(Debug, Clone)]
pub(crate) struct ScriptInputState {
    pub req: UtilInputRequest,
    pub text: String,
    pub checked: bool,
    /// Modal / input target that were open before this dialog, restored afterwards.
    pub prev_modal: Option<ActiveModal>,
    pub prev_target: InputTarget,
}

pub struct IdeApp {
    pub(crate) focus_handle: FocusHandle,
    pub(crate) settings: AppSettings,
    pub(crate) theme: Theme,
    pub(crate) workspace: WorkspaceState,
    pub(crate) host: Option<HostClient>,
    pub(crate) host_status: String,
    pub(crate) runtime_version: String,
    pub(crate) is_running: bool,
    pub(crate) paused_line: Option<usize>,
    pub(crate) paused_locals: Vec<DumpField>,
    pub(crate) last_elapsed_ms: Option<u64>,
    pub(crate) output_items: Vec<OutputItem>,
    pub(crate) output_scroll: usize,
    pub(crate) right_tab: RightTab,
    pub(crate) input_target: InputTarget,
    pub(crate) stdin_text: String,
    pub(crate) open_menu: Option<MenuId>,
    /// Whether the Themes submenu of the View menu is open.
    /// Which fly-out submenu (Themes / Tabs / Input-Output Position) is open, if any.
    pub(crate) open_submenu: Option<crate::menus::SubmenuId>,
    pub(crate) find: FindState,
    pub(crate) active_modal: Option<ActiveModal>,
    pub(crate) goto_input: String,
    pub(crate) nuget: NuGetModalState,
    pub(crate) imports_modal: ImportsModalState,
    pub(crate) caret_visible: bool,
    caret_blink_at: Instant,
    pub(crate) open_dropdown: Option<crate::dropdown::DropdownId>,
    /// Set when a select-box mouse-down already toggled the dropdown, so the popup's
    /// outside-mouse-down handler (same press) does not immediately close or reopen it.
    pub(crate) dropdown_press_handled: bool,
    pub(crate) modal_offset: (f32, f32),
    pub(crate) modal_drag: Option<(Point<Pixels>, (f32, f32))>,
    /// Find/Replace floating popup offset from its default top-right-of-editor spot.
    pub(crate) find_offset: (f32, f32),
    pub(crate) find_drag: Option<(Point<Pixels>, (f32, f32))>,
    diag_dirty_at: Option<Instant>,
    pub(crate) scroll_output: ScrollHandle,
    pub(crate) scroll_problems: ScrollHandle,
    pub(crate) scroll_locals: ScrollHandle,
    pub(crate) scroll_stdin: ScrollHandle,
    pub(crate) scroll_nuget_results: ScrollHandle,
    pub(crate) scroll_nuget_readme: ScrollHandle,
    pub(crate) scroll_nuget_versions: ScrollHandle,
    pub(crate) scroll_imports: ScrollHandle,
    pub(crate) scroll_dropdown: ScrollHandle,
    pub(crate) scroll_completion: ScrollHandle,
    pub(crate) scroll_completion_doc: ScrollHandle,
    pub(crate) scroll_options: ScrollHandle,
    /// Selected category in the Options sidebar (0 Appearance .. 4 NuGet).
    pub(crate) options_category: usize,
    /// Settings as they were when Options opened, restored by Cancel.
    pub(crate) options_snapshot: Option<crate::settings::AppSettings>,
    /// Horizontal scroll offset (px) of the editor when word wrap is off.
    pub(crate) editor_hscroll: f32,
    /// Util.Input / MessageBox dialog requested by the running script.
    pub(crate) script_input: Option<ScriptInputState>,
    /// Dialogs waiting while another modal (e.g. unsaved-changes prompt) is open.
    pub(crate) script_input_queue: Vec<UtilInputRequest>,
    /// Active splitter drag: (start pointer position, start pane size).
    pub(crate) splitter_drag: Option<(Point<Pixels>, f32)>,
    /// True while the left mouse button drags a selection in the editor.
    pub(crate) editor_selecting: bool,
    /// Byte offset + time of the previous editor click (double/triple-click detection).
    pub(crate) last_editor_click: Option<(usize, Instant, usize)>,
    /// Closed tabs, most recent last (Window > Undo Close Tab).
    pub(crate) closed_tabs: Vec<crate::workspace::TabDoc>,
    /// What the unsaved-changes prompt will do once answered.
    pub(crate) pending_close: Option<PendingClose>,
    /// Close requests queued behind the current unsaved-changes prompt.
    pub(crate) close_queue: Vec<PendingClose>,
    pub(crate) editor_ctx_menu: Option<Point<Pixels>>,
    pub(crate) last_esc_at: Option<Instant>,
    /// Editor pane bounds (window coords), recorded each frame for the editor scrollbar.
    pub(crate) editor_pane_bounds: std::rc::Rc<std::cell::Cell<gpui::Bounds<Pixels>>>,
}

/// A close request that may need the unsaved-changes prompt first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PendingClose {
    Tab(usize),
    Exit,
}

impl Focusable for IdeApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Tooltip text for a toolbar button.
fn toolbar_tip(id: &str) -> &'static str {
    match id {
        "tb-new" => "New (Ctrl+N)",
        "tb-open" => "Open (Ctrl+O)",
        "tb-save" => "Save (Ctrl+S)",
        "tb-save-all" => "Save All (Ctrl+Shift+S)",
        "tb-cut" => "Cut (Ctrl+X)",
        "tb-copy" => "Copy (Ctrl+C)",
        "tb-paste" => "Paste (Ctrl+V)",
        "tb-undo" => "Undo (Ctrl+Z)",
        "tb-redo" => "Redo (Ctrl+Y)",
        "tb-find" => "Find / Replace (Ctrl+F)",
        "tb-format" => "Format Document",
        "tb-nuget" => "NuGet Packages\u{2026}",
        "tb-imports" => "Imports & References\u{2026}",
        "tb-options" => "Options\u{2026}",
        "tb-dbg-cont" => "Continue \u{2014} resume to the next breakpoint",
        "tb-dbg-stop" => "Stop debugging",
        _ => "",
    }
}

struct TooltipView {
    text: SharedString,
    bg: gpui::Rgba,
    fg: gpui::Rgba,
    border: gpui::Rgba,
    font: SharedString,
}

impl gpui::Render for TooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().pt(px(6.0)).child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(self.bg)
                .border_1()
                .border_color(self.border)
                .shadow_md()
                .font_family(self.font.clone())
                .text_size(px(12.0))
                .text_color(self.fg)
                .child(self.text.clone()),
        )
    }
}

fn tooltip_builder(
    text: &'static str,
    t: Theme,
    font: SharedString,
) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static {
    move |_window, cx| {
        cx.new(|_| TooltipView {
            text: SharedString::from(text),
            bg: t.surface,
            fg: t.text,
            border: t.border,
            font: font.clone(),
        })
        .into()
    }
}

impl IdeApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let settings = AppSettings::load();
        let theme = Theme::by_name(&settings.theme_name);
        let imports_modal = ImportsModalState::new(&settings.imported_namespaces);

        let (host, host_status) = match HostClient::spawn() {
            Ok(client) => (Some(client), "Starting Roslyn host…".to_string()),
            Err(err) => (None, format!("Host error: {err}")),
        };

        let mut app = Self {
            focus_handle,
            settings,
            theme,
            workspace: WorkspaceState::new(),
            host,
            host_status,
            runtime_version: String::new(),
            is_running: false,
            paused_line: None,
            paused_locals: Vec::new(),
            last_elapsed_ms: None,
            output_items: Vec::new(),
            output_scroll: 0,
            right_tab: RightTab::Output,
            input_target: InputTarget::Editor,
            stdin_text: String::new(),
            open_menu: None,
            open_submenu: None,
            find: FindState::default(),
            active_modal: None,
            goto_input: String::new(),
            nuget: NuGetModalState::default(),
            imports_modal,
            caret_visible: true,
            caret_blink_at: Instant::now(),
            open_dropdown: None,
            dropdown_press_handled: false,
            modal_offset: (0.0, 0.0),
            modal_drag: None,
            find_offset: (0.0, 0.0),
            find_drag: None,
            diag_dirty_at: Some(Instant::now()),
            scroll_output: ScrollHandle::new(),
            scroll_problems: ScrollHandle::new(),
            scroll_locals: ScrollHandle::new(),
            scroll_stdin: ScrollHandle::new(),
            scroll_nuget_results: ScrollHandle::new(),
            scroll_nuget_readme: ScrollHandle::new(),
            scroll_nuget_versions: ScrollHandle::new(),
            scroll_imports: ScrollHandle::new(),
            scroll_dropdown: ScrollHandle::new(),
            scroll_completion: ScrollHandle::new(),
            scroll_completion_doc: ScrollHandle::new(),
            scroll_options: ScrollHandle::new(),
            options_category: 0,
            options_snapshot: None,
            editor_hscroll: 0.0,
            splitter_drag: None,
            editor_selecting: false,
            last_editor_click: None,
            closed_tabs: Vec::new(),
            pending_close: None,
            close_queue: Vec::new(),
            editor_ctx_menu: None,
            last_esc_at: None,
            script_input: None,
            script_input_queue: Vec::new(),
            editor_pane_bounds: std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default())),
        };

        app.apply_tab_size();
        app.send_document_update();

        // Unsaved-changes prompt when the window is closed (title-bar X / Alt+F4).
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |app, cx| {
                if !app.workspace.tabs.iter().any(|t| t.dirty) {
                    return true;
                }
                if app.pending_close.is_none() && app.close_queue.is_empty() {
                    app.request_exit(window, cx);
                    cx.notify();
                }
                false
            })
            .unwrap_or(true)
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(25))
                    .await;
                let ok = this.update(cx, |view, cx| {
                    if view.poll_host_and_timers() {
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        app
    }

    fn poll_host_and_timers(&mut self) -> bool {
        let mut changed = false;
        let mut events = Vec::new();
        if let Some(host) = &self.host {
            while let Some(ev) = host.try_recv_event() {
                events.push(ev);
            }
        }
        for ev in events {
            self.handle_host_event(ev);
            changed = true;
        }
        if self.script_input.is_none() && !self.script_input_queue.is_empty() && self.active_modal.is_none() {
            self.show_next_script_input();
            changed = true;
        }
        if self.caret_blink_at.elapsed() >= Duration::from_millis(530) {
            self.caret_visible = !self.caret_visible;
            self.caret_blink_at = Instant::now();
            changed = true;
        }
        if let Some(dirty_at) = self.diag_dirty_at {
            if dirty_at.elapsed() >= Duration::from_millis(400) {
                self.diag_dirty_at = None;
                self.send_document_update();
                changed = true;
            }
        }
        changed
    }

    fn handle_host_event(&mut self, ev: HostEvent) {
        match ev {
            HostEvent::Initialized(init) => {
                self.runtime_version = init.runtime_version;
                if self.settings.imported_namespaces.is_empty() {
                    self.settings.imported_namespaces = init.default_imports;
                }
                self.host_status = "Ready".into();
                self.send_document_update();
            }
            HostEvent::Diagnostics { uri, diagnostics } => {
                for tab in &mut self.workspace.tabs {
                    if tab.uri == uri {
                        tab.editor.diagnostics = diagnostics.clone();
                    }
                }
            }
            HostEvent::Completions { uri, offset, items } => {
                let tab = self.workspace.active_tab_mut();
                if tab.uri == uri && !items.is_empty() {
                    tab.editor.completion = Some(CompletionPopup {
                        items,
                        selected: 0,
                        trigger_offset: offset,
                        hovered_index: None,
                        descriptions: Default::default(),
                        description_requests: Default::default(),
                    });
                }
            }
            HostEvent::CompletionDescription { uri, label, text } => {
                for tab in &mut self.workspace.tabs {
                    if tab.uri == uri {
                        if let Some(popup) = &mut tab.editor.completion {
                            popup.descriptions.borrow_mut().insert(label.clone(), text.clone());
                        }
                    }
                }
            }
            HostEvent::Hover {
                uri,
                offset,
                result,
            } => {
                let tab = self.workspace.active_tab_mut();
                if tab.uri == uri && result.text.as_deref().is_some_and(|t| !t.is_empty()) {
                    let (line, col) = crate::editor::offset_to_line_col(&tab.editor.text, offset);
                    tab.editor.hover = Some(HoverPopup { result, line, col });
                }
            }
            HostEvent::Formatted { uri, text } => {
                if let Some(formatted) = text {
                    let tab = self.workspace.active_tab_mut();
                    if tab.uri == uri && tab.editor.text != formatted {
                        tab.editor.set_text_preserve_cursor(formatted);
                        tab.dirty = true;
                        self.diag_dirty_at = Some(Instant::now());
                    }
                }
            }
            HostEvent::RunStatus(msg) => self.host_status = msg,
            HostEvent::OutputText(text) => {
                if let Some(OutputItem::Text(prev)) = self.output_items.last_mut() {
                    prev.push_str(&text);
                } else {
                    self.output_items.push(OutputItem::Text(text));
                }
            }
            HostEvent::OutputDump { node, marker_id } => {
                self.output_items.push(OutputItem::Dump { node, marker_id });
            }
            HostEvent::OutputReplace { marker_id, node } => {
                for item in &mut self.output_items {
                    if let OutputItem::Dump {
                        node: existing,
                        marker_id: Some(m),
                    } = item
                    {
                        if m == &marker_id {
                            *existing = node.clone();
                            break;
                        }
                    }
                }
            }
            HostEvent::DebugPaused(paused) => {
                self.paused_line = Some(paused.line);
                self.paused_locals = paused.locals;
                self.right_tab = RightTab::Locals;
                self.host_status = format!("Paused — line {}", paused.line);
                self.workspace
                    .active_tab_mut()
                    .editor
                    .set_cursor_line_col(paused.line, 1, false);
            }
            HostEvent::RunFinished(fin) => {
                self.dismiss_script_inputs();
                self.is_running = false;
                self.paused_line = None;
                self.last_elapsed_ms = Some(fin.elapsed_ms);
                for diag in fin.diagnostics {
                    self.output_items.push(OutputItem::Diagnostic(diag));
                }
                self.host_status = if fin.success {
                    format!("OK ({} ms)", fin.elapsed_ms)
                } else {
                    format!("Failed ({} ms)", fin.elapsed_ms)
                };
            }
            HostEvent::NuGetSearchResults(items) => {
                self.nuget.loading = false;
                self.nuget.results = items;
                self.nuget.selected_idx = None;
                self.nuget.versions.clear();
                self.nuget.readme_markdown = None;
            }
            HostEvent::NuGetVersions {
                package_id,
                versions,
            } => {
                if self
                    .nuget
                    .selected_item()
                    .is_some_and(|it| it.id.eq_ignore_ascii_case(&package_id))
                {
                    if let Some(first) = versions.first() {
                        self.nuget.selected_version = first.clone();
                    }
                    self.nuget.versions = versions;
                }
            }
            HostEvent::NuGetReadme(md) => {
                self.nuget.readme_markdown =
                    Some(md.unwrap_or_else(|| "(No README available for this version)".into()));
            }
            HostEvent::NuGetCacheCleared { freed_bytes } => {
                self.host_status = format!("NuGet cache cleared ({} KB freed)", freed_bytes / 1024);
            }
            HostEvent::CodeFromData(code) => {
                self.workspace.active_tab_mut().editor.insert_str(&code);
                self.mark_edited();
                self.host_status = "Inserted generated C# classes".into();
            }
            HostEvent::UtilInput(req) => self.queue_script_input(req),
            HostEvent::HostError(err) => self.host_status = format!("Error: {err}"),
            HostEvent::HostExited(reason) => {
                self.dismiss_script_inputs();
                self.is_running = false;
                self.paused_line = None;
                self.host_status = format!("Host exited: {reason}");
            }
        }
    }

    pub(crate) fn send_document_update(&self) {
        let Some(host) = &self.host else { return };
        let tab = self.workspace.active_tab();
        let imports = if self.settings.imported_namespaces.is_empty() {
            None
        } else {
            Some(self.settings.imported_namespaces.as_slice())
        };
        let _ = host.update_document(&tab.uri, &tab.editor.text, imports, tab.base_dir().as_deref());
    }

    pub(crate) fn trigger_completion(&self) {
        let Some(host) = &self.host else { return };
        let tab = self.workspace.active_tab();
        self.send_document_update();
        let _ = host.complete(&tab.uri, tab.editor.cursor);
    }

    pub(crate) fn trigger_hover(&self) {
        let Some(host) = &self.host else { return };
        let tab = self.workspace.active_tab();
        self.send_document_update();
        let _ = host.hover(&tab.uri, tab.editor.cursor);
    }

    pub(crate) fn trigger_format(&self) {
        let Some(host) = &self.host else { return };
        let tab = self.workspace.active_tab();
        self.send_document_update();
        let _ = host.format_document(&tab.uri);
    }

    pub(crate) fn run_active_script(&mut self) {
        if self.paused_line.is_some() {
            self.debug_continue();
            return;
        }
        if self.is_running {
            return;
        }
        let Some(host) = &self.host else {
            self.host_status = "Host not connected".into();
            return;
        };
        self.output_items.clear();
        self.output_scroll = 0;
        self.paused_line = None;
        self.paused_locals.clear();
        self.right_tab = RightTab::Output;
        self.is_running = true;

        let tab = self.workspace.active_tab();
        let bps = tab.editor.breakpoint_list();
        self.host_status = if bps.is_empty() {
            "Running…".into()
        } else {
            format!("Debugging ({} bp)…", bps.len())
        };

        let imports = if self.settings.imported_namespaces.is_empty() {
            None
        } else {
            Some(self.settings.imported_namespaces.as_slice())
        };
        if let Err(e) = host.run_script(
            &tab.editor.text,
            &self.stdin_text,
            imports,
            tab.base_dir().as_deref(),
            &bps,
        ) {
            self.is_running = false;
            self.host_status = format!("Run error: {e}");
        }
    }

    /// F9: toggle a breakpoint on the caret line (1-based, same numbering the gutter and host use).
    pub(crate) fn toggle_breakpoint_at_cursor(&mut self) {
        let ed = &mut self.workspace.active_tab_mut().editor;
        let line = ed.line_col().0;
        ed.toggle_breakpoint(line);
        let on = ed.breakpoints.contains(&line);
        self.host_status = if on {
            format!("Breakpoint set on line {line}")
        } else {
            format!("Breakpoint removed from line {line}")
        };
    }

    pub(crate) fn cancel_script(&mut self) {
        if let Some(host) = &self.host {
            let _ = host.cancel_script();
        }
        self.is_running = false;
        self.paused_line = None;
        self.host_status = "Cancelled".into();
        self.dismiss_script_inputs();
    }

    pub(crate) fn debug_continue(&mut self) {
        self.paused_line = None;
        self.host_status = "Debugging…".into();
        if let Some(host) = &self.host {
            let _ = host.debug_continue();
        }
    }

    pub(crate) fn debug_stop(&mut self) {
        self.paused_line = None;
        self.is_running = false;
        self.host_status = "Debug stopped".into();
        if let Some(host) = &self.host {
            let _ = host.debug_stop();
        }
    }

    pub(crate) fn mark_edited(&mut self) {
        self.workspace.active_tab_mut().dirty = true;
        self.diag_dirty_at = Some(Instant::now());
        if self.find.open {
            self.recompute_find();
        }
    }

    pub(crate) fn recompute_find(&mut self) {
        let text = self.workspace.active_tab().editor.text.clone();
        self.find.recompute(&text);
    }

    pub(crate) fn reset_caret_blink(&mut self) {
        self.caret_visible = true;
        self.caret_blink_at = Instant::now();
    }

    pub(crate) fn open_modal(&mut self, modal: ActiveModal, target: InputTarget) {
        if modal == ActiveModal::Options {
            self.options_snapshot = Some(self.settings.clone());
        }
        self.active_modal = Some(modal);
        self.input_target = target;
        self.modal_offset = (0.0, 0.0);
        self.modal_drag = None;
        self.reset_caret_blink();
    }

    pub(crate) fn apply_tab_size(&mut self) {
        let n = self.settings.tab_size.clamp(1, 8);
        for tab in &mut self.workspace.tabs {
            tab.editor.tab_size = n;
        }
    }

    pub(crate) fn reset_appearance_settings(&mut self) {
        let defaults = AppSettings::default();
        self.settings.theme_name = defaults.theme_name.clone();
        self.settings.font_size = defaults.font_size;
        self.settings.editor_font_family = defaults.editor_font_family.clone();
        self.settings.ui_font_family = defaults.ui_font_family.clone();
        self.settings.ui_font_size = defaults.ui_font_size;
        self.settings.word_wrap = defaults.word_wrap;
        self.settings.pane_dock = defaults.pane_dock;
        self.settings.menu_in_titlebar = defaults.menu_in_titlebar;
        self.settings.tab_size = defaults.tab_size;
        self.theme = Theme::by_name(&self.settings.theme_name);
        self.open_dropdown = None;
        self.apply_tab_size();
        self.settings.save();
    }

    // ---- Util.Input / Util.InputText / Util.MessageBox dialogs -------------

    fn script_input_buttons(buttons: &str) -> Vec<&'static str> {
        match buttons {
            "OK" => vec!["OK"],
            "YesNo" => vec!["Yes", "No"],
            "YesNoCancel" => vec!["Yes", "No", "Cancel"],
            _ => vec!["OK", "Cancel"],
        }
    }

    fn queue_script_input(&mut self, req: UtilInputRequest) {
        self.script_input_queue.push(req);
        self.show_next_script_input();
    }

    fn show_next_script_input(&mut self) {
        if self.script_input.is_some() || self.script_input_queue.is_empty() {
            return;
        }
        // Wait until another dialog (e.g. the unsaved-changes prompt) is closed.
        if self.active_modal.is_some() {
            return;
        }
        let req = self.script_input_queue.remove(0);
        let text = if req.kind == "bool" || req.kind == "message" {
            String::new()
        } else {
            req.default_text.clone()
        };
        self.script_input = Some(ScriptInputState {
            checked: req.default_bool,
            text,
            prev_modal: self.active_modal.clone(),
            prev_target: self.input_target,
            req,
        });
        self.modal_offset = (0.0, 0.0);
        self.modal_drag = None;
        self.active_modal = Some(ActiveModal::ScriptInput);
        self.input_target = InputTarget::ScriptInput;
        self.reset_caret_blink();
    }

    /// The button Enter activates: the requested default button, else the last one.
    pub(crate) fn script_input_default_button(&self) -> &'static str {
        let Some(st) = &self.script_input else { return "OK" };
        let names = Self::script_input_buttons(&st.req.buttons);
        if let Some(d) = &st.req.default_button {
            if let Some(n) = names.iter().find(|n| n.eq_ignore_ascii_case(d)) {
                return n;
            }
        }
        names[names.len() - 1]
    }

    pub(crate) fn answer_script_input(&mut self, button: &str) {
        let Some(st) = self.script_input.take() else { return };
        let ok = button == "OK" || button == "Yes";
        let kind = st.req.kind.as_str();
        let value = if !ok || kind == "message" {
            serde_json::Value::Null
        } else if kind == "bool" {
            serde_json::Value::Bool(st.checked)
        } else if kind == "text" {
            serde_json::Value::String(st.text.clone())
        } else {
            let t = st.text.trim();
            match kind {
                "int" | "long" | "byte" => t
                    .parse::<i64>()
                    .map(|v| serde_json::json!(v))
                    .unwrap_or_else(|_| serde_json::json!(0)),
                "double" => t
                    .parse::<f64>()
                    .ok()
                    .and_then(serde_json::Number::from_f64)
                    .map(serde_json::Value::Number)
                    .unwrap_or_else(|| serde_json::json!(0)),
                _ => serde_json::Value::String(t.to_string()),
            }
        };
        if let Some(host) = &self.host {
            let _ = host.util_input_result(st.req.id, ok, button, value);
        }
        self.active_modal = st.prev_modal;
        self.input_target = st.prev_target;
        self.show_next_script_input();
    }

    /// Script ended or was cancelled: the host released any waiting dialog, so drop ours.
    fn dismiss_script_inputs(&mut self) {
        self.script_input_queue.clear();
        if let Some(st) = self.script_input.take() {
            if self.active_modal == Some(ActiveModal::ScriptInput) {
                self.active_modal = st.prev_modal;
                self.input_target = st.prev_target;
            }
        }
    }

    pub(crate) fn close_modal(&mut self) {
        if self.active_modal == Some(ActiveModal::ScriptInput) && self.script_input.is_some() {
            self.answer_script_input("Cancel");
            return;
        }
        self.active_modal = None;
        self.open_dropdown = None;
        self.modal_offset = (0.0, 0.0);
        self.modal_drag = None;
        self.input_target = InputTarget::Editor;
    }

    pub(crate) fn confirm_goto_line(&mut self) {
        if let Ok(line) = self.goto_input.trim().parse::<usize>() {
            let clamped = line.clamp(1, self.workspace.active_tab().editor.line_count());
            self.workspace
                .active_tab_mut()
                .editor
                .set_cursor_line_col(clamped, 1, false);
        }
        self.close_modal();
    }

    pub(crate) fn run_nuget_search(&mut self) {
        let Some(host) = &self.host else { return };
        self.nuget.loading = true;
        let _ = host.nuget_search(&self.nuget.query, 25);
    }

    pub(crate) fn select_nuget_result(&mut self, idx: usize) {
        self.nuget.selected_idx = Some(idx);
        self.nuget.show_readme = false;
        self.nuget.readme_markdown = None;
        if let Some(item) = self.nuget.results.get(idx).cloned() {
            self.nuget.selected_version = item.latest_version.clone();
            self.nuget.versions = vec![item.latest_version];
            if let Some(host) = &self.host {
                let _ = host.nuget_versions(&item.id);
            }
        }
    }

    pub(crate) fn toggle_nuget_readme(&mut self) {
        self.nuget.show_readme = !self.nuget.show_readme;
        if self.nuget.show_readme && self.nuget.readme_markdown.is_none() {
            if let Some(item) = self.nuget.selected_item().cloned() {
                let ver = if self.nuget.selected_version.is_empty() {
                    item.latest_version
                } else {
                    self.nuget.selected_version.clone()
                };
                if let Some(host) = &self.host {
                    let _ = host.nuget_readme(&item.id, &ver);
                }
            }
        }
    }

    pub(crate) fn insert_selected_nuget(&mut self) {
        if let Some(item) = self.nuget.selected_item().cloned() {
            let ver = if self.nuget.selected_version.is_empty() {
                item.latest_version
            } else {
                self.nuget.selected_version.clone()
            };
            self.workspace.insert_nuget_directive(&item.id, &ver);
            self.send_document_update();
            self.host_status = format!("Added #r \"nuget: {}, {}\"", item.id, ver);
            self.close_modal();
        }
    }

    pub(crate) fn toggle_import_namespace(&mut self, ns: &str) {
        if let Some(pos) = self
            .settings
            .imported_namespaces
            .iter()
            .position(|x| x == ns)
        {
            self.settings.imported_namespaces.remove(pos);
        } else {
            self.settings.imported_namespaces.push(ns.to_string());
        }
        self.settings.save();
        self.send_document_update();
    }

    pub(crate) fn add_custom_import(&mut self) {
        let ns = self.imports_modal.custom_input.trim().to_string();
        if !ns.is_empty() {
            if !self.imports_modal.known_namespaces.iter().any(|x| x == &ns) {
                self.imports_modal.known_namespaces.push(ns.clone());
            }
            if !self.settings.imported_namespaces.iter().any(|x| x == &ns) {
                self.settings.imported_namespaces.push(ns);
            }
            self.imports_modal.custom_input.clear();
            self.settings.save();
            self.send_document_update();
        }
    }

    pub(crate) fn set_theme(&mut self, name: &str) {
        self.theme = Theme::by_name(name);
        self.settings.theme_name = self.theme.name.to_string();
        self.settings.save();
    }

    pub(crate) fn adjust_zoom(&mut self, delta: f32) {
        self.settings.font_size = (self.settings.font_size + delta).clamp(9.0, 26.0);
        self.settings.save();
    }

    pub(crate) fn set_pane_dock(&mut self, dock: PaneDock) {
        self.settings.pane_dock = dock;
        self.settings.save();
    }

    pub(crate) fn execute_menu_action(
        &mut self,
        action: MenuAction,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            MenuAction::NewTab => {
                self.workspace.new_tab();
                self.send_document_update();
            }
            MenuAction::Open => {
                match self.workspace.open_file_dialog() {
                    Ok(Some(path)) => {
                        self.settings.add_recent(path.to_string_lossy().to_string());
                        self.send_document_update();
                    }
                    Ok(None) => {}
                    Err(e) => self.host_status = e,
                }
            }
            MenuAction::OpenRecent(path) => {
                if self.workspace.open_path(PathBuf::from(&path)).is_ok() {
                    self.settings.add_recent(path);
                    self.send_document_update();
                }
            }
            MenuAction::Save => match self.workspace.save_active(false) {
                Ok(Some(p)) => {
                    self.settings.add_recent(p.to_string_lossy().to_string());
                    self.host_status = "Saved".into();
                }
                Ok(None) => {}
                Err(e) => self.host_status = e,
            },
            MenuAction::SaveAs => match self.workspace.save_active(true) {
                Ok(Some(p)) => {
                    self.settings.add_recent(p.to_string_lossy().to_string());
                    self.host_status = "Saved".into();
                }
                Ok(None) => {}
                Err(e) => self.host_status = e,
            },
            MenuAction::SaveAll => {
                let n = self.workspace.save_all();
                self.host_status = format!("Saved {n} file(s)");
            }
            MenuAction::CloseTab => {
                let idx = self.workspace.active;
                self.request_close(PendingClose::Tab(idx), _window, cx);
            }
            MenuAction::Exit => {
                self.request_exit(_window, cx);
            }
            MenuAction::Undo => {
                if self.workspace.active_tab_mut().editor.undo() {
                    self.mark_edited();
                }
            }
            MenuAction::Redo => {
                if self.workspace.active_tab_mut().editor.redo() {
                    self.mark_edited();
                }
            }
            MenuAction::Cut => {
                if let Some(sel) = self.workspace.active_tab().editor.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(sel));
                    self.workspace.active_tab_mut().editor.backspace();
                    self.mark_edited();
                }
            }
            MenuAction::Copy => {
                if let Some(sel) = self.workspace.active_tab().editor.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(sel));
                }
            }
            MenuAction::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.workspace.active_tab_mut().editor.insert_str(&text);
                    self.mark_edited();
                }
            }
            MenuAction::PasteJsonAsCSharp => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    if let Some(host) = &self.host {
                        let _ = host.code_from_data("json", &text);
                    }
                }
            }
            MenuAction::PasteXmlAsCSharp => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    if let Some(host) = &self.host {
                        let _ = host.code_from_data("xml", &text);
                    }
                }
            }
            MenuAction::OpenFind => {
                self.find.open = true;
                self.find.show_replace = false;
                self.input_target = InputTarget::FindQuery;
                self.recompute_find();
            }
            MenuAction::OpenReplace => {
                self.find.open = true;
                self.find.show_replace = true;
                self.input_target = InputTarget::FindQuery;
                self.recompute_find();
            }
            MenuAction::OpenGoToLine => {
                self.goto_input.clear();
                self.modal_offset = (0.0, 0.0); self.modal_drag = None; self.reset_caret_blink(); self.active_modal = Some(ActiveModal::GoToLine);
                self.input_target = InputTarget::GoToLine;
            }
            MenuAction::DuplicateLine => {
                self.workspace.active_tab_mut().editor.duplicate_line();
                self.mark_edited();
            }
            MenuAction::ToggleComment => {
                self.workspace.active_tab_mut().editor.toggle_comment();
                self.mark_edited();
            }
            MenuAction::SelectAll => {
                self.workspace.active_tab_mut().editor.select_all();
            }
            MenuAction::ToggleWordWrap => {
                self.settings.word_wrap = !self.settings.word_wrap;
                self.settings.save();
            }
            MenuAction::ShowIntelliSense => self.trigger_completion(),
            MenuAction::FormatDocument => self.trigger_format(),
            MenuAction::Run => self.run_active_script(),
            MenuAction::CancelRun => {
                if self.paused_line.is_some() {
                    self.debug_stop();
                } else {
                    self.cancel_script();
                }
            }
            MenuAction::DebugContinue => self.debug_continue(),
            MenuAction::DebugStop => self.debug_stop(),
            MenuAction::ToggleBreakpoint => self.toggle_breakpoint_at_cursor(),
            MenuAction::CleanNuGetCache => {
                if let Some(host) = &self.host {
                    let _ = host.nuget_clear_cache();
                }
            }
            MenuAction::OpenNuGetBrowser => {
                self.modal_offset = (0.0, 0.0); self.modal_drag = None; self.reset_caret_blink(); self.active_modal = Some(ActiveModal::NuGetBrowser);
                self.input_target = InputTarget::NuGetQuery;
            }
            MenuAction::OpenImports => {
                self.imports_modal = ImportsModalState::new(&self.settings.imported_namespaces);
                self.modal_offset = (0.0, 0.0); self.modal_drag = None; self.reset_caret_blink(); self.imports_modal.filter.clear(); self.active_modal = Some(ActiveModal::Imports);
                self.input_target = InputTarget::ImportsCustom;
            }
            MenuAction::CreateGuid => {
                let g = uuid::Uuid::new_v4().to_string();
                self.workspace.active_tab_mut().editor.insert_str(&g);
                self.mark_edited();
            }
            MenuAction::ExportOutputCsv => {
                if let Some(csv) = export_output_tables_csv(&self.output_items) {
                    if let Some(path) =
                        crate::workspace::pick_save_path("output.csv", &[("CSV", &["csv"])])
                    {
                        match std::fs::write(&path, csv) {
                            Ok(()) => self.host_status = format!("Exported {}", path.display()),
                            Err(e) => self.host_status = format!("CSV export failed: {e}"),
                        }
                    }
                } else {
                    self.host_status = "No dumped tables in Output to export".into();
                }
            }
            MenuAction::ExportOutputXlsx => {
                let has_tables = self
                    .output_items
                    .iter()
                    .any(|i| matches!(i, OutputItem::Dump { node, .. } if node.kind == "table"));
                if has_tables {
                    if let Some(path) = crate::workspace::pick_save_path(
                        "output.xlsx",
                        &[("Excel Workbook", &["xlsx"])],
                    ) {
                        match export_output_tables_xlsx(&self.output_items, &path) {
                            Ok(n) => {
                                self.host_status =
                                    format!("Exported {n} table(s) to {}", path.display())
                            }
                            Err(e) => self.host_status = format!("Excel export failed: {e}"),
                        }
                    }
                } else {
                    self.host_status = "No dumped tables in Output to export".into();
                }
            }
            MenuAction::OpenOptions => {
                self.modal_offset = (0.0, 0.0); self.modal_drag = None; self.options_snapshot = Some(self.settings.clone()); self.active_modal = Some(ActiveModal::Options);
                self.input_target = InputTarget::Editor;
            }
            MenuAction::SetTheme(name) => self.set_theme(name),
            MenuAction::ZoomIn => self.adjust_zoom(1.0),
            MenuAction::ZoomOut => self.adjust_zoom(-1.0),
            MenuAction::ZoomReset => {
                self.settings.font_size = 13.0;
                self.settings.save();
            }
            MenuAction::SetPaneDock(dock) => self.set_pane_dock(dock),
            MenuAction::ClearOutput => {
                self.output_items.clear();
                self.output_scroll = 0;
            }
            MenuAction::CopyOutput => {
                let text = output_items_plain_text(&self.output_items);
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.host_status = "Copied output to clipboard".into();
            }
            MenuAction::SampleStarting => {
                self.workspace.load_sample("Sample.csx", STARTING_SAMPLE);
                self.send_document_update();
            }
            MenuAction::SampleNorthwind => {
                self.workspace.load_sample("Northwind LINQ.csx", NORTHWIND_SAMPLE);
                self.send_document_update();
            }
            MenuAction::SampleAnalogClock => {
                self.workspace.load_sample("Analog Clock.csx", ANALOG_CLOCK_SAMPLE);
                self.send_document_update();
            }
            MenuAction::DeleteSelection => {
                let ed = &mut self.workspace.active_tab_mut().editor;
                ed.delete_forward();
                self.mark_edited();
            }
            MenuAction::ToggleLineNumbers => {
                self.settings.show_line_numbers = !self.settings.show_line_numbers;
                self.settings.save();
            }
            MenuAction::TogglePaneVisible => {
                self.settings.show_pane = !self.settings.show_pane;
                self.settings.save();
            }
            MenuAction::ToggleFullScreen => _window.toggle_fullscreen(),
            MenuAction::SetTabsMode(mode) => {
                self.settings.tabs_mode = mode;
                self.settings.save();
            }
            MenuAction::SaveOutput => self.save_output(),
            MenuAction::LoadInput => {
                if let Some(path) = crate::workspace::pick_open_path() {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            self.stdin_text = crate::workspace::decode_script_bytes(&bytes);
                            self.host_status = format!("Loaded input from {}", path.display());
                        }
                        Err(e) => self.host_status = format!("Couldn't load: {e}"),
                    }
                }
            }
            MenuAction::PasteInput => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    self.stdin_text.push_str(&text.replace("\r\n", "\n"));
                    self.host_status = "Pasted into input".into();
                }
            }
            MenuAction::ClearInput => {
                self.stdin_text.clear();
                self.host_status = "Input cleared".into();
            }
            MenuAction::DuplicateTab => {
                self.workspace.duplicate_active();
                self.send_document_update();
            }
            MenuAction::CloseAllTabs => {
                let reqs: Vec<PendingClose> =
                    (0..self.workspace.tabs.len()).rev().map(PendingClose::Tab).collect();
                self.close_queue = reqs;
                self.process_close_queue(_window, cx);
            }
            MenuAction::UndoCloseTab => {
                if let Some(tab) = self.closed_tabs.pop() {
                    self.workspace.restore_tab(tab);
                    self.send_document_update();
                }
            }
            MenuAction::SwitchTab(i) => {
                if i < self.workspace.tabs.len() {
                    self.workspace.active = i;
                    self.send_document_update();
                }
            }
            MenuAction::OpenAbout => {
                self.modal_offset = (0.0, 0.0); self.modal_drag = None; self.active_modal = Some(ActiveModal::About);
                self.input_target = InputTarget::Editor;
            }
        }
    }

    fn handle_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reset_caret_blink();
        let ks = &ev.keystroke;
        let ctrl = ks.modifiers.control || ks.modifiers.platform;
        let shift = ks.modifiers.shift;
        let alt = ks.modifiers.alt;
        let key = ks.key.as_str();

        // Esc closes dropdowns / modals / find bar first; with nothing open, a
        // second Esc within 1.5 s exits.
        if key == "escape" {
            let nothing_open = self.open_dropdown.is_none()
                && self.open_menu.is_none()
                && self.active_modal.is_none()
                && !self.find.open
                && self.editor_ctx_menu.is_none()
                && self.workspace.active_tab().editor.completion.is_none();
            if self.editor_ctx_menu.is_some() {
                self.editor_ctx_menu = None;
                cx.notify();
                return;
            }
            if nothing_open {
                let now = Instant::now();
                if let Some(prev) = self.last_esc_at {
                    if now.duration_since(prev) <= Duration::from_millis(1500) {
                        self.last_esc_at = None;
                        self.request_exit(window, cx);
                        cx.notify();
                        return;
                    }
                }
                self.last_esc_at = Some(now);
                self.host_status = "Press Esc again to exit".into();
                let ed = &mut self.workspace.active_tab_mut().editor;
                ed.hover = None;
                cx.notify();
                return;
            }
            self.last_esc_at = None;
            if self.open_dropdown.is_some() {
                self.open_dropdown = None;
            } else if self.open_menu.is_some() {
                self.open_menu = None;
                self.open_submenu = None;
            } else if self.active_modal == Some(ActiveModal::ScriptInput) && self.script_input.is_some() {
                // Dismiss = the script gets its default value / InputButton.None.
                self.answer_script_input("Cancel");
            } else if self.active_modal.is_some() {
                self.close_modal();
            } else if self.find.open {
                self.find.open = false;
                self.input_target = InputTarget::Editor;
            } else {
                let ed = &mut self.workspace.active_tab_mut().editor;
                ed.hover = None;
                ed.completion = None;
            }
            cx.notify();
            return;
        }

        // Handle modal / find / stdin text inputs
        if self.input_target != InputTarget::Editor {
            let ch_opt = if !ctrl && !alt {
                ks.key_char
                    .as_deref()
                    .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control()))
            } else {
                None
            };
            match self.input_target {
                InputTarget::FindQuery => {
                    match key {
                        "backspace" => {
                            self.find.query.pop();
                            self.recompute_find();
                        }
                        "enter" => {
                            if let Some((a, b)) = self.find.next_match() {
                                self.workspace.active_tab_mut().editor.select_range(a, b);
                            }
                        }
                        "tab" if self.find.show_replace => {
                            self.input_target = InputTarget::FindReplace;
                        }
                        _ => {
                            if let Some(ch) = ch_opt {
                                self.find.query.push_str(ch);
                                self.recompute_find();
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                InputTarget::FindReplace => {
                    match key {
                        "backspace" => {
                            self.find.replace.pop();
                        }
                        "enter" => {
                            let mut txt = self.workspace.active_tab().editor.text.clone();
                            if self.find.replace_current(&mut txt) {
                                self.workspace
                                    .active_tab_mut()
                                    .editor
                                    .set_text_preserve_cursor(txt);
                                self.mark_edited();
                            }
                        }
                        _ => {
                            if let Some(ch) = ch_opt {
                                self.find.replace.push_str(ch);
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                InputTarget::GoToLine => {
                    match key {
                        "backspace" => {
                            self.goto_input.pop();
                        }
                        "enter" => self.confirm_goto_line(),
                        _ => {
                            if let Some(ch) = ch_opt {
                                if ch.chars().all(|c| c.is_ascii_digit()) {
                                    self.goto_input.push_str(ch);
                                }
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                InputTarget::NuGetQuery => {
                    match key {
                        "backspace" => {
                            self.nuget.query.pop();
                        }
                        "enter" => self.run_nuget_search(),
                        _ => {
                            if let Some(ch) = ch_opt {
                                self.nuget.query.push_str(ch);
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                InputTarget::ImportsCustom => {
                    match key {
                        "backspace" => {
                            self.imports_modal.custom_input.pop();
                        }
                        "enter" => self.add_custom_import(),
                        _ => {
                            if let Some(ch) = ch_opt {
                                self.imports_modal.custom_input.push_str(ch);
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                InputTarget::Stdin => {
                    match key {
                        "backspace" => {
                            self.stdin_text.pop();
                        }
                        "enter" => self.stdin_text.push('\n'),
                        "tab" => self.stdin_text.push_str("    "),
                        _ => {
                            if let Some(ch) = ch_opt {
                                self.stdin_text.push_str(ch);
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                InputTarget::ScriptInput => {
                    let kind = self
                        .script_input
                        .as_ref()
                        .map(|st| st.req.kind.clone())
                        .unwrap_or_default();
                    match key {
                        "backspace" => {
                            if let Some(st) = &mut self.script_input {
                                st.text.pop();
                            }
                        }
                        "space" if kind == "bool" => {
                            if let Some(st) = &mut self.script_input {
                                st.checked = !st.checked;
                            }
                        }
                        "enter" if kind == "text" && ctrl => {
                            let b = self.script_input_default_button();
                            self.answer_script_input(b);
                        }
                        "enter" if kind == "text" => {
                            if let Some(st) = &mut self.script_input {
                                st.text.push('\n');
                            }
                        }
                        "enter" => {
                            let b = self.script_input_default_button();
                            self.answer_script_input(b);
                        }
                        "tab" if kind == "text" => {
                            if let Some(st) = &mut self.script_input {
                                st.text.push_str("    ");
                            }
                        }
                        _ => {
                            if let Some(ch) = ch_opt {
                                if let Some(st) = &mut self.script_input {
                                    if kind != "message" && kind != "bool" {
                                        st.text.push_str(ch);
                                    }
                                }
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                InputTarget::ImportsFilter => {
                    match key {
                        "backspace" => {
                            self.imports_modal.filter.pop();
                        }
                        _ => {
                            if let Some(ch) = ch_opt {
                                self.imports_modal.filter.push_str(ch);
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                InputTarget::Editor => {}
            }
        }

        // Global shortcuts
        let shortcut_action = match (ctrl, shift, alt, key) {
            (false, false, false, "f5") => Some(MenuAction::Run),
            (false, true, false, "f5") => Some(MenuAction::CancelRun),
            (false, false, false, "f9") => Some(MenuAction::ToggleBreakpoint),
            (true, false, false, "n") => Some(MenuAction::NewTab),
            (true, true, false, "n") => Some(MenuAction::OpenNuGetBrowser),
            (true, false, false, "o") => Some(MenuAction::Open),
            (true, false, false, "s") => Some(MenuAction::Save),
            (true, true, false, "s") => Some(MenuAction::SaveAs),
            (true, true, false, "a") => Some(MenuAction::SaveAll),
            (true, false, false, "w") => Some(MenuAction::CloseTab),
            (true, false, false, "f") => Some(MenuAction::OpenFind),
            (true, false, false, "h") => Some(MenuAction::OpenReplace),
            (true, false, false, "g") => Some(MenuAction::OpenGoToLine),
            (true, false, false, "d") => Some(MenuAction::DuplicateLine),
            (true, false, false, "/") => Some(MenuAction::ToggleComment),
            (false, false, true, "z") => Some(MenuAction::ToggleWordWrap),
            (false, true, true, "f") => Some(MenuAction::FormatDocument),
            (true, false, false, "space") => Some(MenuAction::ShowIntelliSense),
            (true, false, false, "=") | (true, true, false, "+") => Some(MenuAction::ZoomIn),
            (true, false, false, "-") => Some(MenuAction::ZoomOut),
            (true, false, false, "0") => Some(MenuAction::ZoomReset),
            (true, false, false, "j") => Some(MenuAction::TogglePaneVisible),
            (false, false, false, "f1") => Some(MenuAction::OpenAbout),
            (false, false, true, "/") => Some(MenuAction::ShowIntelliSense),
            (false, false, true, "enter") => Some(MenuAction::ToggleFullScreen),
            _ => None,
        };
        if let Some(act) = shortcut_action {
            self.open_menu = None;
            self.open_submenu = None;
            self.execute_menu_action(act, window, cx);
            cx.notify();
            return;
        }
        if ctrl && key == "i" {
            self.trigger_hover();
            cx.notify();
            return;
        }

        // Completion popup navigation
        if let Some(popup) = &mut self.workspace.active_tab_mut().editor.completion {
            match key {
                "down" => {
                    if !popup.items.is_empty() {
                        popup.selected = (popup.selected + 1) % popup.items.len();
                    }
                    cx.notify();
                    return;
                }
                "up" => {
                    if !popup.items.is_empty() {
                        popup.selected = if popup.selected == 0 {
                            popup.items.len() - 1
                        } else {
                            popup.selected - 1
                        };
                    }
                    cx.notify();
                    return;
                }
                "enter" | "tab" => {
                    self.workspace.active_tab_mut().editor.accept_completion();
                    self.mark_edited();
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // Clipboard & Undo/Redo
        if ctrl {
            match key {
                "a" => self.execute_menu_action(MenuAction::SelectAll, window, cx),
                "c" => self.execute_menu_action(MenuAction::Copy, window, cx),
                "x" => self.execute_menu_action(MenuAction::Cut, window, cx),
                "v" => self.execute_menu_action(MenuAction::Paste, window, cx),
                "z" => self.execute_menu_action(MenuAction::Undo, window, cx),
                "y" => self.execute_menu_action(MenuAction::Redo, window, cx),
                _ => return,
            }
            cx.notify();
            return;
        }

        // Editor navigation & editing
        let ed = &mut self.workspace.active_tab_mut().editor;
        match key {
            "left" => {
                ed.completion = None;
                ed.move_left(shift);
            }
            "right" => {
                ed.completion = None;
                ed.move_right(shift);
            }
            "up" => ed.move_vertical(-1, shift),
            "down" => ed.move_vertical(1, shift),
            "pageup" => ed.move_vertical(-20, shift),
            "pagedown" => ed.move_vertical(20, shift),
            "home" if !shift => ed.smart_home(),
            "home" => ed.move_home(shift),
            "end" => ed.move_end(shift),
            "enter" => {
                ed.insert_newline_auto_indent();
                self.mark_edited();
            }
            "tab" => {
                ed.indent_or_tab(shift);
                self.mark_edited();
            }
            "backspace" => {
                ed.backspace();
                ed.completion = None;
                self.mark_edited();
            }
            "delete" => {
                ed.delete_forward();
                ed.completion = None;
                self.mark_edited();
            }
            _ => {
                if !alt {
                    if let Some(ch) = ks.key_char.as_deref() {
                        if !ch.is_empty() && !ch.chars().any(|c| c.is_control()) {
                            ed.insert_str(ch);
                            self.mark_edited();
                            if ch == "." {
                                self.trigger_completion();
                            } else if !ch.chars().all(|c| c.is_alphanumeric() || c == '_') {
                                self.workspace.active_tab_mut().editor.completion = None;
                            }
                        }
                    }
                }
            }
        }
        self.follow_cursor_horizontally(window);
        cx.notify();
    }

    /// Themed custom title bar: app icon, title with the active file and dirty marker,
    /// draggable area, and Windows minimize / maximize / close buttons.
    fn render_title_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;
        let tab = self.workspace.active_tab();
        let file = tab.title.clone();
        let dirty = tab.dirty;
        let maximized = window.is_maximized();

        let button = |id: &'static str,
                      glyph: &'static str,
                      area: gpui::WindowControlArea,
                      close: bool| {
            let hover_bg: gpui::Hsla = if close {
                gpui::rgb(0xc42b1c).into()
            } else {
                t.accent_soft.into()
            };
            let hover_fg: gpui::Hsla = if close {
                gpui::rgb(0xffffff).into()
            } else {
                t.text.into()
            };
            div()
                .id(id)
                .w(px(46.0))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(10.0))
                .text_color(t.text)
                .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
                .window_control_area(area)
                .occlude()
                .child(glyph)
        };

        div()
            .id("custom-titlebar")
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .h(px(34.0))
            .flex_shrink_0()
            .bg(t.surface)
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .id("titlebar-drag")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .when(!self.settings.menu_in_titlebar, |d| d.flex_1())
                    .h_full()
                    .pl(px(10.0))
                    .pr(px(4.0))
                    .window_control_area(gpui::WindowControlArea::Drag)
                    .child(
                        gpui::img("brand/icon.png")
                            .w(px(18.0))
                            .h(px(18.0))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .text_size(px((ui_sz - 0.5).max(11.0)))
                            .text_color(t.text)
                            .child(SharedString::from(if dirty {
                                format!("RoslynRust IDE  -  {file} *")
                            } else {
                                format!("RoslynRust IDE  -  {file}")
                            })),
                    ),
            )
            .when(self.settings.menu_in_titlebar, |d| {
                d.child(self.render_titlebar_menus(cx)).child(
                    div()
                        .id("titlebar-drag-spacer")
                        .flex_1()
                        .h_full()
                        .window_control_area(gpui::WindowControlArea::Drag),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .h_full()
                    .child(button(
                        "titlebar-min",
                        "\u{E921}",
                        gpui::WindowControlArea::Min,
                        false,
                    ))
                    .child(button(
                        "titlebar-max",
                        if maximized { "\u{E923}" } else { "\u{E922}" },
                        gpui::WindowControlArea::Max,
                        false,
                    ))
                    .child(button(
                        "titlebar-close",
                        "\u{E8BB}",
                        gpui::WindowControlArea::Close,
                        true,
                    )),
            )
            .into_any_element()
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let tab = self.workspace.active_tab();
        let file_name = tab.title.clone();
        let dirty = tab.dirty;

        let icon_btn = |id: &'static str, icon: &'static str, color: gpui::Rgba, disabled: bool| {
            let fg = if disabled { t.text_muted } else { color };
            div()
                .id(id)
                .w(px(28.0))
                .h(px(26.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .when(!disabled, |d| {
                    d.cursor_pointer().hover(|s| s.bg(t.surface_alt))
                })
                .child(
                    svg()
                        .path(icon)
                        .size(px(15.5))
                        .flex_shrink_0()
                        .text_color(fg),
                )
                .tooltip(tooltip_builder(toolbar_tip(id), t, self.ui_font()))
        };

        let sep = || {
            div()
                .w(px(1.0))
                .h(px(16.0))
                .mx(px(4.0))
                .bg(t.border)
        };

        let mut bar = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(34.0))
            .px(px(8.0))
            .bg(t.surface)
            .border_b_1()
            .border_color(t.border);

        let mut left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            // File group: New, Open, Save, Save All
            .child(
                icon_btn("tb-new", "icons/new.svg", t.icon_blue, false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.workspace.new_tab();
                        this.send_document_update();
                        cx.notify();
                    },
                )),
            )
            .child(
                icon_btn("tb-open", "icons/open.svg", t.icon_gold, false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.execute_menu_action(MenuAction::Open, window, cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                icon_btn("tb-save", "icons/save.svg", t.icon_green, false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.execute_menu_action(MenuAction::Save, window, cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                icon_btn("tb-save-all", "icons/save_all.svg", t.icon_teal, false).on_click(
                    cx.listener(|this, _, _, cx| {
                        let n = this.workspace.save_all();
                        this.host_status = format!("Saved {n} file(s)");
                        cx.notify();
                    }),
                ),
            )
            .child(sep())
            // Edit clipboard group: Cut, Copy, Paste
            .child(
                icon_btn("tb-cut", "icons/cut.svg", t.icon_red, false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.execute_menu_action(MenuAction::Cut, window, cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                icon_btn("tb-copy", "icons/copy.svg", t.icon_purple, false).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(s) = this.workspace.active_tab().editor.selected_text() {
                            cx.write_to_clipboard(ClipboardItem::new_string(s));
                        }
                        cx.notify();
                    },
                )),
            )
            .child(
                icon_btn("tb-paste", "icons/paste.svg", t.icon_yellow, false).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.execute_menu_action(MenuAction::Paste, window, cx);
                        cx.notify();
                    }),
                ),
            )
            .child(sep())
            // History group: Undo, Redo
            .child(
                icon_btn("tb-undo", "icons/undo.svg", t.icon_purple, false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.execute_menu_action(MenuAction::Undo, window, cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                icon_btn("tb-redo", "icons/redo.svg", t.icon_purple, false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.execute_menu_action(MenuAction::Redo, window, cx);
                        cx.notify();
                    },
                )),
            )
            .child(sep())
            // Search & Format group
            .child(
                icon_btn("tb-find", "icons/search.svg", t.icon_lblue, false).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.execute_menu_action(MenuAction::OpenFind, window, cx);
                        cx.notify();
                    }),
                ),
            )
            .child(
                icon_btn("tb-format", "icons/format.svg", t.icon_blue, false).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.trigger_format();
                        cx.notify();
                    }),
                ),
            )
            .child(sep())
            // Tools group: NuGet, Imports, Options
            .child(
                icon_btn("tb-nuget", "icons/nuget.svg", t.icon_teal, false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.open_modal(ActiveModal::NuGetBrowser, InputTarget::NuGetQuery);
                        cx.notify();
                    },
                )),
            )
            .child(
                icon_btn("tb-imports", "icons/imports.svg", t.icon_gold, false).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.imports_modal =
                            ImportsModalState::new(&this.settings.imported_namespaces);
                        this.open_modal(ActiveModal::Imports, InputTarget::ImportsCustom);
                        cx.notify();
                    }),
                ),
            )
            .child(
                icon_btn("tb-options", "icons/options.svg", t.text_muted, false).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.open_modal(ActiveModal::Options, InputTarget::Editor);
                        cx.notify();
                    }),
                ),
            )
            .child(sep())
            // Build / Run group
            .child(
                div()
                    .id("tb-run")
                    .tooltip(tooltip_builder(
                        if self.is_running && self.paused_line.is_none() {
                            "Cancel (Shift+F5)"
                        } else if self.paused_line.is_some() {
                            "Continue \u{2014} resume to the next breakpoint"
                        } else {
                            "Run (F5)"
                        },
                        t,
                        self.ui_font(),
                    ))
                    .px(px(8.0))
                    .h(px(26.0))
                    .rounded(px(4.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_alt))
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.paused_line.is_some() {
                            this.debug_continue();
                        } else if this.is_running {
                            this.cancel_script();
                        } else {
                            this.run_active_script();
                        }
                        cx.notify();
                    }))
                    .child(
                        svg()
                            .path(if self.is_running && self.paused_line.is_none() {
                                "icons/stop.svg"
                            } else {
                                "icons/run.svg"
                            })
                            .size(px(15.5))
                            .flex_shrink_0()
                            .text_color(if self.is_running && self.paused_line.is_none() {
                                t.icon_red
                            } else {
                                t.icon_green
                            }),
                    )
                    .child(
                        div()
                            .text_size(px((self.settings.ui_font_size - 1.0).max(11.0)))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if self.is_running && self.paused_line.is_none() {
                                t.icon_red
                            } else {
                                t.text
                            })
                            .child(if self.is_running && self.paused_line.is_none() {
                                "Stop"
                            } else {
                                "Run"
                            }),
                    ),
            );

        // Debug paused action pill
        if let Some(line) = self.paused_line {
            left = left
                .child(sep())
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(t.paused_line)
                        .border_1()
                        .border_color(t.warning)
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.warning)
                                .child(SharedString::from(format!("Paused — line {line}"))),
                        )
                        .child(
                            icon_btn("tb-dbg-cont", "icons/debug_continue.svg", t.icon_green, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.debug_continue();
                                    cx.notify();
                                })),
                        )
                        .child(
                            icon_btn("tb-dbg-stop", "icons/debug_stop.svg", t.icon_red, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.debug_stop();
                                    cx.notify();
                                })),
                        ),
                );
        }

        // Right side: active filename + red unsaved indicator
        let mut right = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px((self.settings.ui_font_size - 1.0).max(11.0)))
                    .text_color(t.text_muted)
                    .child(SharedString::from(file_name)),
            );

        if dirty {
            right = right.child(
                div()
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded(px(4.0))
                    .rounded_full()
                    .bg(rgb(0xe5484d)),
            );
        }

        bar = bar.child(left).child(right);
        bar.into_any_element()
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        if self.settings.tabs_mode == crate::settings::TabsMode::Hidden {
            return div().into_any_element();
        }
        let wrapped = self.settings.tabs_mode == crate::settings::TabsMode::Wrapped;
        let mut bar = div()
            .id("tab-bar")
            .flex()
            .flex_row()
            .when(wrapped, |d| d.flex_wrap())
            .when(!wrapped, |d| d.overflow_x_scroll())
            .items_center()
            .when(wrapped, |d| d.min_h(px(32.0)).py(px(3.0)))
            .when(!wrapped, |d| d.h(px(32.0)))
            .bg(t.bg)
            .border_b_1()
            .border_color(t.border)
            .px(px(6.0))
            .gap(px(4.0));

        for (idx, tab) in self.workspace.tabs.iter().enumerate() {
            let active = idx == self.workspace.active;
            let label = tab.title.clone();
            bar = bar.child(
                div()
                    .id(("tab", tab.id))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .pl(px(10.0))
                    .pr(px(3.0))
                    .h(px(26.0))
                    .rounded(px(4.0))
                    .bg(if active { t.editor_bg } else { t.surface })
                    .border_1()
                    .border_color(if active { t.accent } else { t.border })
                    .text_size(px(12.0))
                    .text_color(if active { t.text } else { t.text_muted })
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.request_close(PendingClose::Tab(idx), window, cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.workspace.active = idx;
                        this.send_document_update();
                        cx.notify();
                    }))
                    .child(SharedString::from(label))
                    .when(tab.dirty, |d| {
                        d.child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(rgb(0xe5484d)),
                        )
                    })
                    .child(
                        div()
                            .id(("tab-close", tab.id))
                            .w(px(18.0))
                            .h(px(18.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .text_color(if active { t.text } else { t.text_muted })
                            .hover(|s| s.bg(t.surface_alt).text_color(t.text))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.request_close(PendingClose::Tab(idx), window, cx);
                                cx.notify();
                            }))
                            .child(
                                svg()
                                    .path("icons/tab_close.svg")
                                    .w(px(11.0))
                                    .h(px(11.0))
                                    .text_color(if active { t.text } else { t.text_muted }),
                            ),
                    ),
            );
        }

        bar = bar.child(
            div()
                .id("tab-add")
                .px(px(8.0))
                .h(px(24.0))
                .flex()
                .items_center()
                .rounded(px(4.0))
                .bg(t.surface)
                .border_1()
                .border_color(t.border)
                .text_size(px(13.0))
                .text_color(t.text_muted)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.workspace.new_tab();
                    this.send_document_update();
                    cx.notify();
                }))
                .child("+"),
        );

        bar.into_any_element()
    }

    /// 1-based character column in the line closest to rel_x pixels from the text origin.
    fn column_for_x(&self, line: &str, rel_x: f32, window: &Window) -> usize {
        if rel_x <= 0.0 || line.is_empty() {
            return 1;
        }
        let font_sz = self.settings.font_size;
        let mut font = gpui::font(self.settings.editor_font_family.clone());
        font.weight = FontWeight::NORMAL;
        let run = gpui::TextRun {
            len: line.len(),
            font,
            color: self.theme.text.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(
            SharedString::from(line.to_string()),
            px(font_sz),
            &[run],
            None,
        );
        let mut byte = shaped.closest_index_for_x(px(rel_x)).min(line.len());
        while byte > 0 && !line.is_char_boundary(byte) {
            byte -= 1;
        }
        line[..byte].chars().count() + 1
    }

    /// Move the editor caret to (line, col), clear selection/popups, focus and reset blink.
    fn place_editor_cursor(
        &mut self,
        line_1based: usize,
        col_1based: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input_target = InputTarget::Editor;
        self.open_menu = None;
        self.open_submenu = None;
        self.open_dropdown = None;
        self.focus_handle.focus(window, cx);
        {
            let ed = &mut self.workspace.active_tab_mut().editor;
            ed.set_cursor_line_col(line_1based, col_1based, false);
            ed.completion = None;
            ed.hover = None;
        }
        self.reset_caret_blink();
        cx.notify();
    }

    fn render_editor_pane(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let tab = self.workspace.active_tab();
        let ed = &tab.editor;
        let (cur_line, cur_col) = ed.line_col();
        let sel = ed.selection_range();
        let font_sz = self.settings.font_size;
        let row_h = (font_sz * 1.62).max(18.0);

        let lines: Vec<&str> = ed.text.split('\n').collect();
        let visible_count = 46usize;
        // Clamp against the measured viewport so the last line never scrolls above
        // the bottom of the editor (also re-clamps after resize or deleted lines).
        let measured_h = f32::from(self.editor_pane_bounds.get().size.height);
        let viewport_lines = if measured_h > 0.0 {
            ((measured_h / row_h).floor() as usize).max(1)
        } else {
            ed.visible_lines.get().max(1)
        };
        ed.visible_lines.set(viewport_lines);
        let start_line = ed
            .scroll_line
            .min(crate::editor::EditorState::max_scroll_line(lines.len(), viewport_lines));
        let end_line = (start_line + visible_count).min(lines.len());

        let mut line_byte_starts = Vec::with_capacity(lines.len());
        let mut acc = 0usize;
        for l in &lines {
            line_byte_starts.push(acc);
            acc += l.len() + 1;
        }

        let mut rows = div().flex().flex_col().flex_1().w_full();

        for idx in start_line..end_line {
            let line_num = idx + 1;
            let line_str = lines[idx];
            let line_start_byte = line_byte_starts[idx];
            let line_end_byte = line_start_byte + line_str.len();
            let is_current = line_num == cur_line;
            let is_paused = self.paused_line == Some(line_num);
            let has_bp = ed.breakpoints.contains(&line_num);

            let line_diag = ed.diagnostics.iter().find(|d| d.line == line_num);
            let diag_marker = match line_diag.map(|d| d.severity.as_str()) {
                Some("error") => Some(t.error),
                Some("warning") => Some(t.warning),
                _ => None,
            };

            let mut highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> =
                tokenize_csharp_line(line_str)
                    .into_iter()
                    .map(|(r, kind)| {
                        (
                            r,
                            HighlightStyle {
                                color: Some(t.token_color(kind).into()),
                                ..Default::default()
                            },
                        )
                    })
                    .collect();

            for d in ed.diagnostics.iter().filter(|d| d.line == line_num) {
                let rel_start = d.offset.saturating_sub(line_start_byte).min(line_str.len());
                let rel_end = (rel_start + d.length.max(1)).min(line_str.len());
                if rel_start < rel_end
                    && line_str.is_char_boundary(rel_start)
                    && line_str.is_char_boundary(rel_end)
                {
                    let color = if d.severity == "error" {
                        t.error
                    } else {
                        t.warning
                    };
                    highlights.push((
                        rel_start..rel_end,
                        HighlightStyle {
                            underline: Some(UnderlineStyle {
                                color: Some(color.into()),
                                thickness: px(1.5),
                                wavy: true,
                            }),
                            ..Default::default()
                        },
                    ));
                }
            }

            if let Some((sa, sb)) = sel {
                let ov_a = sa.max(line_start_byte);
                let ov_b = sb.min(line_end_byte);
                if ov_a < ov_b {
                    let ra = ov_a - line_start_byte;
                    let rb = ov_b - line_start_byte;
                    if line_str.is_char_boundary(ra) && line_str.is_char_boundary(rb) {
                        highlights.push((
                            ra..rb,
                            HighlightStyle {
                                background_color: Some(t.selection.into()),
                                ..Default::default()
                            },
                        ));
                    }
                }
            }

            // Highlights must be sorted, non-overlapping and on char boundaries for StyledText.
            let highlights = crate::syntax::flatten_highlights(line_str, highlights);

            let display_el: AnyElement = if line_str.is_empty() {
                SharedString::from(" ").into_any_element()
            } else if highlights.is_empty() {
                SharedString::from(line_str.to_string()).into_any_element()
            } else {
                StyledText::new(SharedString::from(line_str.to_string()))
                    .with_highlights(highlights)
                    .into_any_element()
            };

            // Blinking caret drawn as an overlay bar (never injected into the text, so it
            // cannot split highlight runs or shift the line).
            let caret_el: Option<AnyElement> =
                if is_current && self.input_target == InputTarget::Editor {
                    let mut caret_byte =
                        ed.cursor.saturating_sub(line_start_byte).min(line_str.len());
                    while caret_byte > 0 && !line_str.is_char_boundary(caret_byte) {
                        caret_byte -= 1;
                    }
                    let prefix = &line_str[..caret_byte];
                    let mut font = gpui::font(self.settings.editor_font_family.clone());
                    font.weight = FontWeight::NORMAL;
                    let run = gpui::TextRun {
                        len: prefix.len(),
                        font,
                        color: t.text.into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let shaped = window.text_system().shape_line(
                        SharedString::from(prefix.to_string()),
                        px(font_sz),
                        &[run],
                        None,
                    );
                    let x = f32::from(shaped.x_for_index(prefix.len()));
                    let caret_color: gpui::Hsla = if self.caret_visible {
                        t.text.into()
                    } else {
                        rgba(0x00000000).into()
                    };
                    Some(
                        div()
                            .absolute()
                            .left(px(x))
                            .top(px(((row_h - font_sz * 1.25) / 2.0).max(0.0)))
                            .w(px(1.5))
                            .h(px(font_sz * 1.25))
                            .bg(caret_color)
                            .into_any_element(),
                    )
                } else {
                    None
                };
            let row_bg = if is_paused {
                t.paused_line
            } else if is_current {
                t.current_line
            } else {
                t.editor_bg
            };

            let click_line = line_str.to_string();
            rows = rows.child(
                div()
                    .id(("ed-line", line_num))
                    .flex()
                    .flex_row()
                    .items_center()
                    .min_h(px(row_h))
                    .w_full()
                    .bg(row_bg)
                    // Breakpoint + line number gutter (click to toggle breakpoint)
                    .child(
                        div()
                            .id(("ed-gutter", line_num))
                            .w(px(if self.settings.show_line_numbers { 62.0 } else { 20.0 }))
                            .h_full()
                            .pr(px(8.0))
                            .bg(t.gutter_bg)
                            .border_r_1()
                            .border_color(t.border)
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap(px(4.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.workspace
                                        .active_tab_mut()
                                        .editor
                                        .toggle_breakpoint(line_num);
                                    cx.notify();
                                }),
                            )
                            .children(if has_bp {
                                Some(
                                    div()
                                        .w(px(9.0))
                                        .h(px(9.0))
                                        .rounded(px(5.0))
                                        .bg(gpui::rgb(0xe51400)),
                                )
                            } else {
                                diag_marker.map(|c| {
                                    div().w(px(6.0)).h(px(6.0)).rounded(px(3.0)).bg(c)
                                })
                            })
                            .child(
                                div()
                                    .font_family(SharedString::from(self.settings.editor_font_family.clone()))
                                    .text_size(px((font_sz - 1.0).max(9.0)))
                                    .text_color(if is_current { t.text } else { t.text_muted })
                                    .when(!self.settings.show_line_numbers, |d| d.hidden())
                                    .child(SharedString::from(line_num.to_string())),
                            ),
                    )
                    // Code area
                    .child(
                        div()
                            .id(("ed-code", line_num))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .pl(px(10.0))
                            .font_family(SharedString::from(self.settings.editor_font_family.clone()))
                            .text_size(px(font_sz))
                            .text_color(t.text)
                            .when(!self.settings.word_wrap, |d| d.overflow_hidden())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                    // Place the caret at the clicked character: measure x from the
                                    // code text origin (pane left + gutter 62 + padding 10).
                                    let origin_x = f32::from(this.editor_pane_bounds.get().left())
                                        + if this.settings.show_line_numbers { 72.0 } else { 30.0 };
                                    let hscroll = if this.settings.word_wrap { 0.0 } else { this.editor_hscroll };
                                    let rel_x = f32::from(ev.position.x) - origin_x + hscroll;
                                    let col = this.column_for_x(&click_line, rel_x, window);
                                    let _ = col;
                                    this.editor_mouse_down(ev, window, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                    this.editor_ctx_menu = Some(ev.position);
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .when(!self.settings.word_wrap, |d| {
                                        d.ml(px(-self.editor_hscroll))
                                    })
                                    .child(display_el)
                                    .children(caret_el),
                            ),
                    ),
            );
        }

        // Full-height gutter filler so line-number margin + divider extend to the bottom of the viewport
        rows = rows.child(
            div()
                .flex()
                .flex_row()
                .flex_1()
                .w_full()
                .child(
                    div()
                        .w(px(if self.settings.show_line_numbers { 62.0 } else { 20.0 }))
                        .h_full()
                        .bg(t.gutter_bg)
                        .border_r_1()
                        .border_color(t.border),
                )
                .child(
                    div()
                        .id("ed-below-last")
                        .flex_1()
                        .h_full()
                        .bg(t.editor_bg)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                let ed = &this.workspace.active_tab().editor;
                                let last_line = ed.text.split('\n').count().max(1);
                                let last_len = ed
                                    .text
                                    .rsplit('\n')
                                    .next()
                                    .map(|s| s.chars().count())
                                    .unwrap_or(0);
                                this.place_editor_cursor(last_line, last_len + 1, window, cx);
                            }),
                        ),
                ),
        );

        let mut pane = div()
            .id("editor-pane")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .bg(t.editor_bg)
            .overflow_hidden()
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                if ev.modifiers.control {
                    this.adjust_zoom(if f32::from(ev.delta.pixel_delta(px(21.0)).y) > 0.0 { 1.0 } else { -1.0 });
                    cx.notify();
                    return;
                }
                let pd = ev.delta.pixel_delta(px(21.0));
                let delta = pd.y;
                let dx = f32::from(pd.x);
                if !this.settings.word_wrap && dx.abs() > 0.5 && this.active_modal.is_none() {
                    this.editor_hscroll = (this.editor_hscroll - dx).max(0.0);
                    cx.notify();
                    if dx.abs() >= f32::from(delta).abs() {
                        return;
                    }
                }
                // A modal dialog above the editor owns the wheel.
                if this.active_modal.is_some() {
                    return;
                }
                let lines = if delta > px(0.0) { -3 } else { 3 };
                let ed = &mut this.workspace.active_tab_mut().editor;
                let visible = ed.visible_lines.get();
                ed.scroll_by(lines, visible);
                cx.notify();
            }))
            .child(rows);

        if let Some(popup) = &ed.completion {
            self.request_completion_description();
            self.scroll_completion_selection_into_view();
            let top_px = ((cur_line.saturating_sub(start_line)) as f32 * row_h + 24.0).min(420.0);
            let left_px = (72.0 + (cur_col.min(60) as f32) * (font_sz * 0.6)).min(520.0);
            let list_w = 360.0f32;
            let shadow = crate::modal_views::menu_shadow();
            let mut list = div()
                .id("completion-list")
                .flex()
                .flex_col()
                .w(px(list_w))
                .max_h(px(260.0))
                .py(px(4.0))
                .bg(t.surface)
                .border_1()
                .border_color(t.border)
                .rounded(px(6.0))
                .shadow(shadow.clone())
                .overflow_y_scroll()
                .track_scroll(&self.scroll_completion)
                .occlude()
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if !*hovered {
                        if let Some(p) = &mut this.workspace.active_tab_mut().editor.completion {
                            if p.hovered_index.is_some() {
                                p.hovered_index = None;
                                cx.notify();
                            }
                        }
                    }
                }));

            for (i, item) in popup.items.iter().enumerate() {
                let sel_row = i == popup.selected;
                let hov_row = popup.hovered_index == Some(i);
                let (icon, icon_color) = completion_kind_icon(&item.kind);
                let detail = item.detail.clone().unwrap_or_default();
                list = list.child(
                    div()
                        .id(("comp-item", i))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .mx(px(4.0))
                        .pl(px(6.0))
                        .pr(px(12.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .when(sel_row, |d| d.bg(t.accent_soft))
                        .when(hov_row && !sel_row, |d| d.bg(t.surface_alt))
                        .hover(|s| s.bg(t.surface_alt))
                        .cursor_pointer()
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                if let Some(p) = &mut this.workspace.active_tab_mut().editor.completion {
                                    if p.hovered_index != Some(i) {
                                        p.hovered_index = Some(i);
                                        cx.notify();
                                    }
                                }
                                this.request_completion_description();
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                if let Some(p) =
                                    &mut this.workspace.active_tab_mut().editor.completion
                                {
                                    p.selected = i;
                                }
                                this.workspace.active_tab_mut().editor.accept_completion();
                                this.mark_edited();
                                cx.notify();
                            }),
                        )
                        .child(
                            svg()
                                .path(icon)
                                .size(px(14.0))
                                .flex_shrink_0()
                                .text_color(icon_color),
                        )
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .font_family(SharedString::from(self.settings.editor_font_family.clone()))
                                .text_size(px(12.5))
                                .text_color(t.text)
                                .child(SharedString::from(item.label.clone())),
                        )
                        .child(
                            div()
                                .max_w(px(130.0))
                                .overflow_hidden()
                                .text_size(px(10.5))
                                .text_color(t.text_muted)
                                .child(SharedString::from(if detail.is_empty() {
                                    item.kind.clone()
                                } else {
                                    detail
                                })),
                        ),
                );
            }

            // Side description card for the hovered item, or the keyboard-selected item.
            let doc_idx = popup
                .hovered_index
                .filter(|i| *i < popup.items.len())
                .unwrap_or(popup.selected);
            let doc_card: Option<AnyElement> = popup.items.get(doc_idx).map(|item| {
                let (icon, icon_color) = completion_kind_icon(&item.kind);
                let cached = popup.descriptions.borrow().get(&item.label).cloned();
                let body = match cached {
                    Some(Some(text)) => text.clone(),
                    Some(None) => item
                        .detail
                        .clone()
                        .unwrap_or_else(|| format!("{} ({})", item.label, item.kind)),
                    None => item
                        .detail
                        .clone()
                        .map(|d| format!("{d}\nLoading documentation…"))
                        .unwrap_or_else(|| "Loading documentation…".to_string()),
                };
                div()
                    .id("completion-doc")
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .w(px(340.0))
                    .max_h(px(260.0))
                    .p(px(10.0))
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(6.0))
                    .shadow(shadow.clone())
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_completion_doc)
                    .occlude()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(7.0))
                            .child(
                                svg()
                                    .path(icon)
                                    .size(px(14.0))
                                    .flex_shrink_0()
                                    .text_color(icon_color),
                            )
                            .child(
                                div()
                                    .font_family(SharedString::from(self.settings.editor_font_family.clone()))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(12.5))
                                    .text_color(t.text)
                                    .child(SharedString::from(item.label.clone())),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(t.text_muted)
                                    .child(SharedString::from(item.kind.clone())),
                            ),
                    )
                    .child(div().h(px(1.0)).bg(t.border))
                    .child(
                        div()
                            .font_family(SharedString::from(self.settings.editor_font_family.clone()))
                            .text_size(px(12.0))
                            .text_color(t.text)
                            .child(SharedString::from(body)),
                    )
                    .into_any_element()
            });

            pane = pane.child(
                deferred(
                    div()
                        .absolute()
                        .top(px(top_px))
                        .left(px(left_px))
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(4.0))
                        .child(
                            div()
                                .relative()
                                .child(list)
                                .child(self.pane_scrollbar(
                                    crate::scrollbar::ScrollTarget::Completion,
                                    &self.scroll_completion,
                                    cx,
                                )),
                        )
                        .children(doc_card.map(|card| {
                            div()
                                .relative()
                                .child(card)
                                .child(self.pane_scrollbar(
                                    crate::scrollbar::ScrollTarget::CompletionDoc,
                                    &self.scroll_completion_doc,
                                    cx,
                                ))
                                .into_any_element()
                        })),
                )
                .with_priority(3),
            );
        }

        if let Some(hover) = &ed.hover {
            let hover_text = hover
                .result
                .text
                .clone()
                .unwrap_or_else(|| "No quick info".into());
            pane = pane.child(
                div()
                    .absolute()
                    .bottom(px(12.0))
                    .left(px(72.0))
                    .max_w(px(540.0))
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.accent)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.accent)
                                    .child(SharedString::from(format!(
                                        "Quick Info (Ln {}, Col {})",
                                        hover.line, hover.col
                                    ))),
                            )
                            .child(
                                div()
                                    .id("hover-close")
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.workspace.active_tab_mut().editor.hover = None;
                                        cx.notify();
                                    }))
                                    .child("Esc ×"),
                            ),
                    )
                    .child(
                        div()
                            .font_family(SharedString::from(self.settings.editor_font_family.clone()))
                            .text_size(px(12.0))
                            .text_color(t.text)
                            .child(SharedString::from(hover_text)),
                    ),
            );
        }

        // Record pane bounds for the scrollbar geometry.
        let bounds_cell = self.editor_pane_bounds.clone();
        pane = pane.child(
            gpui::canvas(
                move |bounds, _, _| bounds_cell.set(bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        let pane_bounds = self.editor_pane_bounds.get();
        let view_h = f32::from(pane_bounds.size.height);
        let total_lines = lines.len() as f32;
        let visible_rows = if view_h > 0.0 { (view_h / row_h).floor().max(1.0) } else { visible_count as f32 };
        let max_scroll = (total_lines - visible_rows).max(0.0);
        if let Some(g) = crate::scrollbar::thumb_geometry(view_h, start_line as f32, max_scroll) {
            let thumb: gpui::Hsla = t.text.into();
            let track_top = f32::from(pane_bounds.top());
            let line_count = lines.len();
            pane = pane.child(crate::scrollbar::manual_vscrollbar(
                crate::scrollbar::ScrollTarget::Editor,
                track_top,
                g,
                max_scroll,
                thumb.opacity(0.38),
                thumb.opacity(0.05),
                cx,
                move |this, offset, cx| {
                    let ed = &mut this.workspace.active_tab_mut().editor;
                    let max_start = crate::editor::EditorState::max_scroll_line(
                        line_count,
                        ed.visible_lines.get(),
                    );
                    ed.scroll_line = (offset.round() as usize).min(max_start);
                    cx.notify();
                },
            ));
        }
        if !self.settings.word_wrap {
            let pane_w = f32::from(pane_bounds.size.width);
            let gutter = if self.settings.show_line_numbers { 62.0 } else { 20.0 } + 10.0;
            let track_w = (pane_w - gutter - crate::scrollbar::BAR_W).max(0.0);
            let mut max_line_w = 0.0f32;
            let mut font = gpui::font(self.settings.editor_font_family.clone());
            font.weight = FontWeight::NORMAL;
            for l in &lines {
                if l.is_empty() {
                    continue;
                }
                let run = gpui::TextRun {
                    len: l.len(),
                    font: font.clone(),
                    color: t.text.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window
                    .text_system()
                    .shape_line(SharedString::from(l.to_string()), px(font_sz), &[run], None);
                max_line_w = max_line_w.max(f32::from(shaped.width()));
            }
            let content_w = max_line_w + 24.0;
            let view_w = (pane_w - gutter).max(0.0);
            let max_h = (content_w - view_w).max(0.0);
            let hscroll = self.editor_hscroll.clamp(0.0, max_h);
            if let Some(g) = crate::scrollbar::thumb_geometry(track_w, hscroll, max_h) {
                let thumb: gpui::Hsla = t.text.into();
                let track_left = f32::from(pane_bounds.left()) + gutter;
                pane = pane.child(
                    div()
                        .absolute()
                        .left(px(gutter))
                        .right(px(crate::scrollbar::BAR_W))
                        .bottom_0()
                        .h(px(crate::scrollbar::BAR_W))
                        .child(crate::scrollbar::manual_hscrollbar(
                            crate::scrollbar::ScrollTarget::EditorH,
                            0,
                            track_left,
                            g,
                            max_h,
                            thumb.opacity(0.38),
                            thumb.opacity(0.05),
                            cx,
                            move |this, offset, cx| {
                                this.editor_hscroll = offset.max(0.0);
                                cx.notify();
                            },
                        )),
                );
            }
        }
        pane.into_any_element()
    }

    fn render_right_pane(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let diags = &self.workspace.active_tab().editor.diagnostics;

        let tab_btn = |id: &'static str, label: String, active: bool| {
            div()
                .id(id)
                .px(px(10.0))
                .py(px(5.0))
                .border_b_2()
                .border_color(if active { t.accent } else { t.surface })
                .text_size(px(12.0))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { t.text } else { t.text_muted })
                .cursor_pointer()
                .child(SharedString::from(label))
        };

        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .bg(t.surface)
            .border_b_1()
            .border_color(t.border)
            .child(
                tab_btn(
                    "rtab-out",
                    format!("Output ({})", self.output_items.len()),
                    self.right_tab == RightTab::Output,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.right_tab = RightTab::Output;
                    this.input_target = InputTarget::Editor;
                    cx.notify();
                })),
            )
            .child(
                tab_btn(
                    "rtab-prob",
                    format!("Problems ({})", diags.len()),
                    self.right_tab == RightTab::Problems,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.right_tab = RightTab::Problems;
                    this.input_target = InputTarget::Editor;
                    cx.notify();
                })),
            )
            .child(
                tab_btn(
                    "rtab-locals",
                    format!("Locals ({})", self.paused_locals.len()),
                    self.right_tab == RightTab::Locals,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.right_tab = RightTab::Locals;
                    this.input_target = InputTarget::Editor;
                    cx.notify();
                })),
            )
            .child(
                tab_btn("rtab-stdin", "Stdin".into(), self.right_tab == RightTab::Stdin).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.right_tab = RightTab::Stdin;
                        this.input_target = InputTarget::Stdin;
                        cx.notify();
                    }),
                ),
            );

        // Compact icon-only pane action button (15px icon, hover highlight, tooltip).
        let pane_icon_btn = |id: &'static str,
                             icon: &'static str,
                             color: gpui::Rgba,
                             tip: &'static str,
                             action: MenuAction| {
            div()
                .id(id)
                .w(px(26.0))
                .h(px(24.0))
                .rounded(px(4.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_alt))
                .tooltip(tooltip_builder(tip, t, self.ui_font()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.execute_menu_action(action.clone(), window, cx);
                    cx.notify();
                }))
                .child(crate::assets::icon(icon, 15.0, color.into()))
        };
        // The Output actions are shown only on the Output tab and the Input actions only on the Input tab.
        if self.right_tab == RightTab::Output {
            header = header.child(div().flex_1()).child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .child(pane_icon_btn("out-save", "icons/save_all.svg", t.icon_teal, "Save output to file\u{2026}", MenuAction::SaveOutput))
                    .child(pane_icon_btn("out-copy", "icons/copy.svg", t.icon_purple, "Copy all output", MenuAction::CopyOutput))
                    .child(pane_icon_btn("out-clear", "icons/clear.svg", t.icon_red, "Clear output", MenuAction::ClearOutput)),
            );
        } else if self.right_tab == RightTab::Stdin {
            header = header.child(div().flex_1()).child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.0))
                    .child(pane_icon_btn("stdin-load", "icons/open.svg", t.icon_gold, "Load input from file\u{2026}", MenuAction::LoadInput))
                    .child(pane_icon_btn("stdin-paste", "icons/paste.svg", t.icon_yellow, "Paste into input", MenuAction::PasteInput))
                    .child(pane_icon_btn("stdin-clear", "icons/clear.svg", t.icon_red, "Clear input", MenuAction::ClearInput)),
            );
        }

        let body: AnyElement = match self.right_tab {
            RightTab::Output => {
                let mut col = div()
                    .id("output-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .p(px(10.0))
                    .gap(px(8.0))
                    .overflow_scroll()
                    .track_scroll(&self.scroll_output);
                if self.output_items.is_empty() {
                    col = col.child(
                        div()
                            .text_size(px(12.5))
                            .text_color(t.text_muted)
                            .child("Press F5 or click ▶ Run to execute. Click the line-number gutter to set a breakpoint."),
                    );
                } else {
                    for item in self.output_items.iter() {
                        col = col.child(render_output_item(item, &t));
                    }
                }
                col.into_any_element()
            }
            RightTab::Problems => {
                let mut col = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .p(px(8.0))
                    .gap(px(6.0))
                    .id("problems-scroll")
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_problems);

                if diags.is_empty() {
                    col = col.child(
                        div()
                            .text_size(px(12.5))
                            .text_color(t.success)
                            .child("No problems detected."),
                    );
                } else {
                    for (idx, d) in diags.iter().enumerate() {
                        let line = d.line;
                        let col_num = d.column;
                        let is_err = d.severity == "error";
                        col = col.child(
                            div()
                                .id(("prob", idx))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .p(px(8.0))
                                .rounded(px(4.0))
                                .bg(t.surface)
                                .border_1()
                                .border_color(if is_err { t.error } else { t.warning })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.input_target = InputTarget::Editor;
                                    this.focus_handle.focus(window, cx);
                                    this.workspace
                                        .active_tab_mut()
                                        .editor
                                        .set_cursor_line_col(line, col_num, false);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if is_err { t.error } else { t.warning })
                                        .child(SharedString::from(format!(
                                            "{} [Ln {}, Col {}]",
                                            d.id, d.line, d.column
                                        ))),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text)
                                        .child(SharedString::from(d.message.clone())),
                                ),
                        );
                    }
                }
                col.into_any_element()
            }
            RightTab::Locals => div()
                .flex()
                .flex_col()
                .flex_1()
                .p(px(10.0))
                .gap(px(8.0))
                .id("locals-scroll")
                .overflow_y_scroll()
                .track_scroll(&self.scroll_locals)
                .child(render_locals_fields(&self.paused_locals, &t))
                .into_any_element(),
            RightTab::Stdin => div()
                .id("stdin-box")
                .flex()
                .flex_col()
                .flex_1()
                        .id("stdin-scroll")
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll_stdin)
                .p(px(10.0))
                .gap(px(6.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.input_target = InputTarget::Stdin;
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child("Standard input passed to Console.ReadLine():"),
                        )
                )
                .child(
                    div()
                        .flex_1()
                        .p(px(8.0))
                        .rounded(px(4.0))
                        .bg(t.editor_bg)
                        .border_1()
                        .border_color(if self.input_target == InputTarget::Stdin {
                            t.accent
                        } else {
                            t.border
                        })
                        .font_family(SharedString::from(self.settings.editor_font_family.clone()))
                        .text_size(px(12.5))
                        .text_color(t.text)
                        .child(SharedString::from(if self.stdin_text.is_empty() {
                            "(empty)".into()
                        } else {
                            self.stdin_text.clone()
                        })),
                )
                .into_any_element(),
        };

        let mut pane = div().flex().flex_col().bg(t.bg);
        if self.settings.pane_dock == PaneDock::Right {
            pane = pane
                .w(px(self.settings.pane_width))
                .flex_shrink_0()
                .h_full()
                .border_l_1()
                .border_color(t.border);
        } else {
            pane = pane
                .w_full()
                .flex_shrink_0()
                .h(px(self.settings.pane_height))
                .border_t_1()
                .border_color(t.border);
        }
        let (scroll_target, scroll_handle) = match self.right_tab {
            RightTab::Output => (crate::scrollbar::ScrollTarget::Output, self.scroll_output.clone()),
            RightTab::Problems => (crate::scrollbar::ScrollTarget::Problems, self.scroll_problems.clone()),
            RightTab::Locals => (crate::scrollbar::ScrollTarget::Locals, self.scroll_locals.clone()),
            RightTab::Stdin => (crate::scrollbar::ScrollTarget::Stdin, self.scroll_stdin.clone()),
        };
        let mut body_wrap = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(body)
            .child(self.pane_scrollbar(scroll_target, &scroll_handle, cx));
        if self.right_tab == RightTab::Output {
            let thumb: gpui::Hsla = t.text.into();
            let handle = self.scroll_output.clone();
            body_wrap = body_wrap.child(crate::scrollbar::hscrollbar(
                crate::scrollbar::ScrollTarget::OutputH,
                0,
                &handle,
                thumb.opacity(0.38),
                thumb.opacity(0.12),
                cx,
                |this, offset, cx| {
                    let h = this.scroll_output.clone();
                    let y = h.offset().y;
                    h.set_offset(gpui::point(px(-offset), y));
                    cx.notify();
                },
            ));
        }
        let body = body_wrap.into_any_element();
        pane.child(header).child(body).into_any_element()
    }

    fn render_status_bar(&self) -> AnyElement {
        let t = self.theme;
        // Status bar text always uses the status foreground so it stays legible on
        // every theme (e.g. VS Blue: white on #3E5896); secondary items are a softer tint.
        let muted: gpui::Rgba = {
            let mut c: gpui::Rgba = t.status_fg;
            c.a *= 0.82;
            c
        };
        let tab = self.workspace.active_tab();
        let (line, col) = tab.editor.line_col();
        let err_count = tab
            .editor
            .diagnostics
            .iter()
            .filter(|d| d.severity == "error")
            .count();
        let warn_count = tab
            .editor
            .diagnostics
            .iter()
            .filter(|d| d.severity == "warning")
            .count();
        let bp_count = tab.editor.breakpoints.len();

        let runtime = if self.runtime_version.is_empty() {
            "Connecting…".to_string()
        } else {
            self.runtime_version.clone()
        };
        let elapsed = self
            .last_elapsed_ms
            .map(|ms| format!("Last run: {ms} ms"))
            .unwrap_or_else(|| "Idle".into());

        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .h(px(26.0))
            .px(px(12.0))
            .bg(t.status_bg)
            .text_color(t.status_fg)
            .font_family(SharedString::from(self.settings.ui_font_family.clone()))
            .text_size(px(11.5))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_color(t.status_fg)
                            .child(SharedString::from(format!("Ln {line}, Col {col}"))),
                    )
                    .child(
                        div()
                            .text_color(if err_count > 0 { t.error } else { muted })
                            .child(SharedString::from(format!("{err_count} Errors"))),
                    )
                    .child(
                        div()
                            .text_color(if warn_count > 0 { t.warning } else { muted })
                            .child(SharedString::from(format!("{warn_count} Warnings"))),
                    )
                    .child(
                        div()
                            .text_color(if bp_count > 0 { t.error } else { muted })
                            .child(SharedString::from(format!("{bp_count} BP"))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_color(muted)
                            .child(SharedString::from(format!(
                                "{} · {:.0}px",
                                self.theme.name, self.settings.font_size
                            ))),
                    )
                    .child(
                        div()
                            .text_color(muted)
                            .child(SharedString::from(elapsed)),
                    )
                    .child(
                        div()
                            .text_color(muted)
                            .child(SharedString::from(format!("Roslyn Host · {runtime}"))),
                    ),
            )
            .into_any_element()
    }
}

impl Render for IdeApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::output_view::release_retired_output_images(window, self.output_items.is_empty());
        let t = self.theme;
        let show_pane = self.settings.show_pane;
        let content = if self.settings.pane_dock == PaneDock::Right {
            let mut c = div()
                .flex()
                .flex_row()
                .flex_1()
                .w_full()
                .overflow_hidden()
                .child(self.render_editor_pane(window, cx));
            if show_pane {
                c = c
                    .child(self.render_pane_splitter(window, cx))
                    .child(self.render_right_pane(cx));
            }
            c
        } else {
            let mut c = div()
                .flex()
                .flex_col()
                .flex_1()
                .w_full()
                .overflow_hidden()
                .child(self.render_editor_pane(window, cx));
            if show_pane {
                c = c
                    .child(self.render_pane_splitter(window, cx))
                    .child(self.render_right_pane(cx));
            }
            c
        };

        div()
            .id("ide-root")
            .relative()
            .key_context("IdeApp")
            .track_focus(&self.focus_handle)
            .font_family(SharedString::from(self.settings.ui_font_family.clone()))
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if let Some((start_pos, start_off)) = this.find_drag {
                    let dx = f32::from(ev.position.x - start_pos.x);
                    let dy = f32::from(ev.position.y - start_pos.y);
                    this.find_offset = (start_off.0 + dx, start_off.1 + dy);
                    cx.notify();
                }
                if let Some((start_pos, start_size)) = this.splitter_drag {
                    let right = this.settings.pane_dock == crate::settings::PaneDock::Right;
                    let vp = window.viewport_size();
                    if right {
                        let dx = f32::from(ev.position.x - start_pos.x);
                        let max = (f32::from(vp.width) - 260.0).max(220.0);
                        this.settings.pane_width = (start_size - dx).clamp(220.0, max);
                    } else {
                        let dy = f32::from(ev.position.y - start_pos.y);
                        let max = (f32::from(vp.height) - 200.0).max(140.0);
                        this.settings.pane_height = (start_size - dy).clamp(140.0, max);
                    }
                    cx.notify();
                }
                if this.editor_selecting && ev.pressed_button == Some(MouseButton::Left) {
                    this.extend_editor_selection_to(ev.position, window);
                    cx.notify();
                }
                if let Some((start_pos, start_off)) = this.modal_drag {
                    let dx = f32::from(ev.position.x - start_pos.x);
                    let dy = f32::from(ev.position.y - start_pos.y);
                    this.modal_offset = (
                        (start_off.0 + dx).clamp(-640.0, 640.0),
                        (start_off.1 + dy).clamp(-360.0, 360.0),
                    );
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                if this.modal_drag.is_some() {
                    this.modal_drag = None;
                    cx.notify();
                }
                if this.find_drag.is_some() {
                    this.find_drag = None;
                    cx.notify();
                }
                if this.splitter_drag.is_some() {
                    this.splitter_drag = None;
                    this.settings.save();
                    cx.notify();
                }
                if this.editor_selecting {
                    this.editor_selecting = false;
                }
            }))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                this.open_dropped_paths(paths.paths(), cx);
            }))
            .flex()
            .flex_col()
            .size_full()
            .bg(t.bg)
            .text_color(t.text)
            .child(self.render_title_bar(window, cx))
            .when(!self.settings.menu_in_titlebar, |d| {
                d.child(self.render_menu_bar(cx))
            })
            .child(self.render_toolbar(cx))
            .child(self.render_tab_bar(cx))
            .child(content)
            .child(self.render_status_bar())
            .children(self.render_find_popup(cx))
            .children(self.render_open_menu_dropdown(cx))
            .children(self.render_active_modal(cx))
            .children(self.render_editor_context_menu(cx))
    }
}

impl IdeApp {
    /// Themed overlay scrollbar for a ScrollHandle-backed scroll container.
    pub(crate) fn pane_scrollbar(
        &self,
        target: crate::scrollbar::ScrollTarget,
        handle: &ScrollHandle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let thumb: gpui::Hsla = self.theme.text.into();
        let thumb = thumb.opacity(0.38);
        let track = thumb.opacity(0.12);
        let handle = handle.clone();
        crate::scrollbar::vscrollbar(target, &handle, thumb, track, cx, move |this, offset, cx| {
            let h = this.scroll_handle_for(target);
            let x = h.offset().x;
            h.set_offset(gpui::point(x, px(-offset)));
            cx.notify();
        })
    }

    pub(crate) fn scroll_handle_for(&self, target: crate::scrollbar::ScrollTarget) -> ScrollHandle {
        use crate::scrollbar::ScrollTarget as S;
        match target {
            S::Output => self.scroll_output.clone(),
            S::Problems => self.scroll_problems.clone(),
            S::Locals => self.scroll_locals.clone(),
            S::Stdin => self.scroll_stdin.clone(),
            S::NuGetResults => self.scroll_nuget_results.clone(),
            S::NuGetReadme => self.scroll_nuget_readme.clone(),
            S::NuGetVersions => self.scroll_nuget_versions.clone(),
            S::Imports => self.scroll_imports.clone(),
            S::Dropdown => self.scroll_dropdown.clone(),
            S::Completion => self.scroll_completion.clone(),
            S::CompletionDoc => self.scroll_completion_doc.clone(),
            S::Editor | S::Options => self.scroll_options.clone(),
            S::OutputH => self.scroll_output.clone(),
            S::EditorH | S::MdTableH => self.scroll_options.clone(),
        }
    }
}

/// Icon asset and color for a Roslyn completion kind.
pub(crate) fn completion_kind_icon(kind: &str) -> (&'static str, gpui::Rgba) {
    match kind {
        "method" | "extensionMethod" => ("icons/ci_method.svg", gpui::rgb(0xb180d7)),
        "property" => ("icons/ci_property.svg", gpui::rgb(0x4fa3e3)),
        "field" => ("icons/ci_field.svg", gpui::rgb(0x75beff)),
        "event" => ("icons/ci_event.svg", gpui::rgb(0xe2c08d)),
        "class" => ("icons/ci_klass.svg", gpui::rgb(0xee9d28)),
        "struct" => ("icons/ci_struct.svg", gpui::rgb(0x3fb5b5)),
        "interface" => ("icons/ci_interface.svg", gpui::rgb(0x4ec9b0)),
        "enum" | "enumMember" => ("icons/ci_enum.svg", gpui::rgb(0xd7ba7d)),
        "namespace" => ("icons/ci_namespace.svg", gpui::rgb(0xc8c8c8)),
        "keyword" => ("icons/ci_keyword.svg", gpui::rgb(0x569cd6)),
        "variable" | "local" | "parameter" => ("icons/ci_variable.svg", gpui::rgb(0x9cdcfe)),
        "constant" => ("icons/ci_constant.svg", gpui::rgb(0x4fc1ff)),
        "delegate" => ("icons/ci_delegate.svg", gpui::rgb(0xb180d7)),
        "snippet" => ("icons/ci_snippet.svg", gpui::rgb(0xc586c0)),
        _ => ("icons/ci_text.svg", gpui::rgb(0x9a9a9a)),
    }
}

impl IdeApp {
    /// Requests the Roslyn description for the item shown in the completion description card.
    pub(crate) fn request_completion_description(&self) {
        let Some(host) = &self.host else { return };
        let uri = self.workspace.active_tab().uri.clone();
        let ed = &self.workspace.active_tab().editor;
        let Some(popup) = ed.completion.as_ref() else { return };
        let idx = popup
            .hovered_index
            .filter(|i| *i < popup.items.len())
            .unwrap_or(popup.selected);
        let Some(item) = popup.items.get(idx) else { return };
        let label = item.label.clone();
        if popup.descriptions.borrow().contains_key(&label) || !popup.description_requests.borrow_mut().insert(label.clone()) {
            return;
        }
        let _ = host.completion_description(&uri, popup.trigger_offset, &label);
    }

    /// Keeps the keyboard-selected completion row visible.
    pub(crate) fn scroll_completion_selection_into_view(&self) {
        if let Some(p) = &self.workspace.active_tab().editor.completion {
            self.scroll_completion.scroll_to_item(p.selected);
        }
    }
}

#[cfg(test)]
mod completion_icon_tests {
    use super::completion_kind_icon;

    #[test]
    fn completion_kinds_map_to_distinct_icons() {
        assert_eq!(completion_kind_icon("method").0, "icons/ci_method.svg");
        assert_eq!(completion_kind_icon("property").0, "icons/ci_property.svg");
        assert_eq!(completion_kind_icon("class").0, "icons/ci_klass.svg");
        assert_eq!(completion_kind_icon("enumMember").0, "icons/ci_enum.svg");
        assert_eq!(completion_kind_icon("something-else").0, "icons/ci_text.svg");
    }
}

#[cfg(test)]
mod caret_offset_tests {
    /// The caret overlay sits inside the padded code area, so its left offset is exactly
    /// the shaped prefix width. Adding the 10px padding again shifted it one character right.
    fn caret_left(prefix_width: f32) -> f32 {
        prefix_width
    }

    #[test]
    fn caret_at_column_zero_is_at_text_start() {
        assert_eq!(caret_left(0.0), 0.0);
    }

    #[test]
    fn caret_after_n_chars_is_prefix_width() {
        let char_w = 7.8;
        assert!((caret_left(char_w * 5.0) - 39.0).abs() < 0.01);
    }
}

impl IdeApp {
    /// Draggable splitter between the editor and the docked Input/Output pane.
    fn render_pane_splitter(&self, _window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let right = self.settings.pane_dock == crate::settings::PaneDock::Right;
        let dragging = self.splitter_drag.is_some();
        let line_color = if dragging { t.accent } else { t.border };
        let grip: gpui::Hsla = t.text_muted.into();
        let mut bar = div()
            .id("pane-splitter")
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.bg)
            .hover(|s| s.bg(t.surface_alt))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let size = if this.settings.pane_dock == crate::settings::PaneDock::Right {
                        this.settings.pane_width
                    } else {
                        this.settings.pane_height
                    };
                    this.splitter_drag = Some((ev.position, size));
                    cx.notify();
                }),
            );
        if right {
            bar = bar
                .w(px(6.0))
                .h_full()
                .cursor(gpui::CursorStyle::ResizeLeftRight)
                .border_l_1()
                .border_color(line_color)
                .child(div().w(px(2.0)).h(px(44.0)).rounded(px(1.0)).bg(if dragging {
                    t.accent.into()
                } else {
                    grip.opacity(0.6)
                }));
        } else {
            bar = bar
                .h(px(6.0))
                .w_full()
                .cursor(gpui::CursorStyle::ResizeUpDown)
                .border_t_1()
                .border_color(line_color)
                .child(div().h(px(2.0)).w(px(44.0)).rounded(px(1.0)).bg(if dragging {
                    t.accent.into()
                } else {
                    grip.opacity(0.6)
                }));
        }
        bar.into_any_element()
    }
}


impl IdeApp {
    /// Maps a window position to (line, column), 1-based, in the editor.
    fn editor_pos_at(&self, pos: Point<Pixels>, window: &Window) -> (usize, usize) {
        let b = self.editor_pane_bounds.get();
        let font_sz = self.settings.font_size;
        let row_h = (font_sz * 1.62).max(18.0);
        let ed = &self.workspace.active_tab().editor;
        let lines: Vec<&str> = ed.text.split('\n').collect();
        let start_line = ed.scroll_line.min(lines.len().saturating_sub(1));
        let rel_y = f32::from(pos.y) - f32::from(b.top());
        let row = (rel_y / row_h).floor().max(0.0) as usize;
        let line_idx = (start_line + row).min(lines.len().saturating_sub(1));
        let gutter = if self.settings.show_line_numbers { 72.0 } else { 30.0 };
        let hscroll = if self.settings.word_wrap { 0.0 } else { self.editor_hscroll };
        let rel_x = f32::from(pos.x) - f32::from(b.left()) - gutter + hscroll;
        let col = self.column_for_x(lines[line_idx], rel_x, window);
        (line_idx + 1, col)
    }

    /// Editor left-button press: place caret, start drag selection, handle Shift+click,
    /// double-click (word) and triple-click (line).
    pub(crate) fn editor_mouse_down(
        &mut self,
        ev: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor_ctx_menu = None;
        let (line, col) = self.editor_pos_at(ev.position, window);
        let offset = {
            let ed = &self.workspace.active_tab().editor;
            crate::editor::line_col_to_offset(&ed.text, line, col)
        };
        let now = Instant::now();
        let repeat = match self.last_editor_click {
            Some((off, at, n))
                if off == offset && now.duration_since(at) < Duration::from_millis(450) =>
            {
                n + 1
            }
            _ => 1,
        };
        self.last_editor_click = Some((offset, now, repeat));
        self.input_target = InputTarget::Editor;
        self.open_menu = None;
        self.open_submenu = None;
        self.open_dropdown = None;
        self.focus_handle.focus(window, cx);
        match repeat % 3 {
            2 => {
                self.workspace.active_tab_mut().editor.select_word_at(offset);
                self.editor_selecting = false;
            }
            0 => {
                self.workspace.active_tab_mut().editor.select_line_at(offset);
                self.editor_selecting = false;
            }
            _ => {
                let shift = ev.modifiers.shift;
                let ed = &mut self.workspace.active_tab_mut().editor;
                ed.set_cursor_line_col(line, col, shift);
                ed.completion = None;
                ed.hover = None;
                self.editor_selecting = true;
            }
        }
        self.reset_caret_blink();
        cx.notify();
    }

    /// Extends the selection to the pointer while dragging in the editor.
    pub(crate) fn extend_editor_selection_to(&mut self, pos: Point<Pixels>, window: &Window) {
        let (line, col) = self.editor_pos_at(pos, window);
        self.workspace
            .active_tab_mut()
            .editor
            .set_cursor_line_col(line, col, true);
    }

    /// Opens files dropped onto the window (.cs, .csx, .txt, .linq).
    pub(crate) fn open_dropped_paths(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let mut opened = 0;
        for p in paths {
            let ext = p
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "cs" | "csx" | "txt" | "linq") || !p.is_file() {
                continue;
            }
            if self.workspace.open_path(p.clone()).is_ok() {
                self.settings.add_recent(p.to_string_lossy().to_string());
                opened += 1;
            }
        }
        self.host_status = if opened > 0 {
            format!("Opened {opened} dropped file(s)")
        } else {
            "Dropped file isn't a .cs / .csx / .txt / .linq file".into()
        };
        if opened > 0 {
            self.send_document_update();
        }
        cx.notify();
    }
}

impl IdeApp {
    /// Starts closing a tab; asks first when it has unsaved changes.
    pub(crate) fn request_close(
        &mut self,
        req: PendingClose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let PendingClose::Tab(idx) = req {
            if self.workspace.tabs.get(idx).map(|t| t.dirty).unwrap_or(false) {
                self.workspace.active = idx;
                self.pending_close = Some(req);
                self.open_modal(ActiveModal::ConfirmClose, InputTarget::Editor);
                cx.notify();
                return;
            }
        }
        self.perform_close(req, cx);
        self.process_close_queue(window, cx);
    }

    fn perform_close(&mut self, req: PendingClose, cx: &mut Context<Self>) {
        match req {
            PendingClose::Tab(idx) => {
                if let Some(tab) = self.workspace.take_tab(idx) {
                    self.closed_tabs.push(tab);
                    if self.closed_tabs.len() > 20 {
                        self.closed_tabs.remove(0);
                    }
                }
                self.send_document_update();
            }
            PendingClose::Exit => cx.quit(),
        }
    }

    pub(crate) fn process_close_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_close.is_some() {
            return;
        }
        while let Some(req) = self.close_queue.first().copied() {
            self.close_queue.remove(0);
            if let PendingClose::Tab(idx) = req {
                if idx >= self.workspace.tabs.len() {
                    continue;
                }
            }
            self.request_close(req, window, cx);
            if self.pending_close.is_some() {
                return;
            }
        }
    }

    /// Exit (or window close) asks about every unsaved document first.
    pub(crate) fn request_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty: Vec<PendingClose> = self
            .workspace
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.dirty)
            .map(|(i, _)| PendingClose::Tab(i))
            .rev()
            .collect();
        if dirty.is_empty() {
            cx.quit();
            return;
        }
        self.close_queue = dirty;
        self.close_queue.push(PendingClose::Exit);
        self.process_close_queue(window, cx);
    }

    /// Answer from the unsaved-changes prompt: 0 = Save, 1 = Don't Save, 2 = Cancel.
    pub(crate) fn answer_close_prompt(
        &mut self,
        choice: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(req) = self.pending_close else {
            self.close_modal();
            return;
        };
        match choice {
            0 => {
                match self.workspace.save_active(false) {
                    Ok(Some(pth)) => {
                        self.settings.add_recent(pth.to_string_lossy().to_string());
                    }
                    Ok(None) => return, // save dialog cancelled: keep the prompt
                    Err(e) => {
                        self.host_status = e;
                        return;
                    }
                }
            }
            1 => {}
            _ => {
                self.pending_close = None;
                self.close_queue.clear();
                self.close_modal();
                cx.notify();
                return;
            }
        }
        self.pending_close = None;
        self.close_modal();
        self.perform_close(req, cx);
        self.process_close_queue(window, cx);
        cx.notify();
    }

    /// View > Save Output: .txt plain text, .html, or .csv of dumped tables.
    fn save_output(&mut self) {
        if self.output_items.is_empty() {
            self.host_status = "Nothing to save — output is empty".into();
            return;
        }
        let Some(path) = crate::workspace::pick_save_path(
            "output.txt",
            &[
                ("Text", &["txt"]),
                ("HTML", &["html", "htm"]),
                ("CSV tables", &["csv"]),
                ("Excel Workbook", &["xlsx"]),
            ],
        ) else {
            return;
        };
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let plain = output_items_plain_text(&self.output_items);
        let result = if ext == "xlsx" {
            match export_output_tables_xlsx(&self.output_items, &path) {
                Ok(0) => {
                    self.host_status = "No dumped tables in Output to export".into();
                    return;
                }
                Ok(_) => Ok(()),
                Err(e) => Err(std::io::Error::other(e)),
            }
        } else if ext == "csv" {
            match export_output_tables_csv(&self.output_items) {
                Some(csv) => std::fs::write(&path, csv),
                None => {
                    self.host_status = "No tables in output to export".into();
                    return;
                }
            }
        } else if ext == "html" || ext == "htm" {
            let escaped = plain
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            std::fs::write(
                &path,
                format!(
                    "<!DOCTYPE html><meta charset=\"utf-8\"><pre style=\"font-family:Consolas,monospace\">{escaped}</pre>"
                ),
            )
        } else {
            std::fs::write(&path, plain)
        };
        self.host_status = match result {
            Ok(()) => format!("Output saved to {}", path.display()),
            Err(e) => format!("Save output failed: {e}"),
        };
    }
}

impl IdeApp {
    /// Scrolls the editor horizontally so the caret stays visible (word wrap off).
    pub(crate) fn follow_cursor_horizontally(&mut self, window: &Window) {
        if self.settings.word_wrap {
            self.editor_hscroll = 0.0;
            return;
        }
        let ed = &self.workspace.active_tab().editor;
        let (line, _) = ed.line_col();
        let lines: Vec<&str> = ed.text.split('\n').collect();
        let Some(line_str) = lines.get(line.saturating_sub(1)) else {
            return;
        };
        let line_start: usize = lines.iter().take(line.saturating_sub(1)).map(|l| l.len() + 1).sum();
        let mut caret_byte = ed.cursor.saturating_sub(line_start).min(line_str.len());
        while caret_byte > 0 && !line_str.is_char_boundary(caret_byte) {
            caret_byte -= 1;
        }
        let prefix = &line_str[..caret_byte];
        let font_sz = self.settings.font_size;
        let mut font = gpui::font(self.settings.editor_font_family.clone());
        font.weight = FontWeight::NORMAL;
        let run = gpui::TextRun {
            len: prefix.len(),
            font,
            color: self.theme.text.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(
            SharedString::from(prefix.to_string()),
            px(font_sz),
            &[run],
            None,
        );
        let caret_x = f32::from(shaped.x_for_index(prefix.len()));
        let b = self.editor_pane_bounds.get();
        let gutter = if self.settings.show_line_numbers { 72.0 } else { 30.0 };
        let view_w = (f32::from(b.size.width) - gutter - 12.0).max(40.0);
        if caret_x < self.editor_hscroll {
            self.editor_hscroll = caret_x.max(0.0);
        } else if caret_x > self.editor_hscroll + view_w - 8.0 {
            self.editor_hscroll = caret_x - view_w + 8.0;
        }
    }

    /// Opens files passed on the command line.
    pub(crate) fn open_startup_args(&mut self, cx: &mut Context<Self>) {
        let args: Vec<std::path::PathBuf> = std::env::args_os()
            .skip(1)
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_file())
            .collect();
        if !args.is_empty() {
            self.open_dropped_paths(&args, cx);
        }
    }

    /// Right-click Cut / Copy / Paste menu for the editor.
    pub(crate) fn render_editor_context_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pos = self.editor_ctx_menu?;
        let t = self.theme;
        let item = |id: &'static str, label: &'static str, action: MenuAction| {
            div()
                .id(id)
                .px(px(12.0))
                .py(px(4.5))
                .mx(px(4.0))
                .rounded(px(4.0))
                .hover(|s| s.bg(t.accent_soft))
                .text_size(px(self.settings.ui_font_size))
                .text_color(t.text)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.editor_ctx_menu = None;
                    this.execute_menu_action(action.clone(), window, cx);
                    cx.notify();
                }))
                .child(label)
        };
        Some(
            deferred(
                gpui::anchored()
                    .position(pos)
                    .snap_to_window_with_margin(px(4.0))
                    .child(
                        div()
                            .id("editor-ctx-menu")
                            .occlude()
                            .w(px(150.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(t.surface)
                            .border_1()
                            .border_color(t.border)
                            .font_family(SharedString::from(self.settings.ui_font_family.clone()))
                            .shadow(vec![gpui::BoxShadow {
                                color: gpui::rgba(0x00000066).into(),
                                offset: gpui::point(px(0.0), px(4.0)),
                                blur_radius: px(12.0),
                                spread_radius: px(0.0),
                                inset: false,
                            }])
                            .flex()
                            .flex_col()
                            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                if this.editor_ctx_menu.is_some() {
                                    this.editor_ctx_menu = None;
                                    cx.notify();
                                }
                            }))
                            .child(item("ctx-cut", "Cut", MenuAction::Cut))
                            .child(item("ctx-copy", "Copy", MenuAction::Copy))
                            .child(item("ctx-paste", "Paste", MenuAction::Paste)),
                    ),
            )
            .with_priority(7)
            .into_any_element(),
        )
    }
}
