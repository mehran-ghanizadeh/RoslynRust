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

    public static View MakeDivider(Context ctx, AppTheme theme, bool vertical = false)
    {
        var v = new View(ctx);
        v.SetBackgroundColor(theme.Border);
        v.LayoutParameters = vertical
            ? new LinearLayout.LayoutParams(Math.Max(1, Dp(ctx, 1)), ViewGroup.LayoutParams.MatchParent)
            : new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, Math.Max(1, Dp(ctx, 1)));
        return v;
    }

    public sealed record MenuEntry(
        string Label,
        Action? OnClick = null,
        string? Prefix = null,
        bool IsDivider = false,
        IReadOnlyList<MenuEntry>? SubItems = null);

    public static void ShowThemedMenu(Context ctx, View anchor, AppTheme theme, IReadOnlyList<MenuEntry> items)
    {
        var card = new LinearLayout(ctx) { Orientation = Orientation.Vertical };
        var bg = new GradientDrawable();
        bg.SetColor(theme.Surface);
        bg.SetStroke(Math.Max(1, Dp(ctx, 1)), theme.Border);
        bg.SetCornerRadius(Dp(ctx, 6));
        card.Background = bg;
        card.SetPadding(0, Dp(ctx, 4), 0, Dp(ctx, 4));
        card.Elevation = Dp(ctx, 8);

        var scroll = new ScrollView(ctx);
        var list = new LinearLayout(ctx) { Orientation = Orientation.Vertical };
        scroll.AddView(list);
        card.AddView(scroll, new LinearLayout.LayoutParams(Dp(ctx, 232), ViewGroup.LayoutParams.WrapContent));

        var popup = new PopupWindow(card, Dp(ctx, 234), ViewGroup.LayoutParams.WrapContent, true)
        {
            OutsideTouchable = true,
            Elevation = Dp(ctx, 8)
        };
        popup.SetBackgroundDrawable(new ColorDrawable(Color.Transparent));

        foreach (var entry in items)
        {
            if (entry.IsDivider)
            {
                var div = new View(ctx);
                div.SetBackgroundColor(theme.Border);
                var dlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, Math.Max(1, Dp(ctx, 1)));
                dlp.SetMargins(Dp(ctx, 8), Dp(ctx, 3), Dp(ctx, 8), Dp(ctx, 3));
                list.AddView(div, dlp);
                continue;
            }

            var row = new LinearLayout(ctx)
            {
                Orientation = Orientation.Horizontal,
                Clickable = true,
                Background = MakeFlatPressable(ctx, theme.AccentSoft, 3f)
            };
            row.SetGravity(GravityFlags.CenterVertical);
            row.SetPadding(Dp(ctx, 10), Dp(ctx, 8), Dp(ctx, 10), Dp(ctx, 8));

            var prefixTv = new TextView(ctx)
            {
                Text = entry.Prefix ?? "",
                Gravity = GravityFlags.Center
            };
            prefixTv.SetTextSize(ComplexUnitType.Sp, 12f);
            prefixTv.SetTextColor(theme.Accent);
            row.AddView(prefixTv, new LinearLayout.LayoutParams(Dp(ctx, 18), ViewGroup.LayoutParams.WrapContent));

            var lbl = new TextView(ctx) { Text = entry.Label };
            lbl.SetTextSize(ComplexUnitType.Sp, 13f);
            lbl.SetTextColor(theme.Text);
            lbl.SetSingleLine(true);
            row.AddView(lbl, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));

            if (entry.SubItems != null)
            {
                var arrow = new TextView(ctx) { Text = "▸" };
                arrow.SetTextSize(ComplexUnitType.Sp, 12f);
                arrow.SetTextColor(theme.TextMuted);
                arrow.SetPadding(Dp(ctx, 6), 0, 0, 0);
                row.AddView(arrow);
            }

            row.Click += (_, __) =>
            {
                popup.Dismiss();
                if (entry.SubItems != null)
                    ShowThemedMenu(ctx, anchor, theme, entry.SubItems);
                else
                    entry.OnClick?.Invoke();
            };

            list.AddView(row, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));
        }

        // Clamp height to 70% of screen height so long menus scroll cleanly
        int maxH = (int)((ctx.Resources?.DisplayMetrics?.HeightPixels ?? 1200) * 0.70f);
        card.Measure(
            View.MeasureSpec.MakeMeasureSpec(Dp(ctx, 234), MeasureSpecMode.Exactly),
            View.MeasureSpec.MakeMeasureSpec(maxH, MeasureSpecMode.AtMost));
        if (card.MeasuredHeight >= maxH)
            popup.Height = maxH;

        popup.ShowAsDropDown(anchor, 0, Dp(ctx, 2));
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
        cardBg.SetStroke(Math.Max(1, Dp(activity, 1)), theme.Border);
        cardBg.SetCornerRadius(Dp(activity, 8));
        card.Background = cardBg;

        if (!string.IsNullOrEmpty(title))
        {
            var header = new TextView(activity)
            {
                Text = title,
                Typeface = Typeface.DefaultBold
            };
            header.SetTextSize(ComplexUnitType.Sp, 15f);
            header.SetTextColor(theme.Text);
            header.SetPadding(Dp(activity, 16), Dp(activity, 12), Dp(activity, 16), Dp(activity, 10));
            card.AddView(header);
            card.AddView(MakeDivider(activity, theme));
        }

        var bodyWrap = new FrameLayout(activity);
        bodyWrap.SetPadding(Dp(activity, 14), Dp(activity, 10), Dp(activity, 14), Dp(activity, 10));
        bodyWrap.AddView(body);
        card.AddView(bodyWrap, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, 0, 1f));

        if (actions.Count > 0)
        {
            card.AddView(MakeDivider(activity, theme));
            var footer = new LinearLayout(activity) { Orientation = Orientation.Horizontal };
            footer.SetGravity(GravityFlags.End | GravityFlags.CenterVertical);
            footer.SetPadding(Dp(activity, 12), Dp(activity, 8), Dp(activity, 12), Dp(activity, 8));

            foreach (var act in actions)
            {
                var btn = new TextView(activity)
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
                };
                btn.SetTextSize(ComplexUnitType.Sp, 13f);
                btn.SetTextColor(act.IsAccent ? Color.White : theme.Text);
                btn.SetPadding(Dp(activity, 14), Dp(activity, 7), Dp(activity, 14), Dp(activity, 7));
                btn.Click += (_, __) => act.OnClick(dlg);
                var lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
                lp.SetMargins(Dp(activity, 6), 0, 0, 0);
                footer.AddView(btn, lp);
            }
            card.AddView(footer);
        }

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
