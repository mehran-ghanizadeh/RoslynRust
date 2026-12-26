use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    Type,
    String,
    Comment,
    Number,
    Directive,
    Operator,
}

const KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "base", "bool", "break", "byte", "case", "catch", "char",
    "checked", "class", "const", "continue", "decimal", "default", "delegate", "do", "double",
    "else", "enum", "event", "explicit", "extern", "false", "finally", "fixed", "float", "for",
    "foreach", "from", "get", "global", "goto", "group", "if", "implicit", "in", "init", "int",
    "interface", "internal", "into", "is", "join", "let", "lock", "long", "namespace", "new",
    "null", "object", "operator", "orderby", "out", "override", "params", "partial", "private",
    "protected", "public", "readonly", "record", "ref", "required", "return", "sbyte", "sealed",
    "select", "set", "short", "sizeof", "stackalloc", "static", "string", "struct", "switch",
    "this", "throw", "true", "try", "typeof", "uint", "ulong", "unchecked", "unsafe", "ushort",
    "using", "var", "virtual", "void", "volatile", "when", "where", "while", "with", "yield",
];

/// Tokenizes a single line of C# source into byte-range highlights (UTF-8 safe).
pub fn tokenize_csharp_line(line: &str) -> Vec<(Range<usize>, TokenKind)> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    // Leading preprocessor / script directives (#r, #load, #region, #if, ...)
    let trimmed_start = line.len() - line.trim_start().len();
    if trimmed_start < len && bytes[trimmed_start] == b'#' {
        out.push((trimmed_start..len, TokenKind::Directive));
        return out;
    }

    while i < len {
        let b = bytes[i];

        // Single-line comment
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            out.push((i..len, TokenKind::Comment));
            break;
        }

        // Inline block comment
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            out.push((start..i, TokenKind::Comment));
            continue;
        }

        // Strings: "...", @"...", $"...", $@"..."
        if b == b'"'
            || ((b == b'$' || b == b'@') && i + 1 < len && bytes[i + 1] == b'"')
            || ((b == b'$' || b == b'@')
                && i + 2 < len
                && (bytes[i + 1] == b'$' || bytes[i + 1] == b'@')
                && bytes[i + 2] == b'"')
        {
            let start = i;
            let is_verbatim = bytes[i] == b'@' || (i + 1 < len && bytes[i + 1] == b'@');
            while i < len && bytes[i] != b'"' {
                i += 1;
            }
            if i < len {
                i += 1; // opening quote
            }
            while i < len {
                if bytes[i] == b'"' {
                    if is_verbatim && i + 1 < len && bytes[i + 1] == b'"' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                if !is_verbatim && bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            out.push((start..i, TokenKind::String));
            continue;
        }

        // Char literal
        if b == b'\'' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'\'' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push((start..i, TokenKind::String));
            continue;
        }

        // Number literal
        if b.is_ascii_digit() {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            out.push((start..i, TokenKind::Number));
            continue;
        }

        // Identifier / keyword / PascalCase type
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            if KEYWORDS.binary_search(&word).is_ok() {
                out.push((start..i, TokenKind::Keyword));
            } else if word.as_bytes()[0].is_ascii_uppercase() {
                out.push((start..i, TokenKind::Type));
            }
            continue;
        }

        // Operators
        if matches!(
            b,
            b'=' | b'+' | b'-' | b'*' | b'/' | b'%' | b'!' | b'<' | b'>' | b'&' | b'|' | b'^' | b'?'
        ) {
            out.push((i..i + 1, TokenKind::Operator));
            i += 1;
            continue;
        }

        // Advance safely by UTF-8 char length
        let ch = line[i..].chars().next().unwrap();
        i += ch.len_utf8();
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_keywords_types_strings_and_comments() {
        let line = r#"var users = new List<User> { "Alice" }; // hi"#;
        let toks = tokenize_csharp_line(line);
        assert!(toks.iter().any(|(r, k)| &line[r.clone()] == "var" && *k == TokenKind::Keyword));
        assert!(toks.iter().any(|(r, k)| &line[r.clone()] == "List" && *k == TokenKind::Type));
        assert!(toks.iter().any(|(r, k)| &line[r.clone()] == r#""Alice""# && *k == TokenKind::String));
        assert!(toks.iter().any(|(r, k)| &line[r.clone()] == "// hi" && *k == TokenKind::Comment));
    }

    #[test]
    fn tokenizes_directives_and_numbers() {
        let dir = r#"#r "nuget: Newtonsoft.Json, 13.0.3""#;
        let toks = tokenize_csharp_line(dir);
        assert_eq!(toks.len(), 1);
        assert_eq!(toks[0].1, TokenKind::Directive);

        let num = "int x = 42;";
        let ntoks = tokenize_csharp_line(num);
        assert!(ntoks.iter().any(|(r, k)| &num[r.clone()] == "42" && *k == TokenKind::Number));
    }
}

/// Produces highlight ranges that GPUI's `StyledText::with_highlights` can consume safely:
/// sorted by start, non-overlapping, within bounds, and aligned to UTF-8 char boundaries.
/// When ranges overlap, the later range in `highlights` wins for the overlapped segment
/// (diagnostics / selection painted over syntax colors). Adjacent segments with identical
/// styles are merged.
pub fn flatten_highlights<S: Clone + PartialEq>(
    text: &str,
    highlights: Vec<(Range<usize>, S)>,
) -> Vec<(Range<usize>, S)> {
    let len = text.len();
    let snap_down = |mut p: usize| {
        p = p.min(len);
        while p > 0 && !text.is_char_boundary(p) {
            p -= 1;
        }
        p
    };
    let snap_up = |mut p: usize| {
        p = p.min(len);
        while p < len && !text.is_char_boundary(p) {
            p += 1;
        }
        p
    };

    let norm: Vec<(Range<usize>, S)> = highlights
        .into_iter()
        .map(|(r, s)| {
            let a = snap_down(r.start.min(r.end));
            let b = snap_up(r.start.max(r.end));
            (a..b, s)
        })
        .filter(|(r, _)| r.start < r.end)
        .collect();

    if norm.len() <= 1 {
        return norm;
    }

    let mut points: Vec<usize> = Vec::with_capacity(norm.len() * 2);
    for (r, _) in &norm {
        points.push(r.start);
        points.push(r.end);
    }
    points.sort_unstable();
    points.dedup();

    let mut out: Vec<(Range<usize>, S)> = Vec::new();
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b {
            continue;
        }
        // Later entries win.
        let winner = norm.iter().rev().find(|(r, _)| r.start <= a && r.end >= b);
        if let Some((_, style)) = winner {
            if let Some(last) = out.last_mut() {
                if last.0.end == a && last.1 == *style {
                    last.0.end = b;
                    continue;
                }
            }
            out.push((a..b, style.clone()));
        }
    }
    out
}

#[cfg(test)]
mod highlight_tests {
    use super::*;

    fn assert_safe<S>(text: &str, hs: &[(Range<usize>, S)]) {
        let mut prev_end = 0;
        for (r, _) in hs {
            assert!(r.start >= prev_end, "overlapping or unsorted");
            assert!(r.end <= text.len());
            assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
            prev_end = r.end;
        }
    }

    #[test]
    fn flatten_resolves_overlaps_and_later_wins() {
        let text = "var x = 1;";
        let hs = vec![(0..3, "kw"), (2..6, "diag"), (4..9, "sel")];
        let out = flatten_highlights(text, hs);
        assert_safe(text, &out);
        assert_eq!(out, vec![(0..2, "kw"), (2..4, "diag"), (4..9, "sel")]);
    }

    #[test]
    fn flatten_snaps_multibyte_boundaries_and_clamps() {
        let text = "a│ب";
        let hs = vec![(0..2, 1u8), (3..4, 2u8), (5..99, 3u8), (7..7, 4u8)];
        let out = flatten_highlights(text, hs);
        assert_safe(text, &out);
        assert_eq!(out.first().unwrap().0.start, 0);
        assert_eq!(out.last().unwrap().0.end, text.len());
    }

    #[test]
    fn flatten_handles_caret_like_overlaps_with_utf8() {
        let text = "سلام│ دنیا";
        let caret = text.find('│').unwrap();
        let hs = vec![
            (0..text.len(), "all"),
            (caret..caret + '│'.len_utf8(), "caret"),
            (2..5, "bad-mid"),
        ];
        let out = flatten_highlights(text, hs);
        assert_safe(text, &out);
    }
}
