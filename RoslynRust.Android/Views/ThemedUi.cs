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
    // One menu session = ONE full-window, transparent PopupWindow attached to the Activity window.
    // The root dropdown and every cascaded submenu are child views of that single overlay, positioned
    // absolutely. This avoids nesting PopupWindows (a PopupWindow cannot be anchored to a view that
    // lives inside another PopupWindow: WindowManager.BadTokenException -> crash), and because all
    // levels share one window, tapping a submenu never counts as an "outside touch" that would
    // dismiss the parent. The parent popup stays open while a submenu is shown (desktop behaviour);
    // picking a leaf, tapping outside any card, or pressing Back closes everything.
    private sealed class MenuSession
    {
        public PopupWindow? Popup;
        public FrameLayout? Overlay;
        public readonly List<View> Outers = new();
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
        try { if (s.Popup != null && s.Popup.IsShowing) s.Popup.Dismiss(); } catch { }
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
        for (int i = s.Outers.Count - 1; i >= level && i >= 0; i--)
        {
            var outer = s.Outers[i];
            s.Outers.RemoveAt(i);
            if (i < s.Cards.Count) s.Cards.RemoveAt(i);
            try { s.Overlay?.RemoveView(outer); } catch { }
        }
        for (int i = s.HighlightedRows.Count - 1; i >= level - 1 && i >= 0; i--)
        {
            var row = s.HighlightedRows[i];
            if (row != null) row.Background = MakeFlatPressable(s.Ctx, s.Theme.AccentSoft, 4f);
            s.HighlightedRows.RemoveAt(i);
        }
    }

    /// <summary>The Activity window's decor view: a valid application window token for the menu overlay.</summary>
    private static View ActivityTokenView(Context ctx, View fallback)
    {
        Context? c = ctx;
        while (c != null)
        {
            if (c is Activity a && a.Window?.DecorView != null) return a.Window.DecorView;
            c = (c as ContextWrapper)?.BaseContext;
        }
        return fallback.RootView ?? fallback;
    }

    private static bool IsActivityGone(Context ctx)
    {
        Context? c = ctx;
        while (c != null)
        {
            if (c is Activity a) return a.IsFinishing || a.IsDestroyed;
            c = (c as ContextWrapper)?.BaseContext;
        }
        return false;
    }

    /// <summary>Converts a view's on-screen position into coordinates inside the overlay.</summary>
    private static int[] LocationInOverlay(MenuSession s, View v)
    {
        int[] loc = new int[2];
        v.GetLocationOnScreen(loc);
        var overlay = s.Overlay;
        if (overlay != null)
        {
            int[] ov = new int[2];
            overlay.GetLocationOnScreen(ov);
            loc[0] -= ov[0];
            loc[1] -= ov[1];
        }
        return loc;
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
        // Swallow taps on the card (and its shadow gutter) so they don't reach the overlay and close the menu.
        outer.Clickable = true;
        outer.AddView(card, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent));
        return (outer, list, shadowPad);
    }

    public static void ShowThemedMenu(Context ctx, View anchor, AppTheme theme, IReadOnlyList<MenuEntry> items)
    {
        CloseMenuSession();
        if (IsActivityGone(ctx)) return;

        var s = new MenuSession { Ctx = ctx, Theme = theme };
        _menuSession = s;

        // Keep the top-level menu-bar item highlighted for as long as its menu (or a submenu) is open.
        s.TopAnchor = anchor;
        s.TopAnchorBackground = anchor.Background;
        anchor.Background = MakeMenuRowHighlight(ctx, theme);

        var overlay = new FrameLayout(ctx);
        overlay.SetClipChildren(false);
        overlay.SetClipToPadding(false);
        overlay.Clickable = true;
        // A tap anywhere outside the menu cards closes the whole session.
        overlay.Click += (_, __) =>
        {
            if (!s.Closing && ReferenceEquals(_menuSession, s)) CloseMenuSession();
        };
        s.Overlay = overlay;

        var popup = new PopupWindow(overlay, ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.MatchParent, true)
        {
            OutsideTouchable = true,
            ClippingEnabled = false
        };
        popup.SetBackgroundDrawable(new ColorDrawable(Color.Transparent));
        popup.DismissEvent += (_, __) =>
        {
            // Back button / external dismiss: clear the session and the top-level highlight.
            if (s.Closing) return;
            s.Closing = true;
            if (ReferenceEquals(_menuSession, s)) _menuSession = null;
            RestoreTopAnchor(s);
        };
        s.Popup = popup;

        var built = BuildMenuLevel(s, 0, items);
        built.Outer.Visibility = ViewStates.Invisible; // shown once positioned
        s.Outers.Add(built.Outer);
        s.Cards.Add(built.Card);
        overlay.AddView(built.Outer, new FrameLayout.LayoutParams(built.OuterW, built.OuterH));

        try
        {
            popup.ShowAtLocation(ActivityTokenView(ctx, anchor), GravityFlags.NoGravity | GravityFlags.Left | GravityFlags.Top, 0, 0);
        }
        catch
        {
            CloseMenuSession();
            return;
        }

        void PlaceRoot()
        {
            if (s.Closing || !ReferenceEquals(_menuSession, s)) return;
            PositionRoot(s, built, anchor);
            built.Outer.Visibility = ViewStates.Visible;
        }
        if (overlay.IsLaidOut) PlaceRoot();
        else overlay.Post(PlaceRoot);
    }

    /// <summary>Places the root dropdown exactly where ShowAsDropDown(anchor, -shadowPad, -shadowPad + 1dp) put it.</summary>
    private static void PositionRoot(MenuSession s, BuiltMenu built, View anchor)
    {
        var ctx = s.Ctx;
        int shadowPad = built.ShadowPad;
        int[] a = LocationInOverlay(s, anchor);
        int overlayW = s.Overlay?.Width ?? (ctx.Resources?.DisplayMetrics?.WidthPixels ?? 1080);
        int overlayH = s.Overlay?.Height ?? (ctx.Resources?.DisplayMetrics?.HeightPixels ?? 1920);

        int x = a[0] - shadowPad;
        int y = a[1] + anchor.Height - shadowPad + Dp(ctx, 1);
        // Not enough room below: drop the menu above the anchor instead (ShowAsDropDown behaviour).
        if (y + built.OuterH > overlayH && a[1] - built.OuterH + shadowPad >= 0)
            y = a[1] - built.OuterH + shadowPad;

        x = Math.Clamp(x, 0, Math.Max(0, overlayW - built.OuterW));
        y = Math.Clamp(y, 0, Math.Max(0, overlayH - built.OuterH));
        PlaceOuter(built.Outer, x, y);
    }

    private static void PlaceOuter(View outer, int x, int y)
    {
        var lp = outer.LayoutParameters as FrameLayout.LayoutParams ?? new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
        lp.Gravity = GravityFlags.Left | GravityFlags.Top;
        lp.LeftMargin = x;
        lp.TopMargin = y;
        outer.LayoutParameters = lp;
    }

    private sealed record BuiltMenu(FrameLayout Outer, View Card, int ShadowPad, int OuterW, int OuterH);

    private static BuiltMenu BuildMenuLevel(MenuSession s, int level, IReadOnlyList<MenuEntry> items)
    {
        var ctx = s.Ctx;
        var theme = s.Theme;
        var (outer, list, shadowPad) = BuildMenuCard(ctx, theme);
        var card = outer.GetChildAt(0)!;

        int outerW = Dp(ctx, MenuWidthDp + 6) + shadowPad * 2;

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
        int outerH = Math.Min(outer.MeasuredHeight, maxH);
        return new BuiltMenu(outer, card, shadowPad, outerW, outerH);
    }

    private static void OpenSubmenu(MenuSession s, int level, IReadOnlyList<MenuEntry> items, View parentRow, View parentCard)
    {
        var ctx = s.Ctx;
        var overlay = s.Overlay;
        if (overlay == null) return;
        var built = BuildMenuLevel(s, level, items);

        int overlayW = overlay.Width > 0 ? overlay.Width : (ctx.Resources?.DisplayMetrics?.WidthPixels ?? 1080);
        int overlayH = overlay.Height > 0 ? overlay.Height : (ctx.Resources?.DisplayMetrics?.HeightPixels ?? 1920);

        int[] cardLoc = LocationInOverlay(s, parentCard);
        int[] rowLoc = LocationInOverlay(s, parentRow);

        int shadowPad = built.ShadowPad;
        int cardW = built.OuterW - shadowPad * 2;
        int overlap = Dp(ctx, 3);

        // Prefer the right side of the parent card; flip to the left when it would not fit.
        int cardX = cardLoc[0] + parentCard.Width - overlap;
        if (cardX + cardW > overlayW - Dp(ctx, 2))
            cardX = cardLoc[0] - cardW + overlap;
        cardX = Math.Clamp(cardX, Dp(ctx, 2), Math.Max(Dp(ctx, 2), overlayW - cardW - Dp(ctx, 2)));

        int cardY = rowLoc[1] - Dp(ctx, 4);
        int cardH = built.OuterH - shadowPad * 2;
        if (cardY + cardH > overlayH - Dp(ctx, 2))
            cardY = overlayH - Dp(ctx, 2) - cardH;
        cardY = Math.Max(Dp(ctx, 2), cardY);

        s.Outers.Add(built.Outer);
        s.Cards.Add(built.Card);
        var lp = new FrameLayout.LayoutParams(built.OuterW, built.OuterH) { Gravity = GravityFlags.Left | GravityFlags.Top };
        lp.LeftMargin = cardX - shadowPad;
        lp.TopMargin = cardY - shadowPad;
        overlay.AddView(built.Outer, lp);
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
