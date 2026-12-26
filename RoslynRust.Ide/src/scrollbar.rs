//! Themed overlay scrollbars.
//! GPUI overflow scrolling paints no scrollbar, so scrollable regions draw one from here.

use gpui::{
    div, prelude::*, px, relative, AnyElement, Bounds, Context, Hsla, IntoElement, Pixels, Point,
    Render, ScrollHandle, SharedString, Window,
};

pub const BAR_W: f32 = 10.0;
const THUMB_W: f32 = 6.0;
const MIN_THUMB: f32 = 24.0;

/// Identifies which scrollbar is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScrollTarget {
    Output,
    Problems,
    Locals,
    Stdin,
    NuGetResults,
    NuGetReadme,
    NuGetVersions,
    Imports,
    Dropdown,
    Completion,
    CompletionDoc,
    Editor,
    Options,
    EditorH,
    OutputH,
    MdTableH,
}

/// Drag payload for a scrollbar thumb.
#[derive(Clone)]
pub struct ScrollbarDrag {
    pub target: ScrollTarget,
    /// Distance from the thumb start to the pointer when the drag started (px).
    pub grab: f32,
    /// Distinguishes several scrollbars that share a target (e.g. markdown tables).
    pub key: usize,
}

impl Render for ScrollbarDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ThumbGeom {
    pub track: f32,
    pub thumb: f32,
    pub top: f32,
}

/// Thumb geometry for a track. `offset` is the distance scrolled from the top (>= 0),
/// `max` the maximum scroll distance. Returns None when nothing overflows.
pub fn thumb_geometry(track: f32, offset: f32, max: f32) -> Option<ThumbGeom> {
    if max <= 0.5 || track <= 0.0 {
        return None;
    }
    let content = track + max;
    let thumb = (track * track / content).max(MIN_THUMB).min(track);
    let travel = (track - thumb).max(0.0);
    let t = (offset / max).clamp(0.0, 1.0);
    Some(ThumbGeom { track, thumb, top: travel * t })
}

/// Maps a pointer y to a scroll offset.
pub fn offset_for_pointer(track_top: f32, pointer_y: f32, grab: f32, g: ThumbGeom, max: f32) -> f32 {
    let travel = (g.track - g.thumb).max(1.0);
    let t = ((pointer_y - grab - track_top) / travel).clamp(0.0, 1.0);
    t * max
}

fn hthumb_element(g: ThumbGeom, color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .left(relative((g.top / g.track).clamp(0.0, 1.0)))
        .w(relative((g.thumb / g.track).clamp(0.0, 1.0)))
        .bottom(px((BAR_W - THUMB_W) / 2.0))
        .h(px(THUMB_W))
        .rounded(px(THUMB_W / 2.0))
        .bg(color)
}

fn thumb_element(g: ThumbGeom, color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top(relative((g.top / g.track).clamp(0.0, 1.0)))
        .h(relative((g.thumb / g.track).clamp(0.0, 1.0)))
        .right(px((BAR_W - THUMB_W) / 2.0))
        .w(px(THUMB_W))
        .rounded(px(THUMB_W / 2.0))
        .bg(color)
}

fn grab_for(y: f32, thumb_top: f32, thumb_h: f32) -> f32 {
    if y >= thumb_top && y <= thumb_top + thumb_h {
        y - thumb_top
    } else {
        thumb_h / 2.0
    }
}

/// Overlay vertical scrollbar bound to a ScrollHandle.
/// Place inside a relative() wrapper that also holds the scroll container.
pub fn vscrollbar<T: 'static>(
    target: ScrollTarget,
    handle: &ScrollHandle,
    thumb_color: Hsla,
    track_color: Hsla,
    cx: &mut Context<T>,
    on_scroll: impl Fn(&mut T, f32, &mut Context<T>) + Clone + 'static,
) -> AnyElement {
    let bounds: Bounds<Pixels> = handle.bounds();
    let track = f32::from(bounds.size.height);
    let max = f32::from(handle.max_offset().y).max(0.0);
    let offset = (-f32::from(handle.offset().y)).clamp(0.0, max);
    let Some(g) = thumb_geometry(track, offset, max) else {
        return div().into_any_element();
    };
    let track_top = f32::from(bounds.top());
    manual_vscrollbar(target, track_top, g, max, thumb_color, track_color, cx, on_scroll)
}

/// Overlay vertical scrollbar with explicit geometry (editor, output pane).
#[allow(clippy::too_many_arguments)]
pub fn manual_vscrollbar<T: 'static>(
    target: ScrollTarget,
    track_top: f32,
    g: ThumbGeom,
    max: f32,
    thumb_color: Hsla,
    track_color: Hsla,
    cx: &mut Context<T>,
    on_scroll: impl Fn(&mut T, f32, &mut Context<T>) + Clone + 'static,
) -> AnyElement {
    let click_scroll = on_scroll.clone();
    let drag_scroll = on_scroll;
    let thumb_top_abs = track_top + g.top;
    let thumb_h = g.thumb;
    div()
        .id(SharedString::from(format!("vscroll-{target:?}")))
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(BAR_W))
        .occlude()
        .bg(track_color)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let y = f32::from(ev.position.y);
                if y < thumb_top_abs || y > thumb_top_abs + thumb_h {
                    let new_off = offset_for_pointer(track_top, y, thumb_h / 2.0, g, max);
                    click_scroll(this, new_off, cx);
                }
            }),
        )
        .on_drag(
            ScrollbarDrag { target, grab: 0.0, key: 0 },
            move |_, pointer: Point<Pixels>, _, cx| {
                let grab = grab_for(f32::from(pointer.y), thumb_top_abs, thumb_h);
                cx.new(|_| ScrollbarDrag { target, grab, key: 0 })
            },
        )
        .on_drag_move::<ScrollbarDrag>(cx.listener(
            move |this, e: &gpui::DragMoveEvent<ScrollbarDrag>, _, cx| {
                let drag = e.drag(cx).clone();
                if drag.target != target {
                    return;
                }
                let y = f32::from(e.event.position.y);
                let new_off = offset_for_pointer(track_top, y, drag.grab, g, max);
                drag_scroll(this, new_off, cx);
            },
        ))
        .child(thumb_element(g, thumb_color))
        .into_any_element()
}

/// Overlay horizontal scrollbar bound to a ScrollHandle.
/// Place inside a relative() wrapper that also holds the scroll container.
#[allow(clippy::too_many_arguments)]
pub fn hscrollbar<T: 'static>(
    target: ScrollTarget,
    key: usize,
    handle: &ScrollHandle,
    thumb_color: Hsla,
    track_color: Hsla,
    cx: &mut Context<T>,
    on_scroll: impl Fn(&mut T, f32, &mut Context<T>) + Clone + 'static,
) -> AnyElement {
    let bounds: Bounds<Pixels> = handle.bounds();
    let track = f32::from(bounds.size.width);
    let max = f32::from(handle.max_offset().x).max(0.0);
    let offset = (-f32::from(handle.offset().x)).clamp(0.0, max);
    let Some(g) = thumb_geometry(track, offset, max) else {
        return div().into_any_element();
    };
    let track_left = f32::from(bounds.left());
    manual_hscrollbar(target, key, track_left, g, max, thumb_color, track_color, cx, on_scroll)
}

/// Overlay horizontal scrollbar with explicit geometry (editor).
#[allow(clippy::too_many_arguments)]
pub fn manual_hscrollbar<T: 'static>(
    target: ScrollTarget,
    key: usize,
    track_left: f32,
    g: ThumbGeom,
    max: f32,
    thumb_color: Hsla,
    track_color: Hsla,
    cx: &mut Context<T>,
    on_scroll: impl Fn(&mut T, f32, &mut Context<T>) + Clone + 'static,
) -> AnyElement {
    let click_scroll = on_scroll.clone();
    let drag_scroll = on_scroll;
    let thumb_left_abs = track_left + g.top;
    let thumb_w = g.thumb;
    div()
        .id(SharedString::from(format!("hscroll-{target:?}-{key}")))
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(BAR_W))
        .occlude()
        .bg(track_color)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let x = f32::from(ev.position.x);
                if x < thumb_left_abs || x > thumb_left_abs + thumb_w {
                    let new_off = offset_for_pointer(track_left, x, thumb_w / 2.0, g, max);
                    click_scroll(this, new_off, cx);
                }
            }),
        )
        .on_drag(
            ScrollbarDrag { target, grab: 0.0, key },
            move |_, pointer: Point<Pixels>, _, cx| {
                let grab = grab_for(f32::from(pointer.x), thumb_left_abs, thumb_w);
                cx.new(|_| ScrollbarDrag { target, grab, key })
            },
        )
        .on_drag_move::<ScrollbarDrag>(cx.listener(
            move |this, e: &gpui::DragMoveEvent<ScrollbarDrag>, _, cx| {
                let drag = e.drag(cx).clone();
                if drag.target != target || drag.key != key {
                    return;
                }
                let x = f32::from(e.event.position.x);
                let new_off = offset_for_pointer(track_left, x, drag.grab, g, max);
                drag_scroll(this, new_off, cx);
            },
        ))
        .child(hthumb_element(g, thumb_color))
        .into_any_element()
}

/// Persistent scroll handle for a markdown table, keyed by caller-provided id.
pub fn table_scroll_handle(key: usize) -> ScrollHandle {
    thread_local! {
        static HANDLES: std::cell::RefCell<std::collections::HashMap<usize, ScrollHandle>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    HANDLES.with(|m| m.borrow_mut().entry(key).or_default().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_hidden_when_nothing_to_scroll() {
        assert!(thumb_geometry(400.0, 0.0, 0.0).is_none());
    }

    #[test]
    fn thumb_moves_from_top_to_bottom() {
        let top = thumb_geometry(400.0, 0.0, 600.0).unwrap();
        assert!(top.top.abs() < 0.01);
        assert!(top.thumb >= MIN_THUMB);
        let bottom = thumb_geometry(400.0, 600.0, 600.0).unwrap();
        assert!((bottom.top + bottom.thumb - 400.0).abs() < 0.01);
        let mid = thumb_geometry(400.0, 300.0, 600.0).unwrap();
        assert!(mid.top > top.top && mid.top < bottom.top);
    }

    #[test]
    fn pointer_maps_back_to_offsets() {
        let g = thumb_geometry(400.0, 0.0, 600.0).unwrap();
        assert!(offset_for_pointer(100.0, 100.0, 0.0, g, 600.0).abs() < 0.01);
        let end = offset_for_pointer(100.0, 100.0 + g.track, 0.0, g, 600.0);
        assert!((end - 600.0).abs() < 0.01);
    }
}
