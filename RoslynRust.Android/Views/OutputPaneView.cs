using System.Text;
using System.Text.RegularExpressions;
using Android.Content;
using Android.Graphics;
using Android.Graphics.Drawables;
using Android.Util;
using Android.Views;
using Android.Widget;
using AndroidX.Core.Text;
using RoslynRust.Android.Models;
using RoslynRust.Android.Services;
using RoslynRust.Core;
using ClipboardManager = Android.Content.ClipboardManager;

namespace RoslynRust.Android.Views;

/// <summary>
/// Docked Input/Output pane with 4 tabs (Output, Problems, Locals, Stdin), compact icon-only header
/// actions, structured DumpNode table and expandable tree rendering, and flicker-free live base64 PNG
/// marker-slot replacement (recycling bitmaps safely for Analog Clock.csx).
/// </summary>
public sealed class OutputPaneView : LinearLayout
{
    public enum PaneTab { Output, Problems, Locals, Stdin }

    private readonly LinearLayout _headerBar;
    private readonly View _headerDivider;
    private readonly TextView _tabOutput, _tabProblems, _tabLocals, _tabStdin;
    private readonly LinearLayout _outputActions, _stdinActions;
    private readonly ImageButton _btnOutSave, _btnOutCopy, _btnOutClear;
    private readonly ImageButton _btnInLoad, _btnInPaste, _btnInClear;

    private readonly FrameLayout _body;
    private readonly ScrollView _outputScroll;
    private readonly LinearLayout _outputStack;
    private readonly ScrollView _problemsScroll;
    private readonly LinearLayout _problemsStack;
    private readonly ScrollView _localsScroll;
    private readonly LinearLayout _localsStack;
    private readonly EditText _stdinEdit;

    private readonly Dictionary<string, FrameLayout> _markerSlots = new(StringComparer.Ordinal);
    private readonly Dictionary<string, Bitmap> _markerBitmaps = new(StringComparer.Ordinal);
    private readonly List<DumpNode> _dumpHistory = new();
    private readonly StringBuilder _plainTextLog = new();
    private TextView? _lastTextBlock;
    private readonly Typeface _codeFont;

    private AppTheme _theme = AppTheme.All[0];
    private float _fontSizeSp = 12.5f;
    private PaneTab _activeTab = PaneTab.Output;

    public string StdinText
    {
        get => _stdinEdit.Text ?? string.Empty;
        set => _stdinEdit.Text = value;
    }

    public IReadOnlyList<DumpNode> DumpHistory => _dumpHistory;
    public string PlainOutputText => _plainTextLog.ToString();

    public event Action? SaveOutputRequested;
    public event Action? LoadStdinRequested;
    public event Action<int>? ProblemLineClicked;

    private static readonly Regex Base64PngRegex = new(
        @"data:image/(?:png|jpeg|jpg|webp);base64,([A-Za-z0-9+/=\r\n]+)",
        RegexOptions.IgnoreCase | RegexOptions.Compiled);

    public OutputPaneView(Context context) : base(context)
    {
        Orientation = Orientation.Vertical;
        _codeFont = ThemedUi.GetCodeTypeface(context);

        _headerBar = new LinearLayout(context) { Orientation = Orientation.Horizontal };
        _headerBar.SetGravity(GravityFlags.CenterVertical);
        _headerBar.SetPadding(Dp(2), Dp(2), Dp(4), Dp(2));

        _tabOutput = MakeTabButton(context, "Output", PaneTab.Output);
        _tabProblems = MakeTabButton(context, "Problems", PaneTab.Problems);
        _tabLocals = MakeTabButton(context, "Locals", PaneTab.Locals);
        _tabStdin = MakeTabButton(context, "Stdin", PaneTab.Stdin);

        _headerBar.AddView(_tabOutput);
        _headerBar.AddView(_tabProblems);
        _headerBar.AddView(_tabLocals);
        _headerBar.AddView(_tabStdin);
        _headerBar.AddView(new View(context), new LinearLayout.LayoutParams(0, 1, 1f));

        // Output icon-only actions: Save, Copy, Clear
        _outputActions = new LinearLayout(context) { Orientation = Orientation.Horizontal };
        _btnOutSave = MakeIconBtn(context, Resource.Drawable.ic_save, "Save output", () => SaveOutputRequested?.Invoke());
        _btnOutCopy = MakeIconBtn(context, Resource.Drawable.ic_copy, "Copy output", CopyOutputToClipboard);
        _btnOutClear = MakeIconBtn(context, Resource.Drawable.ic_clear, "Clear output", ClearOutput);
        _outputActions.AddView(_btnOutSave);
        _outputActions.AddView(_btnOutCopy);
        _outputActions.AddView(_btnOutClear);
        _headerBar.AddView(_outputActions);

        // Stdin icon-only actions: Load, Paste, Clear
        _stdinActions = new LinearLayout(context) { Orientation = Orientation.Horizontal, Visibility = ViewStates.Gone };
        _btnInLoad = MakeIconBtn(context, Resource.Drawable.ic_open, "Load stdin", () => LoadStdinRequested?.Invoke());
        _btnInPaste = MakeIconBtn(context, Resource.Drawable.ic_paste, "Paste stdin", PasteStdinFromClipboard);
        _btnInClear = MakeIconBtn(context, Resource.Drawable.ic_clear, "Clear stdin", () => _stdinEdit.Text = "");
        _stdinActions.AddView(_btnInLoad);
        _stdinActions.AddView(_btnInPaste);
        _stdinActions.AddView(_btnInClear);
        _headerBar.AddView(_stdinActions);

        AddView(_headerBar, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));

        _headerDivider = ThemedUi.MakeDivider(context, _theme);
        AddView(_headerDivider);

        _body = new FrameLayout(context);

        _outputStack = new LinearLayout(context) { Orientation = Orientation.Vertical };
        _outputStack.SetPadding(Dp(6), Dp(4), Dp(6), Dp(10));
        _outputScroll = new ScrollView(context) { FillViewport = true };
        _outputScroll.AddView(_outputStack);

        _problemsStack = new LinearLayout(context) { Orientation = Orientation.Vertical };
        _problemsStack.SetPadding(Dp(4), Dp(2), Dp(4), Dp(6));
        _problemsScroll = new ScrollView(context) { FillViewport = true, Visibility = ViewStates.Gone };
        _problemsScroll.AddView(_problemsStack);

        _localsStack = new LinearLayout(context) { Orientation = Orientation.Vertical };
        _localsStack.SetPadding(Dp(6), Dp(4), Dp(6), Dp(10));
        _localsScroll = new ScrollView(context) { FillViewport = true, Visibility = ViewStates.Gone };
        _localsScroll.AddView(_localsStack);

        _stdinEdit = new EditText(context)
        {
            Gravity = GravityFlags.Top | GravityFlags.Start,
            Typeface = _codeFont,
            Hint = "stdin — lines read by Console.ReadLine() / Util.ReadLine()",
            Background = null,
            Visibility = ViewStates.Gone
        };
        _stdinEdit.SetIncludeFontPadding(false);
        _stdinEdit.SetPadding(Dp(6), Dp(4), Dp(6), Dp(6));

        _body.AddView(_outputScroll);
        _body.AddView(_problemsScroll);
        _body.AddView(_localsScroll);
        _body.AddView(_stdinEdit);

        AddView(_body, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, 0, 1f));

        ApplyTheme(_theme);
        SelectTab(PaneTab.Output);
    }

    public void ApplyTheme(AppTheme theme)
    {
        _theme = theme;
        SetBackgroundColor(theme.Bg);
        _headerBar.SetBackgroundColor(theme.Surface);
        _headerDivider.SetBackgroundColor(theme.Border);
        _body.SetBackgroundColor(theme.EditorBg);
        _stdinEdit.SetTextColor(theme.Text);
        _stdinEdit.SetHintTextColor(theme.TextMuted);

        var press = ThemedUi.MakeFlatPressable(Context!, theme.SurfaceAlt, 4f);
        _btnOutSave.SetColorFilter(theme.IconGreen); _btnOutSave.Background = press;
        _btnOutCopy.SetColorFilter(theme.IconPurple); _btnOutCopy.Background = ThemedUi.MakeFlatPressable(Context!, theme.SurfaceAlt, 4f);
        _btnOutClear.SetColorFilter(theme.IconRed); _btnOutClear.Background = ThemedUi.MakeFlatPressable(Context!, theme.SurfaceAlt, 4f);
        _btnInLoad.SetColorFilter(theme.IconGold); _btnInLoad.Background = ThemedUi.MakeFlatPressable(Context!, theme.SurfaceAlt, 4f);
        _btnInPaste.SetColorFilter(theme.IconYellow); _btnInPaste.Background = ThemedUi.MakeFlatPressable(Context!, theme.SurfaceAlt, 4f);
        _btnInClear.SetColorFilter(theme.IconRed); _btnInClear.Background = ThemedUi.MakeFlatPressable(Context!, theme.SurfaceAlt, 4f);

        UpdateTabStyles();
    }

    public void SetFontSize(float sp)
    {
        _fontSizeSp = sp;
        _stdinEdit.SetTextSize(ComplexUnitType.Sp, sp);
    }

    public void SelectTab(PaneTab tab)
    {
        _activeTab = tab;
        _outputScroll.Visibility = tab == PaneTab.Output ? ViewStates.Visible : ViewStates.Gone;
        _problemsScroll.Visibility = tab == PaneTab.Problems ? ViewStates.Visible : ViewStates.Gone;
        _localsScroll.Visibility = tab == PaneTab.Locals ? ViewStates.Visible : ViewStates.Gone;
        _stdinEdit.Visibility = tab == PaneTab.Stdin ? ViewStates.Visible : ViewStates.Gone;

        _outputActions.Visibility = tab == PaneTab.Output ? ViewStates.Visible : ViewStates.Gone;
        _stdinActions.Visibility = tab == PaneTab.Stdin ? ViewStates.Visible : ViewStates.Gone;
        UpdateTabStyles();
    }

    public void ClearOutput()
    {
        _outputStack.RemoveAllViews();
        foreach (var bmp in _markerBitmaps.Values)
        {
            try { if (!bmp.IsRecycled) bmp.Recycle(); } catch { }
        }
        _markerBitmaps.Clear();
        _markerSlots.Clear();
        _dumpHistory.Clear();
        _plainTextLog.Clear();
        _lastTextBlock = null;
        _tabOutput.Text = "Output";
    }

    public void AppendText(string text, bool isError = false)
    {
        if (string.IsNullOrEmpty(text)) return;
        _plainTextLog.Append(text);

        if (!isError && _lastTextBlock != null)
        {
            _lastTextBlock.Append(text);
        }
        else
        {
            var tv = ThemedUi.Compact(new TextView(Context!) { Text = text, Typeface = _codeFont });
            tv.SetTextSize(ComplexUnitType.Sp, _fontSizeSp);
            tv.SetTextColor(isError ? _theme.Error : _theme.Text);
            tv.SetTextIsSelectable(true);
            _outputStack.AddView(tv);
            ThemedUi.CompactTree(tv);
            _lastTextBlock = isError ? null : tv;
        }
        ScrollOutputToBottom();
    }

    public void AppendDump(DumpNode node, string? markerId = null)
    {
        _lastTextBlock = null;
        _dumpHistory.Add(node);
        _tabOutput.Text = $"Output ({_dumpHistory.Count})";
        _plainTextLog.AppendLine(SummarizeNode(node));

        if (!string.IsNullOrEmpty(markerId))
        {
            UpdateMarkerSlot(markerId, node);
            return;
        }

        var rendered = RenderDumpNode(node, 0);
        var lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent);
        lp.SetMargins(0, Dp(3), 0, Dp(3));
        _outputStack.AddView(rendered, lp);
        ThemedUi.CompactTree(rendered);
        ScrollOutputToBottom();
    }

    public void ReplaceOutput(string markerId, DumpNode node)
    {
        _lastTextBlock = null;
        UpdateMarkerSlot(markerId, node);
    }

    private void UpdateMarkerSlot(string markerId, DumpNode node)
    {
        bool created = false;
        if (!_markerSlots.TryGetValue(markerId, out var slot))
        {
            slot = new FrameLayout(Context!);
            _markerSlots[markerId] = slot;
            var lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent);
            lp.SetMargins(0, Dp(4), 0, Dp(4));
            _outputStack.AddView(slot, lp);
            created = true;
        }

        // Fast flicker-free Bitmap update for live HTML images (e.g. Analog Clock.csx)
        if (node.Kind == "html" && node.Value is string html)
        {
            var bmp = TryDecodeBase64Bitmap(html);
            if (bmp != null)
            {
                ImageView img;
                if (slot.ChildCount == 1 && slot.GetChildAt(0) is ImageView existing)
                {
                    img = existing;
                }
                else
                {
                    slot.RemoveAllViews();
                    img = new ImageView(Context!);
                    img.SetAdjustViewBounds(true);
                    img.SetScaleType(ImageView.ScaleType.FitCenter);
                    var ilp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent)
                    {
                        Gravity = GravityFlags.CenterHorizontal
                    };
                    slot.AddView(img, ilp);
                }

                _markerBitmaps.TryGetValue(markerId, out var oldBmp);
                img.SetImageBitmap(bmp);
                _markerBitmaps[markerId] = bmp;
                if (oldBmp != null && !ReferenceEquals(oldBmp, bmp) && !oldBmp.IsRecycled)
                {
                    try { oldBmp.Recycle(); } catch { }
                }
                if (created) ScrollOutputToBottom();
                return;
            }
        }

        slot.RemoveAllViews();
        var slotView = RenderDumpNode(node, 0);
        slot.AddView(slotView);
        ThemedUi.CompactTree(slotView);
        if (created) ScrollOutputToBottom();
    }

    public void SetProblems(IReadOnlyList<WorkspaceDiagnostic> diagnostics)
    {
        _problemsStack.RemoveAllViews();
        int errCount = diagnostics.Count(d => d.Severity == "error");
        int warnCount = diagnostics.Count(d => d.Severity == "warning");
        _tabProblems.Text = (errCount + warnCount) > 0 ? $"Problems ({errCount + warnCount})" : "Problems";

        if (diagnostics.Count == 0)
        {
            var empty = new TextView(Context!) { Text = "No problems detected." };
            empty.SetTextColor(_theme.TextMuted);
            empty.SetTextSize(ComplexUnitType.Sp, _fontSizeSp);
            empty.SetPadding(Dp(6), Dp(6), Dp(6), Dp(6));
            _problemsStack.AddView(empty);
            ThemedUi.CompactTree(empty);
            return;
        }

        foreach (var d in diagnostics)
        {
            var row = new LinearLayout(Context!)
            {
                Orientation = Orientation.Horizontal,
                Clickable = true,
                Background = ThemedUi.MakeFlatPressable(Context!, _theme.SurfaceAlt, 4f)
            };
            row.SetPadding(Dp(6), Dp(2), Dp(6), Dp(2));
            row.Click += (_, __) => ProblemLineClicked?.Invoke(d.Line);

            var badge = ThemedUi.Compact(new TextView(Context!)
            {
                Text = d.Severity == "error" ? "● " : "▲ ",
                Typeface = _codeFont
            });
            badge.SetTextColor(d.Severity == "error" ? _theme.Error : _theme.Warning);
            badge.SetTextSize(ComplexUnitType.Sp, _fontSizeSp);

            var msg = ThemedUi.Compact(new TextView(Context!)
            {
                Text = $"({d.Line},{d.Column}) {d.Id}: {d.Message}",
                Typeface = _codeFont
            });
            msg.SetTextColor(_theme.Text);
            msg.SetTextSize(ComplexUnitType.Sp, _fontSizeSp - 0.5f);

            row.AddView(badge);
            row.AddView(msg, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));
            _problemsStack.AddView(row);
            ThemedUi.CompactTree(row);
        }
    }

    public void SetLocals(IReadOnlyList<DebugLocalItem> locals)
    {
        _localsStack.RemoveAllViews();
        _tabLocals.Text = locals.Count > 0 ? $"Locals ({locals.Count})" : "Locals";

        if (locals.Count == 0)
        {
            var empty = new TextView(Context!) { Text = "Not paused at a breakpoint." };
            empty.SetTextColor(_theme.TextMuted);
            empty.SetTextSize(ComplexUnitType.Sp, _fontSizeSp);
            _localsStack.AddView(empty);
            ThemedUi.CompactTree(empty);
            return;
        }

        foreach (var item in locals)
        {
            var row = RenderDumpNode(item.Value with { Label = item.Name }, 0);
            var lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent);
            lp.SetMargins(0, Dp(2), 0, Dp(2));
            _localsStack.AddView(row, lp);
            ThemedUi.CompactTree(row);
        }
    }

    private View RenderDumpNode(DumpNode node, int depth)
    {
        var ctx = Context!;
        switch (node.Kind)
        {
            case "html":
                return RenderHtmlNode(node.Value?.ToString() ?? string.Empty);
            case "table":
                return RenderTableNode(node);
            case "object":
                return RenderObjectTreeNode(node, depth);
            case "list":
                return RenderListTreeNode(node, depth);
            default:
            {
                var tv = new TextView(ctx) { Typeface = _codeFont };
                tv.SetTextSize(ComplexUnitType.Sp, _fontSizeSp);
                tv.SetTextIsSelectable(true);
                string prefix = string.IsNullOrEmpty(node.Label) ? "" : $"{node.Label}: ";
                string val = node.Kind == "null" ? "null" : (node.Value?.ToString() ?? "");
                tv.Text = prefix + val;
                tv.SetTextColor(node.Kind switch
                {
                    "error" => _theme.Error,
                    "null" => _theme.TextMuted,
                    "string" => _theme.SynString,
                    "primitive" => _theme.SynNumber,
                    _ => _theme.Text
                });
                return tv;
            }
        }
    }

    private static Bitmap? TryDecodeBase64Bitmap(string html)
    {
        var match = Base64PngRegex.Match(html);
        if (!match.Success) return null;
        try
        {
            var b64 = match.Groups[1].Value.Replace("\r", "").Replace("\n", "").Trim();
            var bytes = Convert.FromBase64String(b64);
            return BitmapFactory.DecodeByteArray(bytes, 0, bytes.Length);
        }
        catch
        {
            return null;
        }
    }

    private View RenderHtmlNode(string html)
    {
        var ctx = Context!;
        var bmp = TryDecodeBase64Bitmap(html);
        if (bmp != null)
        {
            var wrap = new FrameLayout(ctx);
            var img = new ImageView(ctx);
            img.SetImageBitmap(bmp);
            img.SetAdjustViewBounds(true);
            img.SetScaleType(ImageView.ScaleType.FitCenter);
            wrap.AddView(img, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent)
            {
                Gravity = GravityFlags.CenterHorizontal
            });
            return wrap;
        }

        var tv = new TextView(ctx);
        tv.SetTextSize(ComplexUnitType.Sp, _fontSizeSp);
        tv.SetTextColor(_theme.Text);
        tv.SetTextIsSelectable(true);
        tv.TextFormatted = HtmlCompat.FromHtml(html, HtmlCompat.FromHtmlModeCompact);
        return tv;
    }

    private View RenderTableNode(DumpNode node)
    {
        var ctx = Context!;
        var wrapper = new LinearLayout(ctx) { Orientation = Orientation.Vertical };

        if (!string.IsNullOrEmpty(node.Label) || !string.IsNullOrEmpty(node.TypeName))
        {
            var hdr = new TextView(ctx)
            {
                Text = $"{node.Label ?? node.TypeName} ({node.TotalCount ?? node.Rows?.Count ?? 0} rows)",
                Typeface = Typeface.DefaultBold
            };
            hdr.SetTextSize(ComplexUnitType.Sp, _fontSizeSp - 0.5f);
            hdr.SetTextColor(_theme.Accent);
            hdr.SetPadding(Dp(2), Dp(2), Dp(2), Dp(3));
            wrapper.AddView(hdr);
        }

        var hScroll = new HorizontalScrollView(ctx) { HorizontalScrollBarEnabled = true };
        var table = new TableLayout(ctx);
        var borderBg = new GradientDrawable();
        borderBg.SetColor(_theme.Surface);
        borderBg.SetStroke(ThemedUi.Hairline(ctx), _theme.Border);
        borderBg.SetCornerRadius(Dp(4));
        table.Background = borderBg;

        var cols = node.Columns ?? Array.Empty<string>();
        var headerRow = new TableRow(ctx);
        headerRow.SetBackgroundColor(_theme.SurfaceAlt);
        foreach (var col in cols)
        {
            var cell = new TextView(ctx) { Text = col, Typeface = Typeface.DefaultBold };
            cell.SetTextSize(ComplexUnitType.Sp, _fontSizeSp - 1f);
            cell.SetTextColor(_theme.Text);
            ThemedUi.Compact(cell);
            cell.SetPadding(Dp(5), Dp(2), Dp(5), Dp(2));
            headerRow.AddView(cell);
        }
        table.AddView(headerRow);
        table.AddView(ThemedUi.MakeDivider(ctx, _theme));

        var rows = node.Rows ?? Array.Empty<IReadOnlyList<DumpNode>>();
        for (int r = 0; r < rows.Count; r++)
        {
            var tr = new TableRow(ctx);
            tr.SetBackgroundColor(r % 2 == 1 ? _theme.Bg : _theme.Surface);
            foreach (var cNode in rows[r])
            {
                var cell = new TextView(ctx) { Text = SummarizeNode(cNode), Typeface = _codeFont };
                cell.SetTextSize(ComplexUnitType.Sp, _fontSizeSp - 1f);
                cell.SetTextColor(cNode.Kind == "null" ? _theme.TextMuted : _theme.Text);
                ThemedUi.Compact(cell);
                cell.SetPadding(Dp(5), Dp(2), Dp(5), Dp(2));
                cell.SetMaxWidth(Dp(230));
                tr.AddView(cell);
            }
            table.AddView(tr);
        }

        hScroll.AddView(table);
        wrapper.AddView(hScroll);
        return wrapper;
    }

    private View RenderObjectTreeNode(DumpNode node, int depth)
    {
        var ctx = Context!;
        var card = new LinearLayout(ctx) { Orientation = Orientation.Vertical };
        var bg = new GradientDrawable();
        bg.SetColor(_theme.Surface);
        bg.SetStroke(1, _theme.Border);
        bg.SetCornerRadius(Dp(4));
        card.Background = bg;
        card.SetPadding(Dp(6), Dp(3), Dp(6), Dp(3));

        var fields = node.Fields ?? Array.Empty<DumpField>();
        bool expanded = depth == 0 && fields.Count <= 12;

        var title = new TextView(ctx) { Typeface = _codeFont, Clickable = true };
        title.SetTextSize(ComplexUnitType.Sp, _fontSizeSp - 0.5f);
        title.SetTextColor(_theme.IconTeal);

        var childrenBox = new LinearLayout(ctx)
        {
            Orientation = Orientation.Vertical,
            Visibility = expanded ? ViewStates.Visible : ViewStates.Gone
        };
        childrenBox.SetPadding(Dp(10), Dp(1), 0, 0);

        void RefreshHeader()
        {
            string arrow = expanded ? "▾ " : "▸ ";
            string lbl = string.IsNullOrEmpty(node.Label) ? "" : $"{node.Label}: ";
            title.Text = $"{arrow}{lbl}{node.TypeName ?? "Object"} ({{{fields.Count}}})";
        }
        RefreshHeader();

        foreach (var f in fields)
            childrenBox.AddView(RenderDumpNode(f.Value with { Label = f.Name }, depth + 1));

        title.Click += (_, __) =>
        {
            expanded = !expanded;
            childrenBox.Visibility = expanded ? ViewStates.Visible : ViewStates.Gone;
            RefreshHeader();
        };

        card.AddView(title);
        card.AddView(childrenBox);
        return card;
    }

    private View RenderListTreeNode(DumpNode node, int depth)
    {
        var ctx = Context!;
        var card = new LinearLayout(ctx) { Orientation = Orientation.Vertical };
        var bg = new GradientDrawable();
        bg.SetColor(_theme.Surface);
        bg.SetStroke(1, _theme.Border);
        bg.SetCornerRadius(Dp(4));
        card.Background = bg;
        card.SetPadding(Dp(6), Dp(3), Dp(6), Dp(3));

        var items = node.Items ?? Array.Empty<DumpNode>();
        bool expanded = depth == 0 && items.Count <= 15;

        var title = new TextView(ctx) { Typeface = _codeFont, Clickable = true };
        title.SetTextSize(ComplexUnitType.Sp, _fontSizeSp - 0.5f);
        title.SetTextColor(_theme.IconBlue);

        var childrenBox = new LinearLayout(ctx)
        {
            Orientation = Orientation.Vertical,
            Visibility = expanded ? ViewStates.Visible : ViewStates.Gone
        };
        childrenBox.SetPadding(Dp(10), Dp(1), 0, 0);

        void RefreshHeader()
        {
            string arrow = expanded ? "▾ " : "▸ ";
            string lbl = string.IsNullOrEmpty(node.Label) ? "" : $"{node.Label}: ";
            title.Text = $"{arrow}{lbl}{node.TypeName ?? "List"} [{node.TotalCount ?? items.Count}]";
        }
        RefreshHeader();

        for (int i = 0; i < items.Count; i++)
            childrenBox.AddView(RenderDumpNode(items[i] with { Label = $"[{i}]" }, depth + 1));

        title.Click += (_, __) =>
        {
            expanded = !expanded;
            childrenBox.Visibility = expanded ? ViewStates.Visible : ViewStates.Gone;
            RefreshHeader();
        };

        card.AddView(title);
        card.AddView(childrenBox);
        return card;
    }

    private static string SummarizeNode(DumpNode n) => n.Kind switch
    {
        "null" => "null",
        "string" or "primitive" or "error" => n.Value?.ToString() ?? "",
        "table" => $"[Table {n.TotalCount ?? n.Rows?.Count ?? 0} rows]",
        "list" => $"[{n.TypeName ?? "List"} ({n.TotalCount ?? n.Items?.Count ?? 0})]",
        "object" => n.TypeName ?? "{object}",
        "html" => "[HTML]",
        _ => n.Value?.ToString() ?? ""
    };

    private void CopyOutputToClipboard()
    {
        var cm = Context?.GetSystemService(Context.ClipboardService) as ClipboardManager;
        if (cm != null) cm.PrimaryClip = ClipData.NewPlainText("RoslynRust Output", _plainTextLog.ToString());
        Toast.MakeText(Context, "Output copied", ToastLength.Short)?.Show();
    }

    private void PasteStdinFromClipboard()
    {
        var cm = Context?.GetSystemService(Context.ClipboardService) as ClipboardManager;
        var txt = cm?.PrimaryClip?.GetItemAt(0)?.CoerceToText(Context)?.ToString();
        if (!string.IsNullOrEmpty(txt)) _stdinEdit.Append(txt);
    }

    private void ScrollOutputToBottom()
    {
        _outputScroll.Post(() => _outputScroll.FullScroll(FocusSearchDirection.Down));
    }

    private TextView MakeTabButton(Context ctx, string title, PaneTab tab)
    {
        var tv = ThemedUi.Compact(new TextView(ctx) { Text = title, Clickable = true });
        tv.SetTextSize(ComplexUnitType.Sp, 12.5f);
        tv.SetPadding(Dp(9), Dp(4), Dp(9), Dp(4));
        var tlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
        tlp.SetMargins(0, 0, Dp(4), 0);
        tv.LayoutParameters = tlp;
        tv.Click += (_, __) => SelectTab(tab);
        return tv;
    }

    private ImageButton MakeIconBtn(Context ctx, int resId, string desc, Action onClick)
    {
        var btn = new ImageButton(ctx) { ContentDescription = desc };
        btn.SetImageResource(resId);
        ThemedUi.CompactIconButton(btn, 26, 22, 15);
        btn.LayoutParameters = new LinearLayout.LayoutParams(Dp(26), Dp(22));
        btn.Click += (_, __) => onClick();
        return btn;
    }

    private void UpdateTabStyles()
    {
        StyleTab(_tabOutput, _activeTab == PaneTab.Output);
        StyleTab(_tabProblems, _activeTab == PaneTab.Problems);
        StyleTab(_tabLocals, _activeTab == PaneTab.Locals);
        StyleTab(_tabStdin, _activeTab == PaneTab.Stdin);
    }

    private void StyleTab(TextView tv, bool active)
    {
        tv.SetTextColor(active ? _theme.Text : _theme.TextMuted);
        tv.SetTypeface(null, active ? TypefaceStyle.Bold : TypefaceStyle.Normal);
        if (active)
        {
            // Active tab with 2dp bottom accent bar
            var baseBg = new ColorDrawable(_theme.SurfaceAlt);
            var bar = new ColorDrawable(_theme.Accent);
            var layer = new LayerDrawable(new Drawable[] { baseBg, bar });
            layer.SetLayerGravity(1, GravityFlags.Bottom);
            layer.SetLayerHeight(1, Dp(2));
            tv.Background = layer;
        }
        else
        {
            tv.Background = ThemedUi.MakeFlatPressable(Context!, _theme.SurfaceAlt, 2f);
        }
    }

    private int Dp(int dp) => ThemedUi.Dp(Context!, dp);
}
