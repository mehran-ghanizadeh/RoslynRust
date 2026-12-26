use crate::theme::Theme;
use gpui::{
    div, img, prelude::*, px, AnyElement, Context, FontStyle, FontWeight, HighlightStyle,
    IntoElement, ObjectFit, ParentElement, SharedString, Styled, StyledText, UnderlineStyle,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading { level: u8, text: String },
    Paragraph(String),
    CodeBlock { lang: String, code: String },
    BulletItem(String),
    OrderedItem { number: String, text: String },
    Blockquote(String),
    Rule,
    Table(MdTable),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdTable {
    pub header: Vec<String>,
    pub aligns: Vec<Align>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineKind {
    Bold,
    Italic,
    Code,
    Link,
}

/// One piece of inline content: styled text or an image/badge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlinePiece {
    Text {
        text: String,
        spans: Vec<(Range<usize>, InlineKind)>,
    },
    Image {
        alt: String,
        url: String,
    },
}

/// Normalizes line endings (CRLF and lone CR become LF) and strips a UTF-8 BOM.
pub fn normalize_markdown(input: &str) -> String {
    let s = input.strip_prefix('\u{feff}').unwrap_or(input);
    if s.contains('\r') {
        s.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        s.to_string()
    }
}

pub fn parse_markdown_blocks(input: &str) -> Vec<MdBlock> {
    let normalized = normalize_markdown(input);
    let mut blocks = Vec::new();
    let lines: Vec<&str> = normalized.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        // Fenced code block
        if let Some(rest) = trimmed.strip_prefix("```") {
            let lang = rest.trim().to_string();
            let mut code_lines = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1; // closing fence
            }
            blocks.push(MdBlock::CodeBlock {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("~~~") {
            let lang = rest.trim().to_string();
            let mut code_lines = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("~~~") {
                code_lines.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                i += 1;
            }
            blocks.push(MdBlock::CodeBlock {
                lang,
                code: code_lines.join("\n"),
            });
            continue;
        }

        // GFM pipe table: header row followed by a delimiter row.
        if let Some((table, consumed)) = parse_table(&lines, i) {
            blocks.push(MdBlock::Table(table));
            i += consumed;
            continue;
        }

        // Horizontal rule
        if is_rule(trimmed) {
            blocks.push(MdBlock::Rule);
            i += 1;
            continue;
        }

        // Headings
        if let Some((level, text)) = parse_heading(trimmed) {
            blocks.push(MdBlock::Heading {
                level,
                text: text.to_string(),
            });
            i += 1;
            continue;
        }

        // Blockquote
        if let Some(rest) = trimmed.strip_prefix('>') {
            let mut q = vec![rest.trim_start()];
            i += 1;
            while i < lines.len() {
                if let Some(next_q) = lines[i].trim().strip_prefix('>') {
                    q.push(next_q.trim_start());
                    i += 1;
                } else {
                    break;
                }
            }
            blocks.push(MdBlock::Blockquote(q.join(" ")));
            continue;
        }

        // Bullet list item
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            blocks.push(MdBlock::BulletItem(rest.trim().to_string()));
            i += 1;
            continue;
        }

        // Ordered list item (e.g. "1. item")
        if let Some((num, rest)) = parse_ordered_item(trimmed) {
            blocks.push(MdBlock::OrderedItem {
                number: num.to_string(),
                text: rest.to_string(),
            });
            i += 1;
            continue;
        }

        // Paragraph (coalesce contiguous plain lines)
        let mut para = vec![trimmed];
        i += 1;
        while i < lines.len() {
            let t = lines[i].trim();
            if t.is_empty()
                || t.starts_with("```")
                || t.starts_with("~~~")
                || is_rule(t)
                || parse_heading(t).is_some()
                || t.starts_with('>')
                || t.starts_with("- ")
                || t.starts_with("* ")
                || t.starts_with("+ ")
                || parse_ordered_item(t).is_some()
                || parse_table(&lines, i).is_some()
            {
                break;
            }
            para.push(t);
            i += 1;
        }
        blocks.push(MdBlock::Paragraph(para.join(" ")));
    }

    blocks
}

fn is_rule(s: &str) -> bool {
    let chars: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
    chars.len() >= 3
        && (chars.iter().all(|&c| c == '-')
            || chars.iter().all(|&c| c == '*')
            || chars.iter().all(|&c| c == '_'))
}

fn parse_heading(s: &str) -> Option<(u8, &str)> {
    let hashes = s.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) {
        // '#' is ASCII, so 'hashes' is always a char boundary.
        let rest = s.get(hashes..)?;
        if rest.starts_with(' ') || rest.is_empty() {
            let text = rest.trim().trim_end_matches('#').trim_end();
            return Some((hashes as u8, text));
        }
    }
    None
}

fn parse_ordered_item(s: &str) -> Option<(&str, &str)> {
    let dot = s.find(". ")?;
    let num = s.get(..dot)?;
    if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
        Some((num, s.get(dot + 2..)?.trim()))
    } else {
        None
    }
}

/// Splits a table row on unescaped pipes outside inline code spans.
fn split_table_row(line: &str) -> Vec<String> {
    let s = line.trim();
    let chars: Vec<char> = s.chars().collect();
    let mut cells: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_code = false;
    let start = if chars.first() == Some(&'|') { 1 } else { 0 };
    let mut end = chars.len();
    if end > start && chars[end - 1] == '|' && !(end >= 2 && chars[end - 2] == '\\') {
        end -= 1;
    }
    let mut k = start;
    while k < end {
        let c = chars[k];
        if c == '\\' && k + 1 < end && chars[k + 1] == '|' {
            cur.push('|');
            k += 2;
            continue;
        }
        if c == '\u{60}' {
            in_code = !in_code;
            cur.push(c);
            k += 1;
            continue;
        }
        if c == '|' && !in_code {
            cells.push(cur.trim().to_string());
            cur.clear();
            k += 1;
            continue;
        }
        cur.push(c);
        k += 1;
    }
    cells.push(cur.trim().to_string());
    cells
}

fn parse_align_cell(cell: &str) -> Option<Align> {
    let c = cell.trim();
    let left = c.starts_with(':');
    let right = c.ends_with(':');
    let core = c.trim_start_matches(':').trim_end_matches(':');
    if core.is_empty() || !core.chars().all(|ch| ch == '-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => Align::Center,
        (false, true) => Align::Right,
        _ => Align::Left,
    })
}

fn is_table_delimiter(line: &str) -> Option<Vec<Align>> {
    let t = line.trim();
    if !t.contains('-') || !t.contains('|') {
        return None;
    }
    let cells = split_table_row(t);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::with_capacity(cells.len());
    for c in &cells {
        aligns.push(parse_align_cell(c)?);
    }
    Some(aligns)
}

fn looks_like_row(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && t.contains('|') && !t.starts_with("```")
}

/// Parses a GFM table starting at 'start'. Returns the table and lines consumed.
fn parse_table(lines: &[&str], start: usize) -> Option<(MdTable, usize)> {
    let header_line = lines.get(start)?.trim();
    if !header_line.contains('|') || header_line.starts_with("```") {
        return None;
    }
    let mut aligns = is_table_delimiter(lines.get(start + 1)?)?;
    if is_table_delimiter(header_line).is_some() {
        return None;
    }
    let mut header = split_table_row(header_line);
    let cols = header.len().max(aligns.len());
    header.resize(cols, String::new());
    aligns.resize(cols, Align::Left);

    let mut rows = Vec::new();
    let mut i = start + 2;
    while i < lines.len() && looks_like_row(lines[i]) {
        let mut row = split_table_row(lines[i]);
        row.resize(cols, String::new());
        row.truncate(cols);
        rows.push(row);
        i += 1;
    }
    Some((
        MdTable {
            header,
            aligns,
            rows,
        },
        i - start,
    ))
}


/// Returns the index just past? No: returns the byte index of the matching ']' for a '[' at 'open'.
fn find_close_bracket(input: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut idx = open;
    while idx < input.len() {
        let ch = input.get(idx..)?.chars().next()?;
        if ch == '\\' {
            idx += 1;
            if let Some(n) = input.get(idx..).and_then(|s| s.chars().next()) {
                idx += n.len_utf8();
            }
            continue;
        }
        if ch == '[' {
            depth += 1;
        } else if ch == ']' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(idx);
            }
        }
        idx += ch.len_utf8();
    }
    None
}

/// Parses a link destination starting at '(' (index 'open'). Returns (url, index after ')').
fn parse_destination(input: &str, open: usize) -> Option<(String, usize)> {
    let bytes = input.as_bytes();
    if bytes.get(open) != Some(&b'(') {
        return None;
    }
    let mut i = open + 1;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let url: String;
    if bytes.get(i) == Some(&b'<') {
        let rel = input.get(i + 1..)?.find('>')?;
        url = input.get(i + 1..i + 1 + rel)?.to_string();
        i = i + 1 + rel + 1;
    } else {
        let start = i;
        let mut depth = 0usize;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'\\' {
                i += 1;
                if let Some(n) = input.get(i..).and_then(|s| s.chars().next()) {
                    i += n.len_utf8();
                }
                continue;
            }
            if b.is_ascii_whitespace() {
                break;
            }
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            if b < 0x80 {
                i += 1;
            } else if let Some(n) = input.get(i..).and_then(|s| s.chars().next()) {
                i += n.len_utf8();
            } else {
                break;
            }
        }
        url = input.get(start..i)?.replace("\\)", ")").replace("\\(", "(");
    }
    // Optional title.
    while i < bytes.len() && bytes[i].is_ascii_whitespace() && bytes[i] != b'\n' {
        i += 1;
    }
    if let Some(&q) = bytes.get(i) {
        if q == b'"' || q == b'\'' {
            i += 1;
            while i < bytes.len() && bytes[i] != q {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                if let Some(n) = input.get(i..).and_then(|s| s.chars().next()) {
                    i += n.len_utf8();
                } else {
                    break;
                }
            }
            if bytes.get(i) == Some(&q) {
                i += 1;
            }
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
        }
    }
    if bytes.get(i) == Some(&b')') {
        Some((url.trim().to_string(), i + 1))
    } else {
        None
    }
}

/// Parses '![alt](url)' starting at 'start' (the '!'). Returns (alt, url, end).
fn parse_image_at(input: &str, start: usize) -> Option<(String, String, usize)> {
    let bytes = input.as_bytes();
    if bytes.get(start) != Some(&b'!') || bytes.get(start + 1) != Some(&b'[') {
        return None;
    }
    let close = find_close_bracket(input, start + 1)?;
    let alt = input.get(start + 2..close)?.to_string();
    let (url, end) = parse_destination(input, close + 1)?;
    Some((alt, url, end))
}

fn attr_value(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(rel) = lower.get(from..)?.find(name) {
        let at = from + rel;
        let lb = lower.as_bytes();
        let before_ok = at == 0
            || lb
                .get(at - 1)
                .map(|b| b.is_ascii_whitespace())
                .unwrap_or(false);
        let mut j = at + name.len();
        while j < lb.len() && lb[j].is_ascii_whitespace() {
            j += 1;
        }
        if before_ok && lb.get(j) == Some(&b'=') {
            j += 1;
            while j < lb.len() && lb[j].is_ascii_whitespace() {
                j += 1;
            }
            let rest = tag.get(j..)?;
            match rest.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let body = rest.get(q.len_utf8()..)?;
                    let end = body.find(q)?;
                    return Some(body[..end].to_string());
                }
                Some(_) => {
                    let end = rest
                        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                        .unwrap_or(rest.len());
                    return Some(rest[..end].to_string());
                }
                None => return None,
            }
        }
        from = at + name.len();
    }
    None
}

/// Parses a simple HTML '<img ...>' tag starting at 'start'. Returns (alt, src, end).
fn parse_html_img_at(input: &str, start: usize) -> Option<(String, String, usize)> {
    let rest = input.get(start..)?;
    if rest.len() < 4 || !rest.get(..4)?.eq_ignore_ascii_case("<img") {
        return None;
    }
    if let Some(b) = rest.as_bytes().get(4).copied() {
        if !(b.is_ascii_whitespace() || b == b'/' || b == b'>') {
            return None;
        }
    }
    let mut quote: Option<char> = None;
    let mut end_rel = None;
    for (off, ch) in rest.char_indices() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                } else if ch == '>' {
                    end_rel = Some(off);
                    break;
                }
            }
        }
    }
    let end_rel = end_rel?;
    let tag = rest.get(4..end_rel)?;
    let src = attr_value(tag, "src").unwrap_or_default();
    let alt = attr_value(tag, "alt").unwrap_or_default();
    Some((
        decode_entities(&alt),
        decode_entities(&src),
        start + end_rel + 1,
    ))
}

fn decode_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

struct TextAcc {
    text: String,
    spans: Vec<(Range<usize>, InlineKind)>,
}

impl TextAcc {
    fn push_styled(&mut self, content: &str, kind: InlineKind) {
        let start = self.text.len();
        self.text.push_str(content);
        let end = self.text.len();
        if start < end {
            self.spans.push((start..end, kind));
        }
    }
}

/// Appends text, turning inline code spans into code-styled runs.
fn append_plain_with_code(acc: &mut TextAcc, inner: &str) {
    let bytes = inner.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\x60' {
            if let Some(rel) = inner.get(i + 1..).and_then(|s| s.find('\x60')) {
                let body = inner.get(i + 1..i + 1 + rel).unwrap_or("");
                acc.push_styled(body, InlineKind::Code);
                i = i + 1 + rel + 1;
                continue;
            }
        }
        let Some(ch) = inner.get(i..).and_then(|s| s.chars().next()) else {
            break;
        };
        acc.text.push(ch);
        i += ch.len_utf8();
    }
}

/// Parses inline markdown into a sequence of text runs and images/badges.
pub fn parse_inline_pieces(input: &str) -> Vec<InlinePiece> {
    let normalized;
    let input: &str = if input.contains('\r') {
        normalized = input.replace('\r', "");
        &normalized
    } else {
        input
    };
    let mut pieces: Vec<InlinePiece> = Vec::new();
    let mut acc = TextAcc {
        text: String::with_capacity(input.len()),
        spans: Vec::new(),
    };
    let bytes = input.as_bytes();
    let mut i = 0usize;

    macro_rules! flush {
        () => {
            if !acc.text.is_empty() {
                pieces.push(InlinePiece::Text {
                    text: std::mem::take(&mut acc.text),
                    spans: std::mem::take(&mut acc.spans),
                });
            }
        };
    }

    while i < bytes.len() {
        // Inline code (one or more backticks).
        if bytes[i] == b'\x60' {
            let mut n = 0usize;
            while bytes.get(i + n) == Some(&b'\x60') {
                n += 1;
            }
            let fence: String = std::iter::repeat('\x60').take(n).collect();
            let body_start = i + n;
            if let Some(rel) = input.get(body_start..).and_then(|s| s.find(&fence)) {
                let body = input.get(body_start..body_start + rel).unwrap_or("");
                let after = body_start + rel + n;
                if bytes.get(after) != Some(&b'\x60') && !body.contains('\n') {
                    acc.push_styled(body, InlineKind::Code);
                    i = after;
                    continue;
                }
            }
        }

        // HTML <img>
        if bytes[i] == b'<' {
            if let Some((alt, url, end)) = parse_html_img_at(input, i) {
                flush!();
                pieces.push(InlinePiece::Image { alt, url });
                i = end;
                continue;
            }
        }

        // Linked badge: [![alt](img)](link)
        if bytes[i] == b'[' && bytes.get(i + 1) == Some(&b'!') && bytes.get(i + 2) == Some(&b'[') {
            if let Some((alt, url, img_end)) = parse_image_at(input, i + 1) {
                if bytes.get(img_end) == Some(&b']') {
                    let after = img_end + 1;
                    flush!();
                    if let Some((_, end)) = parse_destination(input, after) {
                        pieces.push(InlinePiece::Image { alt, url });
                        i = end;
                        continue;
                    }
                    // Reference-style badge [![alt](img)][ref]
                    if bytes.get(after) == Some(&b'[') {
                        if let Some(close) = input.get(after + 1..).and_then(|s| s.find(']')) {
                            pieces.push(InlinePiece::Image { alt, url });
                            i = after + 1 + close + 1;
                            continue;
                        }
                    }
                    pieces.push(InlinePiece::Image { alt, url });
                    i = after;
                    continue;
                }
            }
        }

        // Image
        if bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[') {
            if let Some((alt, url, end)) = parse_image_at(input, i) {
                flush!();
                pieces.push(InlinePiece::Image { alt, url });
                i = end;
                continue;
            }
        }

        // Bold: **...** or __...__
        let bold_delim = if input.get(i..).map(|s| s.starts_with("**")).unwrap_or(false) {
            Some("**")
        } else if input.get(i..).map(|s| s.starts_with("__")).unwrap_or(false)
            && (i == 0
                || !input[..i]
                    .chars()
                    .next_back()
                    .map(|c| c.is_alphanumeric())
                    .unwrap_or(false))
        {
            Some("__")
        } else {
            None
        };
        if let Some(d) = bold_delim {
            if let Some(end) = input.get(i + 2..).and_then(|s| s.find(d)) {
                if end > 0 {
                    let inner = input.get(i + 2..i + 2 + end).unwrap_or("");
                    let start_out = acc.text.len();
                    append_plain_with_code(&mut acc, inner);
                    let end_out = acc.text.len();
                    if start_out < end_out {
                        acc.spans.push((start_out..end_out, InlineKind::Bold));
                    }
                    i = i + 2 + end + 2;
                    continue;
                }
            }
        }

        // Link: [label](url)
        if bytes[i] == b'[' {
            if let Some(close) = find_close_bracket(input, i) {
                if let Some((_, end)) = parse_destination(input, close + 1) {
                    let label = input.get(i + 1..close).unwrap_or("");
                    let start_out = acc.text.len();
                    append_plain_with_code(&mut acc, label);
                    let end_out = acc.text.len();
                    if start_out < end_out {
                        acc.spans.push((start_out..end_out, InlineKind::Link));
                    }
                    i = end;
                    continue;
                }
            }
        }

        // Italic: *...*
        if bytes[i] == b'*' && bytes.get(i + 1) != Some(&b'*') {
            if let Some(end) = input.get(i + 1..).and_then(|s| s.find('*')) {
                let inner = input.get(i + 1..i + 1 + end).unwrap_or("");
                if end > 0 && !inner.starts_with(' ') && !inner.contains('\n') {
                    let start_out = acc.text.len();
                    append_plain_with_code(&mut acc, inner);
                    let end_out = acc.text.len();
                    if start_out < end_out {
                        acc.spans.push((start_out..end_out, InlineKind::Italic));
                    }
                    i = i + 1 + end + 1;
                    continue;
                }
            }
        }
        // Italic: _..._
        if bytes[i] == b'_'
            && bytes.get(i + 1) != Some(&b'_')
            && (i == 0
                || !input[..i]
                    .chars()
                    .next_back()
                    .map(|c| c.is_alphanumeric())
                    .unwrap_or(false))
        {
            if let Some(end) = input.get(i + 1..).and_then(|s| s.find('_')) {
                let inner = input.get(i + 1..i + 1 + end).unwrap_or("");
                let after_ok = input
                    .get(i + 1 + end + 1..)
                    .and_then(|s| s.chars().next())
                    .map(|c| !c.is_alphanumeric())
                    .unwrap_or(true);
                if end > 0 && !inner.starts_with(' ') && !inner.ends_with(' ') && after_ok {
                    acc.push_styled(inner, InlineKind::Italic);
                    i = i + 1 + end + 1;
                    continue;
                }
            }
        }

        // Escaped punctuation
        if bytes[i] == b'\\' {
            if let Some(n) = input.get(i + 1..).and_then(|s| s.chars().next()) {
                if n.is_ascii_punctuation() {
                    acc.text.push(n);
                    i += 1 + n.len_utf8();
                    continue;
                }
            }
        }

        let Some(ch) = input.get(i..).and_then(|s| s.chars().next()) else {
            break;
        };
        acc.text.push(ch);
        i += ch.len_utf8();
    }
    flush!();
    pieces
}

/// Parses inline markdown into plain display text plus styled byte ranges.
/// Images are represented by their alt text.
#[cfg(test)]
pub fn parse_inline_spans(input: &str) -> (String, Vec<(Range<usize>, InlineKind)>) {
    let mut plain = String::new();
    let mut spans = Vec::new();
    for piece in parse_inline_pieces(input) {
        match piece {
            InlinePiece::Text { text, spans: s } => {
                let base = plain.len();
                plain.push_str(&text);
                spans.extend(s.into_iter().map(|(r, k)| (r.start + base..r.end + base, k)));
            }
            InlinePiece::Image { alt, .. } => {
                if !alt.is_empty() {
                    let start = plain.len();
                    plain.push_str(&alt);
                    spans.push((start..plain.len(), InlineKind::Link));
                }
            }
        }
    }
    (plain, spans)
}


fn style_for(kind: InlineKind, t: Theme) -> HighlightStyle {
    match kind {
        InlineKind::Bold => HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        },
        InlineKind::Italic => HighlightStyle {
            font_style: Some(FontStyle::Italic),
            ..Default::default()
        },
        InlineKind::Code => HighlightStyle {
            color: Some(t.syn_string.into()),
            background_color: Some(t.surface_alt.into()),
            ..Default::default()
        },
        InlineKind::Link => HighlightStyle {
            color: Some(t.accent.into()),
            underline: Some(UnderlineStyle {
                color: Some(t.accent.into()),
                thickness: px(1.0),
                wavy: false,
            }),
            ..Default::default()
        },
    }
}

fn render_text_run(
    plain: &str,
    spans: Vec<(Range<usize>, InlineKind)>,
    t: Theme,
    bold: bool,
) -> AnyElement {
    let plain = plain.replace('\r', "");
    if spans.is_empty() && !bold {
        return SharedString::from(plain).into_any_element();
    }
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = spans
        .into_iter()
        .map(|(r, kind)| (r, style_for(kind, t)))
        .collect();
    if bold && !plain.is_empty() {
        highlights.insert(0, (0..plain.len(), style_for(InlineKind::Bold, t)));
    }
    // Sorted, non-overlapping, char-boundary-aligned ranges only (StyledText requirement).
    StyledText::new(SharedString::from(plain.clone()))
        .with_highlights(crate::syntax::flatten_highlights(&plain, highlights))
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Remote image cache
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum ImgState {
    Loading,
    Ready(PathBuf),
    Failed,
}

static IMAGE_CACHE: OnceLock<Mutex<HashMap<String, ImgState>>> = OnceLock::new();

fn image_cache() -> &'static Mutex<HashMap<String, ImgState>> {
    IMAGE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_get(url: &str) -> Option<ImgState> {
    let guard = image_cache().lock().unwrap_or_else(|e| e.into_inner());
    guard.get(url).cloned()
}

fn cache_set(url: String, state: ImgState) {
    let mut guard = image_cache().lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(url, state);
}

/// Resolves an image URL to a downloadable absolute http(s) URL.
pub fn normalize_image_url(url: &str) -> Option<String> {
    let u = url.trim().trim_matches(|c| c == '<' || c == '>');
    if u.chars().any(|c| c.is_control() || c == '"') {
        return None;
    }
    if let Some(rest) = u.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Some(u.to_string())
    } else {
        None
    }
}

fn cache_path_for(url: &str) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    let hash = h.finish();
    std::env::temp_dir()
        .join("roslynrust-img-cache")
        .join(format!("{hash:016x}.img"))
}

const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// Downloads 'url' to the cache using curl (curl.exe on Windows). Returns the local path on success.
fn download_image(url: &str) -> Option<PathBuf> {
    let path = cache_path_for(url);
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.is_file() && meta.len() > 0 && meta.len() <= MAX_IMAGE_BYTES {
            return Some(path);
        }
    }
    let dir = path.parent()?;
    std::fs::create_dir_all(dir).ok()?;
    let tmp = path.with_extension(format!("part{}", std::process::id()));
    let mut cmd = std::process::Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    cmd.args([
        "-sL",
        "--fail",
        "--max-time",
        "20",
        "--connect-timeout",
        "10",
        "--max-filesize",
        "8388608",
        "-A",
        "RoslynRust-IDE",
        "-o",
    ])
    .arg(&tmp)
    .arg(url)
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
    let size = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    if !ok || size == 0 || size > MAX_IMAGE_BYTES {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        // Another download may have finished first.
        let _ = std::fs::remove_file(&tmp);
        if !path.is_file() {
            return None;
        }
    }
    Some(path)
}

fn image_pill(label: &str, t: Theme, size: f32) -> AnyElement {
    let label = if label.trim().is_empty() {
        "image".to_string()
    } else {
        label.trim().to_string()
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .px(px(6.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .bg(t.surface_alt)
        .border_1()
        .border_color(t.border)
        .text_size(px((size - 2.0).max(9.5)))
        .text_color(t.text_muted)
        .child(label)
        .into_any_element()
}

fn render_image<V: 'static>(
    alt: &str,
    url: &str,
    t: Theme,
    size: f32,
    cx: &mut Context<V>,
) -> AnyElement {
    let Some(abs) = normalize_image_url(url) else {
        return image_pill(alt, t, size);
    };
    let state = match cache_get(&abs) {
        Some(s) => s,
        None => {
            cache_set(abs.clone(), ImgState::Loading);
            let dl_url = abs.clone();
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn({ let u = dl_url.clone(); async move { download_image(&u) } })
                    .await;
                let st = match result {
                    Some(p) => ImgState::Ready(p),
                    None => ImgState::Failed,
                };
                cache_set(dl_url.clone(), st);
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
            ImgState::Loading
        }
    };
    match state {
        ImgState::Ready(path) => {
            let alt_fallback = alt.to_string();
            let alt_loading = alt.to_string();
            img(path)
                .max_w_full()
                .max_h(px(260.0))
                .object_fit(ObjectFit::Contain)
                .with_fallback(move || image_pill(&alt_fallback, t, size))
                .with_loading(move || image_pill(&alt_loading, t, size))
                .into_any_element()
        }
        ImgState::Loading | ImgState::Failed => image_pill(alt, t, size),
    }
}

/// Adjusts span offsets after trimming whitespace from both ends of a text run.
fn spans_trim(
    text: &str,
    spans: Vec<(Range<usize>, InlineKind)>,
) -> Vec<(Range<usize>, InlineKind)> {
    let lead = text.len() - text.trim_start().len();
    let trimmed_len = text.trim().len();
    spans
        .into_iter()
        .filter_map(|(r, k)| {
            let a = r.start.saturating_sub(lead).min(trimmed_len);
            let b = r.end.saturating_sub(lead).min(trimmed_len);
            (a < b).then_some((a..b, k))
        })
        .collect()
}

/// Renders inline content. Text-only content becomes a single styled text element; content
/// containing images becomes a wrapping horizontal row of text runs and images.
fn render_inline<V: 'static>(
    text: &str,
    t: Theme,
    size: f32,
    bold: bool,
    align: Align,
    cx: &mut Context<V>,
) -> AnyElement {
    let pieces = parse_inline_pieces(text);
    let has_image = pieces
        .iter()
        .any(|p| matches!(p, InlinePiece::Image { .. }));
    if !has_image {
        let mut plain = String::new();
        let mut spans = Vec::new();
        for p in pieces {
            if let InlinePiece::Text { text, spans: s } = p {
                let base = plain.len();
                plain.push_str(&text);
                spans.extend(s.into_iter().map(|(r, k)| (r.start + base..r.end + base, k)));
            }
        }
        return render_text_run(&plain, spans, t, bold);
    }

    let mut row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(4.0))
        .w_full();
    row = match align {
        Align::Left => row.justify_start(),
        Align::Center => row.justify_center(),
        Align::Right => row.justify_end(),
    };
    for piece in pieces {
        match piece {
            InlinePiece::Text { text, spans } => {
                if text.trim().is_empty() {
                    continue;
                }
                let adjusted = spans_trim(&text, spans);
                row = row.child(render_text_run(text.trim(), adjusted, t, bold));
            }
            InlinePiece::Image { alt, url } => {
                row = row.child(render_image(&alt, &url, t, size, cx));
            }
        }
    }
    row.into_any_element()
}

fn render_table<V: 'static>(
    table: &MdTable,
    t: Theme,
    size: f32,
    index: usize,
    cx: &mut Context<V>,
) -> AnyElement {
    let cols = table.header.len().max(1);
    let cell_size = (size - 0.5).max(10.5);

    let make_cell = |content: &str, align: Align, bold: bool, cx: &mut Context<V>| -> AnyElement {
        let mut cell = div()
            .flex_shrink_0()
            .w(px(170.0))
            .flex_grow(1.0)
            .px(px(8.0))
            .py(px(4.0))
            .border_r_1()
            .border_color(t.border)
            .text_size(px(cell_size));
        cell = match align {
            Align::Left => cell.text_left(),
            Align::Center => cell.text_center(),
            Align::Right => cell.text_right(),
        };
        if bold {
            cell = cell.font_weight(FontWeight::BOLD);
        }
        cell.child(render_inline(content, t, cell_size, bold, align, cx))
            .into_any_element()
    };

    let mut grid = div()
        .flex()
        .flex_col()
        .w_full()
        .border_1()
        .border_color(t.border)
        .rounded(px(4.0))
        .overflow_hidden()
        .min_w(px(170.0 * cols as f32));

    let mut head = div()
        .flex()
        .flex_row()
        .bg(t.surface_alt)
        .border_b_1()
        .border_color(t.border);
    for (ci, h) in table.header.iter().enumerate() {
        let align = table.aligns.get(ci).copied().unwrap_or(Align::Left);
        head = head.child(make_cell(h, align, true, cx));
    }
    grid = grid.child(head);

    for (ri, row) in table.rows.iter().enumerate() {
        let mut r = div().flex().flex_row().bg(if ri % 2 == 1 {
            t.surface_alt
        } else {
            t.editor_bg
        });
        if ri + 1 < table.rows.len() {
            r = r.border_b_1().border_color(t.border);
        }
        for ci in 0..cols {
            let content = row.get(ci).map(|s| s.as_str()).unwrap_or("");
            let align = table.aligns.get(ci).copied().unwrap_or(Align::Left);
            r = r.child(make_cell(content, align, false, cx));
        }
        grid = grid.child(r);
    }

    // Unique key per rendered table so several tables keep independent offsets.
    let key = index;
    let handle = crate::scrollbar::table_scroll_handle(key);
    let thumb: gpui::Hsla = t.text.into();
    div()
        .relative()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id(("md-table", index))
                .w_full()
                .overflow_x_scroll()
                .track_scroll(&handle)
                .pb(px(crate::scrollbar::BAR_W))
                .child(grid),
        )
        .child(crate::scrollbar::hscrollbar(
            crate::scrollbar::ScrollTarget::MdTableH,
            key,
            &handle,
            thumb.opacity(0.38),
            thumb.opacity(0.12),
            cx,
            move |_, offset, cx| {
                let h = crate::scrollbar::table_scroll_handle(key);
                let y = h.offset().y;
                h.set_offset(gpui::point(px(-offset), y));
                cx.notify();
            },
        ))
        .into_any_element()
}

pub fn render_markdown<V: 'static>(
    markdown: &str,
    t: Theme,
    ui_font: &str,
    code_font: &str,
    base_size: f32,
    cx: &mut Context<V>,
) -> AnyElement {
    let blocks = parse_markdown_blocks(markdown);
    let mut container = div()
        .flex()
        .flex_col()
        .gap(px(7.0))
        .w_full()
        .font_family(SharedString::from(ui_font.to_string()))
        .text_size(px(base_size))
        .text_color(t.text);

    for (bi, block) in blocks.into_iter().enumerate() {
        match block {
            MdBlock::Heading { level, text } => {
                let sz = match level {
                    1 => base_size + 5.0,
                    2 => base_size + 3.0,
                    _ => base_size + 1.0,
                };
                let mut h = div()
                    .pt(px(if level == 1 { 4.0 } else { 2.0 }))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(sz))
                    .text_color(t.text)
                    .child(render_inline(&text, t, sz, true, Align::Left, cx));
                if level <= 2 {
                    h = h.pb(px(3.0)).border_b_1().border_color(t.border);
                }
                container = container.child(h);
            }
            MdBlock::Paragraph(text) => {
                container = container.child(div().w_full().child(render_inline(
                    &text,
                    t,
                    base_size,
                    false,
                    Align::Left,
                    cx,
                )));
            }
            MdBlock::CodeBlock { lang, code } => {
                let mut card = div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .rounded(px(4.0))
                    .bg(t.bg)
                    .border_1()
                    .border_color(t.border)
                    .px(px(10.0))
                    .py(px(7.0))
                    .font_family(SharedString::from(code_font.to_string()))
                    .text_size(px((base_size - 1.0).max(10.5)));
                if !lang.is_empty() {
                    card = card.child(
                        div()
                            .pb(px(3.0))
                            .text_size(px(10.0))
                            .text_color(t.text_muted)
                            .child(lang),
                    );
                }
                for line in code.lines() {
                    card = card.child(div().text_color(t.syn_type).child(
                        if line.trim().is_empty() {
                            " ".to_string()
                        } else {
                            line.to_string()
                        },
                    ));
                }
                container = container.child(card);
            }
            MdBlock::BulletItem(text) => {
                container = container.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .pl(px(8.0))
                        .child(div().text_color(t.accent).child("•"))
                        .child(div().flex_1().child(render_inline(
                            &text,
                            t,
                            base_size,
                            false,
                            Align::Left,
                            cx,
                        ))),
                );
            }
            MdBlock::OrderedItem { number, text } => {
                container = container.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .pl(px(8.0))
                        .child(
                            div()
                                .text_color(t.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{number}.")),
                        )
                        .child(div().flex_1().child(render_inline(
                            &text,
                            t,
                            base_size,
                            false,
                            Align::Left,
                            cx,
                        ))),
                );
            }
            MdBlock::Blockquote(text) => {
                container = container.child(
                    div()
                        .w_full()
                        .pl(px(10.0))
                        .py(px(4.0))
                        .bg(t.surface_alt)
                        .border_l_2()
                        .border_color(t.accent)
                        .text_color(t.text_muted)
                        .child(render_inline(&text, t, base_size, false, Align::Left, cx)),
                );
            }
            MdBlock::Rule => {
                container =
                    container.child(div().w_full().h(px(1.0)).my(px(2.0)).bg(t.border));
            }
            MdBlock::Table(table) => {
                container = container.child(render_table(&table, t, base_size, bi, cx));
            }
        }
    }

    container.into_any_element()
}


#[cfg(test)]
mod tests {
    use super::*;

    fn check_pieces(input: &str) {
        for piece in parse_inline_pieces(input) {
            if let InlinePiece::Text { text, spans } = piece {
                for (r, _) in &spans {
                    assert!(r.start <= r.end, "inverted span in {input:?}");
                    assert!(r.end <= text.len(), "span out of bounds in {input:?}");
                    assert!(text.is_char_boundary(r.start), "start not boundary in {input:?}");
                    assert!(text.is_char_boundary(r.end), "end not boundary in {input:?}");
                }
                let hs: Vec<(Range<usize>, u8)> =
                    spans.iter().map(|(r, _)| (r.clone(), 1u8)).collect();
                let flat = crate::syntax::flatten_highlights(&text, hs);
                for (r, _) in &flat {
                    assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
                }
                for w in flat.windows(2) {
                    assert!(w[0].0.end <= w[1].0.start, "overlap after flatten");
                }
                assert!(!text.contains('\r'), "CR survived in {input:?}");
            }
        }
        let (plain, spans) = parse_inline_spans(input);
        for (r, _) in &spans {
            assert!(r.end <= plain.len());
            assert!(plain.is_char_boundary(r.start) && plain.is_char_boundary(r.end));
        }
    }

    fn images(input: &str) -> Vec<(String, String)> {
        parse_inline_pieces(input)
            .into_iter()
            .filter_map(|p| match p {
                InlinePiece::Image { alt, url } => Some((alt, url)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn parses_headings_lists_code_quotes_and_rules() {
        let md = "# Title\n\nHello **world** with `code` and [docs](https://example.com).\n\n- First\n- Second\n1. Step one\n\n> A quote\n\n---\n\n```csharp\nvar x = 1;\n```";
        let blocks = parse_markdown_blocks(md);
        assert!(matches!(&blocks[0], MdBlock::Heading { level: 1, text } if text == "Title"));
        assert!(matches!(&blocks[1], MdBlock::Paragraph(_)));
        assert!(matches!(&blocks[2], MdBlock::BulletItem(s) if s == "First"));
        assert!(matches!(&blocks[3], MdBlock::BulletItem(s) if s == "Second"));
        assert!(matches!(&blocks[4], MdBlock::OrderedItem { number, text } if number == "1" && text == "Step one"));
        assert!(matches!(&blocks[5], MdBlock::Blockquote(s) if s == "A quote"));
        assert!(matches!(&blocks[6], MdBlock::Rule));
        assert!(matches!(&blocks[7], MdBlock::CodeBlock { lang, code } if lang == "csharp" && code == "var x = 1;"));
    }

    #[test]
    fn parses_inline_bold_italic_code_and_link() {
        let (plain, spans) =
            parse_inline_spans("Use **Json** or *xml* with `Dump()` via [NuGet](https://nuget.org)");
        assert_eq!(plain, "Use Json or xml with Dump() via NuGet");
        assert_eq!(spans.len(), 4);
        assert_eq!(spans[0].1, InlineKind::Bold);
        assert_eq!(&plain[spans[0].0.clone()], "Json");
        assert_eq!(spans[1].1, InlineKind::Italic);
        assert_eq!(&plain[spans[1].0.clone()], "xml");
        assert_eq!(spans[2].1, InlineKind::Code);
        assert_eq!(&plain[spans[2].0.clone()], "Dump()");
        assert_eq!(spans[3].1, InlineKind::Link);
        assert_eq!(&plain[spans[3].0.clone()], "NuGet");
    }

    #[test]
    fn parses_gfm_tables_with_alignment_and_optional_pipes() {
        let md = "| Left | Center | Right |\n| :--- | :----: | ----: |\n| a | **b** | `c` |\n| d | e |\n\nafter";
        let blocks = parse_markdown_blocks(md);
        let MdBlock::Table(t) = &blocks[0] else {
            panic!("expected table, got {:?}", blocks[0]);
        };
        assert_eq!(t.header, vec!["Left", "Center", "Right"]);
        assert_eq!(t.aligns, vec![Align::Left, Align::Center, Align::Right]);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0], vec!["a", "**b**", "`c`"]);
        assert_eq!(t.rows[1], vec!["d", "e", ""]);
        assert!(matches!(&blocks[1], MdBlock::Paragraph(p) if p == "after"));

        let md2 = "Branch | Status\n--- | ---\nx | y";
        let b2 = parse_markdown_blocks(md2);
        assert!(matches!(&b2[0], MdBlock::Table(t) if t.header == vec!["Branch", "Status"] && t.rows.len() == 1));
    }

    #[test]
    fn table_cells_keep_escaped_pipes_and_code_pipes() {
        let cells = split_table_row("| a \\| b | `x|y` | c |");
        assert_eq!(cells, vec!["a | b", "`x|y`", "c"]);
    }

    #[test]
    fn paragraph_before_table_is_split() {
        let md = "Intro line\n| A | B |\n|---|---|\n| 1 | 2 |";
        let blocks = parse_markdown_blocks(md);
        assert!(matches!(&blocks[0], MdBlock::Paragraph(p) if p == "Intro line"));
        assert!(matches!(&blocks[1], MdBlock::Table(_)));
    }

    #[test]
    fn parses_images_badges_and_html_img() {
        assert_eq!(
            images("![Logo](https://example.com/logo.png)"),
            vec![("Logo".into(), "https://example.com/logo.png".into())]
        );
        assert_eq!(
            images("[![Build](https://img.shields.io/b.svg)](https://ci.example.com)"),
            vec![("Build".into(), "https://img.shields.io/b.svg".into())]
        );
        assert_eq!(
            images("<img src=\"https://example.com/a.png\" alt=\"A &amp; B\" width=\"20\"> <IMG alt='Q' src='//cdn/x.svg'/>"),
            vec![
                ("A & B".into(), "https://example.com/a.png".into()),
                ("Q".into(), "//cdn/x.svg".into())
            ]
        );
        let row = "![a](https://x/a.png) [![b](https://x/b.svg \"t\")](https://l) <img src=https://x/c.png>";
        assert_eq!(images(row).len(), 3);
        // Leftover link syntax from the old badge handling must be gone.
        let pieces = parse_inline_pieces("[![NuGet](https://img.shields.io/n.svg)](https://nuget.org) text");
        assert!(matches!(&pieces[0], InlinePiece::Image { .. }));
        assert!(matches!(&pieces[1], InlinePiece::Text { text, .. } if text.trim() == "text"));
    }

    #[test]
    fn normalizes_crlf_and_lone_cr() {
        let md = "# T\r\n\r\npara\rline\r\n\r\n| A |\r\n|---|\r\n| 1 |\r\n";
        let blocks = parse_markdown_blocks(md);
        assert!(matches!(&blocks[0], MdBlock::Heading { text, .. } if text == "T"));
        assert!(matches!(&blocks[1], MdBlock::Paragraph(p) if !p.contains('\r')));
        assert!(matches!(&blocks[2], MdBlock::Table(t) if t.rows == vec![vec!["1".to_string()]]));
        let (plain, _) = parse_inline_spans("a\r\nb **✨**");
        assert!(!plain.contains('\r'));
    }

    #[test]
    fn image_url_normalization() {
        assert_eq!(normalize_image_url("//img.shields.io/x.svg").as_deref(), Some("https://img.shields.io/x.svg"));
        assert_eq!(normalize_image_url("HTTPS://a/b.png").as_deref(), Some("HTTPS://a/b.png"));
        assert_eq!(normalize_image_url("docs/logo.png"), None);
        assert_eq!(normalize_image_url("javascript:alert(1)"), None);
    }

    #[test]
    fn panic_safety_on_adversarial_utf8_markdown() {
        let samples = [
            "",
            "✨",
            "**✨",
            "*🚀",
            "`📦",
            "[✨](",
            "![🚀](",
            "[![✨](https://x/—)",
            "[![✨](https://x/a)](",
            "![]()",
            "[]()",
            "**",
            "***",
            "___",
            "\\",
            "\\✨",
            "<img",
            "<img src=\"✨",
            "<img src='🚀 alt=—>",
            "<img src= alt=>",
            "<img src=\"a>b\" alt=\"—\">",
            "# ✨ **🚀** [📦](https://x) — “quotes” • bullet",
            "— **em—dash** — *it* — `c—d`",
            "| ✨ | 🚀 |\n|---|---|\n| — | “q” |",
            "| |\n|-|\n",
            "|\n|---|\n|",
            "> “quote” ✨\n> 🚀",
            "1. ✨ item\n2) not ordered",
            "snake_case_name and _italic_ and __bold__",
            "[link with (parens) inside](https://x/(a)/b)",
            "![alt](https://x/a.png \"title\")",
            "\r\n\r✨\r\n",
        ];
        for s in samples {
            let blocks = parse_markdown_blocks(s);
            for b in &blocks {
                match b {
                    MdBlock::Heading { text, .. }
                    | MdBlock::Paragraph(text)
                    | MdBlock::BulletItem(text)
                    | MdBlock::Blockquote(text)
                    | MdBlock::OrderedItem { text, .. } => check_pieces(text),
                    MdBlock::Table(t) => {
                        for c in t.header.iter().chain(t.rows.iter().flatten()) {
                            check_pieces(c);
                        }
                    }
                    _ => {}
                }
            }
            check_pieces(s);
        }

        // Very long lines and many delimiters.
        let long = format!("{}✨{}", "**a—".repeat(2000), "🚀[".repeat(2000));
        check_pieces(&long);
        let _ = parse_markdown_blocks(&long);

        // Deterministic fuzz over a README-like alphabet.
        let alphabet: Vec<&str> = vec![
            "*", "_", "`", "[", "]", "(", ")", "!", "<", ">", "img", "src=", "\"", "'", "|",
            "-", "#", " ", "\n", "\r", "✨", "🚀", "—", "“", "”", "•", "a", "\\", "/", ":", "=",
        ];
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..3000 {
            let mut s = String::new();
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let len = (seed % 60) as usize;
            for _ in 0..len {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                s.push_str(alphabet[(seed % alphabet.len() as u64) as usize]);
            }
            check_pieces(&s);
            for b in parse_markdown_blocks(&s) {
                if let MdBlock::Table(t) = b {
                    for c in t.header.iter().chain(t.rows.iter().flatten()) {
                        check_pieces(c);
                    }
                }
            }
        }
    }

    #[test]
    fn real_nuget_readme_snippets() {
        let serilog = "# Serilog [![Build status](https://ci.appveyor.com/api/projects/status/x?svg=true)](https://ci.appveyor.com/project/serilog/serilog) [![NuGet Version](http://img.shields.io/nuget/v/Serilog.svg?style=flat)](https://www.nuget.org/packages/Serilog/)\r\n\r\nSerilog's support for _structured event data_ shines — really ✨.\r\n\r\n| Branch | AppVeyor |\r\n|--------|----------|\r\n| `dev` | [![Build status](https://ci.appveyor.com/s.svg)](https://ci.appveyor.com/p) |\r\n| `main` | [![Build status](https://ci.appveyor.com/m.svg)](https://ci.appveyor.com/m) |\r\n\r\n```csharp\r\nlog.Information(\"Hello, Serilog!\");\r\n```\r\n";
        let blocks = parse_markdown_blocks(serilog);
        assert!(matches!(&blocks[0], MdBlock::Heading { text, .. } if text.starts_with("Serilog")));
        if let MdBlock::Heading { text, .. } = &blocks[0] {
            assert_eq!(images(text).len(), 2);
        }
        let table = blocks.iter().find_map(|b| match b {
            MdBlock::Table(t) => Some(t),
            _ => None,
        });
        let table = table.expect("serilog table");
        assert_eq!(table.rows.len(), 2);
        assert_eq!(images(&table.rows[0][1]).len(), 1);
        assert!(blocks.iter().any(|b| matches!(b, MdBlock::CodeBlock { lang, code } if lang == "csharp" && !code.contains('\r'))));

        let newtonsoft = "# ![Logo](https://raw.githubusercontent.com/JamesNK/Newtonsoft.Json/master/Doc/icons/logo.jpg) Json.NET\n\n[![NuGet version (Newtonsoft.Json)](https://img.shields.io/nuget/v/Newtonsoft.Json.svg?style=flat-square)](https://www.nuget.org/packages/Newtonsoft.Json/)\n";
        let nb = parse_markdown_blocks(newtonsoft);
        let MdBlock::Heading { text, .. } = &nb[0] else { panic!() };
        assert_eq!(images(text), vec![("Logo".to_string(), "https://raw.githubusercontent.com/JamesNK/Newtonsoft.Json/master/Doc/icons/logo.jpg".to_string())]);
        check_pieces(text);
    }
}

