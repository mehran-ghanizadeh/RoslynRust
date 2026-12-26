use crate::protocol::{DumpField, DumpNode};
use crate::samples::dump_node_flat_text;
use crate::theme::Theme;
use gpui::{div, prelude::*, px, AnyElement, FontWeight, SharedString};
use serde_json::Value;

#[derive(Debug, Clone)]
pub enum OutputItem {
    Text(String),
    Dump {
        node: DumpNode,
        marker_id: Option<String>,
    },
    Diagnostic(String),
}

pub fn output_items_plain_text(items: &[OutputItem]) -> String {
    let mut out = String::new();
    for item in items {
        match item {
            OutputItem::Text(t) => out.push_str(t),
            OutputItem::Diagnostic(d) => {
                out.push_str(d);
                out.push('\n');
            }
            OutputItem::Dump { node, .. } => {
                if let Some(lbl) = &node.label {
                    out.push_str(&format!("--- {lbl} ---\n"));
                }
                out.push_str(&dump_node_flat_text(node));
                out.push('\n');
            }
        }
    }
    out
}

pub fn render_locals_fields(locals: &[DumpField], theme: &Theme) -> AnyElement {
    if locals.is_empty() {
        return div()
            .text_size(px(12.0))
            .italic()
            .text_color(theme.text_muted)
            .child("(no locals in scope)")
            .into_any_element();
    }
    let wrapper = DumpNode {
        kind: "object".into(),
        label: Some("Locals".into()),
        type_name: Some(format!("{} variables", locals.len())),
        value: None,
        columns: None,
        rows: None,
        fields: Some(locals.to_vec()),
        items: None,
        truncated: None,
        total_count: Some(locals.len()),
    };
    render_dump_node(&wrapper, theme, 0)
}

pub fn render_output_item(item: &OutputItem, theme: &Theme) -> AnyElement {
    match item {
        OutputItem::Text(text) => div()
            .flex_shrink_0()
            .whitespace_nowrap()
            .font_family("Cascadia Code")
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(SharedString::from(text.clone()))
            .into_any_element(),
        OutputItem::Dump { node, marker_id } => {
            let slot = match marker_id {
                Some(m) => format!("marker:{m}"),
                None => "dump".to_string(),
            };
            render_dump_node_in(node, theme, 0, &slot)
        }
        OutputItem::Diagnostic(msg) => {
            let is_err = msg.contains(": error ") || msg.starts_with("Runtime:");
            div()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(if is_err { theme.error_bg } else { theme.surface_alt })
                .border_1()
                .border_color(if is_err { theme.error } else { theme.warning })
                .font_family("Cascadia Code")
                .text_size(px(12.0))
                .text_color(if is_err { theme.error } else { theme.warning })
                .child(SharedString::from(msg.clone()))
                .into_any_element()
        }
    }
}

pub fn render_dump_node(node: &DumpNode, theme: &Theme, depth: usize) -> AnyElement {
    render_dump_node_in(node, theme, depth, "dump")
}

fn render_dump_node_in(node: &DumpNode, theme: &Theme, depth: usize, slot: &str) -> AnyElement {
    let mut container = div().flex().flex_col().gap(px(4.0));

    if let Some(label) = &node.label {
        let mut header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .pb(px(3.0))
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.success)
                    .child(SharedString::from(label.clone())),
            );
        if let Some(tn) = &node.type_name {
            header = header.child(type_badge(tn, theme));
        }
        if let Some(total) = node.total_count {
            let count_txt = if node.truncated == Some(true) {
                format!("{total} items (truncated)")
            } else {
                format!("{total} items")
            };
            header = header.child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child(SharedString::from(count_txt)),
            );
        }
        container = container.child(header);
    }

    let body: AnyElement = match node.kind.as_str() {
        "null" => div()
            .font_family("Cascadia Code")
            .text_size(px(12.0))
            .italic()
            .text_color(theme.text_muted)
            .child("null")
            .into_any_element(),

        "primitive" => {
            let (txt, color) = match &node.value {
                Some(Value::Bool(true)) => ("true".to_string(), theme.success),
                Some(Value::Bool(false)) => ("false".to_string(), theme.error),
                Some(Value::Number(n)) => (n.to_string(), theme.syn_number),
                Some(Value::String(s)) => (s.clone(), theme.syn_type),
                Some(other) => (other.to_string(), theme.text),
                None => ("null".to_string(), theme.text_muted),
            };
            div()
                .font_family("Cascadia Code")
                .text_size(px(12.0))
                .text_color(color)
                .child(SharedString::from(txt))
                .into_any_element()
        }

        "string" => {
            let s = node.value.as_ref().and_then(|v| v.as_str()).unwrap_or("");
            let display = if node.truncated == Some(true) {
                format!("{s}… (truncated)")
            } else {
                s.to_string()
            };
            div()
                .font_family("Cascadia Code")
                .text_size(px(12.0))
                .text_color(theme.syn_string)
                .child(SharedString::from(display))
                .into_any_element()
        }

        "html" => render_html(node.value.as_ref().and_then(|v| v.as_str()).unwrap_or(""), theme, slot),

        "error" => {
            let msg = node
                .value
                .as_ref()
                .and_then(|v| v.as_str())
                .unwrap_or("Error");
            let mut card = div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(theme.error_bg)
                .border_1()
                .border_color(theme.error)
                .child(
                    div()
                        .font_family("Cascadia Code")
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.error)
                        .child(SharedString::from(msg.to_string())),
                );
            if let Some(fields) = &node.fields {
                for f in fields {
                    card = card.child(
                        div()
                            .flex()
                            .flex_col()
                            .pl(px(8.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(theme.text_muted)
                                    .child(SharedString::from(f.name.clone())),
                            )
                            .child(render_dump_node(&f.value, theme, depth + 1)),
                    );
                }
            }
            card.into_any_element()
        }

        "table" => render_table(node, theme, depth),
        "object" => render_object(node, theme, depth),
        "list" => render_list(node, theme, depth),

        _ => div()
            .font_family("Cascadia Code")
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(SharedString::from(format!("{:?}", node.value)))
            .into_any_element(),
    };

    if node.label.is_some() {
        container
            .p(px(8.0))
            .rounded(px(6.0))
            .bg(theme.surface)
            .border_1()
            .border_color(theme.border)
            .child(body)
            .into_any_element()
    } else {
        body
    }
}

fn render_table(node: &DumpNode, theme: &Theme, depth: usize) -> AnyElement {
    let cols = node.columns.as_deref().unwrap_or(&[]);
    let rows = node.rows.as_deref().unwrap_or(&[]);

    let mut table = div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .min_w(px(110.0 * cols.len().max(1) as f32))
        .rounded(px(4.0))
        .border_1()
        .border_color(theme.border)
        .overflow_hidden();

    let mut header_row = div()
        .flex()
        .flex_row()
        .bg(theme.surface_alt)
        .border_b_1()
        .border_color(theme.border);

    for col in cols {
        header_row = header_row.child(
            div()
                .flex_1()
                .min_w(px(72.0))
                .px(px(8.0))
                .py(px(5.0))
                .border_r_1()
                .border_color(theme.border)
                .font_family("Cascadia Code")
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(SharedString::from(col.clone())),
        );
    }
    table = table.child(header_row);

    for (r_idx, row) in rows.iter().enumerate() {
        let row_bg = if r_idx % 2 == 0 {
            theme.editor_bg
        } else {
            theme.surface_alt
        };
        let mut row_el = div()
            .flex()
            .flex_row()
            .bg(row_bg)
            .border_b_1()
            .border_color(theme.border);

        for cell in row {
            row_el = row_el.child(
                div()
                    .flex_1()
                    .min_w(px(72.0))
                    .px(px(8.0))
                    .py(px(4.0))
                    .border_r_1()
                    .border_color(theme.border)
                    .child(render_dump_node(cell, theme, depth + 1)),
            );
        }
        table = table.child(row_el);
    }

    if node.truncated == Some(true) {
        table = table.child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .bg(theme.surface_alt)
                .text_size(px(11.0))
                .text_color(theme.warning)
                .child(SharedString::from(format!(
                    "… showing {} of {} rows",
                    rows.len(),
                    node.total_count.unwrap_or(rows.len())
                ))),
        );
    }

    table.into_any_element()
}

fn render_object(node: &DumpNode, theme: &Theme, depth: usize) -> AnyElement {
    let fields = node.fields.as_deref().unwrap_or(&[]);
    let mut card = div()
        .flex()
        .flex_col()
        .rounded(px(4.0))
        .border_1()
        .border_color(theme.border)
        .bg(theme.editor_bg);

    if node.label.is_none() {
        if let Some(tn) = &node.type_name {
            card = card.child(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .bg(theme.surface_alt)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(type_badge(tn, theme)),
            );
        }
    }

    for (idx, field) in fields.iter().enumerate() {
        let bg = if idx % 2 == 0 {
            theme.editor_bg
        } else {
            theme.surface_alt
        };
        card = card.child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .bg(bg)
                .border_b_1()
                .border_color(theme.border)
                .child(
                    div()
                        .w(px(140.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .border_r_1()
                        .border_color(theme.border)
                        .font_family("Cascadia Code")
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.syn_keyword)
                        .child(SharedString::from(field.name.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .px(px(8.0))
                        .py(px(4.0))
                        .child(render_dump_node(&field.value, theme, depth + 1)),
                ),
        );
    }

    card.into_any_element()
}

fn render_list(node: &DumpNode, theme: &Theme, depth: usize) -> AnyElement {
    let items = node.items.as_deref().unwrap_or(&[]);
    let mut list = div()
        .flex()
        .flex_col()
        .rounded(px(4.0))
        .border_1()
        .border_color(theme.border)
        .bg(theme.editor_bg);

    if items.is_empty() {
        list = list.child(
            div()
                .px(px(8.0))
                .py(px(4.0))
                .text_size(px(11.5))
                .italic()
                .text_color(theme.text_muted)
                .child("(empty)"),
        );
    } else {
        for (i, item) in items.iter().enumerate() {
            let bg = if i % 2 == 0 {
                theme.editor_bg
            } else {
                theme.surface_alt
            };
            list = list.child(
                div()
                    .flex()
                    .flex_row()
                    .bg(bg)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .w(px(40.0))
                            .px(px(6.0))
                            .py(px(4.0))
                            .border_r_1()
                            .border_color(theme.border)
                            .font_family("Cascadia Code")
                            .text_size(px(11.0))
                            .text_color(theme.text_muted)
                            .child(SharedString::from(format!("[{i}]"))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .px(px(8.0))
                            .py(px(4.0))
                            .child(render_dump_node(item, theme, depth + 1)),
                    ),
            );
        }
    }

    list.into_any_element()
}

fn type_badge(name: &str, theme: &Theme) -> AnyElement {
    div()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(3.0))
        .bg(theme.accent_soft)
        .font_family("Cascadia Code")
        .text_size(px(10.5))
        .text_color(theme.syn_type)
        .child(SharedString::from(name.to_string()))
        .into_any_element()
}

/// Minimal standard base64 decoder (for data:image/...;base64 payloads).
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a') as u32 + 26,
            b'0'..=b'9' => (c - b'0') as u32 + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &c in input.as_bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        buf = (buf << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn decode_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(name) {
        let at = from + pos;
        let before_ok = at == 0 || !lower.as_bytes()[at - 1].is_ascii_alphanumeric();
        let rest = &tag[at + name.len()..];
        let rest_trim = rest.trim_start();
        if before_ok && rest_trim.starts_with('=') {
            let v = rest_trim[1..].trim_start();
            let (quote, v) = match v.chars().next() {
                Some(q @ '"') => (Some(q), &v[1..]),
                Some(q @ '\'') => (Some(q), &v[1..]),
                _ => (None, v),
            };
            let end = match quote {
                Some(q) => v.find(q).unwrap_or(v.len()),
                None => v.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(v.len()),
            };
            return Some(v[..end].to_string());
        }
        from = at + name.len();
    }
    None
}

enum HtmlPiece {
    Text(String),
    Image { bytes: Vec<u8>, format: gpui::ImageFormat, width: Option<f32>, height: Option<f32> },
    Break,
}

/// Splits an HTML fragment into text, inline data-URI images and line breaks.
fn parse_html_pieces(html: &str) -> Vec<HtmlPiece> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        text.push_str(&rest[..lt]);
        let after = &rest[lt..];
        let Some(gt) = after.find('>') else {
            text.push_str(after);
            rest = "";
            break;
        };
        let tag = &after[1..gt];
        let tl = tag.trim().to_ascii_lowercase();
        if tl.starts_with("!--") {
            // comment (including live-update markers)
        } else if tl.starts_with("img") {
            if let Some(src) = attr_value(tag, "src") {
                if let Some(comma) = src.find(',') {
                    let header = src[..comma].to_ascii_lowercase();
                    if header.starts_with("data:image/") && header.contains("base64") {
                        let format = if header.contains("jpeg") || header.contains("jpg") {
                            gpui::ImageFormat::Jpeg
                        } else if header.contains("gif") {
                            gpui::ImageFormat::Gif
                        } else if header.contains("webp") {
                            gpui::ImageFormat::Webp
                        } else {
                            gpui::ImageFormat::Png
                        };
                        if let Some(bytes) = decode_base64(&src[comma + 1..]) {
                            if !text.trim().is_empty() {
                                pieces.push(HtmlPiece::Text(decode_entities(text.trim())));
                            }
                            text.clear();
                            let num = |n: &str| attr_value(tag, n).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok());
                            pieces.push(HtmlPiece::Image { bytes, format, width: num("width"), height: num("height") });
                        }
                    }
                }
            }
        } else if tl == "br" || tl == "br/" || tl.starts_with("/p") || tl.starts_with("/div") {
            if !text.trim().is_empty() {
                pieces.push(HtmlPiece::Text(decode_entities(text.trim())));
            }
            text.clear();
            pieces.push(HtmlPiece::Break);
        }
        rest = &after[gt + 1..];
    }
    text.push_str(rest);
    if !text.trim().is_empty() {
        pieces.push(HtmlPiece::Text(decode_entities(text.trim())));
    }
    pieces
}

fn render_html(html: &str, theme: &Theme, slot: &str) -> AnyElement {
    let pieces = parse_html_pieces(html);
    let mut col = div().flex().flex_col().gap(px(4.0));
    let mut image_index = 0usize;
    let _ = &mut image_index;
    for piece in pieces {
        match piece {
            HtmlPiece::Text(t) => {
                col = col.child(
                    div()
                        .text_size(px(12.5))
                        .text_color(theme.text)
                        .child(SharedString::from(t)),
                );
            }
            HtmlPiece::Image { bytes, format, width, height } => {
                // Pre-decoded BGRA frames render synchronously, so live updates (Analog Clock)
                // never show the blank frame an async byte decode would cause.
                let slot_key = format!("{slot}#{image_index}");
                let mut el = match decoded_render_image(&bytes, &slot_key) {
                    Some(rendered) => gpui::img(rendered),
                    None => gpui::img(std::sync::Arc::new(gpui::Image::from_bytes(format, bytes))),
                };
                if let Some(w) = width {
                    el = el.w(px(w));
                }
                if let Some(h) = height {
                    el = el.h(px(h));
                }
                col = col.child(el);
                image_index += 1;
            }
            HtmlPiece::Break => {
                col = col.child(div().h(px(4.0)));
            }
        }
    }
    col.into_any_element()
}

// ---------------------------------------------------------------------------
// Flicker-free live images: decode data-URI images into BGRA RenderImages once,
// reuse them by content hash, and release replaced frames from the GPU atlas.
// ---------------------------------------------------------------------------

#[derive(Default)]
struct LiveImageCache {
    /// content hash -> decoded image
    decoded: std::collections::HashMap<u64, std::sync::Arc<gpui::RenderImage>>,
    /// output slot (marker + image index) -> image currently shown there
    shown: std::collections::HashMap<String, (u64, std::sync::Arc<gpui::RenderImage>)>,
    /// replaced images waiting to be removed from the sprite atlas
    retired: Vec<std::sync::Arc<gpui::RenderImage>>,
}

thread_local! {
    static LIVE_IMAGES: std::cell::RefCell<LiveImageCache> = std::cell::RefCell::new(LiveImageCache::default());
}

fn content_hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Decodes an encoded image (PNG/JPEG/GIF/WebP) into GPUI's BGRA RenderImage format.
pub fn decode_to_render_image(bytes: &[u8]) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let mut data = image::load_from_memory(bytes).ok()?.into_rgba8();
    // GPUI stores RenderImage pixels as BGRA (see gpui decode_static_image_from_decoder).
    for pixel in data.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let frames: smallvec::SmallVec<[image::Frame; 1]> = smallvec::SmallVec::from_elem(image::Frame::new(data), 1);
    Some(std::sync::Arc::new(gpui::RenderImage::new(frames)))
}

fn decoded_render_image(bytes: &[u8], slot: &str) -> Option<std::sync::Arc<gpui::RenderImage>> {
    let hash = content_hash(bytes);
    LIVE_IMAGES.with(|c| {
        let mut c = c.borrow_mut();
        let img = match c.decoded.get(&hash) {
            Some(img) => img.clone(),
            None => {
                let img = decode_to_render_image(bytes)?;
                c.decoded.insert(hash, img.clone());
                img
            }
        };
        match c.shown.get(slot) {
            Some((prev_hash, _)) if *prev_hash == hash => {}
            Some(_) => {
                let (prev_hash, prev) = c.shown.insert(slot.to_string(), (hash, img.clone())).unwrap();
                // Only retire the old frame if no other slot still shows it.
                let still_used = c.shown.values().any(|(h, _)| *h == prev_hash);
                if !still_used {
                    c.decoded.remove(&prev_hash);
                    c.retired.push(prev);
                }
            }
            None => {
                c.shown.insert(slot.to_string(), (hash, img.clone()));
            }
        }
        Some(img)
    })
}

/// Removes replaced or cleared live images from the GPU sprite atlas.
/// Call once per frame from the window render.
pub fn release_retired_output_images(window: &mut gpui::Window, output_empty: bool) {
    let retired = LIVE_IMAGES.with(|c| {
        let mut c = c.borrow_mut();
        if output_empty && !c.shown.is_empty() {
            let old: Vec<_> = c.shown.drain().map(|(_, (_, img))| img).collect();
            c.decoded.clear();
            c.retired.extend(old);
        }
        std::mem::take(&mut c.retired)
    });
    for img in retired {
        let _ = window.drop_image(img);
    }
}

#[cfg(test)]
mod live_image_tests {
    use super::*;

    #[test]
    fn png_decodes_to_bgra_render_image() {
        // 2x1 PNG: pixel 0 pure red, pixel 1 pure blue.
        let mut rgba = image::RgbaImage::new(2, 1);
        rgba.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        rgba.put_pixel(1, 0, image::Rgba([0, 0, 255, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(rgba)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let rendered = decode_to_render_image(&png).expect("decode");
        let bytes = rendered.as_bytes(0).expect("frame");
        assert_eq!(&bytes[0..4], &[0, 0, 255, 255], "red must be stored as BGRA");
        assert_eq!(&bytes[4..8], &[255, 0, 0, 255], "blue must be stored as BGRA");
    }

    #[test]
    fn replacing_slot_retires_previous_frame() {
        let mk = |v: u8| {
            let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([v, 0, 0, 255]));
            let mut png = Vec::new();
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            png
        };
        let a = mk(10);
        let b = mk(200);
        assert!(decoded_render_image(&a, "marker:test").is_some());
        assert!(decoded_render_image(&b, "marker:test").is_some());
        let retired = LIVE_IMAGES.with(|c| c.borrow().retired.len());
        assert_eq!(retired, 1);
    }
}
