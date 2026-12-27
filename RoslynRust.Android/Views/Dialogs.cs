using Android.App;
using Android.Content;
using Android.Graphics;
using Android.Graphics.Drawables;
using Android.Text;
using Android.Util;
using Android.Views;
using Android.Widget;
using RoslynRust.Android.Models;
using RoslynRust.Services;
using ClipboardManager = Android.Content.ClipboardManager;

namespace RoslynRust.Android.Views;

/// <summary>
/// 100% custom themed native Android dialogs (zero unstyled system AlertDialog chrome):
/// NuGet Package Browser, Imports and References, categorized Options, About (96dp logo),
/// Go to Line, Create GUID, Unsaved Changes, and interactive Util.Input / MessageBox host prompts.
/// </summary>
public static class Dialogs
{
    public static void ShowNuGetBrowser(
        Activity activity,
        AppTheme theme,
        Action<string, string> onInstallPackage)
    {
        var resolver = new NuGetReferenceResolver();
        var root = new LinearLayout(activity) { Orientation = Orientation.Vertical };

        var searchRow = new LinearLayout(activity) { Orientation = Orientation.Horizontal };
        searchRow.SetGravity(GravityFlags.CenterVertical);
        var queryBox = MakeEditText(activity, theme, "Search NuGet.org (e.g. Newtonsoft.Json)");
        var btnSearch = MakeButton(activity, theme, "Search", accent: true);
        searchRow.AddView(queryBox, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));
        var sLp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
        sLp.SetMargins(Dp(activity, 6), 0, 0, 0);
        searchRow.AddView(btnSearch, sLp);
        root.AddView(searchRow);

        var statusTv = new TextView(activity) { Text = "Enter a package name and tap Search." };
        statusTv.SetTextColor(theme.TextMuted);
        statusTv.SetTextSize(ComplexUnitType.Sp, 12f);
        statusTv.SetPadding(0, Dp(activity, 6), 0, Dp(activity, 6));
        root.AddView(statusTv);

        var resultsStack = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        var scroll = new ScrollView(activity);
        scroll.AddView(resultsStack);
        root.AddView(scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, Dp(activity, 280)));

        var (bytes, files) = NuGetReferenceResolver.CacheStats();
        var cacheRow = new LinearLayout(activity) { Orientation = Orientation.Horizontal };
        cacheRow.SetPadding(0, Dp(activity, 8), 0, 0);
        cacheRow.SetGravity(GravityFlags.CenterVertical);
        var cacheTv = new TextView(activity) { Text = $"Cache: {files} files ({bytes / (1024.0 * 1024.0):F1} MB)" };
        cacheTv.SetTextColor(theme.TextMuted);
        cacheTv.SetTextSize(ComplexUnitType.Sp, 11.5f);
        var btnClearCache = MakeButton(activity, theme, "Clear Cache");
        btnClearCache.Click += (_, __) =>
        {
            NuGetReferenceResolver.ClearCache();
            cacheTv.Text = "Cache: 0 files (0.0 MB)";
            Toast.MakeText(activity, "NuGet cache cleared", ToastLength.Short)?.Show();
        };
        cacheRow.AddView(cacheTv, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));
        cacheRow.AddView(btnClearCache);
        root.AddView(cacheRow);

        btnSearch.Click += async (_, __) =>
        {
            var q = queryBox.Text?.Trim() ?? "";
            if (string.IsNullOrEmpty(q)) return;
            statusTv.Text = "Searching NuGet.org…";
            resultsStack.RemoveAllViews();
            try
            {
                var items = await resolver.SearchAsync(q, 20, CancellationToken.None);
                activity.RunOnUiThread(() =>
                {
                    statusTv.Text = $"{items.Count} packages found";
                    foreach (var pkg in items)
                    {
                        var card = new LinearLayout(activity) { Orientation = Orientation.Vertical };
                        var bg = new GradientDrawable();
                        bg.SetColor(theme.SurfaceAlt);
                        bg.SetStroke(1, theme.Border);
                        bg.SetCornerRadius(Dp(activity, 5));
                        card.Background = bg;
                        card.SetPadding(Dp(activity, 8), Dp(activity, 6), Dp(activity, 8), Dp(activity, 6));

                        var top = new LinearLayout(activity) { Orientation = Orientation.Horizontal };
                        top.SetGravity(GravityFlags.CenterVertical);
                        var title = new TextView(activity)
                        {
                            Text = $"{pkg.Id}  v{pkg.LatestVersion}",
                            Typeface = Typeface.DefaultBold
                        };
                        title.SetTextColor(theme.Text);
                        title.SetTextSize(ComplexUnitType.Sp, 12.5f);
                        var btnInstall = MakeButton(activity, theme, "+ Add", accent: true);
                        btnInstall.Click += (_, __) =>
                        {
                            onInstallPackage(pkg.Id, pkg.LatestVersion);
                            Toast.MakeText(activity, $"Added #r \"nuget: {pkg.Id}, {pkg.LatestVersion}\"", ToastLength.Short)?.Show();
                        };
                        top.AddView(title, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));
                        top.AddView(btnInstall);
                        card.AddView(top);

                        if (!string.IsNullOrWhiteSpace(pkg.Description))
                        {
                            var desc = new TextView(activity) { Text = pkg.Description };
                            desc.SetTextColor(theme.TextMuted);
                            desc.SetTextSize(ComplexUnitType.Sp, 11.5f);
                            desc.SetMaxLines(2);
                            card.AddView(desc);
                        }

                        var lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent);
                        lp.SetMargins(0, Dp(activity, 3), 0, Dp(activity, 3));
                        resultsStack.AddView(card, lp);
                    }
                });
            }
            catch (Exception ex)
            {
                activity.RunOnUiThread(() => statusTv.Text = $"Search failed: {ex.Message}");
            }
        };

        ThemedUi.ShowThemedDialog(activity, theme, "NuGet Package Browser", root, new[]
        {
            new ThemedUi.DialogAction("Close", d => d.Dismiss())
        });
    }

    public static void ShowImportsDialog(
        Activity activity,
        AppTheme theme,
        AppSettings settings,
        Action onChanged)
    {
        var root = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        var font = ThemedUi.GetCodeTypeface(activity);

        var filterBox = MakeEditText(activity, theme, "Filter imports…");
        root.AddView(filterBox);

        var addRow = new LinearLayout(activity) { Orientation = Orientation.Horizontal };
        addRow.SetGravity(GravityFlags.CenterVertical);
        addRow.SetPadding(0, Dp(activity, 6), 0, Dp(activity, 6));
        var addBox = MakeEditText(activity, theme, "Add namespace (e.g. System.Net.Http)");
        var btnAdd = MakeButton(activity, theme, "Add", accent: true);
        addRow.AddView(addBox, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));
        var aLp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
        aLp.SetMargins(Dp(activity, 6), 0, 0, 0);
        addRow.AddView(btnAdd, aLp);
        root.AddView(addRow);

        var listStack = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        var scroll = new ScrollView(activity);
        scroll.AddView(listStack);
        root.AddView(scroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, Dp(activity, 260)));

        void Rebuild()
        {
            listStack.RemoveAllViews();
            var f = filterBox.Text?.Trim() ?? "";
            foreach (var ns in settings.Imports.ToList())
            {
                if (!string.IsNullOrEmpty(f) && !ns.Contains(f, StringComparison.OrdinalIgnoreCase)) continue;
                var row = new LinearLayout(activity) { Orientation = Orientation.Horizontal };
                row.SetGravity(GravityFlags.CenterVertical);
                row.SetPadding(Dp(activity, 6), Dp(activity, 2), Dp(activity, 6), Dp(activity, 2));
                var tv = ThemedUi.Compact(new TextView(activity) { Text = ns, Typeface = font });
                tv.SetTextColor(theme.Text);
                tv.SetTextSize(ComplexUnitType.Sp, 12.5f);
                var rm = ThemedUi.Compact(new TextView(activity)
                {
                    Text = "✕",
                    Clickable = true,
                    Background = ThemedUi.MakeFlatPressable(activity, theme.SurfaceAlt, 4f)
                });
                rm.SetTextColor(theme.IconRed);
                rm.SetPadding(Dp(activity, 10), Dp(activity, 3), Dp(activity, 8), Dp(activity, 3));
                rm.Click += (_, __) => { settings.Imports.Remove(ns); onChanged(); Rebuild(); };
                row.AddView(tv, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));
                row.AddView(rm);
                listStack.AddView(row);
            }
        }

        filterBox.TextChanged += (_, __) => Rebuild();
        btnAdd.Click += (_, __) =>
        {
            var ns = addBox.Text?.Trim() ?? "";
            if (!string.IsNullOrEmpty(ns) && !settings.Imports.Contains(ns, StringComparer.Ordinal))
            {
                settings.Imports.Add(ns);
                addBox.Text = "";
                onChanged();
                Rebuild();
            }
        };
        Rebuild();

        ThemedUi.ShowThemedDialog(activity, theme, "Imports & References", root, new[]
        {
            new ThemedUi.DialogAction("Done", d => d.Dismiss(), IsAccent: true)
        });
    }

    public static void ShowOptionsDialog(
        Activity activity,
        AppTheme theme,
        AppSettings settings,
        Action onApply)
    {
        var root = new LinearLayout(activity) { Orientation = Orientation.Vertical };

        var catBar = new HorizontalScrollView(activity) { HorizontalScrollBarEnabled = false };
        var catRow = new LinearLayout(activity) { Orientation = Orientation.Horizontal };
        catBar.AddView(catRow);
        root.AddView(catBar);
        root.AddView(ThemedUi.MakeDivider(activity, theme));

        var contentBox = new FrameLayout(activity);
        contentBox.SetPadding(0, Dp(activity, 10), 0, Dp(activity, 6));
        root.AddView(contentBox, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, Dp(activity, 270)));

        // Appearance
        var secAppear = new ScrollView(activity);
        var appearList = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        foreach (var t in AppTheme.All)
        {
            var btn = ThemedUi.Compact(new TextView(activity)
            {
                Text = (t.Name == settings.ThemeName ? "●  " : "○  ") + t.Name,
                Clickable = true,
                Background = ThemedUi.MakeFlatPressable(activity, theme.AccentSoft, 4f)
            });
            btn.SetTextColor(theme.Text);
            btn.SetTextSize(ComplexUnitType.Sp, 12.5f);
            btn.SetPadding(Dp(activity, 8), Dp(activity, 4), Dp(activity, 8), Dp(activity, 4));
            btn.Click += (_, __) =>
            {
                settings.ThemeName = t.Name;
                onApply();
                for (int i = 0; i < appearList.ChildCount; i++)
                    if (appearList.GetChildAt(i) is TextView tv)
                        tv.Text = (AppTheme.All[i].Name == settings.ThemeName ? "●  " : "○  ") + AppTheme.All[i].Name;
            };
            appearList.AddView(btn);
        }
        secAppear.AddView(appearList);

        // Fonts
        var secFonts = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        var edFontLbl = new TextView(activity) { Text = $"Editor Font Size: {settings.EditorFontSizeSp:F1} sp" };
        edFontLbl.SetTextColor(theme.Text);
        var edSeek = new SeekBar(activity) { Max = 16, Progress = (int)(settings.EditorFontSizeSp - 10) };
        edSeek.ProgressChanged += (_, e) =>
        {
            settings.EditorFontSizeSp = 10 + e.Progress;
            edFontLbl.Text = $"Editor Font Size: {settings.EditorFontSizeSp:F1} sp";
            onApply();
        };
        var outFontLbl = new TextView(activity) { Text = $"Output Font Size: {settings.OutputFontSizeSp:F1} sp" };
        outFontLbl.SetTextColor(theme.Text);
        outFontLbl.SetPadding(0, Dp(activity, 12), 0, 0);
        var outSeek = new SeekBar(activity) { Max = 14, Progress = (int)(settings.OutputFontSizeSp - 9) };
        outSeek.ProgressChanged += (_, e) =>
        {
            settings.OutputFontSizeSp = 9 + e.Progress;
            outFontLbl.Text = $"Output Font Size: {settings.OutputFontSizeSp:F1} sp";
            onApply();
        };
        secFonts.AddView(edFontLbl);
        secFonts.AddView(edSeek);
        secFonts.AddView(outFontLbl);
        secFonts.AddView(outSeek);

        // Editor
        var secEditor = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        secEditor.AddView(MakeSwitch(activity, theme, "Show Line Numbers", settings.ShowLineNumbers, v => { settings.ShowLineNumbers = v; onApply(); }));
        secEditor.AddView(MakeSwitch(activity, theme, "Word Wrap", settings.WordWrap, v => { settings.WordWrap = v; onApply(); }));
        secEditor.AddView(MakeSwitch(activity, theme, "Show Virtual Keyboard Bar", settings.ShowVirtualKeyboard, v => { settings.ShowVirtualKeyboard = v; onApply(); }));
        var tabLbl = new TextView(activity) { Text = $"Tab Size: {settings.TabSize} spaces" };
        tabLbl.SetTextColor(theme.Text);
        tabLbl.SetPadding(0, Dp(activity, 10), 0, 0);
        var tabSeek = new SeekBar(activity) { Max = 6, Progress = settings.TabSize - 2 };
        tabSeek.ProgressChanged += (_, e) => { settings.TabSize = e.Progress + 2; tabLbl.Text = $"Tab Size: {settings.TabSize} spaces"; onApply(); };
        secEditor.AddView(tabLbl);
        secEditor.AddView(tabSeek);

        // Layout
        var secLayout = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        secLayout.AddView(MakeSwitch(activity, theme, "Show Input/Output Pane", settings.ShowOutputPane, v => { settings.ShowOutputPane = v; onApply(); }));
        secLayout.AddView(MakeSwitch(activity, theme, "Full Screen", settings.FullScreen, v => { settings.FullScreen = v; onApply(); }));
        var dockLbl = new TextView(activity) { Text = "Input/Output Dock Position:" };
        dockLbl.SetTextColor(theme.TextMuted);
        dockLbl.SetPadding(0, Dp(activity, 8), 0, Dp(activity, 4));
        secLayout.AddView(dockLbl);
        var rg = new RadioGroup(activity);
        foreach (var mode in new[] { (IoDockMode.Sensor, "According to Sensor"), (IoDockMode.Bottom, "Bottom"), (IoDockMode.Right, "Right side") })
        {
            var rb = ThemedUi.Compact(new RadioButton(activity) { Text = mode.Item2, Checked = settings.IoDock == mode.Item1 });
            rb.SetTextSize(ComplexUnitType.Sp, 12.5f);
            rb.SetTextColor(theme.Text);
            rb.Click += (_, __) => { settings.IoDock = mode.Item1; onApply(); };
            rg.AddView(rb);
        }
        secLayout.AddView(rg);

        // NuGet
        var secNuget = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        var (b, f) = NuGetReferenceResolver.CacheStats();
        var nStat = new TextView(activity) { Text = $"Local NuGet cache: {f} files ({b / (1024.0 * 1024.0):F1} MB)" };
        nStat.SetTextColor(theme.Text);
        nStat.SetPadding(0, 0, 0, Dp(activity, 10));
        var btnClr = MakeButton(activity, theme, "Clean Package Cache");
        btnClr.Click += (_, __) =>
        {
            NuGetReferenceResolver.ClearCache();
            nStat.Text = "Local NuGet cache: 0 files (0.0 MB)";
        };
        secNuget.AddView(nStat);
        secNuget.AddView(btnClr);

        var sections = new (string Name, View View)[]
        {
            ("Appearance", secAppear),
            ("Fonts", secFonts),
            ("Editor", secEditor),
            ("Layout", secLayout),
            ("NuGet", secNuget)
        };

        var tabButtons = new List<TextView>();
        void SelectSection(int idx)
        {
            contentBox.RemoveAllViews();
            contentBox.AddView(sections[idx].View);
            for (int i = 0; i < tabButtons.Count; i++)
            {
                tabButtons[i].SetTextColor(i == idx ? theme.Accent : theme.TextMuted);
                tabButtons[i].SetTypeface(null, i == idx ? TypefaceStyle.Bold : TypefaceStyle.Normal);
            }
        }

        for (int i = 0; i < sections.Length; i++)
        {
            int idx = i;
            var tb = ThemedUi.Compact(new TextView(activity) { Text = sections[i].Name, Clickable = true });
            tb.SetTextSize(ComplexUnitType.Sp, 12.5f);
            tb.SetPadding(Dp(activity, 9), Dp(activity, 4), Dp(activity, 9), Dp(activity, 4));
            tb.Click += (_, __) => SelectSection(idx);
            catRow.AddView(tb);
            tabButtons.Add(tb);
        }
        SelectSection(0);

        ThemedUi.ShowThemedDialog(activity, theme, "Options", root, new[]
        {
            new ThemedUi.DialogAction("Reset Defaults", d => { settings.ResetDefaults(); onApply(); d.Dismiss(); }),
            new ThemedUi.DialogAction("Done", d => d.Dismiss(), IsAccent: true)
        });
    }

    public static void ShowAboutDialog(Activity activity, AppTheme theme)
    {
        var root = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        root.SetGravity(GravityFlags.CenterHorizontal);
        root.SetPadding(Dp(activity, 10), Dp(activity, 8), Dp(activity, 10), Dp(activity, 6));

        var img = new ImageView(activity);
        img.SetImageResource(Resource.Drawable.icon);
        root.AddView(img, new LinearLayout.LayoutParams(Dp(activity, 96), Dp(activity, 96)));

        var title = new TextView(activity) { Text = "RoslynRust", Typeface = Typeface.DefaultBold };
        title.SetTextColor(theme.Text);
        title.SetTextSize(ComplexUnitType.Sp, 18f);
        title.SetPadding(0, Dp(activity, 10), 0, Dp(activity, 2));
        root.AddView(title);

        var sub = new TextView(activity)
        {
            Text = $"Version 1.0.0  •  .NET {Environment.Version.Major}.{Environment.Version.Minor} for Android\nNative Android UI • Roslyn C# Scripting • LINQPad-style .Dump() • On-device NuGet • Interactive Debugger",
            Gravity = GravityFlags.CenterHorizontal
        };
        sub.SetTextColor(theme.TextMuted);
        sub.SetTextSize(ComplexUnitType.Sp, 12.5f);
        sub.SetPadding(0, Dp(activity, 4), 0, Dp(activity, 4));
        root.AddView(sub);

        ThemedUi.ShowThemedDialog(activity, theme, "About RoslynRust", root, new[]
        {
            new ThemedUi.DialogAction("OK", d => d.Dismiss(), IsAccent: true)
        });
    }

    public static void ShowGoToLineDialog(Activity activity, AppTheme theme, Action<int> onLine)
    {
        var root = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        var et = MakeEditText(activity, theme, "Line number (1-based)");
        et.InputType = InputTypes.ClassNumber;
        root.AddView(et);

        ThemedUi.ShowThemedDialog(activity, theme, "Go to Line", root, new[]
        {
            new ThemedUi.DialogAction("Cancel", d => d.Dismiss()),
            new ThemedUi.DialogAction("Go", d =>
            {
                if (int.TryParse(et.Text?.Trim(), out int line) && line >= 1) onLine(line);
                d.Dismiss();
            }, IsAccent: true)
        });
    }

    public static void ShowCreateGuidDialog(Activity activity, AppTheme theme, Action<string> onInsert)
    {
        var root = new LinearLayout(activity) { Orientation = Orientation.Vertical };
        string current = Guid.NewGuid().ToString("D");
        var tv = new TextView(activity) { Text = current, Typeface = ThemedUi.GetCodeTypeface(activity) };
        tv.SetTextColor(theme.Accent);
        tv.SetTextSize(ComplexUnitType.Sp, 14f);
        tv.SetPadding(0, Dp(activity, 4), 0, Dp(activity, 10));
        tv.SetTextIsSelectable(true);
        root.AddView(tv);

        var btnNew = MakeButton(activity, theme, "Generate New");
        btnNew.Click += (_, __) => { current = Guid.NewGuid().ToString("D"); tv.Text = current; };
        root.AddView(btnNew);

        ThemedUi.ShowThemedDialog(activity, theme, "Create GUID", root, new[]
        {
            new ThemedUi.DialogAction("Close", d => d.Dismiss()),
            new ThemedUi.DialogAction("Copy", d =>
            {
                var cm = activity.GetSystemService(Context.ClipboardService) as ClipboardManager;
                if (cm != null) cm.PrimaryClip = ClipData.NewPlainText("GUID", current);
                Toast.MakeText(activity, "GUID copied", ToastLength.Short)?.Show();
                d.Dismiss();
            }),
            new ThemedUi.DialogAction("Insert", d => { onInsert(current); d.Dismiss(); }, IsAccent: true)
        });
    }

    public static void ShowConfirmUnsavedDialog(
        Activity activity,
        AppTheme theme,
        string tabTitle,
        Action onSave,
        Action onDontSave)
    {
        var msg = new TextView(activity) { Text = $"Save changes to {tabTitle} before closing?" };
        msg.SetTextColor(theme.Text);
        msg.SetTextSize(ComplexUnitType.Sp, 13.5f);
        ThemedUi.ShowThemedDialog(activity, theme, "Unsaved Changes", msg, new[]
        {
            new ThemedUi.DialogAction("Cancel", d => d.Dismiss()),
            new ThemedUi.DialogAction("Don't Save", d => { d.Dismiss(); onDontSave(); }),
            new ThemedUi.DialogAction("Save", d => { d.Dismiss(); onSave(); }, IsAccent: true)
        });
    }

    public static void ShowInfoDialog(Activity activity, AppTheme theme, string title, string message)
    {
        var scroll = new ScrollView(activity);
        var tv = new TextView(activity)
        {
            Text = message,
            Typeface = ThemedUi.GetCodeTypeface(activity)
        };
        tv.SetTextColor(theme.Text);
        tv.SetTextSize(ComplexUnitType.Sp, 12.5f);
        tv.SetTextIsSelectable(true);
        scroll.AddView(tv);

        ThemedUi.ShowThemedDialog(activity, theme, title, scroll, new[]
        {
            new ThemedUi.DialogAction("OK", d => d.Dismiss(), IsAccent: true)
        });
    }

    public static Dictionary<string, object?> ShowScriptInputDialogBlocking(
        Activity activity,
        AppTheme theme,
        Dictionary<string, object?> req)
    {
        var tcs = new TaskCompletionSource<Dictionary<string, object?>>();
        activity.RunOnUiThread(() =>
        {
            string type = req.TryGetValue("type", out var tObj) ? tObj?.ToString() ?? "string" : "string";
            string title = req.TryGetValue("title", out var tiObj) && tiObj != null ? tiObj.ToString()! : "RoslynRust";
            string prompt = req.TryGetValue("prompt", out var pObj) && pObj != null ? pObj.ToString()! : "";
            string defVal = req.TryGetValue("default", out var dObj) && dObj != null ? dObj.ToString()! : "";
            string buttons = req.TryGetValue("buttons", out var bObj) && bObj != null ? bObj.ToString()! : "OKCancel";

            var root = new LinearLayout(activity) { Orientation = Orientation.Vertical };
            if (!string.IsNullOrEmpty(prompt))
            {
                var tv = new TextView(activity) { Text = prompt };
                tv.SetTextColor(theme.Text);
                tv.SetTextSize(ComplexUnitType.Sp, 13.5f);
                tv.SetPadding(0, 0, 0, Dp(activity, 8));
                root.AddView(tv);
            }

            EditText? input = null;
            CheckBox? check = null;
            if (type == "bool")
            {
                check = new CheckBox(activity)
                {
                    Text = "True",
                    Checked = bool.TryParse(defVal, out var b) && b
                };
                check.SetTextColor(theme.Text);
                root.AddView(check);
            }
            else if (type != "message")
            {
                input = MakeEditText(activity, theme, "");
                input.Text = defVal;
                if (type == "text")
                {
                    input.SetSingleLine(false);
                    input.SetMinLines(4);
                    input.Gravity = GravityFlags.Top | GravityFlags.Start;
                }
                else if (type is "int" or "long" or "byte")
                    input.InputType = InputTypes.ClassNumber | InputTypes.NumberFlagSigned;
                else if (type == "double")
                    input.InputType = InputTypes.ClassNumber | InputTypes.NumberFlagSigned | InputTypes.NumberFlagDecimal;
                root.AddView(input);
            }

            object? ReadVal() => check != null ? check.Checked : (object?)(input?.Text ?? "");

            void Complete(Dialog d, bool ok, string btnName)
            {
                d.Dismiss();
                tcs.TrySetResult(new Dictionary<string, object?> { ["ok"] = ok, ["button"] = btnName, ["value"] = ReadVal() });
            }

            var actions = buttons switch
            {
                "OK" => new[] { new ThemedUi.DialogAction("OK", d => Complete(d, true, "OK"), IsAccent: true) },
                "YesNo" => new[]
                {
                    new ThemedUi.DialogAction("No", d => Complete(d, false, "No")),
                    new ThemedUi.DialogAction("Yes", d => Complete(d, true, "Yes"), IsAccent: true)
                },
                "YesNoCancel" => new[]
                {
                    new ThemedUi.DialogAction("Cancel", d => Complete(d, false, "Cancel")),
                    new ThemedUi.DialogAction("No", d => Complete(d, false, "No")),
                    new ThemedUi.DialogAction("Yes", d => Complete(d, true, "Yes"), IsAccent: true)
                },
                _ => new[]
                {
                    new ThemedUi.DialogAction("Cancel", d => Complete(d, false, "Cancel")),
                    new ThemedUi.DialogAction("OK", d => Complete(d, true, "OK"), IsAccent: true)
                }
            };

            ThemedUi.ShowThemedDialog(
                activity, theme, title, root, actions, cancelable: true,
                onCancel: () => tcs.TrySetResult(new Dictionary<string, object?> { ["ok"] = false, ["button"] = "None" }));
        });

        return tcs.Task.GetAwaiter().GetResult();
    }

    private static EditText MakeEditText(Context ctx, AppTheme theme, string hint)
    {
        var et = ThemedUi.Compact(new EditText(ctx) { Hint = hint });
        et.SetTextColor(theme.Text);
        et.SetHintTextColor(theme.TextMuted);
        et.SetTextSize(ComplexUnitType.Sp, 13f);
        var bg = new GradientDrawable();
        bg.SetColor(theme.EditorBg);
        bg.SetStroke(ThemedUi.Hairline(ctx), theme.Border);
        bg.SetCornerRadius(Dp(ctx, 5));
        et.Background = bg;
        et.SetPadding(Dp(ctx, 8), Dp(ctx, 5), Dp(ctx, 8), Dp(ctx, 5));
        et.SetMinHeight(Dp(ctx, 30));
        return et;
    }

    private static TextView MakeButton(Context ctx, AppTheme theme, string text, bool accent = false)
    {
        var btn = ThemedUi.Compact(new TextView(ctx)
        {
            Text = text,
            Clickable = true,
            Gravity = GravityFlags.Center,
            Background = ThemedUi.MakeBorderedPressable(
                ctx,
                accent ? theme.Accent : theme.SurfaceAlt,
                accent ? theme.AccentSoft : theme.Border,
                accent ? theme.Accent : theme.Border,
                5f)
        });
        btn.SetTextSize(ComplexUnitType.Sp, 12.5f);
        btn.SetTextColor(accent ? Color.White : theme.Text);
        btn.SetPadding(Dp(ctx, 12), Dp(ctx, 5), Dp(ctx, 12), Dp(ctx, 5));
        return btn;
    }

    private static Switch MakeSwitch(Context ctx, AppTheme theme, string label, bool initial, Action<bool> onChanged)
    {
        var sw = ThemedUi.Compact(new Switch(ctx) { Text = label, Checked = initial });
        sw.SetTextSize(ComplexUnitType.Sp, 12.5f);
        sw.SetTextColor(theme.Text);
        sw.SetPadding(0, Dp(ctx, 3), 0, Dp(ctx, 3));
        sw.CheckedChange += (_, e) => onChanged(e.IsChecked);
        return sw;
    }

    private static int Dp(Context ctx, int dp) => ThemedUi.Dp(ctx, dp);
}
