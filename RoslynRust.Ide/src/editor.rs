use crate::protocol::{HoverResult, WorkspaceCompletionItem, WorkspaceDiagnostic};
use std::collections::BTreeSet;

#[derive(Debug, Clone)]
struct UndoSnap {
    text: String,
    cursor: usize,
    anchor: usize,
}

#[derive(Debug, Clone)]
pub struct CompletionPopup {
    pub items: Vec<WorkspaceCompletionItem>,
    pub selected: usize,
    pub trigger_offset: usize,
    /// Item under the mouse pointer, if any (description panel prefers it over the selection).
    pub hovered_index: Option<usize>,
    /// Roslyn descriptions keyed by item label.
    pub descriptions: std::cell::RefCell<std::collections::HashMap<String, Option<String>>>,
    /// Labels whose description has been requested from the host.
    pub description_requests: std::cell::RefCell<std::collections::HashSet<String>>,
}

#[derive(Debug, Clone)]
pub struct HoverPopup {
    pub result: HoverResult,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub struct EditorState {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    pub diagnostics: Vec<WorkspaceDiagnostic>,
    pub breakpoints: BTreeSet<usize>,
    pub completion: Option<CompletionPopup>,
    pub hover: Option<HoverPopup>,
    pub scroll_line: usize,
    /// Lines fully visible in the editor viewport, recorded on each render.
    pub visible_lines: std::cell::Cell<usize>,
    pub tab_size: usize,
    undo_stack: Vec<UndoSnap>,
    redo_stack: Vec<UndoSnap>,
}

impl EditorState {
    pub fn new(initial: impl Into<String>) -> Self {
        let text = normalize_newlines(&initial.into());
        Self {
            text,
            tab_size: 4,
            cursor: 0,
            anchor: 0,
            diagnostics: Vec::new(),
            breakpoints: BTreeSet::new(),
            completion: None,
            hover: None,
            scroll_line: 0,
            visible_lines: std::cell::Cell::new(28),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn toggle_breakpoint(&mut self, line_1based: usize) {
        if !self.breakpoints.remove(&line_1based) {
            self.breakpoints.insert(line_1based);
        }
    }

    pub fn breakpoint_list(&self) -> Vec<usize> {
        self.breakpoints.iter().copied().collect()
    }

    pub fn set_text_preserve_cursor(&mut self, new_text: String) {
        self.push_undo();
        self.text = normalize_newlines(&new_text);
        self.cursor = self.clamp_char_boundary(self.cursor.min(self.text.len()));
        self.anchor = self.cursor;
    }

    pub fn select_range(&mut self, start: usize, end: usize) {
        self.anchor = self.clamp_char_boundary(start);
        self.cursor = self.clamp_char_boundary(end);
        self.ensure_cursor_visible(28);
    }

    pub fn selection_range(&self) -> Option<(usize, usize)> {
        if self.cursor == self.anchor {
            None
        } else {
            Some((self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection_range()?;
        Some(self.text[a..b].to_string())
    }

    pub fn line_col(&self) -> (usize, usize) {
        offset_to_line_col(&self.text, self.cursor)
    }

    pub fn line_count(&self) -> usize {
        self.text.split('\n').count().max(1)
    }

    pub fn set_cursor_line_col(&mut self, line_1based: usize, col_1based: usize, extend_sel: bool) {
        let offset = line_col_to_offset(&self.text, line_1based, col_1based);
        self.cursor = offset;
        if !extend_sel {
            self.anchor = offset;
        }
        self.hover = None;
        self.ensure_cursor_visible(28);
    }

    pub fn insert_str(&mut self, s: &str) {
        let clean = normalize_newlines(s);
        self.push_undo();
        if let Some((a, b)) = self.selection_range() {
            self.text.replace_range(a..b, &clean);
            self.cursor = a + clean.len();
        } else {
            self.text.insert_str(self.cursor, &clean);
            self.cursor += clean.len();
        }
        self.anchor = self.cursor;
        self.hover = None;
    }

    pub fn insert_newline_auto_indent(&mut self) {
        let (line_idx, _) = self.line_col();
        let cur_line = self
            .text
            .split('\n')
            .nth(line_idx.saturating_sub(1))
            .unwrap_or("");
        let indent: String = cur_line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let extra = if cur_line.trim_end().ends_with('{') {
            " ".repeat(self.tab_size.clamp(1, 8))
        } else {
            String::new()
        };
        let insert = format!("\n{indent}{extra}");
        self.insert_str(&insert);
        self.ensure_cursor_visible(28);
    }

    pub fn indent_or_tab(&mut self, unindent: bool) {
        if !unindent && self.selection_range().is_none() {
            let unit = " ".repeat(self.tab_size.clamp(1, 8));
            self.insert_str(&unit);
            return;
        }
        self.push_undo();
        let (sel_start, sel_end) = self
            .selection_range()
            .unwrap_or((self.cursor, self.cursor));
        let start_line = offset_to_line_col(&self.text, sel_start).0 - 1;
        let end_line = offset_to_line_col(&self.text, sel_end).0 - 1;

        let mut lines: Vec<String> = self.text.split('\n').map(|s| s.to_string()).collect();
        for idx in start_line..=end_line.min(lines.len().saturating_sub(1)) {
            if unindent {
                let unit_len = self.tab_size.clamp(1, 8);
                let lead = lines[idx].chars().take_while(|c| *c == ' ').count().min(unit_len);
                if lead > 0 {
                    lines[idx].drain(..lead);
                } else if lines[idx].starts_with('\t') {
                    lines[idx].drain(..1);
                } else {
                    let spaces = lines[idx].chars().take_while(|c| *c == ' ').count();
                    lines[idx].drain(..spaces);
                }
            } else {
                lines[idx].insert_str(0, &" ".repeat(self.tab_size.clamp(1, 8)));
            }
        }
        self.text = lines.join("\n");
        self.cursor = self.clamp_char_boundary(self.cursor.min(self.text.len()));
        self.anchor = self.cursor;
    }

    pub fn toggle_comment(&mut self) {
        self.push_undo();
        let (sel_start, sel_end) = self
            .selection_range()
            .unwrap_or((self.cursor, self.cursor));
        let start_line = offset_to_line_col(&self.text, sel_start).0 - 1;
        let end_line = offset_to_line_col(&self.text, sel_end).0 - 1;

        let mut lines: Vec<String> = self.text.split('\n').map(|s| s.to_string()).collect();
        let last = end_line.min(lines.len().saturating_sub(1));
        let all_commented = (start_line..=last)
            .filter(|&i| !lines[i].trim().is_empty())
            .all(|i| lines[i].trim_start().starts_with("//"));

        for idx in start_line..=last {
            if lines[idx].trim().is_empty() {
                continue;
            }
            let indent_len = lines[idx].len() - lines[idx].trim_start().len();
            if all_commented {
                if lines[idx][indent_len..].starts_with("// ") {
                    lines[idx].replace_range(indent_len..(indent_len + 3), "");
                } else if lines[idx][indent_len..].starts_with("//") {
                    lines[idx].replace_range(indent_len..(indent_len + 2), "");
                }
            } else {
                lines[idx].insert_str(indent_len, "// ");
            }
        }
        self.text = lines.join("\n");
        self.cursor = self.clamp_char_boundary(self.cursor.min(self.text.len()));
        self.anchor = self.cursor;
    }

    pub fn duplicate_line(&mut self) {
        self.push_undo();
        let (line_1based, col) = self.line_col();
        let idx = line_1based.saturating_sub(1);
        let mut lines: Vec<String> = self.text.split('\n').map(|s| s.to_string()).collect();
        if idx < lines.len() {
            let copy = lines[idx].clone();
            lines.insert(idx + 1, copy);
            self.text = lines.join("\n");
            self.set_cursor_line_col(line_1based + 1, col, false);
        }
    }

    pub fn backspace(&mut self) {
        if let Some((a, b)) = self.selection_range() {
            self.push_undo();
            self.text.replace_range(a..b, "");
            self.cursor = a;
            self.anchor = a;
            return;
        }
        if self.cursor == 0 {
            return;
        }
        self.push_undo();
        let prev = prev_char_boundary(&self.text, self.cursor);
        self.text.replace_range(prev..self.cursor, "");
        self.cursor = prev;
        self.anchor = prev;
    }

    pub fn delete_forward(&mut self) {
        if let Some((a, b)) = self.selection_range() {
            self.push_undo();
            self.text.replace_range(a..b, "");
            self.cursor = a;
            self.anchor = a;
            return;
        }
        if self.cursor >= self.text.len() {
            return;
        }
        self.push_undo();
        let next = next_char_boundary(&self.text, self.cursor);
        self.text.replace_range(self.cursor..next, "");
        self.anchor = self.cursor;
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    pub fn move_left(&mut self, extend: bool) {
        if !extend {
            if let Some((a, _)) = self.selection_range() {
                self.cursor = a;
                self.anchor = a;
                return;
            }
        }
        self.cursor = prev_char_boundary(&self.text, self.cursor);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend {
            if let Some((_, b)) = self.selection_range() {
                self.cursor = b;
                self.anchor = b;
                return;
            }
        }
        self.cursor = next_char_boundary(&self.text, self.cursor);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    pub fn move_vertical(&mut self, delta: isize, extend: bool) {
        let (line, col) = self.line_col();
        let target_line = (line as isize + delta).clamp(1, self.line_count() as isize) as usize;
        self.set_cursor_line_col(target_line, col, extend);
    }

    pub fn move_home(&mut self, extend: bool) {
        let (line, _) = self.line_col();
        self.set_cursor_line_col(line, 1, extend);
    }

    /// Smart Home: first non-whitespace column, or column 0 if already there.
    pub fn smart_home(&mut self) {
        let (line, col) = self.line_col();
        let text_line = self.text.split('\n').nth(line - 1).unwrap_or("");
        let first = text_line
            .chars()
            .take_while(|c| c.is_whitespace())
            .count()
            + 1;
        let target = if col == first { 1 } else { first };
        self.set_cursor_line_col(line, target, false);
    }

    /// Selects the word (or whitespace / symbol run) around a byte offset.
    pub fn select_word_at(&mut self, offset: usize) {
        let mut o = offset.min(self.text.len());
        while o > 0 && !self.text.is_char_boundary(o) {
            o -= 1;
        }
        let chars: Vec<(usize, char)> = self.text.char_indices().collect();
        if chars.is_empty() {
            return;
        }
        let class = |c: char| -> u8 {
            if c == '\n' {
                0
            } else if c.is_alphanumeric() || c == '_' {
                1
            } else if c.is_whitespace() {
                2
            } else {
                3
            }
        };
        let mut idx = chars.iter().position(|(i, _)| *i >= o).unwrap_or(chars.len());
        if idx == chars.len() || (idx > 0 && class(chars[idx].1) == 0) {
            idx -= 1;
        }
        if idx > 0 && class(chars[idx].1) != class(chars[idx - 1].1) && class(chars[idx].1) != 1 {
            idx -= 1;
        }
        let k = class(chars[idx].1);
        if k == 0 {
            self.cursor = chars[idx].0;
            self.anchor = chars[idx].0;
            return;
        }
        let mut a = idx;
        while a > 0 && class(chars[a - 1].1) == k {
            a -= 1;
        }
        let mut b = idx + 1;
        while b < chars.len() && class(chars[b].1) == k {
            b += 1;
        }
        self.anchor = chars[a].0;
        self.cursor = if b < chars.len() { chars[b].0 } else { self.text.len() };
    }

    /// Selects the whole line containing a byte offset (including its newline).
    pub fn select_line_at(&mut self, offset: usize) {
        let o = offset.min(self.text.len());
        let start = self.text[..o].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let end = self.text[o..]
            .find('\n')
            .map(|i| o + i + 1)
            .unwrap_or(self.text.len());
        self.anchor = start;
        self.cursor = end;
    }

    pub fn move_end(&mut self, extend: bool) {
        let (line, _) = self.line_col();
        let line_len = self
            .text
            .split('\n')
            .nth(line - 1)
            .map(|l| l.chars().count())
            .unwrap_or(0);
        self.set_cursor_line_col(line, line_len + 1, extend);
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(UndoSnap {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        self.text = snap.text;
        self.cursor = snap.cursor.min(self.text.len());
        self.anchor = snap.anchor.min(self.text.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(UndoSnap {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        self.text = snap.text;
        self.cursor = snap.cursor.min(self.text.len());
        self.anchor = snap.anchor.min(self.text.len());
        true
    }

    pub fn accept_completion(&mut self) -> bool {
        let Some(popup) = self.completion.take() else {
            return false;
        };
        let Some(item) = popup.items.get(popup.selected) else {
            return false;
        };
        self.push_undo();
        let start = self.word_start_before(self.cursor).min(popup.trigger_offset);
        let start = self.clamp_char_boundary(start);
        let end = self.clamp_char_boundary(self.cursor);
        self.text.replace_range(start..end, &item.insert_text);
        self.cursor = start + item.insert_text.len();
        self.anchor = self.cursor;
        true
    }

    /// Largest valid first-visible line: the last line may reach the bottom of the
    /// viewport but never scrolls above it. Documents that fit in the viewport
    /// cannot scroll at all.
    pub fn max_scroll_line(total_lines: usize, visible_lines: usize) -> usize {
        total_lines.saturating_sub(visible_lines.max(1))
    }

    /// Re-clamps the scroll position, e.g. after the viewport grows or lines are deleted.
    pub fn clamp_scroll(&mut self, visible_lines: usize) {
        self.scroll_line = self
            .scroll_line
            .min(Self::max_scroll_line(self.line_count(), visible_lines));
    }

    pub fn scroll_by(&mut self, delta_lines: isize, visible_lines: usize) {
        self.clamp_scroll(visible_lines);
        let max_scroll = Self::max_scroll_line(self.line_count(), visible_lines);
        self.scroll_line =
            (self.scroll_line as isize + delta_lines).clamp(0, max_scroll as isize) as usize;
    }

    pub fn ensure_cursor_visible(&mut self, visible_lines: usize) {
        let cur_line = self.line_col().0.saturating_sub(1);
        if cur_line < self.scroll_line {
            self.scroll_line = cur_line;
        } else if cur_line >= self.scroll_line + visible_lines {
            self.scroll_line = cur_line.saturating_sub(visible_lines.saturating_sub(1));
        }
        // Never leave the viewport scrolled past the last line.
        self.clamp_scroll(self.visible_lines.get());
    }

    fn word_start_before(&self, pos: usize) -> usize {
        let mut p = self.clamp_char_boundary(pos);
        while p > 0 {
            let prev = prev_char_boundary(&self.text, p);
            let ch = self.text[prev..p].chars().next().unwrap_or(' ');
            if ch.is_alphanumeric() || ch == '_' {
                p = prev;
            } else {
                break;
            }
        }
        p
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(UndoSnap {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        });
        if self.undo_stack.len() > 200 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn clamp_char_boundary(&self, mut pos: usize) -> usize {
        pos = pos.min(self.text.len());
        while pos > 0 && !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
        pos
    }
}

pub fn normalize_newlines(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn offset_to_line_col(text: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = byte_offset.min(text.len());
    let mut line = 1usize;
    let mut col = 1usize;
    for (idx, ch) in text.char_indices() {
        if idx >= clamped {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

pub fn line_col_to_offset(text: &str, target_line: usize, target_col: usize) -> usize {
    let mut cur_line = 1usize;
    let mut cur_col = 1usize;
    for (idx, ch) in text.char_indices() {
        if cur_line == target_line && cur_col == target_col {
            return idx;
        }
        if ch == '\n' {
            if cur_line == target_line {
                return idx;
            }
            cur_line += 1;
            cur_col = 1;
        } else {
            cur_col += 1;
        }
    }
    text.len()
}

fn prev_char_boundary(text: &str, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let mut p = pos.min(text.len()) - 1;
    while p > 0 && !text.is_char_boundary(p) {
        p -= 1;
    }
    p
}

fn next_char_boundary(text: &str, pos: usize) -> usize {
    if pos >= text.len() {
        return text.len();
    }
    let mut p = pos + 1;
    while p < text.len() && !text.is_char_boundary(p) {
        p += 1;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_comment_and_duplicate_line() {
        let mut ed = EditorState::new("    var a = 1;\n    var b = 2;");
        ed.set_cursor_line_col(1, 5, false);
        ed.toggle_comment();
        assert_eq!(ed.text, "    // var a = 1;\n    var b = 2;");
        ed.toggle_comment();
        assert_eq!(ed.text, "    var a = 1;\n    var b = 2;");

        ed.duplicate_line();
        assert_eq!(ed.text, "    var a = 1;\n    var a = 1;\n    var b = 2;");
        assert_eq!(ed.line_col().0, 2);
    }
}

#[cfg(test)]
mod typing_tests {
    use super::*;

    fn assert_cursor_ok(ed: &EditorState) {
        assert!(ed.cursor <= ed.text.len());
        assert!(
            ed.text.is_char_boundary(ed.cursor),
            "cursor {} not on boundary in {:?}",
            ed.cursor,
            ed.text
        );
        assert!(ed.text.is_char_boundary(ed.anchor));
    }

    #[test]
    fn typing_ascii_and_multibyte_keeps_cursor_on_char_boundary() {
        let mut ed = EditorState::new("using System;");
        for ch in ["a", "b", "c", "س", "ل", "│", "😀", "x"] {
            ed.insert_str(ch);
            assert_cursor_ok(&ed);
        }
        assert!(ed.text.starts_with("abcسل│😀x"));
        ed.insert_newline_auto_indent();
        assert_cursor_ok(&ed);
        for _ in 0..12 {
            ed.backspace();
            assert_cursor_ok(&ed);
        }
        ed.move_right(false);
        ed.delete_forward();
        assert_cursor_ok(&ed);
    }

    #[test]
    fn typed_lines_tokenize_on_char_boundaries() {
        let mut ed = EditorState::new("");
        for ch in ["v", "a", "r", " ", "\"", "س", "\"", " ", "=", " ", "1", ";"] {
            ed.insert_str(ch);
            for line in ed.text.split('\n') {
                for (r, _) in crate::syntax::tokenize_csharp_line(line) {
                    assert!(line.is_char_boundary(r.start) && line.is_char_boundary(r.end));
                }
            }
        }
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn double_click_selects_word_and_triple_selects_line() {
        let mut ed = EditorState::new("let alpha_1 = 42;\nnext\n");
        ed.select_word_at(6);
        assert_eq!(ed.selected_text().as_deref(), Some("alpha_1"));
        ed.select_word_at(15);
        assert_eq!(ed.selected_text().as_deref(), Some("42"));
        ed.select_line_at(5);
        assert_eq!(ed.selected_text().as_deref(), Some("let alpha_1 = 42;\n"));
    }

    #[test]
    fn smart_home_toggles_between_indent_and_column_zero() {
        let mut ed = EditorState::new("    abc");
        ed.set_cursor_line_col(1, 6, false);
        ed.smart_home();
        assert_eq!(ed.line_col(), (1, 5));
        ed.smart_home();
        assert_eq!(ed.line_col(), (1, 1));
        ed.smart_home();
        assert_eq!(ed.line_col(), (1, 5));
    }
}

#[cfg(test)]
mod breakpoint_tests {
    use super::*;

    #[test]
    fn breakpoints_toggle_and_list_are_one_based_and_sorted() {
        let mut ed = EditorState::new("a\nb\nc\nd");
        ed.toggle_breakpoint(3);
        ed.toggle_breakpoint(1);
        assert_eq!(ed.breakpoint_list(), vec![1, 3]);
        ed.toggle_breakpoint(3);
        assert_eq!(ed.breakpoint_list(), vec![1]);
        // Caret line used by F9 is 1-based.
        ed.set_cursor_line_col(4, 1, false);
        assert_eq!(ed.line_col().0, 4);
        ed.toggle_breakpoint(ed.line_col().0);
        assert_eq!(ed.breakpoint_list(), vec![1, 4]);
    }
}

#[cfg(test)]
mod scroll_clamp_tests {
    use super::*;

    fn editor_with_lines(n: usize) -> EditorState {
        let mut ed = EditorState::new(String::new());
        ed.text = (1..=n).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        ed
    }

    #[test]
    fn short_document_within_viewport_cannot_scroll() {
        assert_eq!(EditorState::max_scroll_line(10, 30), 0);
        assert_eq!(EditorState::max_scroll_line(30, 30), 0);
        let mut ed = editor_with_lines(10);
        for _ in 0..20 {
            ed.scroll_by(3, 30);
        }
        assert_eq!(ed.scroll_line, 0);
    }

    #[test]
    fn long_document_stops_when_last_line_reaches_bottom() {
        assert_eq!(EditorState::max_scroll_line(144, 40), 104);
        let mut ed = editor_with_lines(144);
        for _ in 0..200 {
            ed.scroll_by(3, 40);
        }
        assert_eq!(ed.scroll_line, 104);
        // The last line (index 143) is the last row of the viewport.
        assert_eq!(ed.scroll_line + 40, 144);
        ed.scroll_by(-3, 40);
        assert_eq!(ed.scroll_line, 101);
        for _ in 0..200 {
            ed.scroll_by(-3, 40);
        }
        assert_eq!(ed.scroll_line, 0);
    }

    #[test]
    fn shrinking_document_or_growing_viewport_reclamps_scroll() {
        let mut ed = editor_with_lines(144);
        ed.scroll_line = 104;
        ed.text = (1..=120).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        ed.clamp_scroll(40);
        assert_eq!(ed.scroll_line, 80);
        ed.clamp_scroll(100);
        assert_eq!(ed.scroll_line, 20);
        ed.clamp_scroll(500);
        assert_eq!(ed.scroll_line, 0);
    }
}
