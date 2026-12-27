using Android.Content;
using Android.Graphics;
using Android.Graphics.Drawables;
using Android.OS;
using Android.Text;
using Android.Util;
using Android.Views;
using Android.Widget;
using RoslynRust.Android.Models;
using RoslynRust.Android.Services;
using RoslynRust.Core;
using Path = Android.Graphics.Path;

namespace RoslynRust.Android.Views;

/// <summary>
/// Native Android code editor pairing a real EditText (100% native IME, selection handles, magnifier,
/// clipboard) with Cascadia Code typography, pixel-exact EditText.Layout-synchronized GutterView,
/// IME-safe C# syntax highlighting, Roslyn diagnostic underlines, undo/redo stack, and IntelliSense popup.
/// </summary>
public sealed class CodeEditorView : LinearLayout
{
    private readonly ScrollView _vScroll;
    private readonly HorizontalScrollView _hScroll;
    private readonly LinearLayout _row;
    private readonly GutterView _gutter;
    private readonly CodeEditText _editText;
    private readonly Handler _handler = new(Looper.MainLooper!);

    private AppTheme _theme = AppTheme.All[0];
    private IReadOnlyList<WorkspaceDiagnostic> _diagnostics = Array.Empty<WorkspaceDiagnostic>();
    private readonly HashSet<int> _breakpoints = new();
    private int? _pausedLine;
    private bool _wordWrap = false;
    private int _tabSize = 4;
    private bool _suppressTextEvents;

    private readonly Stack<(string Text, int Sel)> _undoStack = new();
    private readonly Stack<(string Text, int Sel)> _redoStack = new();
    private string _lastSnapshot = string.Empty;
    private Java.Lang.IRunnable? _highlightRunnable;
    private Java.Lang.IRunnable? _diagRunnable;

    private PopupWindow? _completionPopup;
    private ListView? _completionList;
    private List<WorkspaceCompletionItem> _completionItems = new();

    public event Action<string>? CodeChanged;
    public event Action<string>? CodeChangedDebounced;
    public event Action<int, int>? CursorPositionChanged;
    public event Action<int>? BreakpointToggled;
    public event Action<int>? IntelliSenseRequested;

    public string Text
    {
        get => _editText.Text ?? string.Empty;
        set => SetTextProgrammatically(value, recordUndo: false);
    }

    public int SelectionStart => Math.Clamp(_editText.SelectionStart, 0, Text.Length);
    public int SelectionEnd => Math.Clamp(_editText.SelectionEnd, 0, Text.Length);
    public EditText InnerEditText => _editText;
    public IReadOnlySet<int> Breakpoints => _breakpoints;
    public bool CanUndo => _undoStack.Count > 0;
    public bool CanRedo => _redoStack.Count > 0;

    public CodeEditorView(Context context) : base(context)
    {
        Orientation = Orientation.Vertical;
        var codeFont = ThemedUi.GetCodeTypeface(context);

        _vScroll = new ScrollView(context)
        {
            FillViewport = true,
            VerticalScrollBarEnabled = true
        };

        _row = new LinearLayout(context)
        {
            Orientation = Orientation.Horizontal,
            LayoutParameters = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MatchParent,
                ViewGroup.LayoutParams.MatchParent)
        };

        _gutter = new GutterView(context, codeFont);
        _gutter.LineTapped += line =>
        {
            if (!_breakpoints.Add(line)) _breakpoints.Remove(line);
            _gutter.SetBreakpoints(_breakpoints);
            BreakpointToggled?.Invoke(line);
        };

        _hScroll = new HorizontalScrollView(context)
        {
            FillViewport = true,
            HorizontalScrollBarEnabled = true
        };

        _editText = new CodeEditText(context)
        {
            Gravity = GravityFlags.Top | GravityFlags.Start,
            InputType = InputTypes.ClassText | InputTypes.TextFlagMultiLine | InputTypes.TextFlagNoSuggestions,
            Typeface = codeFont,
            Background = null,
            LayoutParameters = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MatchParent,
                ViewGroup.LayoutParams.MatchParent)
        };
        _editText.SetHorizontallyScrolling(!_wordWrap);
        _editText.SetIncludeFontPadding(false);
        _editText.SetPadding(Dp(4), Dp(3), Dp(12), Dp(48));
        _editText.SetLineSpacing(0f, 1.0f);
        _editText.ImeOptions = global::Android.Views.InputMethods.ImeAction.None |
                               (global::Android.Views.InputMethods.ImeAction)global::Android.Views.InputMethods.ImeFlags.NoExtractUi;

        _editText.TextChanged += OnEditTextChanged;
        _editText.SelectionChangedEvent += OnSelectionChanged;
        _editText.LayoutChange += (_, __) => SyncGutter();

        _hScroll.AddView(_editText);
        _row.AddView(_gutter, new LinearLayout.LayoutParams(Dp(44), ViewGroup.LayoutParams.MatchParent));
        _row.AddView(_hScroll, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MatchParent, 1f));
        _vScroll.AddView(_row);
        AddView(_vScroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.MatchParent));

        ApplyTheme(_theme);
    }

    public void ApplyTheme(AppTheme theme)
    {
        _theme = theme;
        SetBackgroundColor(theme.EditorBg);
        _vScroll.SetBackgroundColor(theme.EditorBg);
        _editText.SetTextColor(theme.Text);
        _editText.SetHighlightColor(theme.Selection);
        _gutter.ApplyTheme(theme);
        ReapplySyntaxHighlight();
    }

    public void SetFontSize(float sp)
    {
        _editText.SetTextSize(ComplexUnitType.Sp, sp);
        _gutter.SetFontSizePx(_editText.TextSize);
        SyncGutter();
    }

    public void SetShowLineNumbers(bool show)
    {
        _gutter.Visibility = show ? ViewStates.Visible : ViewStates.Gone;
    }

    public void SetWordWrap(bool wrap)
    {
        _wordWrap = wrap;
        _editText.SetHorizontallyScrolling(!wrap);
        _editText.LayoutParameters = new FrameLayout.LayoutParams(
            wrap ? ViewGroup.LayoutParams.MatchParent : ViewGroup.LayoutParams.WrapContent,
            ViewGroup.LayoutParams.MatchParent);
        _editText.RequestLayout();
        _editText.Post(SyncGutter);
    }

    public void SetTabSize(int tabSize) => _tabSize = Math.Clamp(tabSize, 2, 8);

    public void SetBreakpoints(IEnumerable<int> lines)
    {
        _breakpoints.Clear();
        foreach (var l in lines) _breakpoints.Add(l);
        _gutter.SetBreakpoints(_breakpoints);
    }

    public void SetPausedLine(int? line)
    {
        _pausedLine = line;
        _gutter.SetPausedLine(line);
        if (line.HasValue) GoToLine(line.Value, focus: false);
    }

    public void SetDiagnostics(IReadOnlyList<WorkspaceDiagnostic> diagnostics)
    {
        _diagnostics = diagnostics;
        _gutter.SetDiagnostics(diagnostics);
        ReapplySyntaxHighlight();
    }

    public void LoadDocument(string text, int selStart, int selEnd, IEnumerable<int> breakpoints)
    {
        _undoStack.Clear();
        _redoStack.Clear();
        _lastSnapshot = text;
        SetBreakpoints(breakpoints);
        SetTextProgrammatically(text, recordUndo: false);
        int len = text.Length;
        _editText.SetSelection(Math.Clamp(selStart, 0, len), Math.Clamp(selEnd, 0, len));
    }

    public void SetTextProgrammatically(string text, bool recordUndo = true)
    {
        if (recordUndo && text != _lastSnapshot)
        {
            _undoStack.Push((_lastSnapshot, SelectionStart));
            _redoStack.Clear();
            _lastSnapshot = text;
        }
        _suppressTextEvents = true;
        try
        {
            int pos = Math.Clamp(SelectionStart, 0, text.Length);
            _editText.SetText(text, TextView.BufferType.Editable);
            _editText.SetSelection(pos);
            ReapplySyntaxHighlight();
            _editText.Post(SyncGutter);
        }
        finally
        {
            _suppressTextEvents = false;
        }
    }

    public void Undo()
    {
        if (_undoStack.Count == 0) return;
        _redoStack.Push((Text, SelectionStart));
        var prev = _undoStack.Pop();
        _lastSnapshot = prev.Text;
        SetTextProgrammatically(prev.Text, recordUndo: false);
        _editText.SetSelection(Math.Clamp(prev.Sel, 0, prev.Text.Length));
        CodeChanged?.Invoke(prev.Text);
        ScheduleDiagnostics();
    }

    public void Redo()
    {
        if (_redoStack.Count == 0) return;
        _undoStack.Push((Text, SelectionStart));
        var next = _redoStack.Pop();
        _lastSnapshot = next.Text;
        SetTextProgrammatically(next.Text, recordUndo: false);
        _editText.SetSelection(Math.Clamp(next.Sel, 0, next.Text.Length));
        CodeChanged?.Invoke(next.Text);
        ScheduleDiagnostics();
    }

    public void Cut() => _editText.OnTextContextMenuItem(global::Android.Resource.Id.Cut);
    public void Copy() => _editText.OnTextContextMenuItem(global::Android.Resource.Id.Copy);
    public void Paste() => _editText.OnTextContextMenuItem(global::Android.Resource.Id.Paste);
    public void SelectAll() => _editText.SelectAll();

    public void InsertText(string snippet)
    {
        var editable = _editText.EditableText;
        if (editable == null) return;
        int len = editable.Length();
        int rawS = Math.Clamp(_editText.SelectionStart, 0, len);
        int rawE = Math.Clamp(_editText.SelectionEnd, 0, len);
        int start = Math.Min(rawS, rawE);
        int end = Math.Max(rawS, rawE);
        if (snippet == "\t") snippet = new string(' ', _tabSize);
        editable.Replace(start, end, snippet);
        _editText.SetSelection(Math.Clamp(start + snippet.Length, 0, editable.Length()));
        _editText.RequestFocus();
    }

    public void MoveCursor(int deltaLines, int deltaCols)
    {
        var text = Text;
        int pos = Math.Clamp(SelectionStart, 0, text.Length);
        if (deltaLines == 0)
        {
            _editText.SetSelection(Math.Clamp(pos + deltaCols, 0, text.Length));
            return;
        }
        var (line, col) = GetLineCol(text, pos);
        int targetLine = Math.Max(1, line + deltaLines);
        _editText.SetSelection(GetOffsetForLineCol(text, targetLine, col));
    }

    public void MoveHomeEnd(bool end)
    {
        var text = Text;
        int pos = Math.Clamp(SelectionStart, 0, text.Length);
        if (!end)
        {
            int idx = pos == 0 ? -1 : text.LastIndexOf('\n', pos - 1);
            _editText.SetSelection(idx < 0 ? 0 : idx + 1);
        }
        else
        {
            int idx = text.IndexOf('\n', pos);
            _editText.SetSelection(idx < 0 ? text.Length : idx);
        }
    }

    public void DuplicateCurrentLine()
    {
        var editable = _editText.EditableText;
        if (editable == null) return;
        var text = Text;
        int pos = Math.Clamp(SelectionStart, 0, text.Length);
        int lineStart = pos == 0 ? 0 : text.LastIndexOf('\n', pos - 1) + 1;
        int lineEnd = text.IndexOf('\n', pos);
        if (lineEnd < 0) lineEnd = text.Length;
        string lineText = text.Substring(lineStart, lineEnd - lineStart);
        editable.Insert(lineEnd, "\n" + lineText);
        _editText.SetSelection(Math.Clamp(lineEnd + 1 + lineText.Length, 0, editable.Length()));
    }

    public void ToggleBreakpointAtCursor()
    {
        var (line, _) = GetLineCol(Text, SelectionStart);
        if (!_breakpoints.Add(line)) _breakpoints.Remove(line);
        _gutter.SetBreakpoints(_breakpoints);
        BreakpointToggled?.Invoke(line);
    }

    public void GoToLine(int oneBasedLine, bool focus = true)
    {
        int offset = GetOffsetForLineCol(Text, Math.Max(1, oneBasedLine), 1);
        _editText.SetSelection(Math.Clamp(offset, 0, Text.Length));
        if (focus) _editText.RequestFocus();
        var layout = _editText.Layout;
        if (layout != null && layout.LineCount > 0)
        {
            int vLine = layout.GetLineForOffset(Math.Clamp(offset, 0, Text.Length));
            int y = layout.GetLineTop(vLine);
            _vScroll.SmoothScrollTo(0, Math.Max(0, y - Dp(48)));
        }
    }

    public bool FindNext(string query, bool matchCase, bool backwards = false)
    {
        if (string.IsNullOrEmpty(query) || Text.Length == 0) return false;
        var text = Text;
        var cmp = matchCase ? StringComparison.Ordinal : StringComparison.OrdinalIgnoreCase;
        int start = backwards ? Math.Max(0, SelectionStart - 1) : SelectionEnd;
        int idx = backwards
            ? text.LastIndexOf(query, Math.Clamp(start, 0, text.Length - 1), cmp)
            : text.IndexOf(query, Math.Clamp(start, 0, text.Length), cmp);

        if (idx < 0)
            idx = backwards ? text.LastIndexOf(query, cmp) : text.IndexOf(query, cmp);

        if (idx < 0) return false;
        _editText.SetSelection(idx, Math.Clamp(idx + query.Length, 0, text.Length));
        _editText.RequestFocus();
        var layout = _editText.Layout;
        if (layout != null && layout.LineCount > 0)
        {
            int vLine = layout.GetLineForOffset(idx);
            _vScroll.SmoothScrollTo(0, Math.Max(0, layout.GetLineTop(vLine) - Dp(64)));
        }
        return true;
    }

    public bool ReplaceCurrent(string query, string replacement, bool matchCase)
    {
        if (string.IsNullOrEmpty(query)) return false;
        var editable = _editText.EditableText;
        if (editable == null) return false;
        var text = Text;
        int s = Math.Min(SelectionStart, SelectionEnd);
        int e = Math.Max(SelectionStart, SelectionEnd);
        var cmp = matchCase ? StringComparison.Ordinal : StringComparison.OrdinalIgnoreCase;
        if (e > s && e <= text.Length && string.Equals(text.Substring(s, e - s), query, cmp))
        {
            editable.Replace(s, e, replacement);
            _editText.SetSelection(Math.Clamp(s + replacement.Length, 0, editable.Length()));
            return FindNext(query, matchCase);
        }
        return FindNext(query, matchCase);
    }

    public int ReplaceAll(string query, string replacement, bool matchCase)
    {
        if (string.IsNullOrEmpty(query)) return 0;
        var text = Text;
        var cmp = matchCase ? StringComparison.Ordinal : StringComparison.OrdinalIgnoreCase;
        int count = 0, idx = 0;
        var sb = new System.Text.StringBuilder(text.Length);
        while (true)
        {
            int found = text.IndexOf(query, idx, cmp);
            if (found < 0) { sb.Append(text, idx, text.Length - idx); break; }
            sb.Append(text, idx, found - idx);
            sb.Append(replacement);
            idx = found + query.Length;
            count++;
        }
        if (count > 0)
        {
            SetTextProgrammatically(sb.ToString(), recordUndo: true);
            CodeChanged?.Invoke(Text);
            ScheduleDiagnostics();
        }
        return count;
    }

    public void ShowCompletions(IReadOnlyList<WorkspaceCompletionItem> items)
    {
        DismissCompletions();
        if (items.Count == 0) return;
        _completionItems = items.Take(40).ToList();

        var container = new LinearLayout(Context!) { Orientation = Orientation.Vertical };
        var bg = new GradientDrawable();
        bg.SetColor(_theme.Surface);
        bg.SetStroke(ThemedUi.Hairline(Context!), _theme.Border);
        bg.SetCornerRadius(Dp(6));
        container.Background = bg;
        container.Elevation = Dp(8);

        _completionList = new ListView(Context!)
        {
            DividerHeight = 1,
            Divider = new ColorDrawable(_theme.Border),
            Adapter = new CompletionAdapter(Context!, _completionItems, _theme)
        };
        _completionList.ItemClick += (_, args) =>
        {
            if (args.Position >= 0 && args.Position < _completionItems.Count)
                ApplyCompletion(_completionItems[args.Position]);
            DismissCompletions();
        };

        container.AddView(_completionList, new LinearLayout.LayoutParams(Dp(260), Dp(210)));

        _completionPopup = new PopupWindow(container, Dp(262), Dp(214), false)
        {
            OutsideTouchable = true,
            InputMethodMode = InputMethod.Needed,
            Elevation = Dp(8)
        };
        _completionPopup.SetBackgroundDrawable(new ColorDrawable(Color.Transparent));

        int xOff = Dp(56), yOff = Dp(32);
        var layout = _editText.Layout;
        if (layout != null && layout.LineCount > 0)
        {
            int pos = Math.Clamp(SelectionStart, 0, Text.Length);
            int line = layout.GetLineForOffset(pos);
            xOff = Math.Clamp((int)layout.GetPrimaryHorizontal(pos) + Dp(50) - _hScroll.ScrollX, Dp(12), Math.Max(Dp(12), Width - Dp(270)));
            yOff = Math.Clamp(layout.GetLineBottom(line) - _vScroll.ScrollY, Dp(8), Math.Max(Dp(8), Height - Dp(220)));
        }
        _completionPopup.ShowAsDropDown(this, xOff, yOff - Height);
    }

    public void DismissCompletions()
    {
        try { _completionPopup?.Dismiss(); } catch { }
        _completionPopup = null;
    }

    private void ApplyCompletion(WorkspaceCompletionItem item)
    {
        var editable = _editText.EditableText;
        if (editable == null) return;
        var text = Text;
        int pos = Math.Clamp(SelectionStart, 0, text.Length);
        int start = pos;
        while (start > 0 && (char.IsLetterOrDigit(text[start - 1]) || text[start - 1] == '_')) start--;
        editable.Replace(start, pos, item.InsertText);
        _editText.SetSelection(Math.Clamp(start + item.InsertText.Length, 0, editable.Length()));
    }

    private void OnEditTextChanged(object? sender, TextChangedEventArgs e)
    {
        if (_suppressTextEvents) return;

        var current = Text;
        if (current != _lastSnapshot)
        {
            if (_undoStack.Count > 60)
            {
                var arr = _undoStack.ToArray();
                _undoStack.Clear();
                for (int i = Math.Min(arr.Length - 1, 45); i >= 0; i--) _undoStack.Push(arr[i]);
            }
            _undoStack.Push((_lastSnapshot, SelectionStart));
            _redoStack.Clear();
            _lastSnapshot = current;
        }

        CodeChanged?.Invoke(current);
        _editText.Post(SyncGutter);

        if (e.AfterCount == 1 && e.Start >= 0 && e.Start < current.Length && current[e.Start] == '.')
            IntelliSenseRequested?.Invoke(e.Start + 1);
        else
            DismissCompletions();

        if (_highlightRunnable != null) _handler.RemoveCallbacks(_highlightRunnable);
        _highlightRunnable = new Java.Lang.Runnable(ReapplySyntaxHighlight);
        _handler.PostDelayed(_highlightRunnable, 80);

        ScheduleDiagnostics();
    }

    private void ScheduleDiagnostics()
    {
        if (_diagRunnable != null) _handler.RemoveCallbacks(_diagRunnable);
        _diagRunnable = new Java.Lang.Runnable(() => CodeChangedDebounced?.Invoke(Text));
        _handler.PostDelayed(_diagRunnable, 450);
    }

    private void OnSelectionChanged(int selStart, int selEnd)
    {
        var (line, col) = GetLineCol(Text, selStart);
        CursorPositionChanged?.Invoke(line, col);
        _gutter.SetCurrentLine(line);
    }

    private void ReapplySyntaxHighlight()
    {
        var editable = _editText.EditableText;
        if (editable == null) return;
        _suppressTextEvents = true;
        try
        {
            SyntaxHighlighter.Apply(editable, _theme, _diagnostics);
        }
        finally
        {
            _suppressTextEvents = false;
        }
    }

    private void SyncGutter() => _gutter.SyncWithEditText(_editText);

    public static (int Line, int Col) GetLineCol(string text, int offset)
    {
        int clamped = Math.Clamp(offset, 0, text.Length);
        int line = 1, col = 1;
        for (int i = 0; i < clamped; i++)
        {
            if (text[i] == '\n') { line++; col = 1; }
            else col++;
        }
        return (line, col);
    }

    private static int GetOffsetForLineCol(string text, int targetLine, int targetCol)
    {
        int line = 1, i = 0;
        while (i < text.Length && line < targetLine)
        {
            if (text[i++] == '\n') line++;
        }
        int col = 1;
        while (i < text.Length && text[i] != '\n' && col < targetCol) { i++; col++; }
        return i;
    }

    private int Dp(int dp) => ThemedUi.Dp(Context!, dp);

    private sealed class CodeEditText : EditText
    {
        public event Action<int, int>? SelectionChangedEvent;
        public CodeEditText(Context context) : base(context) { }

        protected override void OnSelectionChanged(int selStart, int selEnd)
        {
            base.OnSelectionChanged(selStart, selEnd);
            SelectionChangedEvent?.Invoke(selStart, selEnd);
        }
    }

    private sealed class GutterView : View
    {
        private readonly Paint _numPaint = new(PaintFlags.AntiAlias);
        private readonly Paint _curNumPaint = new(PaintFlags.AntiAlias);
        private readonly Paint _curLineBgPaint = new();
        private readonly Paint _pausedBgPaint = new();
        private readonly Paint _bpPaint = new(PaintFlags.AntiAlias);
        private readonly Paint _pausedArrowPaint = new(PaintFlags.AntiAlias);
        private readonly Paint _borderPaint = new();
        private readonly Paint _errPaint = new();
        private readonly Paint _warnPaint = new();
        private readonly Path _arrowPath = new();

        private AppTheme _theme = AppTheme.All[0];
        private EditText? _target;
        private readonly HashSet<int> _breakpoints = new();
        private readonly Dictionary<int, string> _lineDiagSeverity = new();
        private int _currentLine = 1;
        private int? _pausedLine;

        public event Action<int>? LineTapped;

        public GutterView(Context context, Typeface codeFont) : base(context)
        {
            _numPaint.SetTypeface(codeFont);
            _numPaint.TextAlign = Paint.Align.Right;
            _curNumPaint.SetTypeface(codeFont);
            _curNumPaint.TextAlign = Paint.Align.Right;
            _curNumPaint.FakeBoldText = true;
            ApplyTheme(_theme);
        }

        public void ApplyTheme(AppTheme theme)
        {
            _theme = theme;
            SetBackgroundColor(theme.GutterBg);
            _numPaint.Color = theme.TextMuted;
            _curNumPaint.Color = theme.Text;
            _curLineBgPaint.Color = theme.CurrentLine;
            _pausedBgPaint.Color = theme.PausedLine;
            _bpPaint.Color = Color.ParseColor("#FFE51400");
            _pausedArrowPaint.Color = theme.Warning;
            _borderPaint.Color = theme.Border;
            _errPaint.Color = theme.Error;
            _warnPaint.Color = theme.Warning;
            Invalidate();
        }

        public void SetFontSizePx(float px)
        {
            _numPaint.TextSize = px * 0.88f;
            _curNumPaint.TextSize = px * 0.88f;
            Invalidate();
        }

        public void SetBreakpoints(IEnumerable<int> lines)
        {
            _breakpoints.Clear();
            foreach (var l in lines) _breakpoints.Add(l);
            Invalidate();
        }

        public void SetCurrentLine(int line)
        {
            if (_currentLine == line) return;
            _currentLine = line;
            Invalidate();
        }

        public void SetPausedLine(int? line)
        {
            _pausedLine = line;
            Invalidate();
        }

        public void SetDiagnostics(IReadOnlyList<WorkspaceDiagnostic> diags)
        {
            _lineDiagSeverity.Clear();
            foreach (var d in diags)
            {
                if (d.Severity == "error") _lineDiagSeverity[d.Line] = "error";
                else if (d.Severity == "warning" && !_lineDiagSeverity.ContainsKey(d.Line))
                    _lineDiagSeverity[d.Line] = "warning";
            }
            Invalidate();
        }

        public void SyncWithEditText(EditText et)
        {
            _target = et;
            _numPaint.TextSize = et.TextSize * 0.88f;
            _curNumPaint.TextSize = et.TextSize * 0.88f;
            int desiredH = Math.Max(et.Height, et.Layout?.Height + et.TotalPaddingTop + et.TotalPaddingBottom ?? 0);
            if (desiredH > 0 && desiredH != MinimumHeight)
            {
                SetMinimumHeight(desiredH);
                RequestLayout();
            }
            Invalidate();
        }

        public override bool OnTouchEvent(MotionEvent? e)
        {
            if (e?.Action == MotionEventActions.Up && _target?.Layout != null && _target.Layout.LineCount > 0)
            {
                var layout = _target.Layout;
                int y = Math.Clamp((int)e.GetY() + _target.ScrollY - _target.TotalPaddingTop, 0, Math.Max(0, layout.Height - 1));
                int visualLine = layout.GetLineForVertical(y);
                int offset = layout.GetLineStart(visualLine);
                var (logicalLine, _) = GetLineCol(_target.Text ?? string.Empty, offset);
                LineTapped?.Invoke(logicalLine);
                return true;
            }
            return true;
        }

        protected override void OnDraw(Canvas canvas)
        {
            base.OnDraw(canvas);
            canvas.DrawLine(Width - 1, 0, Width - 1, Height, _borderPaint);

            var layout = _target?.Layout;
            if (layout == null || _target == null || layout.LineCount == 0) return;

            var text = _target.Text ?? string.Empty;
            int padTop = _target.TotalPaddingTop - _target.ScrollY;
            float d = Resources?.DisplayMetrics?.Density ?? 2f;

            // Walk logical lines by newline offsets and query EditText.Layout directly (100% pixel-exact even with Word Wrap!)
            int logical = 1;
            int offset = 0;
            while (true)
            {
                int safeOff = Math.Clamp(offset, 0, text.Length);
                int vLine = layout.GetLineForOffset(safeOff);
                int top = layout.GetLineTop(vLine) + padTop;
                int bottom = layout.GetLineBottom(vLine) + padTop;
                int baseline = layout.GetLineBaseline(vLine) + padTop;
                float cy = (top + bottom) * 0.5f;

                if (bottom >= 0 && top <= Height)
                {
                    if (_pausedLine == logical)
                        canvas.DrawRect(0, top, Width - 1, bottom, _pausedBgPaint);
                    else if (_currentLine == logical)
                        canvas.DrawRect(0, top, Width - 1, bottom, _curLineBgPaint);

                    if (_breakpoints.Contains(logical))
                        canvas.DrawCircle(d * 9f, cy, d * 4.5f, _bpPaint);

                    if (_pausedLine == logical)
                    {
                        _arrowPath.Reset();
                        float ax = d * 4.5f;
                        _arrowPath.MoveTo(ax, cy - d * 4f);
                        _arrowPath.LineTo(ax + d * 7f, cy);
                        _arrowPath.LineTo(ax, cy + d * 4f);
                        _arrowPath.Close();
                        canvas.DrawPath(_arrowPath, _pausedArrowPaint);
                    }

                    if (_lineDiagSeverity.TryGetValue(logical, out var sev))
                    {
                        canvas.DrawRect(Width - d * 2.5f, top + 1, Width - 1, bottom - 1,
                            sev == "error" ? _errPaint : _warnPaint);
                    }

                    var paint = logical == _currentLine ? _curNumPaint : _numPaint;
                    canvas.DrawText(logical.ToString(), Width - d * 5f, baseline, paint);
                }

                int nextNl = text.IndexOf('\n', offset);
                if (nextNl < 0) break;
                offset = nextNl + 1;
                logical++;
            }
        }
    }

    private sealed class CompletionAdapter : BaseAdapter<WorkspaceCompletionItem>
    {
        private readonly Context _ctx;
        private readonly List<WorkspaceCompletionItem> _items;
        private readonly AppTheme _theme;
        private readonly Typeface _font;

        public CompletionAdapter(Context ctx, List<WorkspaceCompletionItem> items, AppTheme theme)
        {
            _ctx = ctx; _items = items; _theme = theme; _font = ThemedUi.GetCodeTypeface(ctx);
        }

        public override WorkspaceCompletionItem this[int position] => _items[position];
        public override int Count => _items.Count;
        public override long GetItemId(int position) => position;

        public override View GetView(int position, View? convertView, ViewGroup? parent)
        {
            var item = _items[position];
            int p8 = ThemedUi.Dp(_ctx, 8), p5 = ThemedUi.Dp(_ctx, 5);
            var row = new LinearLayout(_ctx)
            {
                Orientation = Orientation.Horizontal,
                Background = ThemedUi.MakeFlatPressable(_ctx, _theme.AccentSoft, 2f)
            };
            row.SetPadding(p8, ThemedUi.Dp(_ctx, 3), p8, ThemedUi.Dp(_ctx, 3));
            row.SetGravity(GravityFlags.CenterVertical);

            string badge = item.Kind switch
            {
                "method" => "M",
                "property" => "P",
                "field" => "F",
                "class" or "struct" or "interface" or "enum" => "T",
                "keyword" => "K",
                "namespace" => "N",
                _ => "•"
            };
            var badgeColor = item.Kind switch
            {
                "method" => _theme.IconPurple,
                "property" or "field" => _theme.IconBlue,
                "class" or "struct" or "interface" or "enum" => _theme.IconTeal,
                "keyword" => _theme.SynKeyword,
                _ => _theme.TextMuted
            };

            var tvBadge = ThemedUi.Compact(new TextView(_ctx) { Text = badge, Typeface = _font, Gravity = GravityFlags.Center });
            tvBadge.SetTextSize(ComplexUnitType.Sp, 11f);
            tvBadge.SetTextColor(badgeColor);
            row.AddView(tvBadge, new LinearLayout.LayoutParams(ThemedUi.Dp(_ctx, 20), ViewGroup.LayoutParams.WrapContent));

            var tvLabel = ThemedUi.Compact(new TextView(_ctx) { Text = item.Label, Typeface = _font });
            tvLabel.SetTextSize(ComplexUnitType.Sp, 12.5f);
            tvLabel.SetTextColor(_theme.Text);
            tvLabel.SetSingleLine(true);
            row.AddView(tvLabel, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));

            return row;
        }
    }
}
