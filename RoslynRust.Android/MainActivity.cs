using System.Text;
using Android.App;
using Android.Content;
using Android.Content.PM;
using Android.Content.Res;
using Android.Graphics;
using Android.Graphics.Drawables;
using Android.OS;
using Android.Provider;
using Android.Util;
using Android.Views;
using Android.Widget;
using AndroidX.AppCompat.App;
using AndroidX.Core.View;
using RoslynRust.Android.Models;
using RoslynRust.Android.Services;
using RoslynRust.Android.Views;
using RoslynRust.Core;
using RoslynRust.Services;
using Path = System.IO.Path;
using Orientation = Android.Widget.Orientation;
using Environment = System.Environment;
using OperationCanceledException = System.OperationCanceledException;
using ClipboardManager = Android.Content.ClipboardManager;

namespace RoslynRust.Android;

[Activity(
    Label = "RoslynRust",
    Theme = "@style/RoslynRustTheme",
    Icon = "@drawable/icon",
    MainLauncher = true,
    LaunchMode = LaunchMode.SingleTask,
    // Deterministic IME handling: WindowInsetsCompat listener lifts the bottom padding by Max(navBar, ime)
    // so status bar, camera cutout, gesture bar, and soft keyboard never overlap any chrome on Android 15/16.
    WindowSoftInputMode = SoftInput.AdjustNothing | SoftInput.StateHidden,
    ConfigurationChanges = ConfigChanges.Orientation | ConfigChanges.ScreenSize | ConfigChanges.KeyboardHidden | ConfigChanges.UiMode)]
[IntentFilter(
    new[] { Intent.ActionView },
    Categories = new[] { Intent.CategoryDefault, Intent.CategoryBrowsable },
    DataSchemes = new[] { "file", "content" },
    DataHost = "*",
    DataPathPatterns = new[] { @".*\.csx", @".*\..*\.csx", @".*\..*\..*\.csx" })]
public sealed class MainActivity : AppCompatActivity
{
    private const int ReqOpenCsx = 1001;
    private const int ReqSaveCsx = 1002;
    private const int ReqSaveOutput = 1003;
    private const int ReqLoadStdin = 1004;
    private const int ReqExportCsv = 1005;
    private const int ReqExportXlsx = 1006;

    private string _settingsPath = "";
    private AppSettings _settings = new();
    private AppTheme _theme = AppTheme.All[0];

    private RoslynWorkspaceService? _workspace;
    private readonly ScriptExecutionHost _execHost = new();
    private readonly List<OpenTab> _tabs = new();
    private readonly Stack<OpenTab> _closedTabs = new();
    private int _activeTabIdx = -1;
    private int _untitledCounter = 1;
    private int _lastErrCount, _lastWarnCount;
    private byte[]? _pendingExportBytes;
    private string? _pendingExportText;

    // UI chrome
    private LinearLayout _root = null!;
    private HorizontalScrollView _menuScroll = null!;
    private LinearLayout _menuBar = null!;
    private View _divMenu = null!, _divToolbar = null!, _divTabs = null!;
    private HorizontalScrollView _toolbarScroll = null!;
    private LinearLayout _toolbarRow = null!;
    private LinearLayout _tabsOuter = null!;
    private HorizontalScrollView _tabsHScroll = null!;
    private LinearLayout _tabsStrip = null!;
    private ThemedUi.WrapRowLayout _tabsWrap = null!;
    private ImageButton _btnAddTab = null!;
    private LinearLayout _findBar = null!;
    private EditText _findInput = null!;
    private EditText _replaceInput = null!;
    private CheckBox _findMatchCase = null!;
    private LinearLayout _splitContainer = null!;
    private CodeEditorView _editor = null!;
    private FrameLayout _splitter = null!;
    private View _splitterGrip = null!;
    private OutputPaneView _outputPane = null!;
    private VirtualKeyboardBar _vkb = null!;
    private LinearLayout _statusBar = null!;
    private ProgressBar _busyBar = null!;
    private TextView _statusText = null!;
    private TextView _diagSummaryText = null!;
    private TextView _bpSummaryText = null!;
    private TextView _cursorText = null!;
    private TextView _encodingText = null!;

    // Toolbar buttons
    private ImageButton _tbNew = null!, _tbOpen = null!, _tbSave = null!;
    private ImageButton _tbCut = null!, _tbCopy = null!, _tbPaste = null!;
    private ImageButton _tbUndo = null!, _tbRedo = null!, _tbFind = null!, _tbFormat = null!;
    private ImageButton _tbNuget = null!, _tbImports = null!, _tbOptions = null!;
    private ImageButton _tbRun = null!, _tbDebug = null!, _tbContinue = null!, _tbStop = null!;

    private readonly List<TextView> _menuButtons = new();
    private readonly List<View> _toolbarSeps = new();
    private readonly List<ImageButton> _toolbarButtons = new();

    protected override void OnCreate(Bundle? savedInstanceState)
    {
        AndroidX.Core.SplashScreen.SplashScreen.InstallSplashScreen(this);
        base.OnCreate(savedInstanceState);

        SQLitePCL.Batteries_V2.Init();
        ScriptExecutionHost.EnsureNorthwindExtracted(this);

        _settingsPath = Path.Combine(FilesDir!.AbsolutePath, "settings.json");
        _settings = AppSettings.Load(_settingsPath);
        _theme = AppTheme.ByName(_settings.ThemeName);

        BuildUi();
        SetupWindowInsets();
        WireEvents();
        ApplyAllSettings();

        OpenNewTab(BuiltInSamples.StartingSampleName, BuiltInSamples.StartingSample, dirty: false);
        HandleIncomingIntent(Intent);
        InitRoslynAsync();
    }

    protected override void OnNewIntent(Intent? intent)
    {
        base.OnNewIntent(intent);
        HandleIncomingIntent(intent);
    }

    public override void OnConfigurationChanged(Configuration newConfig)
    {
        base.OnConfigurationChanged(newConfig);
        ApplyDockLayout();
    }

    protected override void OnDestroy()
    {
        _execHost.Stop();
        _workspace?.Dispose();
        base.OnDestroy();
    }

    private void SetupWindowInsets()
    {
        if (Window != null) WindowCompat.SetDecorFitsSystemWindows(Window, false);
        ViewCompat.SetOnApplyWindowInsetsListener(_root, new InsetsListener(_root));
        ViewCompat.RequestApplyInsets(_root);
    }

    private sealed class InsetsListener : Java.Lang.Object, IOnApplyWindowInsetsListener
    {
        private readonly View _target;
        public InsetsListener(View target) => _target = target;

        public WindowInsetsCompat OnApplyWindowInsets(View v, WindowInsetsCompat insets)
        {
            var sys = insets.GetInsets(WindowInsetsCompat.Type.SystemBars() | WindowInsetsCompat.Type.DisplayCutout())!;
            var ime = insets.GetInsets(WindowInsetsCompat.Type.Ime())!;
            int bottom = Math.Max(sys.Bottom, ime.Bottom);
            _target.SetPadding(sys.Left, sys.Top, sys.Right, bottom);
            return insets;
        }
    }

    private void BuildUi()
    {
        _root = new LinearLayout(this) { Orientation = Orientation.Vertical };

        // 1. Top Menu Bar (File, Edit, View, Build, Tools, Window, Help)
        _menuScroll = new HorizontalScrollView(this) { HorizontalScrollBarEnabled = false };
        _menuBar = new LinearLayout(this) { Orientation = Orientation.Horizontal };
        _menuBar.SetGravity(GravityFlags.CenterVertical);
        _menuBar.SetPadding(Dp(4), Dp(1), Dp(4), Dp(1));

        var appIcon = new ImageView(this);
        appIcon.SetImageResource(Resource.Drawable.icon);
        var iconLp = new LinearLayout.LayoutParams(Dp(22), Dp(22));
        iconLp.SetMargins(Dp(4), 0, Dp(8), 0);
        _menuBar.AddView(appIcon, iconLp);

        AddMenuButton("File", ShowFileMenu);
        AddMenuButton("Edit", ShowEditMenu);
        AddMenuButton("View", ShowViewMenu);
        AddMenuButton("Build", ShowBuildMenu);
        AddMenuButton("Tools", ShowToolsMenu);
        AddMenuButton("Window", ShowWindowMenu);
        AddMenuButton("Help", ShowHelpMenu);

        _menuScroll.AddView(_menuBar);
        _root.AddView(_menuScroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));
        _divMenu = ThemedUi.MakeDivider(this, _theme);
        _root.AddView(_divMenu);

        // 2. Compact Action Toolbar
        _toolbarScroll = new HorizontalScrollView(this) { HorizontalScrollBarEnabled = false };
        _toolbarRow = new LinearLayout(this) { Orientation = Orientation.Horizontal };
        _toolbarRow.SetGravity(GravityFlags.CenterVertical);
        _toolbarRow.SetPadding(Dp(2), Dp(4), Dp(2), Dp(4));

        _tbNew = AddToolbarIcon(Resource.Drawable.ic_new, "New", () => OpenNewTab($"Script{_untitledCounter++}.csx", "", dirty: false));
        _tbOpen = AddToolbarIcon(Resource.Drawable.ic_open, "Open", OpenFileViaSaf);
        _tbSave = AddToolbarIcon(Resource.Drawable.ic_save, "Save", SaveCurrentTab);
        AddToolbarSep();
        _tbCut = AddToolbarIcon(Resource.Drawable.ic_cut, "Cut", () => _editor.Cut());
        _tbCopy = AddToolbarIcon(Resource.Drawable.ic_copy, "Copy", () => _editor.Copy());
        _tbPaste = AddToolbarIcon(Resource.Drawable.ic_paste, "Paste", () => _editor.Paste());
        AddToolbarSep();
        _tbUndo = AddToolbarIcon(Resource.Drawable.ic_undo, "Undo", () => _editor.Undo());
        _tbRedo = AddToolbarIcon(Resource.Drawable.ic_redo, "Redo", () => _editor.Redo());
        AddToolbarSep();
        _tbFind = AddToolbarIcon(Resource.Drawable.ic_find, "Find & Replace", ToggleFindBar);
        _tbFormat = AddToolbarIcon(Resource.Drawable.ic_format, "Format Document", FormatActiveDocument);
        AddToolbarSep();
        _tbNuget = AddToolbarIcon(Resource.Drawable.ic_nuget, "NuGet Packages", OpenNuGetDialog);
        _tbImports = AddToolbarIcon(Resource.Drawable.ic_imports, "Imports & References", OpenImportsDialog);
        _tbOptions = AddToolbarIcon(Resource.Drawable.ic_options, "Options", OpenOptionsDialog);
        AddToolbarSep();
        _tbRun = AddToolbarIcon(Resource.Drawable.ic_run, "Run", () => RunActiveScript(debug: false));
        _tbDebug = AddToolbarIcon(Resource.Drawable.ic_debug, "Debug", () => RunActiveScript(debug: true));
        _tbContinue = AddToolbarIcon(Resource.Drawable.ic_continue, "Continue", () => _execHost.Continue());
        _tbStop = AddToolbarIcon(Resource.Drawable.ic_stop, "Stop", () => _execHost.Stop());

        _toolbarScroll.AddView(_toolbarRow);
        _root.AddView(_toolbarScroll, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));
        _divToolbar = ThemedUi.MakeDivider(this, _theme);
        _root.AddView(_divToolbar);

        // 3. Multi-Tab Document Bar (Scrollable / Wrapped / Hidden)
        _tabsOuter = new LinearLayout(this) { Orientation = Orientation.Horizontal };
        _tabsOuter.SetGravity(GravityFlags.CenterVertical);
        _tabsOuter.SetPadding(Dp(2), Dp(2), Dp(2), Dp(2));

        _tabsHScroll = new HorizontalScrollView(this) { HorizontalScrollBarEnabled = false };
        _tabsStrip = new LinearLayout(this) { Orientation = Orientation.Horizontal };
        _tabsHScroll.AddView(_tabsStrip);

        _tabsWrap = new ThemedUi.WrapRowLayout(this) { Visibility = ViewStates.Gone };

        var tabHost = new FrameLayout(this);
        tabHost.AddView(_tabsHScroll);
        tabHost.AddView(_tabsWrap);
        _tabsOuter.AddView(tabHost, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));

        _btnAddTab = new ImageButton(this) { ContentDescription = "New Tab" };
        _btnAddTab.SetImageResource(Resource.Drawable.ic_add);
        ThemedUi.CompactIconButton(_btnAddTab, 28, 24, 16);
        _btnAddTab.LayoutParameters = new LinearLayout.LayoutParams(Dp(28), Dp(24));
        _btnAddTab.Click += (_, __) => OpenNewTab($"Script{_untitledCounter++}.csx", "", dirty: false);
        _tabsOuter.AddView(_btnAddTab);
        _root.AddView(_tabsOuter, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));
        _divTabs = ThemedUi.MakeDivider(this, _theme);
        _root.AddView(_divTabs);

        // 4. Inline Find & Replace Bar
        _findBar = BuildFindBar();
        _findBar.Visibility = ViewStates.Gone;
        _root.AddView(_findBar, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));

        // 5. Sensor-Aware Split Container (Editor + Draggable Grip Splitter + OutputPane)
        _splitContainer = new LinearLayout(this) { Orientation = Orientation.Vertical };
        _editor = new CodeEditorView(this);
        _splitter = new FrameLayout(this);
        _splitterGrip = new View(this);
        _splitter.AddView(_splitterGrip);
        _outputPane = new OutputPaneView(this);

        SetupSplitterDrag();

        _splitContainer.AddView(_editor);
        _splitContainer.AddView(_splitter);
        _splitContainer.AddView(_outputPane);
        _root.AddView(_splitContainer, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, 0, 1f));

        // 6. Toggleable Virtual Programming Keyboard Bar
        _vkb = new VirtualKeyboardBar(this);
        _root.AddView(_vkb, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));

        // 7. Compact Status Bar (status + Err/Warn + BP + Ln/Col + UTF-8)
        _statusBar = new LinearLayout(this) { Orientation = Orientation.Horizontal };
        _statusBar.SetGravity(GravityFlags.CenterVertical);
        _statusBar.SetPadding(Dp(8), Dp(2), Dp(8), Dp(2));

        _busyBar = new ProgressBar(this, null, global::Android.Resource.Attribute.ProgressBarStyleSmall)
        {
            Indeterminate = true,
            Visibility = ViewStates.Visible
        };
        var busyLp = new LinearLayout.LayoutParams(Dp(14), Dp(14));
        busyLp.SetMargins(0, 0, Dp(6), 0);
        _statusBar.AddView(_busyBar, busyLp);

        _statusText = new TextView(this) { Text = "Initializing Roslyn…" };
        ThemedUi.Compact(_statusText);
        _statusText.SetTextSize(ComplexUnitType.Sp, 12f);
        _statusText.SetSingleLine(true);
        _statusBar.AddView(_statusText, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));

        var codeFont = ThemedUi.GetCodeTypeface(this);
        _diagSummaryText = new TextView(this) { Text = "0E 0W", Typeface = codeFont };
        ThemedUi.Compact(_diagSummaryText);
        _diagSummaryText.SetTextSize(ComplexUnitType.Sp, 12f);
        _diagSummaryText.SetPadding(Dp(6), 0, Dp(6), 0);
        _statusBar.AddView(_diagSummaryText);

        _bpSummaryText = new TextView(this) { Text = "0 BP", Typeface = codeFont };
        ThemedUi.Compact(_bpSummaryText);
        _bpSummaryText.SetTextSize(ComplexUnitType.Sp, 12f);
        _bpSummaryText.SetPadding(Dp(4), 0, Dp(6), 0);
        _statusBar.AddView(_bpSummaryText);

        _cursorText = new TextView(this) { Text = "Ln 1, Col 1", Typeface = codeFont };
        ThemedUi.Compact(_cursorText);
        _cursorText.SetTextSize(ComplexUnitType.Sp, 12f);
        _cursorText.SetPadding(Dp(4), 0, Dp(6), 0);
        _statusBar.AddView(_cursorText);

        _encodingText = new TextView(this) { Text = "UTF-8" };
        ThemedUi.Compact(_encodingText);
        _encodingText.SetTextSize(ComplexUnitType.Sp, 12f);
        _statusBar.AddView(_encodingText);

        _root.AddView(_statusBar, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.WrapContent));

        ThemedUi.CompactTree(_root);
        SetContentView(_root);
        UpdateRunButtons();
    }

    private LinearLayout BuildFindBar()
    {
        var bar = new LinearLayout(this) { Orientation = Orientation.Vertical };
        bar.SetPadding(Dp(6), Dp(3), Dp(6), Dp(3));

        var row1 = new LinearLayout(this) { Orientation = Orientation.Horizontal };
        row1.SetGravity(GravityFlags.CenterVertical);
        _findInput = new EditText(this) { Hint = "Find…" };
        _findInput.SetSingleLine(true);
        ThemedUi.Compact(_findInput);
        _findInput.SetPadding(Dp(8), Dp(4), Dp(8), Dp(4));
        _findInput.SetTextSize(ComplexUnitType.Sp, 12.5f);
        var btnPrev = MakeSmallBtn("▲", () => _editor.FindNext(_findInput.Text ?? "", _findMatchCase.Checked, backwards: true));
        var btnNext = MakeSmallBtn("▼", () => _editor.FindNext(_findInput.Text ?? "", _findMatchCase.Checked, backwards: false));
        _findMatchCase = new CheckBox(this) { Text = "Aa" };
        ThemedUi.Compact(_findMatchCase);
        _findMatchCase.SetTextSize(ComplexUnitType.Sp, 11.5f);
        var btnClose = MakeSmallBtn("✕", () => _findBar.Visibility = ViewStates.Gone);

        row1.AddView(_findInput, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));
        row1.AddView(_findMatchCase);
        row1.AddView(btnPrev);
        row1.AddView(btnNext);
        row1.AddView(btnClose);

        var row2 = new LinearLayout(this) { Orientation = Orientation.Horizontal };
        row2.SetGravity(GravityFlags.CenterVertical);
        _replaceInput = new EditText(this) { Hint = "Replace with…" };
        _replaceInput.SetSingleLine(true);
        ThemedUi.Compact(_replaceInput);
        _replaceInput.SetPadding(Dp(8), Dp(4), Dp(8), Dp(4));
        _replaceInput.SetTextSize(ComplexUnitType.Sp, 12.5f);
        var btnRep = MakeSmallBtn("Replace", () => _editor.ReplaceCurrent(_findInput.Text ?? "", _replaceInput.Text ?? "", _findMatchCase.Checked));
        var btnRepAll = MakeSmallBtn("All", () =>
        {
            int n = _editor.ReplaceAll(_findInput.Text ?? "", _replaceInput.Text ?? "", _findMatchCase.Checked);
            Toast.MakeText(this, $"Replaced {n} occurrences", ToastLength.Short)?.Show();
        });
        row2.AddView(_replaceInput, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WrapContent, 1f));
        row2.AddView(btnRep);
        row2.AddView(btnRepAll);

        bar.AddView(row1);
        bar.AddView(row2);
        return bar;
    }

    private void WireEvents()
    {
        _editor.CodeChanged += code =>
        {
            var tab = ActiveTab;
            if (tab == null) return;
            tab.Code = code;
            if (!tab.IsDirty)
            {
                tab.IsDirty = true;
                RebuildTabStrip();
            }
        };

        _editor.CodeChangedDebounced += _ => RefreshDiagnosticsAsync();

        _editor.CursorPositionChanged += (line, col) =>
        {
            _cursorText.Text = $"Ln {line}, Col {col}";
            if (ActiveTab != null)
            {
                ActiveTab.SelectionStart = _editor.SelectionStart;
                ActiveTab.SelectionEnd = _editor.SelectionEnd;
            }
        };

        _editor.BreakpointToggled += line =>
        {
            if (ActiveTab == null) return;
            if (!ActiveTab.Breakpoints.Add(line)) ActiveTab.Breakpoints.Remove(line);
            _execHost.UpdateBreakpoints(ActiveTab.Breakpoints);
            UpdateStatusCounters();
        };

        _editor.IntelliSenseRequested += offset => RequestIntelliSenseAsync(offset);

        _vkb.InsertSnippet += s => _editor.InsertText(s);
        _vkb.MoveCursor += (dl, dc) => _editor.MoveCursor(dl, dc);
        _vkb.HomeEnd += end => _editor.MoveHomeEnd(end);
        _vkb.TriggerIntelliSense += () => RequestIntelliSenseAsync(_editor.SelectionStart);

        _outputPane.ProblemLineClicked += line => _editor.GoToLine(line);
        _outputPane.SaveOutputRequested += () =>
        {
            _pendingExportText = _outputPane.PlainOutputText;
            LaunchCreateDocument("output.txt", "text/plain", ReqSaveOutput);
        };
        _outputPane.LoadStdinRequested += () => LaunchOpenDocument("*/*", ReqLoadStdin);

        _execHost.InputDialogHandler = req => Dialogs.ShowScriptInputDialogBlocking(this, _theme, req);
        _execHost.OutputTextReceived += txt => RunOnUiThread(() => _outputPane.AppendText(txt));
        _execHost.DumpReceived += (node, marker) => RunOnUiThread(() => _outputPane.AppendDump(node, marker));
        _execHost.ReplaceOutputReceived += (marker, node) => RunOnUiThread(() => _outputPane.ReplaceOutput(marker, node));
        _execHost.StatusChanged += msg => RunOnUiThread(() => _statusText.Text = msg);
        _execHost.RunningStateChanged += running => RunOnUiThread(() =>
        {
            _busyBar.Visibility = running ? ViewStates.Visible : ViewStates.Gone;
            UpdateRunButtons();
        });
        _execHost.DebugPaused += (line, locals) => RunOnUiThread(() =>
        {
            _editor.SetPausedLine(line);
            _outputPane.SetLocals(locals);
            _outputPane.SelectTab(OutputPaneView.PaneTab.Locals);
            if (!_settings.ShowOutputPane)
            {
                _settings.ShowOutputPane = true;
                ApplyDockLayout();
            }
            UpdateRunButtons();
        });
        _execHost.DebugResumed += () => RunOnUiThread(() =>
        {
            _editor.SetPausedLine(null);
            _outputPane.SetLocals(Array.Empty<DebugLocalItem>());
            UpdateRunButtons();
        });
    }

    private void InitRoslynAsync()
    {
        _ = Task.Run(() =>
        {
            try
            {
                var ws = new RoslynWorkspaceService();
                _workspace = ws;
                RunOnUiThread(() =>
                {
                    _busyBar.Visibility = ViewStates.Gone;
                    _statusText.Text = $"Ready (.NET {Environment.Version.Major}.{Environment.Version.Minor})";
                    RefreshDiagnosticsAsync();
                });
            }
            catch (Exception ex)
            {
                RunOnUiThread(() =>
                {
                    _busyBar.Visibility = ViewStates.Gone;
                    _statusText.Text = $"Roslyn init error: {ex.Message}";
                });
            }
        });
    }

    private async void RefreshDiagnosticsAsync()
    {
        var ws = _workspace;
        var tab = ActiveTab;
        if (ws == null || tab == null) return;
        string uri = tab.Uri;
        string code = tab.Code;
        var imports = _settings.Imports.ToList();
        try
        {
            var diags = await Task.Run(async () =>
            {
                ws.UpdateDocument(uri, code, imports);
                return await ws.GetDiagnosticsAsync(uri);
            });
            RunOnUiThread(() =>
            {
                if (ActiveTab?.Uri != uri) return;
                _lastErrCount = diags.Count(d => d.Severity == "error");
                _lastWarnCount = diags.Count(d => d.Severity == "warning");
                UpdateStatusCounters();
                _editor.SetDiagnostics(diags);
                _outputPane.SetProblems(diags);
            });
        }
        catch { }
    }

    private void UpdateStatusCounters()
    {
        _diagSummaryText.Text = $"{_lastErrCount}E {_lastWarnCount}W";
        _bpSummaryText.Text = $"{ActiveTab?.Breakpoints.Count ?? 0} BP";
    }

    private async void RequestIntelliSenseAsync(int offset)
    {
        var ws = _workspace;
        var tab = ActiveTab;
        if (ws == null || tab == null) return;
        string uri = tab.Uri;
        string code = tab.Code;
        var imports = _settings.Imports.ToList();
        try
        {
            var items = await Task.Run(async () =>
            {
                ws.UpdateDocument(uri, code, imports);
                return await ws.GetCompletionsAsync(uri, offset);
            });
            RunOnUiThread(() =>
            {
                if (ActiveTab?.Uri == uri && items.Count > 0)
                    _editor.ShowCompletions(items);
            });
        }
        catch { }
    }

    private async void ShowHoverQuickInfoAsync()
    {
        var ws = _workspace;
        var tab = ActiveTab;
        if (ws == null || tab == null) return;
        int offset = _editor.SelectionStart;
        string uri = tab.Uri;
        string code = tab.Code;
        var imports = _settings.Imports.ToList();
        try
        {
            var hover = await Task.Run(async () =>
            {
                ws.UpdateDocument(uri, code, imports);
                return await ws.GetHoverAsync(uri, offset);
            });
            RunOnUiThread(() =>
            {
                if (hover == null || hover.Sections.Count == 0)
                {
                    Toast.MakeText(this, "No QuickInfo at cursor", ToastLength.Short)?.Show();
                    return;
                }
                string body = string.Join("\n\n", hover.Sections.Select(s => s.Text));
                Dialogs.ShowInfoDialog(this, _theme, "QuickInfo", body);
            });
        }
        catch { }
    }

    private async void FormatActiveDocument()
    {
        var ws = _workspace;
        var tab = ActiveTab;
        if (ws == null || tab == null) return;
        string uri = tab.Uri;
        string code = tab.Code;
        var imports = _settings.Imports.ToList();
        try
        {
            var formatted = await Task.Run(async () =>
            {
                ws.UpdateDocument(uri, code, imports);
                return await ws.FormatDocumentAsync(uri);
            });
            if (formatted != null && formatted != code)
            {
                RunOnUiThread(() =>
                {
                    if (ActiveTab?.Uri != uri) return;
                    _editor.SetTextProgrammatically(formatted, recordUndo: true);
                    tab.Code = formatted;
                    tab.IsDirty = true;
                    RebuildTabStrip();
                    RefreshDiagnosticsAsync();
                });
            }
        }
        catch (Exception ex)
        {
            RunOnUiThread(() => Toast.MakeText(this, $"Format failed: {ex.Message}", ToastLength.Short)?.Show());
        }
    }

    private async void RunActiveScript(bool debug)
    {
        var tab = ActiveTab;
        if (tab == null) return;
        if (_execHost.IsRunning) _execHost.Stop();

        _outputPane.ClearOutput();
        _outputPane.SelectTab(OutputPaneView.PaneTab.Output);
        if (!_settings.ShowOutputPane)
        {
            _settings.ShowOutputPane = true;
            ApplyDockLayout();
        }

        _statusText.Text = debug ? "Debugging…" : "Running…";
        var code = tab.Code;
        var stdin = _outputPane.StdinText;
        var imports = _settings.Imports.ToList();
        var bps = tab.Breakpoints.ToList();

        try
        {
            var result = await _execHost.RunAsync(code, stdin, imports, baseDir: null, debug: debug, breakpoints: bps);
            RunOnUiThread(() =>
            {
                if (!result.Success && !string.IsNullOrEmpty(result.Output))
                    _outputPane.AppendText(result.Output + "\n", isError: true);
                if (!result.Success && result.Diagnostics.Count > 0)
                {
                    foreach (var d in result.Diagnostics)
                        _outputPane.AppendText(d + "\n", isError: true);
                }
                _statusText.Text = result.Success
                    ? $"Finished in {result.ElapsedMs} ms"
                    : $"Failed ({result.ElapsedMs} ms)";
            });
        }
        catch (OperationCanceledException)
        {
            RunOnUiThread(() => _statusText.Text = "Stopped");
        }
        catch (Exception ex)
        {
            RunOnUiThread(() =>
            {
                _outputPane.AppendText($"Error: {ex.Message}\n", isError: true);
                _statusText.Text = "Failed";
            });
        }
    }

    // ───────────────────────── Tabs Management ─────────────────────────

    private OpenTab? ActiveTab => (_activeTabIdx >= 0 && _activeTabIdx < _tabs.Count) ? _tabs[_activeTabIdx] : null;

    private void OpenNewTab(string title, string code, bool dirty = false, string? contentUri = null)
    {
        var tab = new OpenTab(title, code) { IsDirty = dirty, ContentUri = contentUri };
        _tabs.Add(tab);
        SwitchToTab(_tabs.Count - 1);
    }

    private void SwitchToTab(int idx)
    {
        if (idx < 0 || idx >= _tabs.Count) return;
        _activeTabIdx = idx;
        var tab = _tabs[idx];
        _editor.LoadDocument(tab.Code, tab.SelectionStart, tab.SelectionEnd, tab.Breakpoints);
        UpdateStatusCounters();
        RebuildTabStrip();
        RefreshDiagnosticsAsync();
    }

    private void RequestCloseTab(int idx)
    {
        if (idx < 0 || idx >= _tabs.Count) return;
        var tab = _tabs[idx];
        if (!tab.IsDirty)
        {
            CloseTabImmediate(idx);
            return;
        }
        Dialogs.ShowConfirmUnsavedDialog(
            this, _theme, tab.Title,
            onSave: () => { SwitchToTab(idx); SaveCurrentTab(); },
            onDontSave: () => CloseTabImmediate(idx));
    }

    private void CloseTabImmediate(int idx)
    {
        if (idx < 0 || idx >= _tabs.Count) return;
        _closedTabs.Push(_tabs[idx]);
        _tabs.RemoveAt(idx);
        if (_tabs.Count == 0)
        {
            OpenNewTab($"Script{_untitledCounter++}.csx", "", dirty: false);
            return;
        }
        SwitchToTab(Math.Clamp(_activeTabIdx, 0, _tabs.Count - 1));
    }

    private void RebuildTabStrip()
    {
        bool hidden = _settings.TabsMode == TabsBarMode.Hidden;
        bool wrapped = _settings.TabsMode == TabsBarMode.Wrapped;
        _tabsOuter.Visibility = hidden ? ViewStates.Gone : ViewStates.Visible;
        _divTabs.Visibility = hidden ? ViewStates.Gone : ViewStates.Visible;
        _tabsHScroll.Visibility = wrapped ? ViewStates.Gone : ViewStates.Visible;
        _tabsWrap.Visibility = wrapped ? ViewStates.Visible : ViewStates.Gone;

        _tabsStrip.RemoveAllViews();
        _tabsWrap.RemoveAllViews();
        ViewGroup target = wrapped ? _tabsWrap : _tabsStrip;

        for (int i = 0; i < _tabs.Count; i++)
        {
            int idx = i;
            var tab = _tabs[i];
            bool active = i == _activeTabIdx;

            var pill = new LinearLayout(this) { Orientation = Orientation.Horizontal, Clickable = true };
            pill.SetGravity(GravityFlags.CenterVertical);
            pill.SetPadding(Dp(9), Dp(4), Dp(4), Dp(4));

            if (active)
            {
                var baseBg = new GradientDrawable();
                baseBg.SetColor(_theme.EditorBg);
                baseBg.SetStroke(ThemedUi.Hairline(this), _theme.Border);
                baseBg.SetCornerRadius(Dp(4));
                var underline = new ColorDrawable(_theme.Accent);
                var layer = new LayerDrawable(new Drawable[] { baseBg, underline });
                layer.SetLayerGravity(1, GravityFlags.Bottom);
                layer.SetLayerHeight(1, Dp(2));
                pill.Background = layer;
            }
            else
            {
                pill.Background = ThemedUi.MakeBorderedPressable(this, _theme.Surface, _theme.SurfaceAlt, _theme.Border, 4f);
            }

            var tag = ThemedUi.Compact(new TextView(this) { Text = "C#", Typeface = Typeface.DefaultBold });
            tag.SetTextColor(_theme.IconGreen);
            tag.SetTextSize(ComplexUnitType.Sp, 12f);
            tag.SetPadding(0, 0, Dp(6), 0);
            pill.AddView(tag);

            var lbl = ThemedUi.Compact(new TextView(this) { Text = tab.Title });
            lbl.SetTextColor(active ? _theme.Text : _theme.TextMuted);
            lbl.SetTextSize(ComplexUnitType.Sp, 12.5f);
            lbl.SetSingleLine(true);
            pill.AddView(lbl);

            if (tab.IsDirty)
            {
                var dot = ThemedUi.Compact(new TextView(this) { Text = " ●" });
                dot.SetTextColor(_theme.Error);
                dot.SetTextSize(ComplexUnitType.Sp, 10f);
                pill.AddView(dot);
            }

            var close = ThemedUi.Compact(new TextView(this) { Text = "✕", Clickable = true });
            close.SetTextColor(_theme.TextMuted);
            close.SetTextSize(ComplexUnitType.Sp, 11f);
            close.SetPadding(Dp(6), 0, Dp(4), 0);
            close.Click += (_, __) => RequestCloseTab(idx);
            pill.AddView(close);

            pill.Click += (_, __) => SwitchToTab(idx);

            var lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
            lp.SetMargins(0, 0, Dp(4), 0);
            target.AddView(pill, lp);
            ThemedUi.CompactTree(pill);
        }
    }

    // ───────────────────────── Custom Themed Menus ─────────────────────────

    private void AddMenuButton(string title, Action<View> handler)
    {
        var tv = ThemedUi.Compact(new TextView(this) { Text = title, Clickable = true });
        tv.SetTextSize(ComplexUnitType.Sp, 13f);
        tv.SetPadding(Dp(9), Dp(4), Dp(9), Dp(4));
        var mlp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WrapContent, ViewGroup.LayoutParams.WrapContent);
        mlp.SetMargins(Dp(1), 0, Dp(1), 0);
        tv.LayoutParameters = mlp;
        tv.Click += (_, __) => handler(tv);
        _menuBar.AddView(tv, mlp);
        _menuButtons.Add(tv);
    }

    private void ShowFileMenu(View anchor) => ThemedUi.ShowThemedMenu(this, anchor, _theme, new ThemedUi.MenuEntry[]
    {
        new("New", () => OpenNewTab($"Script{_untitledCounter++}.csx", "", dirty: false)),
        new("Open…", OpenFileViaSaf),
        new("", IsDivider: true),
        new("Save", SaveCurrentTab),
        new("Save As…", SaveCurrentTabAs),
        new("Save All", SaveAllTabs),
        new("", IsDivider: true),
        new("Close Tab", () => RequestCloseTab(_activeTabIdx)),
    });

    private void ShowEditMenu(View anchor) => ThemedUi.ShowThemedMenu(this, anchor, _theme, new ThemedUi.MenuEntry[]
    {
        new("Undo", () => _editor.Undo()),
        new("Redo", () => _editor.Redo()),
        new("", IsDivider: true),
        new("Cut", () => _editor.Cut()),
        new("Copy", () => _editor.Copy()),
        new("Paste", () => _editor.Paste()),
        new("Paste As", SubItems: new ThemedUi.MenuEntry[]
        {
            new("JSON to C#", () => PasteConvertedCode(isJson: true)),
            new("XML to C#", () => PasteConvertedCode(isJson: false)),
        }),
        new("Select All", () => _editor.SelectAll()),
        new("", IsDivider: true),
        new("Duplicate Line", () => _editor.DuplicateCurrentLine()),
        new("Find & Replace", ToggleFindBar),
        new("", IsDivider: true),
        new("Show IntelliSense", () => RequestIntelliSenseAsync(_editor.SelectionStart)),
        new("QuickInfo (Hover)", ShowHoverQuickInfoAsync),
        new("Format Document", FormatActiveDocument),
    });

    private void ShowViewMenu(View anchor) => ThemedUi.ShowThemedMenu(this, anchor, _theme, new ThemedUi.MenuEntry[]
    {
        new("Show Line Numbers", () => { _settings.ShowLineNumbers = !_settings.ShowLineNumbers; SaveAndApply(); }, _settings.ShowLineNumbers ? "✓" : ""),
        new("Show Input/Output Pane", () => { _settings.ShowOutputPane = !_settings.ShowOutputPane; SaveAndApply(); }, _settings.ShowOutputPane ? "✓" : ""),
        new("Show Virtual Keyboard", () => { _settings.ShowVirtualKeyboard = !_settings.ShowVirtualKeyboard; SaveAndApply(); }, _settings.ShowVirtualKeyboard ? "✓" : ""),
        new("Full Screen", () => { _settings.FullScreen = !_settings.FullScreen; SaveAndApply(); }, _settings.FullScreen ? "✓" : ""),
        new("", IsDivider: true),
        new("Go to Line…", () => Dialogs.ShowGoToLineDialog(this, _theme, line => _editor.GoToLine(line))),
        new("Zoom In", () => { _settings.EditorFontSizeSp = Math.Min(26f, _settings.EditorFontSizeSp + 1.5f); SaveAndApply(); }),
        new("Zoom Out", () => { _settings.EditorFontSizeSp = Math.Max(9f, _settings.EditorFontSizeSp - 1.5f); SaveAndApply(); }),
        new("Reset Zoom", () => { _settings.EditorFontSizeSp = 13.5f; SaveAndApply(); }),
        new("", IsDivider: true),
        new("Tabs", SubItems: new ThemedUi.MenuEntry[]
        {
            new("Hidden", () => { _settings.TabsMode = TabsBarMode.Hidden; SaveAndApply(); }, _settings.TabsMode == TabsBarMode.Hidden ? "●" : ""),
            new("Scrollable", () => { _settings.TabsMode = TabsBarMode.Scrollable; SaveAndApply(); }, _settings.TabsMode == TabsBarMode.Scrollable ? "●" : ""),
            new("Wrapped", () => { _settings.TabsMode = TabsBarMode.Wrapped; SaveAndApply(); }, _settings.TabsMode == TabsBarMode.Wrapped ? "●" : ""),
        }),
    });

    private void ShowBuildMenu(View anchor) => ThemedUi.ShowThemedMenu(this, anchor, _theme, new ThemedUi.MenuEntry[]
    {
        new("Run", () => RunActiveScript(debug: false)),
        new("Debug", () => RunActiveScript(debug: true)),
        new("Continue", () => _execHost.Continue()),
        new("Stop", () => _execHost.Stop()),
        new("", IsDivider: true),
        new("Toggle Breakpoint", () => _editor.ToggleBreakpointAtCursor()),
        new("Clean Package Cache", () =>
        {
            NuGetReferenceResolver.ClearCache();
            Toast.MakeText(this, "NuGet package cache cleaned", ToastLength.Short)?.Show();
        }),
    });

    private void ShowToolsMenu(View anchor)
    {
        var themeEntries = AppTheme.All.Select(t => new ThemedUi.MenuEntry(
            t.Name,
            () => { _settings.ThemeName = t.Name; SaveAndApply(); },
            t.Name == _settings.ThemeName ? "●" : "")).ToList();

        ThemedUi.ShowThemedMenu(this, anchor, _theme, new ThemedUi.MenuEntry[]
        {
            new("NuGet Package Browser…", OpenNuGetDialog),
            new("Imports & References…", OpenImportsDialog),
            new("Create GUID", () => Dialogs.ShowCreateGuidDialog(this, _theme, g => _editor.InsertText(g))),
            new("", IsDivider: true),
            new("Export Output to CSV…", ExportCsv),
            new("Export Output to Excel (.xlsx)…", ExportXlsx),
            new("", IsDivider: true),
            new("Input/Output Position", SubItems: new ThemedUi.MenuEntry[]
            {
                new("According to Sensor", () => { _settings.IoDock = IoDockMode.Sensor; SaveAndApply(); }, _settings.IoDock == IoDockMode.Sensor ? "●" : ""),
                new("Bottom", () => { _settings.IoDock = IoDockMode.Bottom; SaveAndApply(); }, _settings.IoDock == IoDockMode.Bottom ? "●" : ""),
                new("Right side", () => { _settings.IoDock = IoDockMode.Right; SaveAndApply(); }, _settings.IoDock == IoDockMode.Right ? "●" : ""),
            }),
            new("Themes", SubItems: themeEntries),
            new("", IsDivider: true),
            new("Options…", OpenOptionsDialog),
        });
    }

    private void ShowWindowMenu(View anchor)
    {
        var items = new List<ThemedUi.MenuEntry>
        {
            new("Duplicate Tab", () => { if (ActiveTab != null) OpenNewTab(ActiveTab.Title + " (copy)", ActiveTab.Code, dirty: true); }),
            new("Close Tab", () => RequestCloseTab(_activeTabIdx)),
            new("Close All", () => { _tabs.Clear(); OpenNewTab($"Script{_untitledCounter++}.csx", "", dirty: false); }),
            new("Undo Close", () => { if (_closedTabs.Count > 0) { _tabs.Add(_closedTabs.Pop()); SwitchToTab(_tabs.Count - 1); } }),
            new("", IsDivider: true),
        };
        for (int i = 0; i < _tabs.Count; i++)
        {
            int idx = i;
            items.Add(new ThemedUi.MenuEntry(_tabs[i].Title, () => SwitchToTab(idx), i == _activeTabIdx ? "●" : ""));
        }
        ThemedUi.ShowThemedMenu(this, anchor, _theme, items);
    }

    private void ShowHelpMenu(View anchor) => ThemedUi.ShowThemedMenu(this, anchor, _theme, new ThemedUi.MenuEntry[]
    {
        new("About", () => Dialogs.ShowAboutDialog(this, _theme)),
        new("", IsDivider: true),
        new("Starting Sample", () => OpenNewTab(BuiltInSamples.StartingSampleName, BuiltInSamples.StartingSample, dirty: false)),
        new("Northwind LINQ Sample", () => OpenNewTab(BuiltInSamples.NorthwindSampleName, BuiltInSamples.NorthwindSample, dirty: false)),
        new("Analog Clock Sample", () => OpenNewTab(BuiltInSamples.AnalogClockSampleName, BuiltInSamples.AnalogClockSample, dirty: false)),
    });

    // ───────────────────────── Dialog & Feature Helpers ─────────────────────────

    private void OpenNuGetDialog()
    {
        Dialogs.ShowNuGetBrowser(this, _theme, (id, ver) =>
        {
            var tab = ActiveTab;
            if (tab == null) return;
            string directive = $"#r \"nuget: {id}, {ver}\"\n";
            if (!tab.Code.Contains($"nuget: {id}", StringComparison.OrdinalIgnoreCase))
            {
                tab.Code = directive + tab.Code;
                tab.IsDirty = true;
                _editor.SetTextProgrammatically(tab.Code, recordUndo: true);
                RebuildTabStrip();
                RefreshDiagnosticsAsync();
            }
        });
    }

    private void OpenImportsDialog() => Dialogs.ShowImportsDialog(this, _theme, _settings, () =>
    {
        _settings.Save(_settingsPath);
        RefreshDiagnosticsAsync();
    });

    private void OpenOptionsDialog() => Dialogs.ShowOptionsDialog(this, _theme, _settings, SaveAndApply);

    private void PasteConvertedCode(bool isJson)
    {
        var cm = GetSystemService(ClipboardService) as ClipboardManager;
        var clip = cm?.PrimaryClip?.GetItemAt(0)?.CoerceToText(this)?.ToString();
        if (string.IsNullOrWhiteSpace(clip))
        {
            Toast.MakeText(this, "Clipboard is empty", ToastLength.Short)?.Show();
            return;
        }
        try
        {
            string cs = isJson ? CodeFromData.JsonToCSharp(clip) : CodeFromData.XmlToCSharp(clip);
            _editor.InsertText(cs);
        }
        catch (Exception ex)
        {
            Toast.MakeText(this, $"Convert failed: {ex.Message}", ToastLength.Long)?.Show();
        }
    }

    private void ExportCsv()
    {
        var csv = OutputExporter.ExportCsv(_outputPane.DumpHistory);
        if (csv == null)
        {
            Toast.MakeText(this, "No tables in Output to export", ToastLength.Short)?.Show();
            return;
        }
        _pendingExportText = csv;
        LaunchCreateDocument("output.csv", "text/csv", ReqExportCsv);
    }

    private void ExportXlsx()
    {
        var bytes = OutputExporter.ExportXlsx(_outputPane.DumpHistory);
        if (bytes == null)
        {
            Toast.MakeText(this, "No tables in Output to export", ToastLength.Short)?.Show();
            return;
        }
        _pendingExportBytes = bytes;
        LaunchCreateDocument("output.xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", ReqExportXlsx);
    }

    private void ToggleFindBar()
    {
        _findBar.Visibility = _findBar.Visibility == ViewStates.Visible ? ViewStates.Gone : ViewStates.Visible;
        if (_findBar.Visibility == ViewStates.Visible) _findInput.RequestFocus();
    }

    // ───────────────────────── Storage Access Framework (Open/Save) ─────────────────────────

    private void OpenFileViaSaf() => LaunchOpenDocument("*/*", ReqOpenCsx);

    private void SaveCurrentTab()
    {
        var tab = ActiveTab;
        if (tab == null) return;
        if (!string.IsNullOrEmpty(tab.ContentUri))
        {
            try
            {
                using var stream = ContentResolver?.OpenOutputStream(global::Android.Net.Uri.Parse(tab.ContentUri)!, "wt");
                if (stream != null)
                {
                    var bytes = Encoding.UTF8.GetBytes(tab.Code);
                    stream.Write(bytes, 0, bytes.Length);
                    tab.IsDirty = false;
                    RebuildTabStrip();
                    Toast.MakeText(this, $"Saved {tab.Title}", ToastLength.Short)?.Show();
                    return;
                }
            }
            catch { }
        }
        if (!string.IsNullOrEmpty(tab.FilePath))
        {
            try
            {
                File.WriteAllText(tab.FilePath, tab.Code, Encoding.UTF8);
                tab.IsDirty = false;
                RebuildTabStrip();
                Toast.MakeText(this, $"Saved {tab.Title}", ToastLength.Short)?.Show();
                return;
            }
            catch { }
        }
        SaveCurrentTabAs();
    }

    private void SaveCurrentTabAs()
    {
        var tab = ActiveTab;
        if (tab == null) return;
        LaunchCreateDocument(tab.Title.EndsWith(".csx", StringComparison.OrdinalIgnoreCase) ? tab.Title : tab.Title + ".csx", "text/plain", ReqSaveCsx);
    }

    private void SaveAllTabs()
    {
        int saved = 0;
        foreach (var tab in _tabs)
        {
            if (!tab.IsDirty || string.IsNullOrEmpty(tab.ContentUri)) continue;
            try
            {
                using var s = ContentResolver?.OpenOutputStream(global::Android.Net.Uri.Parse(tab.ContentUri)!, "wt");
                if (s != null)
                {
                    var bytes = Encoding.UTF8.GetBytes(tab.Code);
                    s.Write(bytes, 0, bytes.Length);
                    tab.IsDirty = false;
                    saved++;
                }
            }
            catch { }
        }
        RebuildTabStrip();
        Toast.MakeText(this, saved > 0 ? $"Saved {saved} tab(s)" : "Use Save As for untitled tabs", ToastLength.Short)?.Show();
    }

    private void LaunchOpenDocument(string mime, int reqCode)
    {
        var intent = new Intent(Intent.ActionOpenDocument);
        intent.AddCategory(Intent.CategoryOpenable);
        intent.SetType(mime);
#pragma warning disable CA1422
        StartActivityForResult(intent, reqCode);
#pragma warning restore CA1422
    }

    private void LaunchCreateDocument(string fileName, string mime, int reqCode)
    {
        var intent = new Intent(Intent.ActionCreateDocument);
        intent.AddCategory(Intent.CategoryOpenable);
        intent.SetType(mime);
        intent.PutExtra(Intent.ExtraTitle, fileName);
#pragma warning disable CA1422
        StartActivityForResult(intent, reqCode);
#pragma warning restore CA1422
    }

#pragma warning disable CA1422
    protected override void OnActivityResult(int requestCode, Result resultCode, Intent? data)
    {
        base.OnActivityResult(requestCode, resultCode, data);
        if (resultCode != Result.Ok || data?.Data == null) return;
        var uri = data.Data;

        try
        {
            switch (requestCode)
            {
                case ReqOpenCsx:
                {
                    using var stream = ContentResolver?.OpenInputStream(uri);
                    if (stream == null) break;
                    using var sr = new StreamReader(stream, Encoding.UTF8);
                    OpenNewTab(QueryDisplayName(uri) ?? "Opened.csx", sr.ReadToEnd(), dirty: false, contentUri: uri.ToString());
                    break;
                }
                case ReqSaveCsx:
                {
                    var tab = ActiveTab;
                    if (tab == null) break;
                    using var s = ContentResolver?.OpenOutputStream(uri, "wt");
                    if (s != null)
                    {
                        var bytes = Encoding.UTF8.GetBytes(tab.Code);
                        s.Write(bytes, 0, bytes.Length);
                        tab.ContentUri = uri.ToString();
                        tab.Title = QueryDisplayName(uri) ?? tab.Title;
                        tab.IsDirty = false;
                        RebuildTabStrip();
                        Toast.MakeText(this, $"Saved {tab.Title}", ToastLength.Short)?.Show();
                    }
                    break;
                }
                case ReqSaveOutput:
                case ReqExportCsv:
                {
                    using var s = ContentResolver?.OpenOutputStream(uri, "wt");
                    if (s != null && _pendingExportText != null)
                    {
                        var bytes = Encoding.UTF8.GetBytes(_pendingExportText);
                        s.Write(bytes, 0, bytes.Length);
                        Toast.MakeText(this, "Exported successfully", ToastLength.Short)?.Show();
                    }
                    break;
                }
                case ReqExportXlsx:
                {
                    using var s = ContentResolver?.OpenOutputStream(uri, "wt");
                    if (s != null && _pendingExportBytes != null)
                    {
                        s.Write(_pendingExportBytes, 0, _pendingExportBytes.Length);
                        Toast.MakeText(this, "Excel (.xlsx) exported", ToastLength.Short)?.Show();
                    }
                    break;
                }
                case ReqLoadStdin:
                {
                    using var stream = ContentResolver?.OpenInputStream(uri);
                    if (stream == null) break;
                    using var sr = new StreamReader(stream, Encoding.UTF8);
                    _outputPane.StdinText = sr.ReadToEnd();
                    break;
                }
            }
        }
        catch (Exception ex)
        {
            Toast.MakeText(this, $"File error: {ex.Message}", ToastLength.Long)?.Show();
        }
    }
#pragma warning restore CA1422

    private void HandleIncomingIntent(Intent? intent)
    {
        if (intent?.Action != Intent.ActionView || intent.Data == null) return;
        try
        {
            using var s = ContentResolver?.OpenInputStream(intent.Data);
            if (s == null) return;
            using var sr = new StreamReader(s, Encoding.UTF8);
            OpenNewTab(QueryDisplayName(intent.Data) ?? "Script.csx", sr.ReadToEnd(), dirty: false, contentUri: intent.Data.ToString());
        }
        catch { }
    }

    private string? QueryDisplayName(global::Android.Net.Uri uri)
    {
        try
        {
            using var cursor = ContentResolver?.Query(uri, new[] { IOpenableColumns.DisplayName }, null, null, null);
            if (cursor != null && cursor.MoveToFirst()) return cursor.GetString(0);
        }
        catch { }
        return uri.LastPathSegment;
    }

    // ───────────────────────── Layout, Theme & Splitter ─────────────────────────

    private void SaveAndApply()
    {
        _settings.Save(_settingsPath);
        ApplyAllSettings();
    }

    private void ApplyAllSettings()
    {
        _theme = AppTheme.ByName(_settings.ThemeName);

        if (Window != null)
        {
#pragma warning disable CA1422
            Window.SetStatusBarColor(Color.Transparent);
            Window.SetNavigationBarColor(Color.Transparent);
#pragma warning restore CA1422
            var insetsCtrl = WindowCompat.GetInsetsController(Window, Window.DecorView);
            if (insetsCtrl != null)
            {
                insetsCtrl.AppearanceLightStatusBars = !_theme.IsDark;
                insetsCtrl.AppearanceLightNavigationBars = !_theme.IsDark;
                insetsCtrl.SystemBarsBehavior = WindowInsetsControllerCompat.BehaviorShowTransientBarsBySwipe;
                if (_settings.FullScreen)
                    insetsCtrl.Hide(WindowInsetsCompat.Type.SystemBars());
                else
                    insetsCtrl.Show(WindowInsetsCompat.Type.SystemBars());
            }
        }

        _root.SetBackgroundColor(_theme.Bg);
        _menuScroll.SetBackgroundColor(_theme.Bg);
        _menuBar.SetBackgroundColor(_theme.Bg);
        foreach (var mb in _menuButtons)
        {
            mb.SetTextColor(_theme.Text);
            mb.Background = ThemedUi.MakeFlatPressable(this, _theme.SurfaceAlt, 4f);
        }

        _divMenu.SetBackgroundColor(_theme.Border);
        _divToolbar.SetBackgroundColor(_theme.Border);
        _divTabs.SetBackgroundColor(_theme.Border);

        _toolbarScroll.SetBackgroundColor(_theme.Surface);
        foreach (var sep in _toolbarSeps) sep.SetBackgroundColor(_theme.Border);
        foreach (var tb in _toolbarButtons) tb.Background = ThemedUi.MakeFlatPressable(this, _theme.SurfaceAlt, 4f);

        _tabsOuter.SetBackgroundColor(_theme.Surface);
        _btnAddTab.SetColorFilter(_theme.Text);
        _btnAddTab.Background = ThemedUi.MakeFlatPressable(this, _theme.SurfaceAlt, 4f);

        _findBar.SetBackgroundColor(_theme.SurfaceAlt);
        _findInput.SetTextColor(_theme.Text);
        _findInput.SetHintTextColor(_theme.TextMuted);
        _replaceInput.SetTextColor(_theme.Text);
        _replaceInput.SetHintTextColor(_theme.TextMuted);
        _findMatchCase.SetTextColor(_theme.Text);

        _splitter.SetBackgroundColor(_theme.Surface);
        var gripBg = new GradientDrawable();
        gripBg.SetColor(_theme.TextMuted);
        gripBg.SetCornerRadius(Dp(2));
        _splitterGrip.Background = gripBg;

        _statusBar.SetBackgroundColor(_theme.StatusBg);
        _statusText.SetTextColor(_theme.StatusFg);
        _diagSummaryText.SetTextColor(_theme.StatusFg);
        _bpSummaryText.SetTextColor(_theme.StatusFg);
        _cursorText.SetTextColor(_theme.StatusFg);
        _encodingText.SetTextColor(_theme.StatusFg);

        // Exact RoslynRust toolbar icon tint palette
        _tbNew.SetColorFilter(_theme.IconBlue);
        _tbOpen.SetColorFilter(_theme.IconGold);
        _tbSave.SetColorFilter(_theme.IconGreen);
        _tbCut.SetColorFilter(_theme.IconRed);
        _tbCopy.SetColorFilter(_theme.IconPurple);
        _tbPaste.SetColorFilter(_theme.IconYellow);
        _tbUndo.SetColorFilter(_theme.IconPurple);
        _tbRedo.SetColorFilter(_theme.IconPurple);
        _tbFind.SetColorFilter(_theme.IconLBlue);
        _tbFormat.SetColorFilter(_theme.IconTeal);
        _tbNuget.SetColorFilter(_theme.IconTeal);
        _tbImports.SetColorFilter(_theme.IconBlue);
        _tbOptions.SetColorFilter(_theme.TextMuted);
        _tbRun.SetColorFilter(_theme.IconGreen);
        _tbDebug.SetColorFilter(_theme.IconYellow);
        _tbContinue.SetColorFilter(_theme.IconGreen);
        _tbStop.SetColorFilter(_theme.IconRed);

        _editor.ApplyTheme(_theme);
        _editor.SetFontSize(_settings.EditorFontSizeSp);
        _editor.SetShowLineNumbers(_settings.ShowLineNumbers);
        _editor.SetWordWrap(_settings.WordWrap);
        _editor.SetTabSize(_settings.TabSize);

        _outputPane.ApplyTheme(_theme);
        _outputPane.SetFontSize(_settings.OutputFontSizeSp);

        _vkb.ApplyTheme(_theme);
        _vkb.Visibility = _settings.ShowVirtualKeyboard ? ViewStates.Visible : ViewStates.Gone;

        RebuildTabStrip();
        ApplyDockLayout();
        UpdateRunButtons();
    }

    private void ApplyDockLayout()
    {
        bool isLandscape = Resources?.Configuration?.Orientation == global::Android.Content.Res.Orientation.Landscape;
        bool dockRight = _settings.IoDock == IoDockMode.Right || (_settings.IoDock == IoDockMode.Sensor && isLandscape);

        _splitContainer.Orientation = dockRight ? Orientation.Horizontal : Orientation.Vertical;

        if (!_settings.ShowOutputPane)
        {
            _splitter.Visibility = ViewStates.Gone;
            _outputPane.Visibility = ViewStates.Gone;
            _editor.LayoutParameters = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MatchParent, ViewGroup.LayoutParams.MatchParent);
            return;
        }

        _splitter.Visibility = ViewStates.Visible;
        _outputPane.Visibility = ViewStates.Visible;

        float outWeight = Math.Clamp(_settings.OutputPaneRatio, 0.15f, 0.75f);
        float edWeight = 1f - outWeight;

        if (dockRight)
        {
            _editor.LayoutParameters = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MatchParent, edWeight);
            _splitter.LayoutParameters = new LinearLayout.LayoutParams(Dp(6), ViewGroup.LayoutParams.MatchParent);
            _splitterGrip.LayoutParameters = new FrameLayout.LayoutParams(Dp(3), Dp(44)) { Gravity = GravityFlags.Center };
            _outputPane.LayoutParameters = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MatchParent, outWeight);
        }
        else
        {
            _editor.LayoutParameters = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, 0, edWeight);
            _splitter.LayoutParameters = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, Dp(8));
            _splitterGrip.LayoutParameters = new FrameLayout.LayoutParams(Dp(44), Dp(3)) { Gravity = GravityFlags.Center };
            _outputPane.LayoutParameters = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MatchParent, 0, outWeight);
        }
        _splitContainer.RequestLayout();
    }

    private void SetupSplitterDrag()
    {
        _splitter.Touch += (_, e) =>
        {
            if (e.Event == null) return;
            if (e.Event.Action == MotionEventActions.Move)
            {
                bool dockRight = _splitContainer.Orientation == Orientation.Horizontal;
                float total = dockRight ? _splitContainer.Width : _splitContainer.Height;
                if (total <= 100) return;

                int[] loc = new int[2];
                _splitContainer.GetLocationOnScreen(loc);
                float pos = dockRight ? (e.Event.RawX - loc[0]) : (e.Event.RawY - loc[1]);
                _settings.OutputPaneRatio = Math.Clamp(1f - (pos / total), 0.15f, 0.75f);
                ApplyDockLayout();
            }
            else if (e.Event.Action == MotionEventActions.Up)
            {
                _settings.Save(_settingsPath);
            }
            e.Handled = true;
        };
    }

    private void UpdateRunButtons()
    {
        bool running = _execHost.IsRunning;
        bool paused = _execHost.IsPaused;
        _tbRun.Alpha = running ? 0.35f : 1f;
        _tbDebug.Alpha = running ? 0.35f : 1f;
        _tbContinue.Enabled = paused;
        _tbContinue.Alpha = paused ? 1f : 0.3f;
        _tbStop.Enabled = running;
        _tbStop.Alpha = running ? 1f : 0.3f;
    }

    private ImageButton AddToolbarIcon(int drawableRes, string desc, Action onClick)
    {
        var btn = new ImageButton(this) { ContentDescription = desc };
        btn.SetImageResource(drawableRes);
        ThemedUi.CompactIconButton(btn, 28, 24, 16);
        btn.Click += (_, __) => onClick();
        _toolbarRow.AddView(btn, new LinearLayout.LayoutParams(Dp(28), Dp(24)));
        _toolbarButtons.Add(btn);
        return btn;
    }

    private void AddToolbarSep()
    {
        var sep = new View(this);
        var lp = new LinearLayout.LayoutParams(ThemedUi.Hairline(this), Dp(16));
        lp.SetMargins(Dp(4), 0, Dp(4), 0);
        _toolbarRow.AddView(sep, lp);
        _toolbarSeps.Add(sep);
    }

    private TextView MakeSmallBtn(string label, Action onClick)
    {
        var tv = ThemedUi.Compact(new TextView(this)
        {
            Text = label,
            Clickable = true,
            Background = ThemedUi.MakeFlatPressable(this, _theme.Border, 4f)
        });
        tv.SetTextSize(ComplexUnitType.Sp, 12f);
        tv.SetTextColor(_theme.Text);
        tv.SetPadding(Dp(8), Dp(3), Dp(8), Dp(3));
        tv.Click += (_, __) => onClick();
        return tv;
    }

    private int Dp(int dp) => ThemedUi.Dp(this, dp);
}
