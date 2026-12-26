using Android.Graphics;
using Android.Text;
using Android.Text.Style;
using RoslynRust.Android.Models;
using RoslynRust.Core;

namespace RoslynRust.Android.Services;

/// <summary>
/// Fast, IME-safe C# syntax highlighter. Uses private tagged span subclasses so removing/reapplying
/// syntax &amp; diagnostic spans NEVER strips Android IME composing underlines or selection spans.
/// </summary>
public static class SyntaxHighlighter
{
    private sealed class SyntaxColorSpan : ForegroundColorSpan
    {
        public SyntaxColorSpan(Color color) : base(color) { }
    }

    private sealed class DiagBgSpan : BackgroundColorSpan
    {
        public DiagBgSpan(Color color) : base(color) { }
    }

    private sealed class DiagUnderlineSpan : UnderlineSpan { }

    private static readonly HashSet<string> Keywords = new(StringComparer.Ordinal)
    {
        "abstract", "as", "base", "bool", "byte", "char", "checked", "class", "const", "decimal",
        "default", "delegate", "double", "enum", "event", "explicit", "extern", "false", "fixed",
        "float", "implicit", "in", "int", "interface", "internal", "is", "lock", "long", "namespace",
        "new", "null", "object", "operator", "out", "override", "params", "private", "protected",
        "public", "readonly", "record", "ref", "sbyte", "sealed", "short", "sizeof", "stackalloc",
        "static", "string", "struct", "this", "true", "typeof", "uint", "ulong", "unchecked",
        "unsafe", "ushort", "using", "var", "virtual", "void", "volatile", "async", "await",
        "dynamic", "get", "set", "init", "value", "partial", "where", "select", "from", "orderby",
        "ascending", "descending", "group", "by", "into", "join", "on", "equals", "let", "nameof",
        "not", "and", "or", "with", "required", "file", "scoped", "global"
    };

    private static readonly HashSet<string> ControlKeywords = new(StringComparer.Ordinal)
    {
        "if", "else", "switch", "case", "for", "foreach", "while", "do", "break", "continue",
        "goto", "return", "throw", "try", "catch", "finally", "yield", "when"
    };

    private static readonly HashSet<string> BuiltinTypes = new(StringComparer.Ordinal)
    {
        "Console", "String", "Int32", "Int64", "Double", "Decimal", "Boolean", "DateTime", "TimeSpan",
        "Guid", "Math", "Task", "List", "Dictionary", "HashSet", "IEnumerable", "IList", "Action",
        "Func", "Exception", "Util", "MessageBox", "Enumerable", "StringBuilder", "Regex", "File",
        "Path", "Directory", "JsonSerializer", "HttpClient", "NorthwindContext", "SqliteConnection"
    };

    public static void Apply(
        ISpannable spannable,
        AppTheme theme,
        IReadOnlyList<WorkspaceDiagnostic>? diagnostics = null)
    {
        var text = spannable.ToString() ?? string.Empty;
        int len = text.Length;

        RemoveSpansOfType(spannable, len, typeof(SyntaxColorSpan));
        RemoveSpansOfType(spannable, len, typeof(DiagBgSpan));
        RemoveSpansOfType(spannable, len, typeof(DiagUnderlineSpan));

        int i = 0;
        while (i < len)
        {
            char c = text[i];

            // Line comment //
            if (c == '/' && i + 1 < len && text[i + 1] == '/')
            {
                int start = i;
                while (i < len && text[i] != '\n') i++;
                SetColor(spannable, theme.SynComment, start, i);
                continue;
            }

            // Block comment /* ... */
            if (c == '/' && i + 1 < len && text[i + 1] == '*')
            {
                int start = i;
                i += 2;
                while (i + 1 < len && !(text[i] == '*' && text[i + 1] == '/')) i++;
                i = Math.Min(len, i + 2);
                SetColor(spannable, theme.SynComment, start, i);
                continue;
            }

            // Preprocessor / script directive (#r, #load, #region, etc.)
            if (c == '#' && (i == 0 || text[i - 1] == '\n' || IsLineStartWhitespace(text, i)))
            {
                int start = i;
                while (i < len && text[i] != '\n') i++;
                SetColor(spannable, theme.SynDirective, start, i);
                continue;
            }

            // Verbatim or interpolated string @"..." / $"..." / "..."
            if (c == '"' || ((c == '@' || c == '$') && i + 1 < len && text[i + 1] == '"')
                || ((c == '$' || c == '@') && i + 2 < len && (text[i + 1] == '@' || text[i + 1] == '$') && text[i + 2] == '"'))
            {
                int start = i;
                bool verbatim = false;
                while (i < len && (text[i] == '@' || text[i] == '$'))
                {
                    if (text[i] == '@') verbatim = true;
                    i++;
                }
                i++;
                while (i < len)
                {
                    if (text[i] == '"')
                    {
                        if (verbatim && i + 1 < len && text[i + 1] == '"') { i += 2; continue; }
                        i++;
                        break;
                    }
                    if (!verbatim && text[i] == '\\' && i + 1 < len) { i += 2; continue; }
                    if (!verbatim && text[i] == '\n') break;
                    i++;
                }
                SetColor(spannable, theme.SynString, start, i);
                continue;
            }

            // Char literal
            if (c == '\'')
            {
                int start = i++;
                while (i < len)
                {
                    if (text[i] == '\\' && i + 1 < len) { i += 2; continue; }
                    if (text[i] == '\'') { i++; break; }
                    if (text[i] == '\n') break;
                    i++;
                }
                SetColor(spannable, theme.SynString, start, i);
                continue;
            }

            // Numbers
            if (char.IsDigit(c))
            {
                int start = i++;
                while (i < len && (char.IsLetterOrDigit(text[i]) || text[i] == '.' || text[i] == '_')) i++;
                SetColor(spannable, theme.SynNumber, start, i);
                continue;
            }

            // Identifiers / Keywords / Types
            if (char.IsLetter(c) || c == '_')
            {
                int start = i++;
                while (i < len && (char.IsLetterOrDigit(text[i]) || text[i] == '_')) i++;
                var word = text.Substring(start, i - start);
                if (ControlKeywords.Contains(word))
                    SetColor(spannable, theme.SynControl, start, i);
                else if (Keywords.Contains(word))
                    SetColor(spannable, theme.SynKeyword, start, i);
                else if (BuiltinTypes.Contains(word) || (word.Length > 1 && char.IsUpper(word[0]) && !word.All(char.IsUpper)))
                    SetColor(spannable, theme.SynType, start, i);
                continue;
            }

            i++;
        }

        // Apply Roslyn diagnostic underlines using tagged spans
        if (diagnostics != null && diagnostics.Count > 0 && len > 0)
        {
            foreach (var d in diagnostics)
            {
                if (d.Severity != "error" && d.Severity != "warning") continue;
                int start = Math.Clamp(d.Offset, 0, len - 1);
                int end = Math.Clamp(d.Offset + Math.Max(d.Length, 1), start + 1, len);
                if (start >= end) continue;
                spannable.SetSpan(new DiagUnderlineSpan(), start, end, SpanTypes.ExclusiveExclusive);
                var bg = d.Severity == "error"
                    ? Color.Argb(85, theme.Error.R, theme.Error.G, theme.Error.B)
                    : Color.Argb(65, theme.Warning.R, theme.Warning.G, theme.Warning.B);
                spannable.SetSpan(new DiagBgSpan(bg), start, end, SpanTypes.ExclusiveExclusive);
            }
        }
    }

    private static void RemoveSpansOfType(ISpannable spannable, int len, Type type)
    {
        var spans = spannable.GetSpans(0, len, Java.Lang.Class.FromType(type));
        if (spans == null) return;
        foreach (var s in spans) spannable.RemoveSpan(s);
    }

    private static void SetColor(ISpannable s, Color color, int start, int end)
    {
        if (start < end)
            s.SetSpan(new SyntaxColorSpan(color), start, end, SpanTypes.ExclusiveExclusive);
    }

    private static bool IsLineStartWhitespace(string text, int idx)
    {
        for (int j = idx - 1; j >= 0; j--)
        {
            if (text[j] == '\n') return true;
            if (text[j] != ' ' && text[j] != '\t') return false;
        }
        return true;
    }
}
