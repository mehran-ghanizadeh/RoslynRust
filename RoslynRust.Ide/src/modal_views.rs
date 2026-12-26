use crate::app::{IdeApp, InputTarget};
use crate::markdown_view::render_markdown;
use crate::menus::{build_menu_entries, MenuAction, MenuEntry, MenuId};
use crate::modals::ActiveModal;
use crate::dropdown::{find_label, DropdownId, DropdownItem};
use crate::settings::{PaneDock, EDITOR_FONT_FAMILIES, UI_FONT_FAMILIES};
use crate::theme::Theme;
use gpui::{
    div, point, prelude::*, px, rgba, AnyElement, BoxShadow, Context, FontWeight, MouseButton,
    MouseDownEvent, SharedString, Window, deferred,
};

pub(crate) fn menu_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x00000066).into(),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(20.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(0x00000033).into(),
            offset: point(px(0.0), px(2.0)),
            blur_radius: px(6.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

fn modal_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x00000088).into(),
            offset: point(px(0.0), px(14.0)),
            blur_radius: px(36.0),
            spread_radius: px(0.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(0x00000044).into(),
            offset: point(px(0.0), px(3.0)),
            blur_radius: px(10.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

impl IdeApp {
    pub(crate) fn ui_font(&self) -> SharedString {
        SharedString::from(self.settings.ui_font_family.clone())
    }

    fn code_font(&self) -> SharedString {
        SharedString::from(self.settings.editor_font_family.clone())
    }

    /// Renders a single-line input display with a crisp blinking caret bar when focused.
    fn render_caret_text(
        &self,
        text: &str,
        placeholder: &str,
        focused: bool,
        caret_h: f32,
    ) -> AnyElement {
        let t = self.theme;
        let show_caret = focused && self.caret_visible;
        let caret = div()
            .w(px(1.5))
            .h(px(caret_h))
            .bg(if show_caret {
                t.accent.into()
            } else {
                rgba(0x00000000)
            })
            .flex_shrink_0();

        if text.is_empty() {
            div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .child(caret)
                .child(
                    div()
                        .ml(px(1.0))
                        .text_color(t.text_muted)
                        .child(SharedString::from(placeholder.to_string())),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_row()
                .items_center()
                .w_full()
                .child(div().text_color(t.text).child(SharedString::from(text.to_string())))
                .child(caret)
                .into_any_element()
        }
    }

    /// Draggable modal title bar with move cursor and close button.
    fn render_modal_title_bar(
        &self,
        close_id: &'static str,
        title: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;
        div()
            .id(SharedString::from(format!("drag-{close_id}")))
            .flex()
            .flex_row()
            .justify_between()
            .items_center()
            .pb(px(8.0))
            .mb(px(2.0))
            .border_b_1()
            .border_color(t.border)
            .cursor_move()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    this.modal_drag = Some((ev.position, this.modal_offset));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(ui_sz + 1.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(title),
                    ),
            )
            .child(
                div()
                    .id(close_id)
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .text_size(px(ui_sz))
                    .text_color(t.text_muted)
                    .hover(|s| s.bg(t.surface_alt).text_color(t.text))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                        cx.stop_propagation();
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_modal();
                        cx.notify();
                    }))
                    .child("✕"),
            )
            .into_any_element()
    }

    pub(crate) fn render_menu_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;
        let bar_h = (ui_sz + 15.0).max(26.0);
        let mut bar = div()
            .id("menu-bar")
            .flex()
            .flex_row()
            .items_center()
            .h(px(bar_h))
            .px(px(6.0))
            .gap(px(2.0))
            .bg(t.bg)
            .font_family(self.ui_font())
            .border_b_1()
            .border_color(t.border);

        bar = self.append_menu_items(bar, false, cx);
        bar.into_any_element()
    }

    /// Main menu items rendered inline on the custom title bar (setting
    /// menu_in_titlebar). This container is NOT a drag area, so clicks and
    /// hover-switching work; the title and the spacer beside it stay draggable.
    pub(crate) fn render_titlebar_menus(&self, cx: &mut Context<Self>) -> AnyElement {
        let bar = div()
            .id("titlebar-menus")
            .flex()
            .flex_row()
            .items_center()
            .h_full()
            .pl(px(6.0))
            .gap(px(2.0))
            .flex_shrink_0()
            .font_family(self.ui_font());
        self.append_menu_items(bar, true, cx).into_any_element()
    }

    fn append_menu_items(
        &self,
        mut bar: gpui::Stateful<gpui::Div>,
        in_titlebar: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;

        for (i, &(menu_id, title)) in MenuId::ALL.iter().enumerate() {
            let is_open = self.open_menu == Some(menu_id);
            bar = bar.child(
                div()
                    .id(("menu-top", i))
                    .relative()
                    .px(px(10.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .bg(if is_open {
                        t.accent_soft
                    } else if in_titlebar {
                        t.surface
                    } else {
                        t.bg
                    })
                    .hover(|s| {
                        s.bg(if is_open {
                            t.accent_soft
                        } else {
                            t.surface_alt
                        })
                        .text_color(t.text)
                    })
                    .text_size(px(ui_sz))
                    .text_color(if is_open { t.text } else { t.text_muted })
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered
                            && this.open_menu.is_some()
                            && this.open_menu != Some(menu_id)
                        {
                            this.open_menu = Some(menu_id);
                            this.open_submenu = None;
                            cx.notify();
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.open_submenu = None;
                            this.open_menu = if this.open_menu == Some(menu_id) {
                                None
                            } else {
                                Some(menu_id)
                            };
                            cx.notify();
                        }),
                    )
                    .child(title)
                    .when(is_open, |d| {
                        d.child(
                            deferred(self.render_menu_dropdown_panel(menu_id, cx))
                                .with_priority(5),
                        )
                    }),
            );
        }

        bar
    }

    pub(crate) fn render_open_menu_dropdown(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.open_menu?;
        let _t = self.theme;
        let ui_sz = self.settings.ui_font_size;
        let bar_h = (ui_sz + 15.0).max(26.0);
        // The custom titlebar sits above the menu bar, so dropdowns start below both.
        let titlebar_h = 34.0;
        let dropdown_top = if self.settings.menu_in_titlebar {
            titlebar_h
        } else {
            titlebar_h + bar_h
        };
        let backdrop = div()
            .id("menu-backdrop")
                .absolute()
                .top(px(dropdown_top))
                .left_0()
                .right_0()
                .bottom_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.open_menu = None;
                        this.open_submenu = None;
                        cx.notify();
                    }),
                );
        Some(backdrop.into_any_element())
    }

    /// Dropdown panel for the open menu, anchored to its own top-level menu button
    /// (the caller renders it as a deferred child of that relative button).
    fn render_menu_dropdown_panel(
        &self,
        menu_id: MenuId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;
        let entries = build_menu_entries(
            menu_id,
            &self.settings.recent_files,
            self.theme.name,
            self.settings.word_wrap,
            self.settings.pane_dock,
            crate::menus::ViewMenuState {
                show_line_numbers: self.settings.show_line_numbers,
                show_pane: self.settings.show_pane,
            },
        );
        let entries = if menu_id == MenuId::Window {
            let docs: Vec<crate::menus::WindowDoc> = self
                .workspace
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| (t.title.clone(), t.dirty, i == self.workspace.active))
                .collect();
            crate::menus::build_window_entries(&docs, !self.closed_tabs.is_empty())
        } else {
            entries
        };

        let mut panel = div()
            .id("menu-dropdown")
            .absolute()
            .top_full()
            .left_0()
            .occlude()
            .w(px(270.0))
            .py(px(5.0))
            .bg(t.surface)
            .font_family(self.ui_font())
            .border_1()
            .border_color(t.border)
            .rounded(px(6.0))
            .shadow(menu_shadow())
            .flex()
            .flex_col();

        let submenu_panel = |id: &'static str| {
            div()
                .id(id)
                .absolute()
                .top_0()
                .left_full()
                .w(px(230.0))
                .py(px(5.0))
                .bg(t.surface)
                .font_family(self.ui_font())
                .border_1()
                .border_color(t.border)
                .rounded(px(6.0))
                .shadow(menu_shadow())
                .flex()
                .flex_col()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
        };
        // Fly-out row: same paddings and left check column as regular items of this menu.
        let submenu_item = |id: (&'static str, usize), label: String, active: bool| {
            div()
                .id(id)
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .mx(px(4.0))
                .px(px(8.0))
                .py(px(4.5))
                .rounded(px(4.0))
                .when(active, |d| d.bg(t.accent_soft))
                .hover(|s| s.bg(t.accent_soft))
                .text_size(px((ui_sz - 0.5).max(11.0)))
                .text_color(t.text)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .w(px(14.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(active.then(|| {
                            crate::assets::icon("icons/check.svg", 12.0, t.accent.into())
                        })),
                )
                .child(div().flex_1().child(SharedString::from(label)))
        };

        let themes_panel: Option<AnyElement> = if self.open_submenu == Some(crate::menus::SubmenuId::Themes) {
            let current = self.theme.name;
            let mut sub = submenu_panel("themes-submenu-panel");
            for (ti, &name) in Theme::ALL_NAMES.iter().enumerate() {
                let active = name == current;
                sub = sub.child(submenu_item(("themes-submenu-item", ti), name.to_string(), active).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.open_menu = None;
                        this.open_submenu = None;
                        this.execute_menu_action(MenuAction::SetTheme(name), window, cx);
                        cx.notify();
                    }),
                ));
            }
            Some(deferred(sub).with_priority(6).into_any_element())
        } else {
            None
        };
        let tabs_panel: Option<AnyElement> = if self.open_submenu == Some(crate::menus::SubmenuId::Tabs) {
            let mut sub = submenu_panel("tabs-submenu-panel");
            for (ti, (mode, label)) in [
                (crate::settings::TabsMode::Hidden, "Hidden"),
                (crate::settings::TabsMode::Scrollable, "Scrollable"),
                (crate::settings::TabsMode::Wrapped, "Wrapped"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = self.settings.tabs_mode == mode;
                sub = sub.child(submenu_item(("tabs-submenu-item", ti), label.to_string(), active).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.open_menu = None;
                        this.open_submenu = None;
                        this.execute_menu_action(MenuAction::SetTabsMode(mode), window, cx);
                        cx.notify();
                    }),
                ));
            }
            Some(deferred(sub).with_priority(6).into_any_element())
        } else {
            None
        };
        let position_panel: Option<AnyElement> = if self.open_submenu == Some(crate::menus::SubmenuId::PanePosition) {
            let mut sub = submenu_panel("position-submenu-panel");
            for (pi, (dock, label)) in [
                (crate::settings::PaneDock::Bottom, "Bottom"),
                (crate::settings::PaneDock::Right, "Right side"),
            ]
            .into_iter()
            .enumerate()
            {
                let active = self.settings.pane_dock == dock;
                sub = sub.child(submenu_item(("position-submenu-item", pi), label.to_string(), active).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.open_menu = None;
                        this.open_submenu = None;
                        this.execute_menu_action(MenuAction::SetPaneDock(dock), window, cx);
                        cx.notify();
                    }),
                ));
            }
            Some(deferred(sub).with_priority(6).into_any_element())
        } else {
            None
        };
        let mut themes_panel = themes_panel;
        let mut tabs_panel = tabs_panel;
        let mut position_panel = position_panel;
        let checkable = menu_id == MenuId::Edit || menu_id == MenuId::View || menu_id == MenuId::Window;
        for (idx, entry) in entries.into_iter().enumerate() {
            match entry {
                MenuEntry::Separator => {
                    panel = panel.child(div().h(px(1.0)).my(px(4.0)).mx(px(8.0)).bg(t.border));
                }
                MenuEntry::Header(title) => {
                    panel = panel.child(
                        div()
                            .px(px(12.0))
                            .py(px(3.0))
                            .text_size(px((ui_sz - 2.0).max(10.0)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_muted)
                            .child(title),
                    );
                }
                MenuEntry::Submenu(kind) => {
                    let is_open = self.open_submenu == Some(kind);
                    let (row_id, label) = match kind {
                        crate::menus::SubmenuId::Themes => ("menu-themes-submenu", "Themes"),
                        crate::menus::SubmenuId::Tabs => ("menu-tabs-submenu", "Tabs"),
                        crate::menus::SubmenuId::PanePosition => {
                            ("menu-position-submenu", "Input/Output Position")
                        }
                    };
                    let flyout = match kind {
                        crate::menus::SubmenuId::Themes => themes_panel.take(),
                        crate::menus::SubmenuId::Tabs => tabs_panel.take(),
                        crate::menus::SubmenuId::PanePosition => position_panel.take(),
                    };
                    panel = panel.child(
                        div()
                            .id(row_id)
                            .relative()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .mx(px(4.0))
                            .px(px(8.0))
                            .py(px(4.5))
                            .rounded(px(4.0))
                            .when(is_open, |d| d.bg(t.accent_soft))
                            .hover(|s| s.bg(t.accent_soft))
                            .text_size(px((ui_sz - 0.5).max(11.0)))
                            .text_color(t.text)
                            .cursor_pointer()
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered && this.open_submenu != Some(kind) {
                                    this.open_submenu = Some(kind);
                                    cx.notify();
                                }
                            }))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_submenu = if this.open_submenu == Some(kind) {
                                    None
                                } else {
                                    Some(kind)
                                };
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .children(checkable.then(|| div().w(px(14.0)).flex_shrink_0()))
                                    .child(label),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(crate::assets::icon(
                                        "icons/chevron-right.svg",
                                        12.0,
                                        if is_open { t.text } else { t.text_muted }.into(),
                                    )),
                            )
                            .children(flyout),
                    );
                }
                MenuEntry::Item {
                    label,
                    shortcut,
                    action,
                } => {
                    let checked = label.starts_with('\u{2713}');
                    let display = label
                        .trim_start_matches('\u{2713}')
                        .trim_start()
                        .to_string();
                    let checkable = menu_id == MenuId::Edit || menu_id == MenuId::View || menu_id == MenuId::Window;
                    panel = panel.child(
                        div()
                            .id(("menu-item", idx))
                            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                                if *hovered && this.open_submenu.is_some() {
                                    this.open_submenu = None;
                                    cx.notify();
                                }
                            }))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .mx(px(4.0))
                            .px(px(8.0))
                            .py(px(4.5))
                            .rounded(px(4.0))
                            .hover(|s| s.bg(t.accent_soft))
                            .text_size(px((ui_sz - 0.5).max(11.0)))
                            .text_color(t.text)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_menu = None;
                                this.open_submenu = None;
                                this.execute_menu_action(action.clone(), window, cx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .children(checkable.then(|| {
                                        div()
                                            .w(px(14.0))
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .children(checked.then(|| {
                                                crate::assets::icon(
                                                    "icons/check.svg",
                                                    12.0,
                                                    t.accent.into(),
                                                )
                                            }))
                                    }))
                                    .child(SharedString::from(display)),
                            )
                            .child(
                                div()
                                    .text_size(px((ui_sz - 2.0).max(10.0)))
                                    .text_color(t.text_muted)
                                    .child(SharedString::from(shortcut)),
                            ),
                    );
                }
            }
        }

        panel.into_any_element()
    }

    pub(crate) fn render_find_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.find.open {
            return None;
        }
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;
        let count_text = self.find.status_label();

        let find_focused = self.input_target == InputTarget::FindQuery;
        let replace_focused = self.input_target == InputTarget::FindReplace;

        let pill = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .bg(if active { t.accent } else { t.surface_alt })
                .text_size(px(11.0))
                .text_color(if active { gpui::rgb(0xffffff) } else { t.text })
                .cursor_pointer()
                .child(label)
        };

        let mut bar = div()
            .id("find-bar")
            .flex()
            .flex_col()
            .gap(px(5.0))
            .px(px(10.0))
            .pb(px(8.0))
            .child(
                div()
                    .id("find-popup-header")
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mx(px(-10.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .mb(px(2.0))
                    .border_b_1()
                    .border_color(t.border)
                    .cursor_move()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                            this.find_drag = Some((ev.position, this.find_offset));
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .text_size(px((ui_sz - 1.0).max(10.5)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(if self.find.show_replace { "Find and Replace" } else { "Find" }),
                    )
                    .child(
                        div()
                            .id("find-popup-close")
                            .w(px(18.0))
                            .h(px(18.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.0))
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .hover(|s| s.bg(t.surface_alt).text_color(t.text))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.find.open = false;
                                this.find_drag = None;
                                this.input_target = InputTarget::Editor;
                                cx.notify();
                            }))
                            .child("\u{2715}"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("find-query-box")
                            .w(px(240.0))
                            .px(px(8.0))
                            .py(px(3.5))
                            .rounded(px(4.0))
                            .bg(t.editor_bg)
                            .border_1()
                            .border_color(if find_focused { t.accent } else { t.border })
                            .font_family(self.code_font())
                            .text_size(px((ui_sz - 0.5).max(11.0)))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input_target = InputTarget::FindQuery;
                                this.reset_caret_blink();
                                cx.notify();
                            }))
                            .child(self.render_caret_text(
                                &self.find.query,
                                "Find…",
                                find_focused,
                                13.0,
                            )),
                    )
                    .child(
                        pill("find-case", "Aa", self.find.match_case).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.find.match_case = !this.find.match_case;
                                this.recompute_find();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        pill("find-word", "W", self.find.whole_word).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.find.whole_word = !this.find.whole_word;
                                this.recompute_find();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        pill("find-regex", ".*", self.find.use_regex).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.find.use_regex = !this.find.use_regex;
                                this.recompute_find();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .text_size(px(11.5))
                            .text_color(t.text_muted)
                            .child(SharedString::from(count_text)),
                    )
                    .child(
                        div()
                            .id("find-prev")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(t.surface_alt)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(crate::assets::icon("icons/chevron-up.svg", 12.0, t.text.into())).on_click(cx.listener(|this, _, _, cx| {
                            if let Some((a, b)) = this.find.prev_match() {
                                this.workspace.active_tab_mut().editor.select_range(a, b);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .id("find-next")
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(t.surface_alt)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(crate::assets::icon("icons/chevron-down.svg", 12.0, t.text.into())).on_click(cx.listener(|this, _, _, cx| {
                            if !this.find.matches.is_empty() {
                                this.find.active_match = (this.find.active_match + 1) % this.find.matches.len();
                                let (a, b) = this.find.matches[this.find.active_match];
                                this.workspace.active_tab_mut().editor.select_range(a, b);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        pill("find-toggle-rep", "Replace", self.find.show_replace).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.find.show_replace = !this.find.show_replace;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        pill("find-close", "✕", false).on_click(cx.listener(|this, _, _, cx| {
                            this.find.open = false;
                            this.input_target = InputTarget::Editor;
                            cx.notify();
                        })),
                    ),
            );

        if self.find.show_replace {
            bar = bar.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("find-replace-box")
                            .w(px(240.0))
                            .px(px(8.0))
                            .py(px(3.5))
                            .rounded(px(4.0))
                            .bg(t.editor_bg)
                            .border_1()
                            .border_color(if replace_focused { t.accent } else { t.border })
                            .font_family(self.code_font())
                            .text_size(px((ui_sz - 0.5).max(11.0)))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input_target = InputTarget::FindReplace;
                                this.reset_caret_blink();
                                cx.notify();
                            }))
                            .child(self.render_caret_text(
                                &self.find.replace,
                                "Replace with…",
                                replace_focused,
                                13.0,
                            )),
                    )
                    .child(pill("rep-one", "Replace", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            let ed = &mut this.workspace.active_tab_mut().editor;
                            if this.find.replace_current(&mut ed.text) {
                                this.mark_edited();
                                this.recompute_find();
                            }
                            cx.notify();
                        },
                    )))
                    .child(pill("rep-all", "Replace All", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            let ed = &mut this.workspace.active_tab_mut().editor;
                            if this.find.replace_all(&mut ed.text) > 0 {
                                this.mark_edited();
                                this.recompute_find();
                            }
                            cx.notify();
                        },
                    ))),
            );
        }

        Some(bar.into_any_element())
    }

    /// Floating, non-blocking, draggable Find/Replace popup anchored near the
    /// top-right of the editor pane; find_offset moves it while dragging.
    pub(crate) fn render_find_popup(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bar = self.render_find_bar(cx)?;
        let b = self.editor_pane_bounds.get();
        let pane_right = f32::from(b.right());
        let pane_left = f32::from(b.left());
        let pane_top = f32::from(b.top());
        let width = 520.0_f32;
        let base_left = if pane_right > 0.0 {
            (pane_right - width - 18.0).max(pane_left + 8.0)
        } else {
            300.0
        };
        let base_top = if pane_top > 0.0 { pane_top + 8.0 } else { 130.0 };
        let left = (base_left + self.find_offset.0).max(0.0);
        let top = (base_top + self.find_offset.1).max(0.0);
        Some(
            deferred(
                div()
                    .id("find-popup")
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width))
                    .occlude()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(self.theme.border)
                    .bg(self.theme.surface)
                    .shadow(menu_shadow())
                    .overflow_hidden()
                    .child(bar),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    pub(crate) fn render_active_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.active_modal.as_ref()?;
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;

        let card: AnyElement = match modal {
            ActiveModal::GoToLine => div()
                .w(px(360.0))
                .p(px(16.0))
                .rounded(px(8.0))
                .bg(t.surface)
                .font_family(self.ui_font())
                .border_1()
                .border_color(t.border)
                .shadow(modal_shadow())
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(self.render_modal_title_bar("goto-close", "Go to Line", cx))
                .child(
                    div()
                        .id("goto-input-box")
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(4.0))
                        .bg(t.editor_bg)
                        .border_1()
                        .border_color(t.accent)
                        .font_family(self.code_font())
                        .text_size(px(ui_sz))
                        .child(self.render_caret_text(
                            &self.goto_input,
                            "Line number (e.g. 12)…",
                            self.input_target == InputTarget::GoToLine,
                            14.0,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("goto-cancel")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .bg(t.surface_alt)
                                .text_size(px(ui_sz - 0.5))
                                .text_color(t.text)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_modal();
                                    cx.notify();
                                }))
                                .child("Cancel"),
                        )
                        .child(
                            div()
                                .id("goto-ok")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .bg(t.accent)
                                .text_size(px(ui_sz - 0.5))
                                .text_color(gpui::rgb(0xffffff))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirm_goto_line();
                                    cx.notify();
                                }))
                                .child("Jump"),
                        ),
                )
                .into_any_element(),

            ActiveModal::NuGetBrowser => self.render_nuget_modal(cx),
            ActiveModal::Imports => self.render_imports_modal(cx),
            ActiveModal::Options => self.render_options_modal(cx),
            ActiveModal::ConfirmClose => {
                let name = self.workspace.active_tab().title.clone();
                let btn = |id: &'static str, label: &'static str, primary: bool| {
                    div()
                        .id(id)
                        .px(px(14.0))
                        .py(px(5.0))
                        .rounded(px(4.0))
                        .bg(if primary { t.accent } else { t.surface_alt })
                        .border_1()
                        .border_color(if primary { t.accent } else { t.border })
                        .text_size(px(ui_sz - 0.5))
                        .text_color(if primary { gpui::rgb(0xffffff).into() } else { t.text })
                        .cursor_pointer()
                        .child(label)
                };
                div()
                    .w(px(440.0))
                    .p(px(16.0))
                    .rounded(px(8.0))
                    .bg(t.surface)
                    .font_family(self.ui_font())
                    .border_1()
                    .border_color(t.border)
                    .shadow(modal_shadow())
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_size(px(ui_sz + 1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child("Unsaved changes"),
                    )
                    .child(
                        div()
                            .text_size(px(ui_sz))
                            .text_color(t.text)
                            .child(SharedString::from(format!(
                                "\u{201C}{name}\u{201D} has unsaved changes. Save them?"
                            ))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_end()
                            .gap(px(8.0))
                            .child(btn("close-save", "Save", true).on_click(cx.listener(
                                |this, _, window, cx| this.answer_close_prompt(0, window, cx),
                            )))
                            .child(btn("close-dont", "Don't Save", false).on_click(cx.listener(
                                |this, _, window, cx| this.answer_close_prompt(1, window, cx),
                            )))
                            .child(btn("close-cancel", "Cancel", false).on_click(cx.listener(
                                |this, _, window, cx| this.answer_close_prompt(2, window, cx),
                            ))),
                    )
                    .into_any_element()
            }
            ActiveModal::ScriptInput => {
                let st = self.script_input.clone().unwrap_or_else(|| crate::app::ScriptInputState {
                    req: crate::protocol::UtilInputRequest::default(),
                    text: String::new(),
                    checked: false,
                    prev_modal: None,
                    prev_target: InputTarget::Editor,
                });
                let req = st.req.clone();
                let kind = req.kind.as_str();
                let names: Vec<&'static str> = match req.buttons.as_str() {
                    "OK" => vec!["OK"],
                    "YesNo" => vec!["Yes", "No"],
                    "YesNoCancel" => vec!["Yes", "No", "Cancel"],
                    _ => vec!["OK", "Cancel"],
                };
                let def_btn = self.script_input_default_button();
                let (glyph, icon_color): (&'static str, gpui::Rgba) = match req.icon.as_str() {
                    "Info" => ("\u{24D8}", gpui::rgb(0x2f80ed)),
                    "Warning" => ("\u{26A0}", gpui::rgb(0xe2a03f)),
                    "Error" => ("\u{26D4}", gpui::rgb(0xe53935)),
                    "Question" => ("?", gpui::rgb(0x2f80ed)),
                    _ => ("", t.text),
                };
                let mut body = div().flex().flex_row().items_start().gap(px(12.0));
                if !glyph.is_empty() {
                    body = body.child(
                        div()
                            .text_size(px(ui_sz + 8.0))
                            .text_color(icon_color)
                            .child(glyph),
                    );
                }
                let mut col = div().flex().flex_col().gap(px(10.0)).flex_1().min_w(px(0.0));
                if !req.prompt.is_empty() {
                    let mut prompt = div()
                        .text_size(px(ui_sz))
                        .text_color(t.text)
                        .flex()
                        .flex_col();
                    for line in req.prompt.split('\n') {
                        prompt = prompt.child(SharedString::from(line.trim_end_matches('\r').to_string()));
                    }
                    col = col.child(prompt);
                }
                let focused = self.input_target == InputTarget::ScriptInput;
                match kind {
                    "message" => {}
                    "bool" => {
                        let checked = st.checked;
                        col = col.child(
                            div()
                                .id("script-input-bool")
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(st) = &mut this.script_input {
                                        st.checked = !st.checked;
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(16.0))
                                        .h(px(16.0))
                                        .rounded(px(3.0))
                                        .border_1()
                                        .border_color(if checked { t.accent } else { t.border })
                                        .bg(if checked { t.accent } else { t.editor_bg })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .children(checked.then(|| {
                                            crate::assets::icon("icons/check.svg", 12.0, gpui::rgb(0xffffff).into())
                                        })),
                                )
                                .child(div().text_size(px(ui_sz)).text_color(t.text).child("True")),
                        );
                    }
                    _ => {
                        let multiline = kind == "text";
                        let placeholder = match kind {
                            "date" => "yyyy-mm-dd",
                            "datetime" => "yyyy-mm-dd hh:mm",
                            "int" | "long" | "byte" | "double" => "Number\u{2026}",
                            _ => "",
                        };
                        let mut field = div()
                            .id("script-input-field")
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(4.0))
                            .bg(t.editor_bg)
                            .border_1()
                            .border_color(t.accent)
                            .font_family(self.code_font())
                            .text_size(px(ui_sz))
                            .text_color(t.text)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.input_target = InputTarget::ScriptInput;
                                    cx.notify();
                                }),
                            );
                        if multiline {
                            field = field.h(px(130.0)).overflow_hidden().flex().flex_col();
                            let lines: Vec<&str> = st.text.split('\n').collect();
                            let last = lines.len() - 1;
                            for (i, line) in lines.iter().enumerate() {
                                let mut row = div().flex().flex_row().items_center().min_h(px(ui_sz + 6.0));
                                row = row.child(SharedString::from(line.to_string()));
                                if i == last && focused && self.caret_visible {
                                    row = row.child(div().w(px(1.5)).h(px(ui_sz + 3.0)).bg(t.accent));
                                }
                                field = field.child(row);
                            }
                        } else {
                            field = field.child(self.render_caret_text(&st.text, placeholder, focused, 14.0));
                        }
                        col = col.child(field);
                    }
                }
                body = body.child(col);

                let mut buttons = div().flex().flex_row().justify_end().gap(px(8.0));
                for (bi, name) in names.iter().enumerate() {
                    let primary = *name == def_btn;
                    let chosen: &'static str = name;
                    buttons = buttons.child(
                        div()
                            .id(("script-input-btn", bi))
                            .px(px(14.0))
                            .py(px(5.0))
                            .min_w(px(76.0))
                            .flex()
                            .justify_center()
                            .rounded(px(4.0))
                            .bg(if primary { t.accent } else { t.surface_alt })
                            .border_1()
                            .border_color(if primary { t.accent } else { t.border })
                            .text_size(px(ui_sz - 0.5))
                            .text_color(if primary { gpui::rgb(0xffffff).into() } else { t.text })
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.answer_script_input(chosen);
                                cx.notify();
                            }))
                            .child(*name),
                    );
                }

                div()
                    .w(px(460.0))
                    .p(px(16.0))
                    .rounded(px(8.0))
                    .bg(t.surface)
                    .font_family(self.ui_font())
                    .border_1()
                    .border_color(t.border)
                    .shadow(modal_shadow())
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_size(px(ui_sz + 1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child(SharedString::from(req.title.clone())),
                    )
                    .child(body)
                    .child(buttons)
                    .into_any_element()
            }
            ActiveModal::About => div()
                .w(px(440.0))
                .p(px(18.0))
                .rounded(px(8.0))
                .bg(t.surface)
                .font_family(self.ui_font())
                .border_1()
                .border_color(t.border)
                .shadow(modal_shadow())
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(self.render_modal_title_bar("about-close", "RoslynRust IDE", cx))
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .pt(px(4.0))
                        .child(
                            gpui::img("brand/icon-about.png")
                                .w(px(96.0))
                                .h(px(96.0))
                                .flex_shrink_0(),
                        ),
                )
                .child(
                    div()
                        .text_size(px(ui_sz - 0.5))
                        .text_color(t.text_muted)
                        .child(SharedString::from(format!(
                            "Rust + GPUI 0.3 frontend  ·  .NET {} Roslyn Core Host",
                            if self.runtime_version.is_empty() {
                                "10"
                            } else {
                                &self.runtime_version
                            }
                        ))),
                )
                .child(
                    div()
                        .text_size(px(ui_sz - 0.5))
                        .text_color(t.text)
                        .child("Features: Roslyn IntelliSense, live diagnostics, structured .Dump() tables, instrumentation debugger with Locals, NuGet Package Browser with Markdown README, Find/Replace, 10 themes, and multi-tab .csx editing."),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .pt(px(6.0))
                        .child(
                            div()
                                .id("about-ok")
                                .px(px(14.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .bg(t.accent)
                                .text_size(px(ui_sz - 0.5))
                                .text_color(gpui::rgb(0xffffff))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.close_modal();
                                    cx.notify();
                                }))
                                .child("OK"),
                        ),
                )
                .into_any_element(),
        };

        Some(
            div()
                .id("modal-overlay")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000077))
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .relative()
                        .left(px(self.modal_offset.0))
                        .top(px(self.modal_offset.1))
                        .child(card),
                )
                .into_any_element(),
        )
    }

    fn render_nuget_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;
        let ng = &self.nuget;
        let search_focused = self.input_target == InputTarget::NuGetQuery;

        let mut results_col = div()
            .id("nuget-results-scroll")
            .track_scroll(&self.scroll_nuget_results)
            .flex()
            .flex_col()
            .flex_1()
            .gap(px(4.0))
            .overflow_y_scroll();

        if ng.loading {
            results_col = results_col.child(
                div()
                    .p(px(10.0))
                    .text_size(px(ui_sz - 0.5))
                    .text_color(t.text_muted)
                    .child("Searching nuget.org…"),
            );
        } else if ng.results.is_empty() {
            results_col = results_col.child(
                div()
                    .p(px(10.0))
                    .text_size(px(ui_sz - 0.5))
                    .text_color(t.text_muted)
                    .child("Type a package name (e.g. Newtonsoft.Json, Humanizer, Dapper) and press Enter or Search."),
            );
        } else {
            for (i, item) in ng.results.iter().take(15).enumerate() {
                let sel = ng.selected_idx == Some(i);
                let dl = item
                    .downloads
                    .map(|d| format!(" · {d} downloads"))
                    .unwrap_or_default();
                results_col = results_col.child(
                    div()
                        .id(("nuget-row", i))
                        .p(px(7.0))
                        .rounded(px(4.0))
                        .bg(if sel { t.accent_soft } else { t.editor_bg })
                        .border_1()
                        .border_color(if sel { t.accent } else { t.border })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_nuget_result(i);
                            cx.notify();
                        }))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(ui_sz - 0.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text)
                                        .child(SharedString::from(item.id.clone())),
                                )
                                .child(
                                    div()
                                        .text_size(px((ui_sz - 2.0).max(10.0)))
                                        .text_color(t.syn_type)
                                        .child(SharedString::from(format!(
                                            "{}{dl}",
                                            item.latest_version
                                        ))),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px((ui_sz - 2.0).max(10.0)))
                                .text_color(t.text_muted)
                                .child(SharedString::from(
                                    item.description.chars().take(110).collect::<String>(),
                                )),
                        ),
                );
            }
        }

        // Right details pane (versions + Markdown README + Insert)
        let mut details = div()
            .w(px(350.0))
            .p(px(10.0))
            .rounded(px(4.0))
            .bg(t.editor_bg)
            .border_1()
            .border_color(t.border)
            .flex()
            .flex_col()
            .gap(px(8.0))
            .relative()
            .overflow_hidden();

        if let Some(item) = ng.selected_item() {
            details = details
                .child(
                    div()
                        .text_size(px(ui_sz + 0.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text)
                        .child(SharedString::from(item.id.clone())),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("nuget-insert")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .bg(t.accent)
                                .text_size(px(ui_sz - 1.0))
                                .text_color(gpui::rgb(0xffffff))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.insert_selected_nuget();
                                    cx.notify();
                                }))
                                .child("Insert #r"),
                        )
                        .child(
                            div()
                                .id("nuget-readme-btn")
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(4.0))
                                .bg(t.surface_alt)
                                .border_1()
                                .border_color(t.border)
                                .text_size(px(ui_sz - 1.0))
                                .text_color(t.text)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_nuget_readme();
                                    cx.notify();
                                }))
                                .child(if ng.show_readme { "Versions" } else { "README" }),
                        ),
                );

            if ng.show_readme {
                let md = ng
                    .readme_markdown
                    .clone()
                    .unwrap_or_else(|| "Loading README (or none available)…".into());
                details = details.child(
                    div()
                        .id("nuget-readme-scroll")
                        .track_scroll(&self.scroll_nuget_readme)
                        .flex_1()
                        .overflow_y_scroll()
                        .pr(px(4.0))
                        .child(render_markdown(
                            &md,
                            t,
                            &self.settings.ui_font_family,
                            &self.settings.editor_font_family,
                            (ui_sz - 1.0).max(11.0),
                            cx,
                        )),
                );
            } else {
                let mut vlist = div()
                    .id("nuget-versions-scroll")
                    .track_scroll(&self.scroll_nuget_versions)
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(3.0))
                    .overflow_y_scroll();
                for (vi, ver) in ng.versions.iter().take(20).enumerate() {
                    let active = ng.selected_version == *ver;
                    let v_clone = ver.clone();
                    vlist = vlist.child(
                        div()
                            .id(("nuget-ver", vi))
                            .px(px(6.0))
                            .py(px(3.5))
                            .rounded(px(3.0))
                            .bg(if active { t.accent_soft } else { t.surface })
                            .text_size(px((ui_sz - 1.0).max(11.0)))
                            .text_color(t.text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.nuget.selected_version = v_clone.clone();
                                cx.notify();
                            }))
                            .child(SharedString::from(ver.clone())),
                    );
                }
                details = details.child(vlist);
            }
        } else {
            details = details.child(
                div()
                    .text_size(px(ui_sz - 0.5))
                    .text_color(t.text_muted)
                    .child("Select a package to choose a version or preview its formatted Markdown README."),
            );
        }

        if ng.selected_idx.is_some() {
            if ng.show_readme {
                details = details.child(self.pane_scrollbar(
                    crate::scrollbar::ScrollTarget::NuGetReadme,
                    &self.scroll_nuget_readme,
                    cx,
                ));
            } else {
                details = details.child(self.pane_scrollbar(
                    crate::scrollbar::ScrollTarget::NuGetVersions,
                    &self.scroll_nuget_versions,
                    cx,
                ));
            }
        }
        div()
            .w(px(840.0))
            .h(px(540.0))
            .p(px(14.0))
            .rounded(px(8.0))
            .bg(t.surface)
            .font_family(self.ui_font())
            .border_1()
            .border_color(t.border)
            .shadow(modal_shadow())
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.render_modal_title_bar("nuget-close", "NuGet Package Browser", cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("nuget-search-input")
                            .flex_1()
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .bg(t.editor_bg)
                            .border_1()
                            .border_color(if search_focused { t.accent } else { t.border })
                            .font_family(self.code_font())
                            .text_size(px(ui_sz - 0.5))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input_target = InputTarget::NuGetQuery;
                                this.reset_caret_blink();
                                cx.notify();
                            }))
                            .child(self.render_caret_text(
                                &ng.query,
                                "Search NuGet packages…",
                                search_focused,
                                14.0,
                            )),
                    )
                    .child(
                        div()
                            .id("nuget-search-btn")
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .bg(t.accent)
                            .text_size(px(ui_sz - 0.5))
                            .text_color(gpui::rgb(0xffffff))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.run_nuget_search();
                                cx.notify();
                            }))
                            .child("Search"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .gap(px(10.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(results_col.pr(px(10.0)))
                            .child(self.pane_scrollbar(crate::scrollbar::ScrollTarget::NuGetResults, &self.scroll_nuget_results, cx)),
                    )
                    .child(details),
            )
            .into_any_element()
    }

    fn render_imports_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;
        let custom_focused = self.input_target == InputTarget::ImportsCustom;

        let mut list = div()
            .id("imports-scroll")
            .track_scroll(&self.scroll_imports)
            .flex()
            .flex_col()
            .gap(px(4.0))
            .max_h(px(260.0))
            .overflow_y_scroll();

        let filter = self.imports_modal.filter.trim().to_lowercase();
        for (i, ns) in self.imports_modal.known_namespaces.iter().enumerate() {
            if !filter.is_empty() && !ns.to_lowercase().contains(&filter) {
                continue;
            }
            let checked = self.settings.imported_namespaces.iter().any(|x| x == ns);
            let ns_clone = ns.clone();
            list = list.child(
                div()
                    .id(("imp-ns", i))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .rounded(px(4.0))
                    .bg(if checked { t.accent_soft } else { t.editor_bg })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_import_namespace(&ns_clone);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(16.0))
                            .text_size(px(ui_sz - 0.5))
                            .text_color(if checked { t.accent } else { t.text_muted })
                            .child(if checked { "☑" } else { "☐" }),
                    )
                    .child(
                        div()
                            .font_family(self.code_font())
                            .text_size(px((ui_sz - 0.5).max(11.0)))
                            .text_color(t.text)
                            .child(SharedString::from(ns.clone())),
                    ),
            );
        }

        div()
            .w(px(460.0))
            .p(px(16.0))
            .rounded(px(8.0))
            .bg(t.surface)
            .font_family(self.ui_font())
            .border_1()
            .border_color(t.border)
            .shadow(modal_shadow())
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(self.render_modal_title_bar("imp-close", "Imports & References", cx))
            .child({
                let filter_focused = self.input_target == InputTarget::ImportsFilter;
                div()
                    .id("imp-filter-input")
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(t.editor_bg)
                    .border_1()
                    .border_color(if filter_focused { t.accent } else { t.border })
                    .font_family(self.code_font())
                    .text_size(px((ui_sz - 0.5).max(11.0)))
                    .cursor_text()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.input_target = InputTarget::ImportsFilter;
                        this.reset_caret_blink();
                        cx.notify();
                    }))
                    .child(self.render_caret_text(
                        &self.imports_modal.filter,
                        "Filter namespaces\u{2026}",
                        filter_focused,
                        13.0,
                    ))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(list.pr(px(10.0)))
                    .child(self.pane_scrollbar(crate::scrollbar::ScrollTarget::Imports, &self.scroll_imports, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("imp-custom-input")
                            .flex_1()
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .bg(t.editor_bg)
                            .border_1()
                            .border_color(if custom_focused { t.accent } else { t.border })
                            .font_family(self.code_font())
                            .text_size(px((ui_sz - 0.5).max(11.0)))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input_target = InputTarget::ImportsCustom;
                                this.reset_caret_blink();
                                cx.notify();
                            }))
                            .child(self.render_caret_text(
                                &self.imports_modal.custom_input,
                                "Add custom namespace…",
                                custom_focused,
                                13.0,
                            )),
                    )
                    .child(
                        div()
                            .id("imp-add")
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .bg(t.accent)
                            .text_size(px(ui_sz - 0.5))
                            .text_color(gpui::rgb(0xffffff))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.add_custom_import();
                                cx.notify();
                            }))
                            .child("Add"),
                    ),
            )
            .into_any_element()
    }

    // ---------- Settings dropdown helpers ----------

    fn theme_dropdown_items(&self) -> Vec<DropdownItem> {
        Theme::ALL_NAMES
            .iter()
            .map(|&name| {
                DropdownItem::new(name, name)
            })
            .collect()
    }

    fn editor_font_items(&self) -> Vec<DropdownItem> {
        EDITOR_FONT_FAMILIES
            .iter()
            .map(|&f| DropdownItem::new(f, f).with_font(f))
            .collect()
    }

    fn ui_font_items(&self) -> Vec<DropdownItem> {
        UI_FONT_FAMILIES
            .iter()
            .map(|&f| DropdownItem::new(f, f).with_font(f))
            .collect()
    }

    fn dock_items(&self) -> Vec<DropdownItem> {
        vec![
            DropdownItem::new("right", "Right side"),
            DropdownItem::new("bottom", "Bottom"),
        ]
    }

    fn tab_size_items(&self) -> Vec<DropdownItem> {
        vec![
            DropdownItem::new("2", "2 spaces"),
            DropdownItem::new("4", "4 spaces"),
            DropdownItem::new("8", "8 spaces"),
        ]
    }

    pub(crate) fn apply_dropdown_choice(&mut self, id: DropdownId, value: &str) {
        match id {
            DropdownId::Theme => self.set_theme(value),
            DropdownId::EditorFont => {
                self.settings.editor_font_family = value.to_string();
                self.settings.save();
            }
            DropdownId::UiFont => {
                self.settings.ui_font_family = value.to_string();
                self.settings.save();
            }
            DropdownId::PaneDock => {
                self.set_pane_dock(if value == "bottom" {
                    PaneDock::Bottom
                } else {
                    PaneDock::Right
                });
            }
            DropdownId::TabSize => {
                if let Ok(n) = value.parse::<usize>() {
                    self.settings.tab_size = n.clamp(1, 8);
                    self.settings.save();
                    self.apply_tab_size();
                }
            }
        }
        self.open_dropdown = None;
    }

    fn settings_row(&self, label: &'static str, control: AnyElement) -> AnyElement {
        let t = self.theme;
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .w(px(190.0))
                    .flex_shrink_0()
                    .text_size(px(self.settings.ui_font_size))
                    .text_color(t.text)
                    .child(label),
            )
            .child(div().flex_1().child(control))
            .into_any_element()
    }

    /// Closed select box of a dropdown: current value and chevron.
    fn render_dropdown_select(
        &self,
        id: DropdownId,
        items: &[DropdownItem],
        current: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let open = self.open_dropdown == Some(id);
        let selected = items.iter().find(|i| i.value == current);
        let label = find_label(items, current);
        let idx = id as usize;

        let mut value = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(7.0))
            .flex_1()
            .overflow_hidden();
        let mut label_el = div().child(SharedString::from(label));
        if let Some(f) = selected.and_then(|s| s.preview_font.clone()) {
            label_el = label_el.font_family(SharedString::from(f));
        }
        value = value.child(label_el);

        div()
            .id(("dd-select", idx))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .h(px(28.0))
            .px(px(9.0))
            .rounded(px(5.0))
            .bg(t.editor_bg)
            .border_1()
            .border_color(if open { t.accent } else { t.border })
            .hover(|s| s.border_color(t.accent))
            .text_size(px(self.settings.ui_font_size))
            .text_color(t.text)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    // Toggle on press and mark the press as handled so the popup's
                    // outside-press handler for the same mouse-down leaves it alone.
                    cx.stop_propagation();
                    if this.open_dropdown == Some(id) {
                        this.open_dropdown = None;
                        this.dropdown_press_handled = true;
                    } else {
                        this.dropdown_press_handled = this.open_dropdown.is_some();
                        this.open_dropdown = Some(id);
                    }
                    cx.notify();
                }),
            )
            .child(value)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(crate::assets::icon(
                        if open { "icons/chevron-up.svg" } else { "icons/chevron-down.svg" },
                        12.0,
                        if open { t.accent } else { t.text_muted }.into(),
                    )),
            )
            .into_any_element()
    }

    /// Floating dropdown list, placed directly under its select box.
    fn render_dropdown_list(
        &self,
        id: DropdownId,
        items: &[DropdownItem],
        current: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let mut list = div()
            .id(("dd-popup", id as usize))
            .track_scroll(&self.scroll_dropdown)
            .absolute()
            .top(px(31.0))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(t.surface)
            .border_1()
            .border_color(t.border)
            .shadow(vec![
                BoxShadow {
                    color: rgba(0x00000070).into(),
                    offset: point(px(0.0), px(8.0)),
                    blur_radius: px(22.0),
                    spread_radius: px(0.0),
                    inset: false,
                },
                BoxShadow {
                    color: rgba(0x00000033).into(),
                    offset: point(px(0.0), px(2.0)),
                    blur_radius: px(6.0),
                    spread_radius: px(0.0),
                    inset: false,
                },
            ])
            .font_family(self.ui_font())
            .max_h(px(300.0))
            .overflow_y_scroll()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.dropdown_press_handled {
                    this.dropdown_press_handled = false;
                    return;
                }
                if this.open_dropdown.is_some() {
                    this.open_dropdown = None;
                    cx.notify();
                }
            }));

        for (i, item) in items.iter().enumerate() {
            let active = item.value == current;
            let value = item.value.clone();
            let row = div()
                .id(("dd-item", i))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(7.0))
                .mx(px(4.0))
                .px(px(7.0))
                .py(px(4.5))
                .rounded(px(4.0))
                .when(active, |d| d.bg(t.accent_soft))
                .hover(|s| s.bg(t.accent_soft))
                .text_size(px(self.settings.ui_font_size))
                .text_color(t.text)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.apply_dropdown_choice(id, &value);
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(14.0))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(active.then(|| {
                            crate::assets::icon("icons/check.svg", 12.0, t.accent.into())
                        })),
                );
            let mut label = div().child(SharedString::from(item.label.clone()));
            if let Some(f) = item.preview_font.clone() {
                label = label.font_family(SharedString::from(f));
            }
            list = list.child(row.child(label));
        }

        list.child(self.pane_scrollbar(
            crate::scrollbar::ScrollTarget::Dropdown,
            &self.scroll_dropdown,
            cx,
        ))
        .into_any_element()
    }

    fn render_stepper(
        &self,
        dec_id: &'static str,
        inc_id: &'static str,
        value: f32,
        cx: &mut Context<Self>,
        on_dec: impl Fn(&mut IdeApp) + 'static,
        on_inc: impl Fn(&mut IdeApp) + 'static,
    ) -> AnyElement {
        let t = self.theme;
        let btn = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .w(px(28.0))
                .h(px(26.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .bg(t.surface_alt)
                .border_1()
                .border_color(t.border)
                .hover(|s| s.border_color(t.accent))
                .text_color(t.text)
                .cursor_pointer()
                .child(label)
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(btn(dec_id, "−").on_click(cx.listener(move |this, _, _, cx| {
                on_dec(this);
                cx.notify();
            })))
            .child(
                div()
                    .w(px(58.0))
                    .text_center()
                    .text_size(px(self.settings.ui_font_size))
                    .text_color(t.text)
                    .child(SharedString::from(format!("{value:.0} px"))),
            )
            .child(btn(inc_id, "+").on_click(cx.listener(move |this, _, _, cx| {
                on_inc(this);
                cx.notify();
            })))
            .into_any_element()
    }

    fn render_switch(
        &self,
        id: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        on_toggle: impl Fn(&mut IdeApp, &mut Window, &mut Context<IdeApp>) + 'static,
    ) -> AnyElement {
        let t = self.theme;
        let knob = div().w(px(16.0)).h(px(16.0)).rounded(px(8.0)).bg(gpui::rgb(0xffffff));
        let mut track = div()
            .id(id)
            .w(px(38.0))
            .h(px(20.0))
            .rounded(px(10.0))
            .px(px(2.0))
            .flex()
            .items_center()
            .bg(if on { t.accent } else { t.surface_alt })
            .border_1()
            .border_color(if on { t.accent } else { t.border })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                on_toggle(this, window, cx);
                cx.notify();
            }));
        track = if on {
            track.justify_end().child(knob)
        } else {
            track.justify_start().child(knob)
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .child(track)
            .child(
                div()
                    .text_size(px(self.settings.ui_font_size))
                    .text_color(t.text_muted)
                    .child(if on { "On" } else { "Off" }),
            )
            .into_any_element()
    }

    fn render_options_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let ui_sz = self.settings.ui_font_size;

        let theme_items = self.theme_dropdown_items();
        let ed_items = self.editor_font_items();
        let ui_items = self.ui_font_items();
        let dock_items = self.dock_items();
        let tab_items = self.tab_size_items();
        let dock_value = if self.settings.pane_dock == PaneDock::Bottom {
            "bottom"
        } else {
            "right"
        };

        let wrap_anchor = |this: &IdeApp,
                           id: DropdownId,
                           select: AnyElement,
                           items: &[DropdownItem],
                           current: &str,
                           cx: &mut Context<Self>| {
            let mut holder = div().relative().w_full().child(select);
            if this.open_dropdown == Some(id) {
                holder = holder.child(
                    deferred(this.render_dropdown_list(id, items, current, cx)).with_priority(8),
                );
            }
            holder.into_any_element()
        };

        let theme_select = wrap_anchor(
            self,
            DropdownId::Theme,
            self.render_dropdown_select(DropdownId::Theme, &theme_items, self.theme.name, cx),
            &theme_items,
            self.theme.name,
            cx,
        );
        let ed_font_select = wrap_anchor(
            self,
            DropdownId::EditorFont,
            self.render_dropdown_select(
                DropdownId::EditorFont,
                &ed_items,
                &self.settings.editor_font_family,
                cx,
            ),
            &ed_items,
            &self.settings.editor_font_family,
            cx,
        );
        let ui_font_select = wrap_anchor(
            self,
            DropdownId::UiFont,
            self.render_dropdown_select(
                DropdownId::UiFont,
                &ui_items,
                &self.settings.ui_font_family,
                cx,
            ),
            &ui_items,
            &self.settings.ui_font_family,
            cx,
        );
        let dock_select = wrap_anchor(
            self,
            DropdownId::PaneDock,
            self.render_dropdown_select(DropdownId::PaneDock, &dock_items, dock_value, cx),
            &dock_items,
            dock_value,
            cx,
        );
        let tab_value = self.settings.tab_size.to_string();
        let tab_select = wrap_anchor(
            self,
            DropdownId::TabSize,
            self.render_dropdown_select(DropdownId::TabSize, &tab_items, &tab_value, cx),
            &tab_items,
            &tab_value,
            cx,
        );

        let editor_size = self.render_stepper(
            "opt-font-dec",
            "opt-font-inc",
            self.settings.font_size,
            cx,
            |a| a.adjust_zoom(-1.0),
            |a| a.adjust_zoom(1.0),
        );
        let ui_size = self.render_stepper(
            "opt-ui-font-dec",
            "opt-ui-font-inc",
            self.settings.ui_font_size,
            cx,
            |a| {
                a.settings.ui_font_size = (a.settings.ui_font_size - 1.0).clamp(10.0, 20.0);
                a.settings.save();
            },
            |a| {
                a.settings.ui_font_size = (a.settings.ui_font_size + 1.0).clamp(10.0, 20.0);
                a.settings.save();
            },
        );
        let categories: [&'static str; 5] = ["Appearance", "Fonts", "Editor", "Layout", "NuGet"];
        let cat = self.options_category.min(categories.len() - 1);

        let mut sidebar = div()
            .id("options-sidebar")
            .w(px(172.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .p(px(8.0))
            .bg(t.surface_alt)
            .border_r_1()
            .border_color(t.border);
        for (ci, name) in categories.iter().enumerate() {
            let active = ci == cat;
            sidebar = sidebar.child(
                div()
                    .id(("opt-cat", ci))
                    .relative()
                    .flex()
                    .flex_row()
                    .items_center()
                    .h(px(30.0))
                    .pl(px(12.0))
                    .pr(px(8.0))
                    .rounded(px(4.0))
                    .when(active, |d| d.bg(t.accent_soft))
                    .when(!active, |d| d.hover(|s| s.bg(t.accent_soft).opacity(0.85)))
                    .text_size(px(ui_sz))
                    .text_color(if active { t.text } else { t.text_muted })
                    .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.options_category = ci;
                        this.open_dropdown = None;
                        this.scroll_options.set_offset(point(px(0.0), px(0.0)));
                        cx.notify();
                    }))
                    .children(active.then(|| {
                        div()
                            .absolute()
                            .left_0()
                            .top(px(6.0))
                            .bottom(px(6.0))
                            .w(px(3.0))
                            .rounded(px(1.5))
                            .bg(t.accent)
                    }))
                    .child(*name),
            );
        }

        let mut content = div()
            .id("options-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(10.0))
            .px(px(18.0))
            .py(px(14.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll_options)
            .child(
                div()
                    .text_size(px(ui_sz + 3.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .pb(px(2.0))
                    .child(categories[cat]),
            );
        content = match cat {
            0 => content.child(self.settings_row("Theme", theme_select)),
            1 => content
                .child(self.settings_row("Editor font", ed_font_select))
                .child(self.settings_row("Editor font size", editor_size))
                .child(self.settings_row("Menu / UI font", ui_font_select))
                .child(self.settings_row("Menu / UI font size", ui_size)),
            2 => content
                .child(self.settings_row(
                    "Word wrap (Alt+Z)",
                    self.render_switch("opt-wrap", self.settings.word_wrap, cx, |a, window, cx| {
                        a.execute_menu_action(MenuAction::ToggleWordWrap, window, cx);
                    }),
                ))
                .child(self.settings_row("Tab size", tab_select)),
            3 => content
                .child(self.settings_row("Input/Output position", dock_select))
                .child(self.settings_row(
                    "Show menu in title bar",
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .child(self.render_switch(
                            "opt-menu-titlebar",
                            self.settings.menu_in_titlebar,
                            cx,
                            |a, _window, _cx| {
                                a.settings.menu_in_titlebar = !a.settings.menu_in_titlebar;
                                a.open_menu = None;
                                a.settings.save();
                            },
                        ))
                        .into_any_element(),
                )),
            _ => content.child(self.settings_row(
                "Package cache",
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .child(
                        div()
                            .id("opt-clear-nuget")
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(t.surface_alt)
                            .border_1()
                            .border_color(t.border)
                            .hover(|s| s.border_color(t.accent))
                            .text_size(px(ui_sz - 0.5))
                            .text_color(t.text)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.execute_menu_action(MenuAction::CleanNuGetCache, window, cx);
                                cx.notify();
                            }))
                            .child("Clear NuGet cache"),
                    )
                    .into_any_element(),
            )),
        };

        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px(px(12.0))
                .py(px(5.0))
                .rounded(px(4.0))
                .bg(t.surface_alt)
                .border_1()
                .border_color(t.border)
                .hover(|s| s.border_color(t.accent))
                .text_size(px(ui_sz - 0.5))
                .text_color(t.text)
                .cursor_pointer()
                .child(label)
        };

        div()
            .w(px(720.0))
            .h(px(480.0))
            .rounded(px(8.0))
            .bg(t.surface)
            .font_family(self.ui_font())
            .border_1()
            .border_color(t.border)
            .shadow(modal_shadow())
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(div().px(px(16.0)).pt(px(12.0)).child(
                self.render_modal_title_bar("opt-close", "Options", cx),
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(sidebar)
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(content.pr(px(12.0)))
                            .child(self.pane_scrollbar(
                                crate::scrollbar::ScrollTarget::Options,
                                &self.scroll_options,
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(16.0))
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        button("opt-reset", "Reset Defaults").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.reset_appearance_settings();
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .child(button("opt-cancel", "Cancel").on_click(cx.listener(
                                |this, _, _, cx| {
                                    if let Some(prev) = this.options_snapshot.take() {
                                        this.settings = prev;
                                        this.theme = Theme::by_name(&this.settings.theme_name);
                                        this.apply_tab_size();
                                        this.settings.save();
                                    }
                                    this.close_modal();
                                    cx.notify();
                                },
                            )))
                            .child(
                                div()
                                    .id("opt-ok")
                                    .px(px(16.0))
                                    .py(px(5.0))
                                    .rounded(px(4.0))
                                    .bg(t.accent)
                                    .text_size(px(ui_sz - 0.5))
                                    .text_color(gpui::rgb(0xffffff))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.options_snapshot = None;
                                        this.settings.save();
                                        this.close_modal();
                                        cx.notify();
                                    }))
                                    .child("Save"),
                            ),
                    ),
            )
            .into_any_element()
    }

}
