using Android.Content;
using Android.Graphics;
using Android.Util;
using Android.Views;
using Android.Widget;
using RoslynRust.Android.Models;

namespace RoslynRust.Android.Views;

/// <summary>
/// Compact scrollable programming key bar sitting cleanly above the Android soft keyboard,
/// with Cascadia Code typography and themed pressed states.
/// </summary>
public sealed class VirtualKeyboardBar : LinearLayout
{
    private readonly View _topBorder;
    private readonly HorizontalScrollView _scroll;
    private readonly LinearLayout _strip;
    private readonly List<TextView> _buttons = new();
    private AppTheme _theme = AppTheme.All[0];

    public event Action<string>? InsertSnippet;
    public event Action<int, int>? MoveCursor;
    public event Action<bool>? HomeEnd;
    public event Action? TriggerIntelliSense;

    private static readonly (string Label, string Action, string Payload)[] Keys =
    {
        ("Tab", "ins", "\t"),
        ("⚡", "intelli", ""),
        ("{", "ins", "{"),
        ("}", "ins", "}"),
        ("(", "ins", "("),
        (")", "ins", ")"),
        ("[", "ins", "["),
        ("]", "ins", "]"),
        (";", "ins", ";"),
        (".", "ins", "."),
        ("\"", "ins", "\""),
        ("'", "ins", "'"),
        ("=", "ins", "="),
        ("=>", "ins", "=> "),
        ("<", "ins", "<"),
        (">", "ins", ">"),
        ("+", "ins", "+"),
        ("-", "ins", "-"),
        ("*", "ins", "*"),
        ("/", "ins", "/"),
        ("\\", "ins", "\\"),
        ("_", "ins", "_"),
        ("!", "ins", "!"),
        ("&", "ins", "&"),
        ("|", "ins", "|"),
        ("$", "ins", "$"),
        ("@", "ins", "@"),
        ("←", "left", ""),
        ("→", "right", ""),
        ("↑", "up", ""),
        ("↓", "down", ""),
        ("Home", "home", ""),
        ("End", "end", ""),
    };

    public VirtualKeyboardBar(Context context) : base(context)
    {
        Orientation = Orientation.Vertical;
        var font = ThemedUi.GetCodeTypeface(context);

        _topBorder = new View(context);
        AddView(_topBorder, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ThemedUi.Hairline(context)));

        _scroll = new HorizontalScrollView(context) { HorizontalScrollBarEnabled = false };
        _strip = new LinearLayout(context) { Orientation = Orientation.Horizontal };
        _strip.SetPadding(ThemedUi.Dp(context, 3), ThemedUi.Dp(context, 3), ThemedUi.Dp(context, 3), ThemedUi.Dp(context, 3));

        int pH = ThemedUi.Dp(context, 8), pV = ThemedUi.Dp(context, 4), minW = ThemedUi.Dp(context, 30), m = ThemedUi.Dp(context, 2);

        foreach (var (label, action, payload) in Keys)
        {
            var btn = ThemedUi.Compact(new TextView(context)
            {
                Text = label,
                Typeface = font,
                Gravity = GravityFlags.Center,
                Clickable = true,
                Focusable = false
            });
            btn.SetTextSize(ComplexUnitType.Sp, 12f);
            btn.SetPadding(pH, pV, pH, pV);
            btn.SetMinWidth(minW);
            btn.Click += (_, __) =>
            {
                switch (action)
                {
                    case "ins": InsertSnippet?.Invoke(payload); break;
                    case "intelli": TriggerIntelliSense?.Invoke(); break;
                    case "left": MoveCursor?.Invoke(0, -1); break;
                    case "right": MoveCursor?.Invoke(0, 1); break;
                    case "up": MoveCursor?.Invoke(-1, 0); break;
                    case "down": MoveCursor?.Invoke(1, 0); break;
                    case "home": HomeEnd?.Invoke(false); break;
                    case "end": HomeEnd?.Invoke(true); break;
                }
            };
            var lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
            lp.SetMargins(m, 0, m, 0);
            _strip.AddView(btn, lp);
            _buttons.Add(btn);
        }

        _scroll.AddView(_strip);
        AddView(_scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));
        ApplyTheme(_theme);
    }

    public void ApplyTheme(AppTheme theme)
    {
        _theme = theme;
        SetBackgroundColor(theme.Surface);
        _topBorder.SetBackgroundColor(theme.Border);
        for (int i = 0; i < _buttons.Count; i++)
        {
            var b = _buttons[i];
            b.Background = ThemedUi.MakeBorderedPressable(Context!, theme.SurfaceAlt, theme.AccentSoft, theme.Border, 3f);
            b.SetTextColor(i == 1 ? theme.IconYellow : theme.Text);
        }
    }
}
