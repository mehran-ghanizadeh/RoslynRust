using Android.App;
using Android.Content;
using Android.Graphics;
using Android.Graphics.Drawables;
using Android.Util;
using Android.Views;
using Android.Widget;
using RoslynRust.Android.Models;

namespace RoslynRust.Android.Views;

/// <summary>
/// Shared native theming utilities so every menu dropdown, dialog, button press state,
/// font, and wrapped tab row matches the active RoslynRust theme with zero unstyled system chrome.
/// </summary>
public static class ThemedUi
{
    private static Typeface? _codeTypeface;

    public static Typeface GetCodeTypeface(Context ctx)
    {
        if (_codeTypeface != null) return _codeTypeface;
        try
        {
            _codeTypeface = Typeface.CreateFromAsset(ctx.Assets, "Fonts/CascadiaCode-Regular.ttf") ?? Typeface.Monospace!;
        }
        catch
        {
            _codeTypeface = Typeface.Monospace!;
        }
        return _codeTypeface;
    }

    public static int Dp(Context ctx, float dp) => (int)Math.Round(dp * (ctx.Resources?.DisplayMetrics?.Density ?? 2f));

    public static StateListDrawable MakeFlatPressable(Context ctx, Color pressedColor, float radiusDp = 4f)
    {
        var pressed = new GradientDrawable();
        pressed.SetColor(pressedColor);
        pressed.SetCornerRadius(Dp(ctx, radiusDp));

        var sld = new StateListDrawable();
        sld.AddState(new[] { global::Android.Resource.Attribute.StatePressed }, pressed);
        sld.AddState(Array.Empty<int>(), new ColorDrawable(Color.Transparent));
        return sld;
    }

    public static StateListDrawable MakeBorderedPressable(Context ctx, Color normalBg, Color pressedBg, Color borderColor, float radiusDp = 5f)
    {
        int stroke = Math.Max(1, Dp(ctx, 0.8f));
        float r = Dp(ctx, radiusDp);

        var normal = new GradientDrawable();
        normal.SetColor(normalBg);
        normal.SetStroke(stroke, borderColor);
        normal.SetCornerRadius(r);

        var pressed = new GradientDrawable();
        pressed.SetColor(pressedBg);
        pressed.SetStroke(stroke, borderColor);
        pressed.SetCornerRadius(r);

        var sld = new StateListDrawable();
        sld.AddState(new[] { global::Android.Resource.Attribute.StatePressed }, pressed);
        sld.AddState(Array.Empty<int>(), normal);
        return sld;
    }

    /// <summary>One physical pixel: a razor-thin hairline on high-DPI screens (1dp would be 2-4px).</summary>
    public static int Hairline(Context ctx) => 1;

    /// <summary>
    /// Removes the platform's built-in widget bloat: extra font padding above/below glyphs,
    /// 48dp minimum touch sizes and Material elevation animators, so controls hug their content.
    /// </summary>
    public static T Compact<T>(T v) where T : View
    {
        v.SetMinimumWidth(0);
        v.SetMinimumHeight(0);
        v.StateListAnimator = null;
        if (v is TextView tv)
        {
            tv.SetIncludeFontPadding(false);
            tv.SetMinWidth(0);
            tv.SetMinHeight(0);
        }
        if (v is CompoundButton cb)
        {
            cb.SetMinWidth(0);
            cb.SetMinimumWidth(0);
        }
        return v;
    }

    /// <summary>Applies Compact to a view and every descendant (used after building chrome, tabs and output rows).</summary>
    public static void CompactTree(View? v)
    {
        if (v == null) return;
        Compact(v);
        if (v is ViewGroup g)
        {
            for (int i = 0; i < g.ChildCount; i++) CompactTree(g.GetChildAt(i));
        }
    }

    /// <summary>Compact flat icon button: fixed box with the vector glyph fitted to iconDp.</summary>
    public static void CompactIconButton(ImageButton btn, float boxWDp, float boxHDp, float iconDp)
    {
        Compact(btn);
        btn.SetScaleType(ImageView.ScaleType.FitCenter);
        float padH = Math.Max(0f, (boxWDp - iconDp) / 2f);
        float padV = Math.Max(0f, (boxHDp - iconDp) / 2f);
        btn.SetPadding(Dp(btn.Context!, padH), Dp(btn.Context!, padV), Dp(btn.Context!, padH), Dp(btn.Context!, padV));
        btn.SetAdjustViewBounds(false);
    }

    public static View MakeDivider(Context ctx, AppTheme theme, bool vertical = false)
    {
        var v = new View(ctx);
        v.SetBackgroundColor(theme.Border);
        v.LayoutParameters = vertical
            ? new LinearLayout.LayoutParams(Hairline(ctx), ViewGroup.LayoutParams.MatchParent)
            : new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, Hairline(ctx));
        return v;
    }

    public sealed record MenuEntry(
        string Label,
        Action? OnClick = null,
        string? Prefix = null,
        bool IsDivider = false,
        IReadOnlyList<MenuEntry>? SubItems = null);

    // ---- Cascading themed menus -------------------------------------------------------------
    // One menu session: the root dropdown plus any cascaded submenu popups. The parent popup stays
    // open while a submenu is shown (desktop behaviour); picking a leaf or tapping outside closes all.
    private sealed class MenuSession
    {
        public readonly List<PopupWindow> Popups = new();
        public readonly List<View> Cards = new();
        public readonly List<View?> HighlightedRows = new();
        public View? TopAnchor;
        public Drawable? TopAnchorBackground;
        public AppTheme Theme = null!;
        public Context Ctx = null!;
        public bool Closing;
    }

    private static MenuSession? _menuSession;

    private const float MenuShadowPadDp = 8f;
    private const float MenuWidthDp = 220f;

    private static void CloseMenuSession()
    {
        var s = _menuSession;
        if (s == null || s.Closing) return;
        s.Closing = true;
        _menuSession = null;
        for (int i = s.Popups.Count - 1; i >= 0; i--)
        {
            try { if (s.Popups[i].IsShowing) s.Popups[i].Dismiss(); } catch { }
        }
        RestoreTopAnchor(s);
    }

    private static void RestoreTopAnchor(MenuSession s)
    {
        if (s.TopAnchor != null)
        {
            s.TopAnchor.Background = s.TopAnchorBackground;
            s.TopAnchor = null;
        }
    }

    private static void CloseSubmenusFrom(MenuSession s, int level)
    {
        for (int i = s.Popups.Count - 1; i >= level; i--)
        {
            var p = s.Popups[i];
            s.Popups.RemoveAt(i);
            s.Cards.RemoveAt(i);
            try { if (p.IsShowing) p.Dismiss(); } catch { }
        }
        for (int i = s.HighlightedRows.Count - 1; i >= level - 1 && i >= 0; i--)
        {
            var row = s.HighlightedRows[i];
            if (row != null) row.Background = MakeFlatPressable(s.Ctx, s.Theme.AccentSoft, 4f);
            s.HighlightedRows.RemoveAt(i);
        }
    }

    private static Drawable MakeMenuRowHighlight(Context ctx, AppTheme theme)
    {
        var g = new GradientDrawable();
        g.SetColor(theme.AccentSoft);
        g.SetCornerRadius(Dp(ctx, 4));
        return g;
    }

    /// <summary>Builds the rounded card + shadow gutter shared by menus and submenus.</summary>
    private static (FrameLayout Outer, LinearLayout List, int ShadowPad) BuildMenuCard(Context ctx, AppTheme theme)
    {
        int shadowPad = Dp(ctx, MenuShadowPadDp);
        var card = new LinearLayout(ctx) { Orientation = Orientation.Vertical };
        var bg = new GradientDrawable();
        bg.SetColor(theme.Surface);
        bg.SetStroke(Hairline(ctx), theme.Border);
        bg.SetCornerRadius(Dp(ctx, 6));
        card.Background = bg;
        card.SetPadding(Dp(ctx, 3), Dp(ctx, 3), Dp(ctx, 3), Dp(ctx, 3));
        card.Elevation = Dp(ctx, 8);
        card.OutlineProvider = ViewOutlineProvider.Background;
        card.ClipToOutline = true;

        var scroll = new ScrollView(ctx);
        var list = new LinearLayout(ctx) { Orientation = Orientation.Vertical };
        scroll.AddView(list);
        card.AddView(scroll, new LinearLayout.LayoutParams(Dp(ctx, MenuWidthDp), ViewGroup.LayoutParams.WrapContent));

        var outer = new FrameLayout(ctx);
        outer.SetPadding(shadowPad, shadowPad, shadowPad, shadowPad);
        outer.SetClipChildren(false);
        outer.SetClipToPadding(false);
        outer.AddView(card, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent));
        return (outer, list, shadowPad);
    }

    public static void ShowThemedMenu(Context ctx, View anchor, AppTheme theme, IReadOnlyList<MenuEntry> items)
    {
        CloseMenuSession();
        var s = new MenuSession { Ctx = ctx, Theme = theme };
        _menuSession = s;

        // Keep the top-level menu-bar item highlighted for as long as its menu (or a submenu) is open.
        s.TopAnchor = anchor;
        s.TopAnchorBackground = anchor.Background;
        anchor.Background = MakeMenuRowHighlight(ctx, theme);

        var popup = BuildMenuLevel(s, 0, items);
        s.Popups.Add(popup.Popup);
        s.Cards.Add(popup.Card);
        popup.Popup.ShowAsDropDown(anchor, -popup.ShadowPad, -popup.ShadowPad + Dp(ctx, 1));
    }

    private sealed record BuiltMenu(PopupWindow Popup, View Card, int ShadowPad, int OuterW, int OuterH);

    private static BuiltMenu BuildMenuLevel(MenuSession s, int level, IReadOnlyList<MenuEntry> items)
    {
        var ctx = s.Ctx;
        var theme = s.Theme;
        var (outer, list, shadowPad) = BuildMenuCard(ctx, theme);
        var card = outer.GetChildAt(0)!;

        bool isRoot = level == 0;
        int outerW = Dp(ctx, MenuWidthDp + 6) + shadowPad * 2;
        var popup = new PopupWindow(outer, outerW, ViewGroup.LayoutParams.WrapContent, isRoot)
        {
            OutsideTouchable = true,
            Elevation = Dp(ctx, 8),
            ClippingEnabled = false
        };
        popup.SetBackgroundDrawable(new ColorDrawable(Color.Transparent));
        if (!isRoot)
        {
            popup.Touchable = true;
            popup.Focusable = false;
        }

        popup.DismissEvent += (_, __) =>
        {
            if (s.Closing) return;
            if (level == 0)
            {
                // Root dismissed (outside tap / Back): close everything and clear the top-level highlight.
                if (ReferenceEquals(_menuSession, s)) CloseMenuSession();
            }
            else if (s.Popups.Contains(popup))
            {
                CloseSubmenusFrom(s, level);
            }
        };

        foreach (var entry in items)
        {
            if (entry.IsDivider)
            {
                var div = new View(ctx);
                div.SetBackgroundColor(theme.Border);
                var dlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, Hairline(ctx));
                dlp.SetMargins(Dp(ctx, 8), Dp(ctx, 3), Dp(ctx, 8), Dp(ctx, 3));
                list.AddView(div, dlp);
                continue;
            }

            var row = new LinearLayout(ctx)
            {
                Orientation = Orientation.Horizontal,
                Clickable = true,
                Background = MakeFlatPressable(ctx, theme.AccentSoft, 4f)
            };
            row.SetGravity(GravityFlags.CenterVertical);
            row.SetPadding(Dp(ctx, 8), Dp(ctx, 4), Dp(ctx, 8), Dp(ctx, 4));

            var prefixTv = Compact(new TextView(ctx)
            {
                Text = entry.Prefix ?? "",
                Gravity = GravityFlags.Center
            });
            prefixTv.SetTextSize(ComplexUnitType.Sp, 11f);
            prefixTv.SetTextColor(theme.Accent);
            row.AddView(prefixTv, new LinearLayout.LayoutParams(Dp(ctx, 16), ViewGroup.LayoutParams.WrapContent));

            var lbl = Compact(new TextView(ctx) { Text = entry.Label });
            lbl.SetTextSize(ComplexUnitType.Sp, 12f);
            lbl.SetTextColor(theme.Text);
            lbl.SetSingleLine(true);
            lbl.SetPadding(Dp(ctx, 4), 0, 0, 0);
            row.AddView(lbl, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));

            if (entry.SubItems != null)
            {
                var arrow = Compact(new TextView(ctx) { Text = "▸" });
                arrow.SetTextSize(ComplexUnitType.Sp, 11f);
                arrow.SetTextColor(theme.TextMuted);
                arrow.SetPadding(Dp(ctx, 6), 0, Dp(ctx, 2), 0);
                row.AddView(arrow);
            }

            var captured = entry;
            var capturedRow = row;
            row.Click += (_, __) =>
            {
                if (s.Closing || !ReferenceEquals(_menuSession, s)) return;
                if (captured.SubItems != null)
                {
                    // Keep this level open; replace any submenu already opened from this level.
                    CloseSubmenusFrom(s, level + 1);
                    capturedRow.Background = MakeMenuRowHighlight(ctx, theme);
                    while (s.HighlightedRows.Count < level) s.HighlightedRows.Add(null);
                    if (s.HighlightedRows.Count == level) s.HighlightedRows.Add(capturedRow);
                    else s.HighlightedRows[level] = capturedRow;
                    OpenSubmenu(s, level + 1, captured.SubItems, capturedRow, card);
                }
                else
                {
                    var action = captured.OnClick;
                    CloseMenuSession();
                    action?.Invoke();
                }
            };

            list.AddView(row, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));
        }

        int maxH = (int)((ctx.Resources?.DisplayMetrics?.HeightPixels ?? 1200) * 0.70f);
        outer.Measure(
            View.MeasureSpec.MakeMeasureSpec(outerW, MeasureSpecMode.Exactly),
            View.MeasureSpec.MakeMeasureSpec(maxH, MeasureSpecMode.AtMost));
        int outerH = outer.MeasuredHeight;
        if (outerH >= maxH)
        {
            popup.Height = maxH;
            outerH = maxH;
        }
        return new BuiltMenu(popup, card, shadowPad, outerW, outerH);
    }

    private static void OpenSubmenu(MenuSession s, int level, IReadOnlyList<MenuEntry> items, View parentRow, View parentCard)
    {
        var ctx = s.Ctx;
        var built = BuildMenuLevel(s, level, items);
        var dm = ctx.Resources!.DisplayMetrics!;
        int screenW = dm.WidthPixels, screenH = dm.HeightPixels;

        int[] cardLoc = new int[2];
        parentCard.GetLocationOnScreen(cardLoc);
        int[] rowLoc = new int[2];
        parentRow.GetLocationOnScreen(rowLoc);

        int shadowPad = built.ShadowPad;
        int cardW = built.OuterW - shadowPad * 2;
        int overlap = Dp(ctx, 3);

        // Prefer the right side of the parent card; flip to the left when it would not fit.
        int cardX = cardLoc[0] + parentCard.Width - overlap;
        if (cardX + cardW > screenW - Dp(ctx, 2))
            cardX = cardLoc[0] - cardW + overlap;
        cardX = Math.Clamp(cardX, Dp(ctx, 2), Math.Max(Dp(ctx, 2), screenW - cardW - Dp(ctx, 2)));

        int cardY = rowLoc[1] - Dp(ctx, 4);
        int cardH = built.OuterH - shadowPad * 2;
        if (cardY + cardH > screenH - Dp(ctx, 2))
            cardY = screenH - Dp(ctx, 2) - cardH;
        cardY = Math.Max(Dp(ctx, 2), cardY);

        s.Popups.Add(built.Popup);
        s.Cards.Add(built.Card);
        built.Popup.ShowAtLocation(parentRow, GravityFlags.NoGravity | GravityFlags.Left | GravityFlags.Top, cardX - shadowPad, cardY - shadowPad);
    }

    public sealed record DialogAction(string Label, Action<Dialog> OnClick, bool IsAccent = false);

    public static Dialog ShowThemedDialog(
        Activity activity,
        AppTheme theme,
        string? title,
        View body,
        IReadOnlyList<DialogAction> actions,
        bool cancelable = true,
        Action? onCancel = null)
    {
        var dlg = new Dialog(activity);
        dlg.RequestWindowFeature((int)WindowFeatures.NoTitle);
        dlg.SetCancelable(cancelable);
        if (onCancel != null) dlg.CancelEvent += (_, __) => onCancel();

        var card = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        var cardBg = new GradientDrawable();
        cardBg.SetColor(theme.Surface);
        cardBg.SetStroke(Hairline(activity), theme.Border);
        cardBg.SetCornerRadius(Dp(activity, 6));
        card.Background = cardBg;

        if (!string.IsNullOrEmpty(title))
        {
            var header = Compact(new TextView(activity)
            {
                Text = title,
                Typeface = Typeface.DefaultBold
            });
            header.SetTextSize(ComplexUnitType.Sp, 15f);
            header.SetTextColor(theme.Text);
            header.SetPadding(Dp(activity, 14), Dp(activity, 8), Dp(activity, 14), Dp(activity, 7));
            card.AddView(header);
            card.AddView(MakeDivider(activity, theme));
        }

        var bodyWrap = new FrameLayout(activity);
        bodyWrap.SetPadding(Dp(activity, 12), Dp(activity, 8), Dp(activity, 12), Dp(activity, 8));
        bodyWrap.AddView(body);
        card.AddView(bodyWrap, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, 0, 1f));

        if (actions.Count > 0)
        {
            card.AddView(MakeDivider(activity, theme));
            var footer = new LinearLayout(activity) { Orientation = Orientation.Horizontal };
            footer.SetGravity(GravityFlags.End | GravityFlags.CenterVertical);
            footer.SetPadding(Dp(activity, 10), Dp(activity, 6), Dp(activity, 10), Dp(activity, 6));

            foreach (var act in actions)
            {
                var btn = Compact(new TextView(activity)
                {
                    Text = act.Label,
                    Clickable = true,
                    Gravity = GravityFlags.Center,
                    Background = MakeBorderedPressable(
                        activity,
                        act.IsAccent ? theme.Accent : theme.SurfaceAlt,
                        act.IsAccent ? theme.AccentSoft : theme.Border,
                        act.IsAccent ? theme.Accent : theme.Border,
                        5f)
                });
                btn.SetTextSize(ComplexUnitType.Sp, 13f);
                btn.SetTextColor(act.IsAccent ? Color.White : theme.Text);
                btn.SetPadding(Dp(activity, 14), Dp(activity, 5), Dp(activity, 14), Dp(activity, 5));
                btn.SetMinWidth(Dp(activity, 64));
                btn.Click += (_, __) => act.OnClick(dlg);
                var lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
                lp.SetMargins(Dp(activity, 6), 0, 0, 0);
                footer.AddView(btn, lp);
            }
            card.AddView(footer);
        }

        CompactTree(card);
        dlg.SetContentView(card);
        if (dlg.Window != null)
        {
            dlg.Window.SetBackgroundDrawable(new ColorDrawable(Color.Transparent));
            int screenW = activity.Resources?.DisplayMetrics?.WidthPixels ?? 1080;
            int dialogW = Math.Min((int)(screenW * 0.92f), Dp(activity, 460));
            dlg.Window.SetLayout(dialogW, ViewGroup.LayoutParams.WrapContent);
        }
        dlg.Show();
        return dlg;
    }

    /// <summary>
    /// Simple flow/wrap ViewGroup for TabsBarMode.Wrapped so tabs wrap onto multiple rows cleanly.
    /// </summary>
    public sealed class WrapRowLayout : ViewGroup
    {
        public WrapRowLayout(Context context) : base(context) { }

        protected override void OnMeasure(int widthMeasureSpec, int heightMeasureSpec)
        {
            int maxW = MeasureSpec.GetSize(widthMeasureSpec);
            int curX = PaddingLeft, curY = PaddingTop, rowH = 0;
            int childSpecW = MeasureSpec.MakeMeasureSpec(Math.Max(0, maxW - PaddingLeft - PaddingRight), MeasureSpecMode.AtMost);
            int childSpecH = MeasureSpec.MakeMeasureSpec(0, MeasureSpecMode.Unspecified);

            for (int i = 0; i < ChildCount; i++)
            {
                var c = GetChildAt(i);
                if (c == null || c.Visibility == ViewStates.Gone) continue;
                c.Measure(childSpecW, childSpecH);
                int cw = c.MeasuredWidth;
                int ch = c.MeasuredHeight;
                if (curX + cw + PaddingRight > maxW && curX > PaddingLeft)
                {
                    curX = PaddingLeft;
                    curY += rowH;
                    rowH = 0;
                }
                curX += cw;
                if (ch > rowH) rowH = ch;
            }
            SetMeasuredDimension(maxW, curY + rowH + PaddingBottom);
        }

        protected override void OnLayout(bool changed, int l, int t, int r, int b)
        {
            int maxW = r - l;
            int curX = PaddingLeft, curY = PaddingTop, rowH = 0;
            for (int i = 0; i < ChildCount; i++)
            {
                var c = GetChildAt(i);
                if (c == null || c.Visibility == ViewStates.Gone) continue;
                int cw = c.MeasuredWidth;
                int ch = c.MeasuredHeight;
                if (curX + cw + PaddingRight > maxW && curX > PaddingLeft)
                {
                    curX = PaddingLeft;
                    curY += rowH;
                    rowH = 0;
                }
                c.Layout(curX, curY, curX + cw, curY + ch);
                curX += cw;
                if (ch > rowH) rowH = ch;
            }
        }
    }
}
