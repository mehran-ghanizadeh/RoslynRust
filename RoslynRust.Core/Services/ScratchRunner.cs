using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.Loader;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using Basic.Reference.Assemblies;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using RoslynRust.Core;

namespace RoslynRust.Services;

public sealed record RunResult(
    bool Success,
    string Output,
    IReadOnlyList<string> Diagnostics,
    long ElapsedMs);

/// <summary>One live (in-editor) diagnostic: a span in the editor's text plus its severity/message,
/// used to draw squiggles. Offsets are in the editor's own text coordinates.</summary>
public sealed record LiveDiag(int Offset, int Length, DiagnosticSeverity Severity, string Id, string Message);

/// <summary>
/// Compiles a C# snippet in memory (Roslyn) and executes it, capturing Console output.
/// Top-level statements are supported, so the editor can hold LINQPad-style code.
/// </summary>
public sealed class ScratchRunner
{
    // net10.0 reference assemblies shipped as metadata-only PE references.
    // Works on Android where Assembly.Location is empty for bundled assemblies.
    private static readonly MetadataReference[] References = BuildReferences();

    // Script-facing library assemblies (Microsoft.Data.Sqlite + EF Core), exposed as compile metadata so
    // scripts AND editor IntelliSense can use them. They have no on-disk path on Android (bundled), so the
    // build embeds them as manifest resources named "RoslynRust.ScriptRef.*" (see RoslynRust.csproj
    // EmbedScriptRefAssemblies); this reads them all back as MetadataReferences.
    private static MetadataReference[]? s_scriptRefs;
    public static MetadataReference[] ScriptReferences()
    {
        if (s_scriptRefs is not null) return s_scriptRefs;
        var asm = typeof(ScratchRunner).Assembly;
        var refs = new List<MetadataReference>();
        foreach (var name in asm.GetManifestResourceNames())
        {
            if (!name.StartsWith("RoslynRust.ScriptRef.", StringComparison.Ordinal)) continue;
            using var s = asm.GetManifestResourceStream(name);
            if (s is not null) refs.Add(MetadataReference.CreateFromStream(s));
        }
        return s_scriptRefs = refs.ToArray();
    }

    private static MetadataReference[] BuildReferences()
    {
        var list = new List<MetadataReference>(Net100.References.All);
        list.AddRange(ScriptReferences());
        return list.ToArray();
    }

    private readonly NuGetReferenceResolver _nuget = new();

    // ----- live (in-editor) diagnostics -----------------------------------------------------------
    // References resolved by the most recent run (restored NuGet packages + local #r DLLs). Fed into the
    // live diagnostics compile so code that uses those refs doesn't show false "missing type" squiggles.
    private IReadOnlyList<MetadataReference> _lastResolvedRefs = Array.Empty<MetadataReference>();
    public IReadOnlyList<MetadataReference> LastResolvedReferences => _lastResolvedRefs;
    // Cached parse of the Util helper source (reused every keystroke so we don't re-parse ~1k lines).
    private static SyntaxTree? s_utilTree;
    // Cached in-memory compile of the Util helpers, exposed to the editor as a metadata reference so
    // IntelliSense offers .Dump()/Util.Input/MessageBox/OnDemand/… (the run compiles its own merged tree).
    private static MetadataReference? s_utilReference;

    /// <summary>Compile the Util helpers to an in-memory assembly so the EDITOR's IntelliSense can offer
    /// them (.Dump() and the rest). Returns null if it fails to emit — the editor just loses Util
    /// completion; running still works (the runner compiles Util into its own merged tree).</summary>
    private static readonly object s_utilLock = new();

    public static MetadataReference? UtilReference()
    {
        if (s_utilReference is not null) return s_utilReference;
        lock (s_utilLock)
        {
            if (s_utilReference is not null) return s_utilReference;

            // Compiling UtilSource (the Util helpers + the EF Core Northwind model — esp. the fluent
            // OnModelCreating) costs ~1.4s and was the dominant app-startup cost. Cache the emitted assembly
            // to disk keyed by a hash of the source: first launch after an install/update compiles + saves it,
            // every launch after loads it in ~0ms. A source change ⇒ new hash ⇒ recompile.
            var image = LoadCachedUtil();
            if (image is null)
            {
                var tree = s_utilTree ??= CSharpSyntaxTree.ParseText(UtilSource);
                var compilation = CSharpCompilation.Create("RoslynRust.Util", new[] { tree }, References,
                    new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary,
                        optimizationLevel: OptimizationLevel.Release, allowUnsafe: false));
                using var ms = new MemoryStream();
                if (!compilation.Emit(ms).Success) return null;
                image = ms.ToArray();
                SaveCachedUtil(image);
            }
            return s_utilReference = MetadataReference.CreateFromImage(image);
        }
    }

    private static string UtilCachePath()
    {
        var hash = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(
            System.Text.Encoding.UTF8.GetBytes(UtilSource)))[..16];
        var dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "RoslynRust", "util-cache");
        return Path.Combine(dir, $"util-{hash}.dll");
    }

    private static byte[]? LoadCachedUtil()
    {
        try { var p = UtilCachePath(); return File.Exists(p) ? File.ReadAllBytes(p) : null; }
        catch { return null; }
    }

    private static void SaveCachedUtil(byte[] image)
    {
        try
        {
            var p = UtilCachePath();
            Directory.CreateDirectory(Path.GetDirectoryName(p)!);
            File.WriteAllBytes(p, image);
        }
        catch { /* best-effort cache; recompiles next launch if it can't write */ }
    }
    // #r / #load directive lines, matched to blank them with equal-length spaces (keeps offsets exact).
    // Trailing "\r?" tolerates Windows CRLF: without it the #r/#load lines weren't blanked on desktop, so
    // they reached the parser and raised a syntax error in the editor (and weren't stripped for the compile).
    private static readonly Regex DirectiveBlankRegex =
        new("""^[ \t]*#(?:r|load)[ \t]+"[^"]*"[ \t]*\r?$""", RegexOptions.Multiline | RegexOptions.Compiled);
    // Same suppressions the run path uses, so live squiggles don't flag CS1701/1702/0105/8019/8933.
    private static readonly CSharpCompilationOptions DiagnosticsOptions =
        new CSharpCompilationOptions(OutputKind.ConsoleApplication, optimizationLevel: OptimizationLevel.Debug, allowUnsafe: false)
            .WithSpecificDiagnosticOptions(new Dictionary<string, ReportDiagnostic>
            {
                ["CS1701"] = ReportDiagnostic.Suppress, ["CS1702"] = ReportDiagnostic.Suppress,
                ["CS0105"] = ReportDiagnostic.Suppress, ["CS8019"] = ReportDiagnostic.Suppress,
                ["CS8933"] = ReportDiagnostic.Suppress,
            });

    /// <summary>
    /// Compiles the current editor text (plus the Util helpers + chosen imports) WITHOUT executing it and
    /// returns the warnings/errors that fall inside the user's own text — for live in-editor squiggles.
    /// #r / #load directive lines are blanked with equal-length spaces so the reported offsets line up
    /// exactly with the editor; restore is NOT run, so code using #r'd nuget/local refs may show
    /// "missing type" diagnostics until it's actually run. Cheap enough to call on a typing debounce.
    /// </summary>
    public IReadOnlyList<LiveDiag> GetDiagnostics(string code, IReadOnlyList<string>? imports = null)
    {
        var userTree = CSharpSyntaxTree.ParseText(DirectiveBlankRegex.Replace(code, m => new string(' ', m.Value.Length)));
        var trees = new List<SyntaxTree> { userTree };
        if (imports is { Count: > 0 })
        {
            var usings = string.Join("\n", imports.Where(n => !string.IsNullOrWhiteSpace(n)).Select(n => $"global using {n.Trim()};"));
            if (usings.Length > 0)
                trees.Add(CSharpSyntaxTree.ParseText(usings, new CSharpParseOptions(LanguageVersion.Latest)));
        }

        // Resolve the Util helpers (Dump/Input/MessageBox/NorthwindContext/…) through the PRECOMPILED metadata
        // assembly (UtilReference, compiled once and cached) — NOT by recompiling ~1.4k lines of Util source on
        // every keystroke. Binding that source each debounce, in particular the EF Core fluent model config in
        // NorthwindContext.OnModelCreating, is very expensive for the binder and was making the whole editor
        // janky. The loop below already discards every diagnostic outside userTree, so including Util as a
        // source tree never surfaced a squiggle — it only cost time. Also fold in the last run's resolved refs
        // (restored packages + #r DLLs) so their types are known.
        var refs = References.AsEnumerable();
        if (UtilReference() is { } ur) refs = refs.Append(ur);
        if (_lastResolvedRefs.Count > 0) refs = refs.Concat(_lastResolvedRefs);
        var compilation = CSharpCompilation.Create("Diag", trees, refs, DiagnosticsOptions);
        var list = new List<LiveDiag>();
        foreach (var d in compilation.GetDiagnostics())
        {
            if (d.IsSuppressed || d.Severity is not (DiagnosticSeverity.Warning or DiagnosticSeverity.Error or DiagnosticSeverity.Info))
                continue;
            // Only diagnostics inside the user's tree map to editor offsets (skip Util / usings trees).
            if (d.Location is not { IsInSource: true } loc || loc.SourceTree != userTree) continue;
            var span = loc.SourceSpan;
            if (span.Length > 0)
                list.Add(new LiveDiag(span.Start, span.Length, d.Severity, d.Id, d.GetMessage()));
        }
        return list;
    }

    // LINQPad-style helpers, compiled alongside the user's snippet (separate syntax tree so the
    // user file can keep top-level statements). Reads come from the redirected Console.In (Input pane).
    private const string UtilSource = """
        #nullable enable
        using System;
        using System.Collections;
        using System.Collections.Generic;
        using System.Data;
        using System.IO;
        using System.Linq;
        using System.Numerics;
        using System.Reflection;
        using System.Text;
        using System.Text.Json;
        using System.Text.Json.Nodes;
        using System.Text.RegularExpressions;
        using System.Threading.Tasks;
        using System.Xml.Linq;
        using System.ComponentModel.DataAnnotations.Schema;
        using Microsoft.EntityFrameworkCore;

        // Options for Util.Input(...) / Util.MessageBox(...) / MessageBox.Show(...).
        public enum InputButtons { OK, OKCancel, YesNo, YesNoCancel }
        public enum InputIcon { None, Info, Warning, Error, Question }
        public enum InputButton { None, OK, Cancel, Yes, No }

        // Device SMS / call-log records returned by Util.Sms() / Util.Calls(). Values mirror Android's
        // provider columns (sms "type" and CallLog.Calls.TYPE). Reading either pops a one-time runtime
        // permission dialog (READ_SMS / READ_CALL_LOG) the first time.
        public enum SmsDirection { Other = 0, Received = 1, Sent = 2, Draft = 3, Outbox = 4, Failed = 5, Queued = 6 }
        public enum CallType { Other = 0, Incoming = 1, Outgoing = 2, Missed = 3, Voicemail = 4, Rejected = 5, Blocked = 6 }
        public sealed record SmsMessage(string Address, string Body, DateTime Date, SmsDirection Direction, bool Read);
        public sealed record CallLogEntry(string Number, string? Name, DateTime Date, TimeSpan Duration, CallType Type);

        // Familiar MessageBox.Show(...) — text first, caption second (WinForms-style). Delegates to
        // Util.MessageBox and returns the clicked button.
        public static class MessageBox
        {
            public static InputButton Show(string? text = null, string? caption = null,
                InputButtons buttons = InputButtons.OK, InputIcon icon = InputIcon.None,
                InputButton defaultButton = InputButton.None)
                => Util.MessageBox(text, caption, buttons, icon, defaultButton);

            // Same prompt-for-a-value dialog as Util.Input, mirrored here for discoverability.
            public static T? Input<T>(string? prompt = null, string? title = null, T? defaultValue = default,
                InputButtons buttons = InputButtons.OKCancel, InputIcon icon = InputIcon.None,
                InputButton defaultButton = InputButton.None)
                => Util.Input<T>(prompt, title, defaultValue, buttons, icon, defaultButton);

            public static string? Input(string? prompt = null, string? title = null, string? defaultValue = null,
                InputButtons buttons = InputButtons.OKCancel, InputIcon icon = InputIcon.None,
                InputButton defaultButton = InputButton.None)
                => Util.Input(prompt, title, defaultValue, buttons, icon, defaultButton);
        }

        public static class Util
        {
            // Connection string for the app-bundled Northwind sample DB (copied to the app's files dir on
            // first launch; the host publishes its path via the RoslynRust.NorthwindPath hook). Use with
            // Microsoft.Data.Sqlite: new SqliteConnection(Util.NorthwindConnectionString).
            public static string NorthwindConnectionString =>
                "Data Source=" + ((AppDomain.CurrentDomain.GetData("RoslynRust.NorthwindPath") as string) ?? "northwind.db");

            // Typed EF Core context over the bundled Northwind DB for LINQ queries:
            //   using var db = Util.Northwind();
            //   db.Products.Where(p => p.UnitPrice > 20).OrderBy(p => p.ProductName).ToList().Dump();
            public static NorthwindContext Northwind() => new NorthwindContext();

            // Device features (SMS, call log, …). Each accessor pops a one-time runtime-permission dialog
            // the first time it's used, and returns an empty list on a non-Android host.
            //   Util.Phone.Sms().Where(m => m.Direction == SmsDirection.Received).Dump();
            //   Util.Phone.Calls().Where(c => c.Type == CallType.Missed).Dump();
            public static class Phone
            {
                // Read the device SMS messages, newest first (the host queries content://sms). The first call
                // pops the READ_SMS runtime-permission dialog; throws UnauthorizedAccessException if denied.
                public static List<SmsMessage> Sms(int max = 200)
                {
                    var list = new List<SmsMessage>();
                    if (AppDomain.CurrentDomain.GetData("RoslynRust.QuerySms") is not Func<int, IEnumerable> hook)
                        return list;   // not running on Android
                    foreach (var row in hook(max))
                    {
                        var r = (object?[])row!;
                        list.Add(new SmsMessage(
                            r[0] as string ?? "", r[1] as string ?? "",
                            DateTimeOffset.FromUnixTimeMilliseconds(Convert.ToInt64(r[2] ?? 0L)).LocalDateTime,
                            (SmsDirection)Convert.ToInt32(r[3] ?? 0), Convert.ToBoolean(r[4] ?? false)));
                    }
                    return list;
                }

                // Read the device call log, newest first (the host queries CallLog.Calls). The first call pops
                // the READ_CALL_LOG runtime-permission dialog; throws UnauthorizedAccessException if denied.
                public static List<CallLogEntry> Calls(int max = 200)
                {
                    var list = new List<CallLogEntry>();
                    if (AppDomain.CurrentDomain.GetData("RoslynRust.QueryCalls") is not Func<int, IEnumerable> hook)
                        return list;   // not running on Android
                    foreach (var row in hook(max))
                    {
                        var r = (object?[])row!;
                        list.Add(new CallLogEntry(
                            r[0] as string ?? "", r[1] as string,
                            DateTimeOffset.FromUnixTimeMilliseconds(Convert.ToInt64(r[2] ?? 0L)).LocalDateTime,
                            TimeSpan.FromSeconds(Convert.ToInt32(r[3] ?? 0)), (CallType)Convert.ToInt32(r[4] ?? 0)));
                    }
                    return list;
                }
            }

            public static string? ReadLine() => System.Console.ReadLine();
            public static char ReadKey() { int c = System.Console.Read(); return c < 0 ? '\0' : (char)c; }
            public static void Beep()
            {
                var hook = AppDomain.CurrentDomain.GetData("RoslynRust.Beep") as Action;
                if (hook != null) { hook(); return; }
                try { Console.Beep(); } catch { /* not supported on this platform */ }
            }

            // A longer beep-like tone (a clean sine at full volume), played asynchronously like Beep().
            //   Util.Alarm();                              // ~1 s at the default ~1 kHz pitch (≈ Beep)
            //   Util.Alarm(440);                           // ~1 s at 440 Hz (musical A)
            //   Util.Alarm(TimeSpan.FromSeconds(3));       // custom length, default pitch
            //   Util.Alarm(TimeSpan.FromSeconds(3), 880);  // custom length and pitch
            // frequency is the tone pitch in hertz — higher = higher-pitched (audible range ~20–20000 Hz).
            public const double DefaultAlarmFrequency = 1000.0;
            public static void Alarm() => Alarm(TimeSpan.FromSeconds(1), DefaultAlarmFrequency);
            public static void Alarm(double frequency) => Alarm(TimeSpan.FromSeconds(1), frequency);
            public static void Alarm(TimeSpan duration) => Alarm(duration, DefaultAlarmFrequency);
            public static void Alarm(TimeSpan duration, double frequency)
            {
                var ms = (long)duration.TotalMilliseconds;
                if (ms <= 0) return;
                var hook = AppDomain.CurrentDomain.GetData("RoslynRust.Alarm") as Action<long, double>;
                if (hook != null) { hook(ms, frequency); return; }
                try { Console.Beep((int)Math.Clamp(frequency, 37, 32767), (int)Math.Min(ms, int.MaxValue)); }
                catch { /* not supported on this platform */ }
            }

            // Prompt the user for a value via a host dialog (blocks the snippet until they respond; returns
            // the default on a console host with no UI). T may be string, int, long, double, byte, bool,
            // DateTime or DateOnly. defaultButton pre-selects a button.
            public static T? Input<T>(string? prompt = null, string? title = null, T? defaultValue = default,
                InputButtons buttons = InputButtons.OKCancel, InputIcon icon = InputIcon.None,
                InputButton defaultButton = InputButton.None)
            {
                var res = AskHost(new Dictionary<string, object?>
                {
                    ["type"] = InputTypeKey(typeof(T)), ["title"] = title, ["prompt"] = prompt,
                    ["default"] = defaultValue, ["buttons"] = buttons.ToString(), ["icon"] = icon.ToString(),
                    ["defaultButton"] = defaultButton == InputButton.None ? null : defaultButton.ToString(),
                });
                if (res is null || res.TryGetValue("ok", out var ok) == false || ok is not true) return defaultValue;
                var v = res.TryGetValue("value", out var raw) ? raw : null;
                if (v is T t) return t;
                if (v is null) return defaultValue;
                try { return (T)System.Convert.ChangeType(v, Nullable.GetUnderlyingType(typeof(T)) ?? typeof(T)); }
                catch { return defaultValue; }
            }

            // Single-line string prompt.
            public static string? Input(string? prompt = null, string? title = null, string? defaultValue = null,
                InputButtons buttons = InputButtons.OKCancel, InputIcon icon = InputIcon.None,
                InputButton defaultButton = InputButton.None)
                => Input<string>(prompt, title, defaultValue, buttons, icon, defaultButton);

            // Multi-line string prompt.
            public static string? InputText(string? prompt = null, string? title = null, string? defaultValue = null,
                InputButtons buttons = InputButtons.OKCancel, InputIcon icon = InputIcon.None)
            {
                var res = AskHost(new Dictionary<string, object?>
                {
                    ["type"] = "text", ["title"] = title, ["prompt"] = prompt,
                    ["default"] = defaultValue, ["buttons"] = buttons.ToString(), ["icon"] = icon.ToString(),
                });
                if (res is null || res.TryGetValue("ok", out var ok) == false || ok is not true) return defaultValue;
                return res.TryGetValue("value", out var v) ? v as string : defaultValue;
            }

            // Show a message and a set of buttons (no value editor); returns the button the user clicked
            // (InputButton.None if dismissed or on a console host with no UI). Same dialog as Util.Input.
            public static InputButton MessageBox(string? prompt = null, string? title = null,
                InputButtons buttons = InputButtons.OK, InputIcon icon = InputIcon.None,
                InputButton defaultButton = InputButton.None)
            {
                var res = AskHost(new Dictionary<string, object?>
                {
                    ["type"] = "message", ["title"] = title, ["prompt"] = prompt,
                    ["buttons"] = buttons.ToString(), ["icon"] = icon.ToString(),
                    ["defaultButton"] = defaultButton == InputButton.None ? null : defaultButton.ToString(),
                });
                var name = res != null && res.TryGetValue("button", out var b) ? b as string : null;
                return name switch
                {
                    "OK"     => InputButton.OK,
                    "Cancel" => InputButton.Cancel,
                    "Yes"    => InputButton.Yes,
                    "No"     => InputButton.No,
                    _        => InputButton.None,
                };
            }

            private static Dictionary<string, object?>? AskHost(Dictionary<string, object?> request) =>
                AppDomain.CurrentDomain.GetData("RoslynRust.Input")
                    is Func<Dictionary<string, object?>, Dictionary<string, object?>> hook ? hook(request) : null;

            private static string InputTypeKey(Type t)
            {
                t = Nullable.GetUnderlyingType(t) ?? t;
                if (t == typeof(int) || t == typeof(short) || t == typeof(uint)) return "int";
                if (t == typeof(long) || t == typeof(ulong)) return "long";
                if (t == typeof(double) || t == typeof(float) || t == typeof(decimal)) return "double";
                if (t == typeof(byte) || t == typeof(sbyte)) return "byte";
                if (t == typeof(bool)) return "bool";
                if (t == typeof(DateTime)) return "datetime";
                if (t == typeof(DateOnly)) return "date";
                return "string";
            }

            // LINQPad-style output helpers (all chainable into .Dump()):
            //   Util.Markdown(text).Dump()        → render markdown as formatted HTML
            //   Util.RawHtml(html).Dump()         → inject HTML verbatim (no escaping)
            //   Util.HorizontalRun(a, b, …).Dump()→ lay the values out side by side
            public static object Markdown(string text) => new MarkdownText(text ?? "");
            public static object RawHtml(string html) => new RawHtmlText(html ?? "");

            public static object HorizontalRun(params object?[] values) => new HRun(values ?? Array.Empty<object?>());

            //   Util.Button("Run", () => …).Dump()   → a clickable button in the output
            //   Util.Link("open", () => …).Dump()    → a clickable text link (action)
            //   Util.Link("docs", "https://…").Dump()→ a hyperlink (opens in the browser)
            // The click callback only fires WHILE THE RUN IS ALIVE — the script's load context unloads when
            // the run finishes, so keep it running (e.g. `await Task.Delay(...)`) for the control to respond.
            // Callbacks are stored as Func<Task>: a sync Action is wrapped into a completed task, an async
            // (Func<Task>) handler is stored as-is so the host can await it (and surface a thrown exception
            // into the Output pane instead of crashing as async-void).
            private static readonly Dictionary<string, Func<Task>> _actions = new();
            private static int _actionSeq;
            private static string Register(Func<Task> onClick)
            {
                // Lazily install the host→script invoker; the host calls it from the output link handler and
                // awaits the returned task (sync handlers return an already-completed one).
                if (AppDomain.CurrentDomain.GetData("RoslynRust.InvokeAction") is not Func<string, Task>)
                    AppDomain.CurrentDomain.SetData("RoslynRust.InvokeAction",
                        new Func<string, Task>(id => _actions.TryGetValue(id, out var a) ? a() : Task.CompletedTask));
                var key = "a" + (++_actionSeq);
                _actions[key] = onClick ?? (() => Task.CompletedTask);
                return key;
            }
            private static Func<Task> AsTask(Action onClick) =>
                () => { onClick?.Invoke(); return Task.CompletedTask; };
            // NB: the HtmlRenderer engine rounds corners via its non-standard "corner-radius" property,
            // NOT the CSS-standard "border-radius" (which it silently ignores).
            private static string ButtonHtml(string text, string id) =>
                "<a href='roslynrust-action:" + id + "' style='display:inline-block;"
                + "padding-top:4px;padding-bottom:4px;padding-left:12px;padding-right:12px;"
                + "margin-top:3px;margin-bottom:3px;margin-left:3px;margin-right:3px;"
                + "border:1px solid rgba(128,128,128,0.6);corner-radius:6px;"
                + "background-color:~HB~;color:~FG~;text-decoration:none'>" + HtmlEsc(text) + "</a>";
            private static string LinkHtml(string text, string id) =>
                "<a href='roslynrust-action:" + id + "' style='color:~LK~;text-decoration:underline'>" + HtmlEsc(text) + "</a>";

            public static object Button(string text, Action onClick) => new RawHtmlText(ButtonHtml(text, Register(AsTask(onClick))));
            public static object Button(string text, Func<Task> onClick) => new RawHtmlText(ButtonHtml(text, Register(onClick)));
            public static object Link(string text, Action onClick) => new RawHtmlText(LinkHtml(text, Register(AsTask(onClick))));
            public static object Link(string text, Func<Task> onClick) => new RawHtmlText(LinkHtml(text, Register(onClick)));
            public static object Link(string text, string url) => new RawHtmlText(
                "<a href='" + HtmlEsc(url) + "' style='color:~LK~;text-decoration:underline'>" + HtmlEsc(text) + "</a>");

            // LinqPad-style deferred dump: render a clickable link now; on click, evaluate the factory and
            // replace the link IN PLACE with the dumped value (the host swaps the comment-delimited region).
            // Backs Util.OnDemand and the Dump of an unforced Lazy<T>. Runs only while the run is alive.
            private static int _lazySeq;
            private static string OnDemandHtml(string description, Func<object?> factory)
            {
                var marker = "ld" + (++_lazySeq);
                var id = Register(() =>
                {
                    object? val;
                    try { val = factory(); } catch (Exception ex) { val = ex; }   // dump the exception in place
                    var html = Html(val, 0);
                    if (AppDomain.CurrentDomain.GetData("RoslynRust.ReplaceOutputObject") is Action<string, object?> repObj)
                        repObj(marker, val);
                    else
                        (AppDomain.CurrentDomain.GetData("RoslynRust.ReplaceOutput") as Action<string, string>)?.Invoke(marker, html);
                    return Task.CompletedTask;
                });
                var link = "<a href='roslynrust-action:" + id + "' style='color:~LK~;text-decoration:underline'>"
                         + "&#9656; " + HtmlEsc(description) + "</a>";   // ▸ marker + description
                return "<!--" + marker + "-->" + link + "<!--/" + marker + "-->";
            }
            // Util.OnDemand("label", () => expensiveThing) → a click-to-evaluate link in the output.
            public static object OnDemand<T>(string description, Func<T> factory) =>
                new RawHtmlText(OnDemandHtml(description, () => (object?)factory()));

            // Dump renders rich output as HTML (tables for collections, a property table for objects;
            // nested collections/objects become nested tables) into the app's Results pane via the host
            // hook; falls back to Console when none is set.
            public static T Dump<T>(this T value, string? label = null)
            {
                if (AppDomain.CurrentDomain.GetData("RoslynRust.DumpObject") is Action<object?, string?> objSink)
                {
                    objSink(value, label);
                }
                else if (AppDomain.CurrentDomain.GetData("RoslynRust.Dump") is Action<string> sink)
                {
                    var sb = new StringBuilder();
                    if (!string.IsNullOrEmpty(label))
                        sb.Append("<div style='font-weight:bold;font-size:14px;margin:4px 0 3px 0;padding-bottom:2px;color:~GR~;border-bottom:1px dotted ~GR~'>")
                          .Append(HtmlEsc(label)).Append("</div>");
                    sb.Append(Html(value, 0));
                    sink(sb.ToString());
                }
                else
                    Console.WriteLine(label is null ? value?.ToString() : label + ": " + value);
                return value;
            }

            private const int MaxRows = 500;
            private const int MaxDepth = 6;
            // Inline styles (HtmlRenderer applies inline CSS reliably; <style> blocks are not trusted).
            // Gray borders read on both light and dark themes; text colour is inherited from the host's
            // root div (themed). Single-quoted attributes avoid escaping inside the C# string.
            // Host replaces the colour tokens per theme: ~FG~ foreground, ~GR~ green (Dump label only),
            // ~HB~ header-row background, ~RB~ alternating (odd) row background. Column header text uses
            // the normal foreground; only the Dump() label argument is green.
            // Opaque base background (~BG~ = theme bg) so a nested table painted inside a tinted (header
            // or alternating-row) parent cell resets to the base colour instead of compounding the tint.
            // An explicit border on the <table> itself draws the outer edges — with border-collapse the
            // renderer otherwise leaves a nested table's outer frame incomplete.
            private const string Tbl = "<table style='border-collapse:collapse;margin:2px 0;background-color:~BG~;border:1px solid #888'>";
            private const string Th = "<th style='border:1px solid #888;padding:2px 6px;text-align:left;font-weight:bold;color:~FG~;background-color:~HB~'>";
            private const string Td = "<td style='border:1px solid #888;padding:2px 6px;vertical-align:top;color:~FG~'>";
            // Same as Td but with the alternating-row background (used on every other data row).
            private const string TdAlt = "<td style='border:1px solid #888;padding:2px 6px;vertical-align:top;color:~FG~;background-color:~RB~'>";

            // Exposed for the debugger Locals pane: renders a value EXACTLY like Util.Dump (optional green
            // label + the rich Html table) so the Locals pane matches the output pane.
            public static string ValueHtml(object? value, string? label)
            {
                var sb = new StringBuilder();
                if (!string.IsNullOrEmpty(label))
                    sb.Append("<div style='font-weight:bold;font-size:14px;margin:4px 0 3px 0;padding-bottom:2px;color:~GR~;border-bottom:1px dotted ~GR~'>")
                      .Append(HtmlEsc(label)).Append("</div>");
                sb.Append(Html(value, 0));
                return sb.ToString();
            }

            private static string Html(object? value, int depth)
            {
                if (value is null) return "<i style='opacity:0.6'>null</i>";
                if (value is bool bl) return BoolGlyph(bl);                              // ✓/✗ glyph
                if (value is string s) return IsUrl(s) ? Anchor(s.Trim()) : HtmlEsc(s);  // bare URL → link
                var t = value.GetType();
                // [Flags] enums → chips for each set flag (plain enums fall through to ToString below).
                if (t.IsEnum && t.IsDefined(typeof(FlagsAttribute), false)) return FlagsEnum(value);
                if (IsScalar(t)) return HtmlEsc(value.ToString());
                // At the depth cap, a compact "Type (N items)"/"Type { … }" summary beats a raw ToString.
                // (True collapsible nodes aren't possible in the HtmlLabel renderer — no JS / <details>.)
                if (depth >= MaxDepth) return DepthSummary(value, t);

                // Library-aware renderers (JSON, XML, DataTable/DataSet, DataFrame, exceptions, numerics,
                // charts, …). Run before the image / enumerable branches so e.g. XDocument isn't treated as
                // a byte source and a JArray isn't tabled element-by-element.
                if (TrySpecial(value, t, depth) is { } special) return special;

                // Image bytes (PNG/JPEG/GIF/BMP/WebP) → inline <img> via a data URI. Checked before the
                // IEnumerable branch (a byte[] is IEnumerable<byte>, which would otherwise table it).
                if (value is byte[] raw && ImageMime(raw) is { } mime)
                    return ImgTag(mime, raw);

                // Imaging wrappers that expose encoded bytes through a byte[] accessor — ToArray()
                // (SkiaSharp SKData via SKImage.Encode(...), MemoryStream), AsBytes() (Maui.Graphics
                // IImage), ToByteArray() (Magick.NET MagickImage). Rendered as an image only if the bytes
                // really are one; otherwise fall through to normal handling.
                if (value is not byte[] && ImageBytesFrom(value, t) is { } arr && ImageMime(arr) is { } m2)
                    return ImgTag(m2, arr);

                // Non-image raw bytes / streams → compact hex+ASCII dump (a byte[] would otherwise table
                // one byte per row; a Stream would dump its CanRead/Length/… properties).
                if (value is byte[] bytes) return HexDump(bytes, bytes.Length);
                if (value is Stream stream) return DumpStream(stream);
                // IAsyncEnumerable<T> → drain (capped) on this thread and render like a normal sequence.
                if (TryAsyncEnumerable(value, t, depth) is { } asyncHtml) return asyncHtml;

                if (value is IEnumerable seq)
                {
                    var items = new List<object?>();
                    foreach (var o in seq) { items.Add(o); if (items.Count >= MaxRows) break; }
                    var elem = items.Count > 0 ? items[0]?.GetType() : null;
                    // One column per property only when elements are complex objects — NOT scalars and
                    // NOT themselves collections (those render recursively as nested tables per cell).
                    var tabular = elem != null && !IsScalar(elem)
                                  && !(typeof(IEnumerable).IsAssignableFrom(elem) && elem != typeof(string));
                    var members = tabular ? Members(elem!) : Array.Empty<MemberInfo>();   // tabular ⇒ elem != null
                    var sb = new StringBuilder(Tbl);
                    if (members.Length > 0)
                    {
                        sb.Append("<tr>");
                        foreach (var m in members) sb.Append(Th).Append(HtmlEsc(m.Name)).Append("</th>");
                        sb.Append("</tr>");
                        var r = 0;
                        foreach (var it in items)
                        {
                            var td = (r++ % 2 == 1) ? TdAlt : Td;   // zebra striping on odd rows
                            sb.Append("<tr>");
                            foreach (var m in members) sb.Append(td).Append(Html(Read(m, it), depth + 1)).Append("</td>");
                            sb.Append("</tr>");
                        }
                    }
                    else
                    {
                        sb.Append("<tr>").Append(Th).Append("Value</th></tr>");
                        var r = 0;
                        foreach (var it in items)
                            sb.Append("<tr>").Append((r++ % 2 == 1) ? TdAlt : Td).Append(Html(it, depth + 1)).Append("</td></tr>");
                    }
                    return sb.Append("</table>").ToString();
                }

                var ob = new StringBuilder(Tbl);
                foreach (var m in Members(t))
                    ob.Append("<tr>").Append(Th).Append(HtmlEsc(m.Name)).Append("</th>").Append(Td)
                      .Append(Html(Read(m, value), depth + 1)).Append("</td></tr>");
                return ob.Append("</table>").ToString();
            }

            // Public instance properties AND fields (so tuples / field-based structs dump as tables too;
            // ValueTuple exposes Item1, Item2, … as fields). Indexers excluded.
            private static MemberInfo[] Members(Type t)
            {
                var props = t.GetProperties(BindingFlags.Public | BindingFlags.Instance)
                             .Where(p => p.CanRead && p.GetIndexParameters().Length == 0)
                             .Cast<MemberInfo>();
                var fields = t.GetFields(BindingFlags.Public | BindingFlags.Instance).Cast<MemberInfo>();
                return props.Concat(fields).ToArray();
            }
            private static object? Read(MemberInfo m, object? o)
            {
                if (o is null) return null;
                try { return m is PropertyInfo p ? p.GetValue(o) : m is FieldInfo f ? f.GetValue(o) : null; }
                catch { return null; }
            }
            private static bool IsScalar(Type t)
            {
                t = Nullable.GetUnderlyingType(t) ?? t;
                return t.IsPrimitive || t.IsEnum || t == typeof(string) || t == typeof(decimal)
                    || t == typeof(DateTime) || t == typeof(DateTimeOffset) || t == typeof(TimeSpan) || t == typeof(Guid)
                    || t == typeof(DateOnly) || t == typeof(TimeOnly);
            }
            private static string HtmlEsc(string? s) => (s ?? "")
                .Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;");

            private static string ImgTag(string mime, byte[] bytes) =>
                $"<img src='data:{mime};base64,{Convert.ToBase64String(bytes)}' style='max-width:100%;height:auto' />";

            // Pull encoded image bytes out of a library's image object via reflection (this code is
            // compiled without references to any imaging library). Tried in order:
            //   1. byte[] accessor — ToArray() (SkiaSharp SKData, MemoryStream), AsBytes() (Maui.Graphics
            //      IImage), ToByteArray() (Magick.NET MagickImage). Optional args are defaulted.
            //   2. parameterless Encode() returning an encoded-data wrapper (SkiaSharp SKImage/SKBitmap/
            //      SKPicture.Encode() → SKData) — recurse to step 1 on the wrapper.
            //   3. single-Stream Save(Stream) instance method (UI framework bitmaps, …).
            //   4. SixLabors.ImageSharp.Image → static ImageExtensions.SaveAsPng(image, stream).
            private static readonly string[] ImageByteMethods = { "ToArray", "AsBytes", "ToByteArray" };
            private static byte[]? ImageBytesFrom(object value, Type t) => ImageBytesFrom(value, t, 0);
            private static byte[]? ImageBytesFrom(object value, Type t, int hop)
            {
                if (hop > 2) return null;
                var methods = t.GetMethods(BindingFlags.Public | BindingFlags.Instance);

                foreach (var name in ImageByteMethods)
                {
                    var m = methods.FirstOrDefault(mi => mi.Name == name && mi.ReturnType == typeof(byte[])
                                && mi.GetParameters().All(p => p.IsOptional));
                    if (m is null) continue;
                    try { if (InvokeOptional(m, value) is byte[] b) return b; } catch { }
                }

                var enc = methods.FirstOrDefault(mi => mi.Name == "Encode" && mi.ReturnType != typeof(void)
                              && mi.ReturnType != typeof(byte[]) && mi.GetParameters().All(p => p.IsOptional));
                if (enc != null)
                {
                    object? data = null;
                    try { data = InvokeOptional(enc, value); } catch { }
                    if (data != null && ImageBytesFrom(data, data.GetType(), hop + 1) is { } b) return b;
                }

                var save = methods.FirstOrDefault(mi => mi.Name == "Save" && mi.ReturnType == typeof(void)
                               && mi.GetParameters() is { Length: 1 } ps && typeof(Stream).IsAssignableFrom(ps[0].ParameterType));
                if (save != null)
                {
                    try { using var ms = new MemoryStream(); save.Invoke(value, new object[] { ms }); if (ms.Length > 0) return ms.ToArray(); }
                    catch { }
                }

                if ((t.Namespace ?? "").StartsWith("SixLabors.ImageSharp"))
                {
                    var ext = Type.GetType("SixLabors.ImageSharp.ImageExtensions, SixLabors.ImageSharp");
                    var sp = ext?.GetMethods().FirstOrDefault(mi => mi.Name == "SaveAsPng"
                                 && mi.GetParameters() is { Length: 2 } p2 && typeof(Stream).IsAssignableFrom(p2[1].ParameterType));
                    if (sp != null)
                    {
                        try { using var ms = new MemoryStream(); sp.Invoke(null, new object[] { value, ms }); if (ms.Length > 0) return ms.ToArray(); }
                        catch { }
                    }
                }
                return null;
            }

            // Invoke a method whose parameters are all optional, letting the runtime supply the declared
            // defaults (Type.Missing + OptionalParamBinding).
            private static object? InvokeOptional(MethodInfo m, object target)
            {
                var args = m.GetParameters().Select(_ => Type.Missing).ToArray();
                return m.Invoke(target, BindingFlags.OptionalParamBinding, null, args, null);
            }

            // ---- library-aware renderers ------------------------------------------------------------
            // BCL types are matched directly; third-party types (Newtonsoft, Microsoft.Data.Analysis,
            // ScottPlot, Math.NET, …) by full type name via reflection, since this code is compiled
            // without references to those packages. Returns null to fall through to generic handling.

            private static string? TrySpecial(object value, Type t, int depth)
            {
                switch (value)
                {
                    case Exception ex:        return DumpException(ex);
                    case DataTable dt:        return DumpDataTable(dt);
                    case DataView dv:         return DumpDataTable(dv.ToTable());
                    case DataSet ds:          return DumpDataSet(ds);
                    case JsonNode jnode:      return JNode(jnode, depth);          // objects/arrays → tables
                    case JsonDocument jdoc:   return JsonTable(jdoc.RootElement.GetRawText(), depth);
                    case JsonElement jel:     return JsonTable(jel.GetRawText(), depth);
                    case XNode xn:            return MarkupHighlight(xn.ToString());
                    case System.Xml.XmlNode x: return MarkupHighlight(x.OuterXml);
                    case Matrix4x4 m44:       return DumpMatrix4x4(m44);
                    case MarkdownText md:     return RenderMarkdown(md.Text);            // Util.Markdown(...)
                    case RawHtmlText rh:      return rh.Html;                            // Util.RawHtml(...)
                    case HRun hr:             return RenderHorizontalRun(hr, depth);     // Util.HorizontalRun(...)
                    case Uri uri:             return Anchor(uri.ToString());
                    case Match mt:            return DumpMatch(mt);
                    case MatchCollection mc:  return DumpMatchCollection(mc, depth);
                    case System.Net.Http.HttpResponseMessage resp: return DumpHttpResponse(resp);
                    case Type ty:             return Code(FriendlyType(ty), "~CT~");
                    case MethodBase mb:       return Code(MethodSig(mb), "~FG~");
                    case MemberInfo mem:      return Code(MemberLabel(mem), "~FG~");
                }

                // Lazy<T>: if not yet realised, show a click-to-evaluate link (LinqPad OnDemand style); once
                // forced, dump the value directly. Forcing .Value here would defeat the whole point.
                if (t.IsGenericType && t.GetGenericTypeDefinition() == typeof(Lazy<>))
                {
                    var created = t.GetProperty("IsValueCreated")?.GetValue(value) as bool? ?? false;
                    var valueProp = t.GetProperty("Value")!;
                    if (created) return Html(valueProp.GetValue(value), depth);
                    var arg = FriendlyType(t.GetGenericArguments()[0]);
                    return OnDemandHtml("Lazy<" + arg + "> — click to evaluate", () => valueProp.GetValue(value));
                }

                // Interface/array-shaped specials (checked before the generic IEnumerable branch).
                if (value is Array arr && arr.Rank >= 2) return DumpMultiArray(arr, depth);  // T[,] grid
                if (TryDictionary(value, depth) is { } dictHtml) return dictHtml;            // Key/Value table
                if (TryGrouping(value, depth) is { } grpHtml) return grpHtml;                // IGrouping<,>
                if (TryColor(value, t) is { } colorHtml) return colorHtml;                   // swatch + hex

                // System.Numerics values with a good ToString() — show formatted, not a field table.
                if (value is BigInteger or Complex or Vector2 or Vector3 or Vector4 or Quaternion or Plane or Matrix3x2)
                    return "<code>" + HtmlEsc(value.ToString()) + "</code>";

                var fn = t.FullName ?? "";

                // Newtonsoft.Json — normalise via its JSON text, then render objects/arrays as tables.
                if (InheritsFromName(t, "Newtonsoft.Json.Linq.JToken"))
                    return JsonTable(value.ToString() ?? "", depth);

                // Microsoft.Data.Analysis.DataFrame — render rows × columns as a table.
                if (fn == "Microsoft.Data.Analysis.DataFrame")
                    return DumpDataFrame(value);

                // Math.NET Numerics matrices/vectors — their ToString() lays out a readable grid.
                if (InheritsFromName(t, "MathNet.Numerics.LinearAlgebra.Matrix`1")
                    || InheritsFromName(t, "MathNet.Numerics.LinearAlgebra.Vector`1"))
                    return CodeBlock(value.ToString() ?? "");

                // ScottPlot (v5, cross-platform/SkiaSharp) — Plot.GetImageBytes(w, h) → inline image.
                if (fn.StartsWith("ScottPlot.") && ChartImage(value, t) is { } chart)
                    return chart;

                // HtmlAgilityPack / AngleSharp documents & nodes — syntax-highlight their markup.
                if (fn.StartsWith("HtmlAgilityPack.") || fn.StartsWith("AngleSharp."))
                {
                    var html = StringProp(value, "OuterHtml") ?? TryInvokeString(value, "ToHtml");
                    if (html != null) return MarkupHighlight(html);
                }

                return null;
            }

            private static string CodeBlock(string s) =>
                "<pre style='white-space:pre-wrap;margin:2px 0;color:~FG~'>" + HtmlEsc(s) + "</pre>";

            // JSON → tables. Objects render as a Name/Value table; arrays of objects render columnar
            // (header = union of keys, one row per element); arrays of scalars as a single Value column;
            // nested objects/arrays recurse as nested tables. Used for both System.Text.Json and (via its
            // JSON text) Newtonsoft. Falls back to indented JSON text if the text won't parse.
            private static string JsonTable(string json, int depth)
            {
                try { return JNode(JsonNode.Parse(json), depth); }
                catch { return CodeBlock(json); }
            }

            private static string JNode(JsonNode? node, int depth)
            {
                if (node is null) return Span("~CB~", "null");
                if (depth >= MaxDepth) return CodeBlock(node.ToJsonString());
                switch (node)
                {
                    case JsonArray arr:  return JArrayHtml(arr, depth);
                    case JsonObject obj: return JObjectHtml(obj, depth);
                    default:             // JsonValue scalar — colour by JSON type (string/number/bool/null)
                        var color = node.GetValueKind() switch
                        {
                            JsonValueKind.String                       => "~CS~",
                            JsonValueKind.Number                       => "~CN~",
                            JsonValueKind.True or JsonValueKind.False  => "~CB~",
                            JsonValueKind.Null                         => "~CB~",
                            _                                          => "~FG~",
                        };
                        return Span(color, node.ToString());
                }
            }

            // A coloured inline span; the colour token is replaced per-theme by the host.
            private static string Span(string colorToken, string text) =>
                "<span style='color:" + colorToken + "'>" + HtmlEsc(text) + "</span>";

            // Syntax-highlight XML/HTML markup: tag names, attribute names/values, comments and text each
            // get a colour token (replaced per-theme by the host). Best-effort scan, not a full parser.
            private static string MarkupHighlight(string markup)
            {
                var sb = new StringBuilder("<pre style='white-space:pre-wrap;margin:2px 0;color:~FG~'>");
                int i = 0, n = markup.Length;
                while (i < n)
                {
                    if (markup[i] == '<')
                    {
                        var end = markup.IndexOf('>', i);
                        if (end < 0) { sb.Append(Span("~FG~", markup.Substring(i))); break; }
                        sb.Append(HighlightTag(markup.Substring(i, end - i + 1)));
                        i = end + 1;
                    }
                    else
                    {
                        var lt = markup.IndexOf('<', i);
                        if (lt < 0) lt = n;
                        sb.Append(Span("~FG~", markup.Substring(i, lt - i)));
                        i = lt;
                    }
                }
                return sb.Append("</pre>").ToString();
            }

            private static string HighlightTag(string tag)
            {
                // Comments, CDATA, doctype and processing instructions → one comment colour.
                if (tag.StartsWith("<!") || tag.StartsWith("<?")) return Span("~CC~", tag);

                var m = Regex.Match(tag, @"^<\s*(/?)\s*([\w:.\-]+)(.*?)(/?)>$", RegexOptions.Singleline);
                if (!m.Success) return Span("~CT~", tag);

                const string p = "<span style='color:~FG~'>";   // punctuation in the inherited foreground
                var sb = new StringBuilder();
                sb.Append(p).Append("&lt;").Append(m.Groups[1].Value).Append("</span>")   // '<' or '</'
                  .Append(Span("~CT~", m.Groups[2].Value));                                // element name
                foreach (Match a in Regex.Matches(m.Groups[3].Value, @"([\w:.\-]+)(\s*=\s*(""[^""]*""|'[^']*'|[^\s/>]+))?"))
                {
                    if (a.Value.Trim().Length == 0) continue;
                    sb.Append(' ').Append(Span("~CA~", a.Groups[1].Value));               // attribute name
                    if (a.Groups[2].Success)
                        sb.Append(p).Append("=</span>").Append(Span("~CV~", a.Groups[3].Value)); // = value
                }
                sb.Append(p).Append(m.Groups[4].Value).Append("&gt;").Append("</span>");  // optional '/' then '>'
                return sb.ToString();
            }

            // Read a public string property by name (e.g. HtmlAgilityPack OuterHtml); null if absent.
            private static string? StringProp(object value, string name)
            {
                try { return value.GetType().GetProperty(name)?.GetValue(value) as string; }
                catch { return null; }
            }

            // Invoke a public parameterless (or all-optional) string-returning method by name; null if absent.
            private static string? TryInvokeString(object value, string method)
            {
                var m = value.GetType().GetMethods(BindingFlags.Public | BindingFlags.Instance)
                             .FirstOrDefault(mi => mi.Name == method && mi.ReturnType == typeof(string)
                                 && mi.GetParameters().All(p => p.IsOptional));
                if (m is null) return null;
                try { return InvokeOptional(m, value) as string; }
                catch { return null; }
            }

            private static string JObjectHtml(JsonObject obj, int depth)
            {
                var sb = new StringBuilder(Tbl);
                var r = 0;
                foreach (var kv in obj)
                {
                    var td = (r++ % 2 == 1) ? TdAlt : Td;
                    sb.Append("<tr>").Append(Th).Append(Span("~CK~", kv.Key)).Append("</th>")
                      .Append(td).Append(JNode(kv.Value, depth + 1)).Append("</td></tr>");
                }
                return r == 0 ? "<i style='opacity:0.6'>{}</i>" : sb.Append("</table>").ToString();
            }

            private static string JArrayHtml(JsonArray arr, int depth)
            {
                if (arr.Count == 0) return "<i style='opacity:0.6'>[]</i>";
                var sb = new StringBuilder(Tbl);

                // Columnar layout when every element is an object: header = union of keys (first-seen order).
                if (arr.All(e => e is JsonObject))
                {
                    var keys = new List<string>();
                    var seen = new HashSet<string>();
                    foreach (JsonObject e in arr.Cast<JsonObject>())
                        foreach (var kv in e) if (seen.Add(kv.Key)) keys.Add(kv.Key);

                    sb.Append("<tr>");
                    foreach (var k in keys) sb.Append(Th).Append(Span("~CK~", k)).Append("</th>");
                    sb.Append("</tr>");

                    var r = 0;
                    foreach (JsonObject e in arr.Cast<JsonObject>())
                    {
                        if (r >= MaxRows) break;
                        var td = (r++ % 2 == 1) ? TdAlt : Td;
                        sb.Append("<tr>");
                        foreach (var k in keys)
                        {
                            var cell = e.TryGetPropertyValue(k, out var v) ? v : null;
                            sb.Append(td).Append(JNode(cell, depth + 1)).Append("</td>");
                        }
                        sb.Append("</tr>");
                    }
                }
                else   // scalars / mixed / nested arrays → single Value column
                {
                    sb.Append("<tr>").Append(Th).Append("Value</th></tr>");
                    var r = 0;
                    foreach (var e in arr)
                    {
                        if (r >= MaxRows) break;
                        var td = (r++ % 2 == 1) ? TdAlt : Td;
                        sb.Append("<tr>").Append(td).Append(JNode(e, depth + 1)).Append("</td></tr>");
                    }
                }
                return sb.Append("</table>").ToString();
            }

            private static string DumpException(Exception ex)
            {
                var sb = new StringBuilder();
                for (Exception? e = ex; e != null; e = e.InnerException)
                {
                    sb.Append("<div style='margin:3px 0'><b style='color:~GR~'>")
                      .Append(HtmlEsc(e.GetType().FullName)).Append("</b>: ")
                      .Append(HtmlEsc(e.Message)).Append("</div>");
                    if (!string.IsNullOrEmpty(e.StackTrace))
                        sb.Append("<pre style='white-space:pre-wrap;margin:0 0 6px 0;color:~FG~;opacity:0.8'>")
                          .Append(HtmlEsc(e.StackTrace)).Append("</pre>");
                }
                return sb.ToString();
            }

            private static string DumpDataTable(DataTable dt)
            {
                var sb = new StringBuilder(Tbl).Append("<tr>");
                foreach (DataColumn c in dt.Columns) sb.Append(Th).Append(HtmlEsc(c.ColumnName)).Append("</th>");
                sb.Append("</tr>");
                var r = 0;
                foreach (DataRow row in dt.Rows)
                {
                    if (r >= MaxRows) break;
                    var td = (r++ % 2 == 1) ? TdAlt : Td;
                    sb.Append("<tr>");
                    foreach (DataColumn c in dt.Columns)
                        sb.Append(td).Append(Html(row[c] is DBNull ? null : row[c], 1)).Append("</td>");
                    sb.Append("</tr>");
                }
                return sb.Append("</table>").ToString();
            }

            private static string DumpDataSet(DataSet ds)
            {
                var sb = new StringBuilder();
                foreach (DataTable dt in ds.Tables)
                    sb.Append("<div style='font-weight:bold;margin:4px 0 2px'>")
                      .Append(HtmlEsc(dt.TableName)).Append("</div>").Append(DumpDataTable(dt));
                return sb.ToString();
            }

            private static string? DumpDataFrame(object df)
            {
                var dt = df.GetType();
                if (dt.GetProperty("Columns")?.GetValue(df) is not IEnumerable cols
                    || dt.GetProperty("Rows")?.GetValue(df) is not IEnumerable rows) return null;
                var sb = new StringBuilder(Tbl).Append("<tr>");
                foreach (var c in cols)
                    sb.Append(Th).Append(HtmlEsc(c?.GetType().GetProperty("Name")?.GetValue(c)?.ToString() ?? "")).Append("</th>");
                sb.Append("</tr>");
                var r = 0;
                foreach (var row in rows)
                {
                    if (r >= MaxRows) break;
                    var td = (r++ % 2 == 1) ? TdAlt : Td;
                    sb.Append("<tr>");
                    if (row is IEnumerable cells && row is not string)
                        foreach (var cell in cells) sb.Append(td).Append(Html(cell, 1)).Append("</td>");
                    sb.Append("</tr>");
                }
                return sb.Append("</table>").ToString();
            }

            private static string DumpMatrix4x4(Matrix4x4 m)
            {
                var v = new[,] { { m.M11, m.M12, m.M13, m.M14 }, { m.M21, m.M22, m.M23, m.M24 },
                                 { m.M31, m.M32, m.M33, m.M34 }, { m.M41, m.M42, m.M43, m.M44 } };
                var sb = new StringBuilder(Tbl);
                for (var i = 0; i < 4; i++)
                {
                    sb.Append("<tr>");
                    for (var j = 0; j < 4; j++) sb.Append(Td).Append(HtmlEsc(v[i, j].ToString())).Append("</td>");
                    sb.Append("</tr>");
                }
                return sb.Append("</table>").ToString();
            }

            // ScottPlot Plot.GetImageBytes(int width, int height[, format]) → PNG/JPEG bytes.
            private static string? ChartImage(object value, Type t)
            {
                var m = t.GetMethods(BindingFlags.Public | BindingFlags.Instance)
                         .FirstOrDefault(mi => mi.Name == "GetImageBytes" && mi.ReturnType == typeof(byte[]));
                if (m is null) return null;
                var ps = m.GetParameters();
                var args = ps.Select((p, i) =>
                    p.IsOptional ? Type.Missing
                    : p.ParameterType == typeof(int) ? (object)(i == 0 ? 800 : 480)
                    : Type.Missing).ToArray();
                try { if (m.Invoke(value, BindingFlags.OptionalParamBinding, null, args, null) is byte[] b && ImageMime(b) is { } mime) return ImgTag(mime, b); }
                catch { }
                return null;
            }

            // Walk the base-type chain; matches an exact full name or an open-generic name like "Foo`1".
            private static bool InheritsFromName(Type? t, string fullName)
            {
                for (; t != null; t = t.BaseType)
                {
                    var n = t.FullName ?? "";
                    if (n == fullName) return true;
                    var br = n.IndexOf('[');
                    if (br > 0 && n.Substring(0, br) == fullName) return true;
                }
                return false;
            }

            // Sniff common image formats by magic bytes; null if the bytes aren't a recognised image.
            private static string? ImageMime(byte[] b)
            {
                if (b.Length >= 8 && b[0]==0x89 && b[1]==0x50 && b[2]==0x4E && b[3]==0x47) return "image/png";
                if (b.Length >= 3 && b[0]==0xFF && b[1]==0xD8 && b[2]==0xFF) return "image/jpeg";
                if (b.Length >= 4 && b[0]==0x47 && b[1]==0x49 && b[2]==0x46 && b[3]==0x38) return "image/gif";
                if (b.Length >= 2 && b[0]==0x42 && b[1]==0x4D) return "image/bmp";
                if (b.Length >= 12 && b[0]==0x52 && b[1]==0x49 && b[2]==0x46 && b[3]==0x46
                    && b[8]==0x57 && b[9]==0x45 && b[10]==0x42 && b[11]==0x50) return "image/webp";
                return null;
            }

            // ---- extended Dump renderers --------------------------------------------------------------

            private static string BoolGlyph(bool b) =>
                b ? "<span style='color:~CN~'>✓ true</span>" : "<span style='color:~CB~'>✗ false</span>";

            private static bool IsUrl(string? s) =>
                !string.IsNullOrEmpty(s) && Regex.IsMatch(s.Trim(), @"^https?://\S+$", RegexOptions.IgnoreCase);

            private static string Anchor(string url) =>
                "<a href='" + HtmlEsc(url) + "' style='color:~LK~'>" + HtmlEsc(url) + "</a>";

            private static string Code(string text, string colorToken) =>
                "<code style='color:" + colorToken + "'>" + HtmlEsc(text) + "</code>";

            // [Flags] enum → a chip per set flag (ToString already comma-joins them).
            private static string FlagsEnum(object value)
            {
                var text = value.ToString() ?? "";
                var parts = text.Split(new[] { ", " }, StringSplitOptions.RemoveEmptyEntries);
                if (parts.Length <= 1) return HtmlEsc(text);
                var sb = new StringBuilder();
                foreach (var p in parts)
                    sb.Append("<span style='display:inline-block;border:1px solid #888;border-radius:3px;padding:0 5px;margin:0 4px 2px 0;background-color:~RB~;color:~FG~'>")
                      .Append(HtmlEsc(p)).Append("</span>");
                return sb.ToString();
            }

            // Compact summary at the MaxDepth cap (the HtmlLabel renderer can't do expand/collapse — no JS).
            private static string DepthSummary(object value, Type t)
            {
                var name = HtmlEsc(FriendlyType(t));
                if (value is IEnumerable e && value is not string)
                {
                    var n = 0; foreach (var _ in e) { if (++n > MaxRows) break; }
                    return "<i style='opacity:0.7'>" + name + " (" + n + (n > MaxRows ? "+" : "") + " items)</i>";
                }
                return "<i style='opacity:0.7'>" + name + " { … }</i>";
            }

            // IAsyncEnumerable<T> → drain on the calling thread (capped) via reflection, then render the
            // collected items like a normal sequence. Best-effort: any failure falls through to null.
            private static string? TryAsyncEnumerable(object value, Type t, int depth)
            {
                var iface = t.GetInterfaces().FirstOrDefault(i => i.IsGenericType
                                && i.GetGenericTypeDefinition() == typeof(IAsyncEnumerable<>));
                if (iface is null) return null;
                var items = new List<object?>();
                try
                {
                    var en = iface.GetMethod("GetAsyncEnumerator")
                                 ?.Invoke(value, new object?[] { default(System.Threading.CancellationToken) });
                    if (en is null) return null;
                    var et = en.GetType();
                    var moveNext = et.GetMethod("MoveNextAsync");
                    var current = et.GetProperty("Current");
                    if (moveNext is null || current is null) return null;
                    while (items.Count < MaxRows)
                    {
                        var vt = moveNext.Invoke(en, null);
                        var task = vt?.GetType().GetMethod("AsTask")?.Invoke(vt, null) as System.Threading.Tasks.Task<bool>;
                        if (task is null || !task.GetAwaiter().GetResult()) break;
                        items.Add(current.GetValue(en));
                    }
                }
                catch { return null; }
                return Html(items, depth);
            }

            // 2-D array → grid; 3-D+ → flattened rows with an [i,j,…] index label.
            private static string DumpMultiArray(Array a, int depth)
            {
                var sb = new StringBuilder(Tbl);
                if (a.Rank == 2)
                {
                    int rows = a.GetLength(0), cols = a.GetLength(1);
                    for (var i = 0; i < rows && i < MaxRows; i++)
                    {
                        var td = (i % 2 == 1) ? TdAlt : Td;
                        sb.Append("<tr>");
                        for (var j = 0; j < cols; j++) sb.Append(td).Append(Html(a.GetValue(i, j), depth + 1)).Append("</td>");
                        sb.Append("</tr>");
                    }
                    return sb.Append("</table>").ToString();
                }
                sb.Append("<tr>").Append(Th).Append("Index</th>").Append(Th).Append("Value</th></tr>");
                var idx = new int[a.Rank];
                var r = 0;
                foreach (var item in a)
                {
                    if (r >= MaxRows) break;
                    var td = (r++ % 2 == 1) ? TdAlt : Td;
                    sb.Append("<tr>").Append(td).Append("[").Append(string.Join(",", idx)).Append("]</td>")
                      .Append(td).Append(Html(item, depth + 1)).Append("</td></tr>");
                    for (var d = a.Rank - 1; d >= 0; d--) { if (++idx[d] < a.GetLength(d)) break; idx[d] = 0; }
                }
                return sb.Append("</table>").ToString();
            }

            // Dictionaries (Hashtable, Dictionary<,>, ConcurrentDictionary, ExpandoObject, …) → 2-col table.
            private static string? TryDictionary(object value, int depth)
            {
                var pairs = new List<(object? k, object? v)>();
                if (value is IDictionary ng)
                {
                    foreach (DictionaryEntry e in ng) { if (pairs.Count >= MaxRows) break; pairs.Add((e.Key, e.Value)); }
                }
                else
                {
                    var gi = value.GetType().GetInterfaces().FirstOrDefault(i =>
                        i.IsGenericType && i.GetGenericTypeDefinition() == typeof(IDictionary<,>));
                    if (gi is null || value is not IEnumerable seq) return null;
                    foreach (var item in seq)
                    {
                        if (pairs.Count >= MaxRows) break;
                        if (item is null) continue;
                        var it = item.GetType();
                        pairs.Add((it.GetProperty("Key")?.GetValue(item), it.GetProperty("Value")?.GetValue(item)));
                    }
                }
                if (pairs.Count == 0) return "<i style='opacity:0.6'>{}</i>";
                var sb = new StringBuilder(Tbl).Append("<tr>").Append(Th).Append("Key</th>").Append(Th).Append("Value</th></tr>");
                var r = 0;
                foreach (var (k, v) in pairs)
                {
                    var td = (r++ % 2 == 1) ? TdAlt : Td;
                    sb.Append("<tr>").Append(td).Append(Html(k, depth + 1)).Append("</td>")
                      .Append(td).Append(Html(v, depth + 1)).Append("</td></tr>");
                }
                return sb.Append("</table>").ToString();
            }

            // LINQ IGrouping<TKey,TElement> → "Key: …" header above the grouped elements (as a table).
            private static string? TryGrouping(object value, int depth)
            {
                var gi = value.GetType().GetInterfaces().FirstOrDefault(i =>
                    i.IsGenericType && i.GetGenericTypeDefinition() == typeof(IGrouping<,>));
                if (gi is null || value is not IEnumerable seq) return null;
                var key = gi.GetProperty("Key")?.GetValue(value);
                var items = new List<object?>();
                foreach (var e in seq) { if (items.Count >= MaxRows) break; items.Add(e); }
                return "<div style='margin:2px 0'><b style='color:~GR~'>Key:</b> " + Html(key, depth + 1) + "</div>"
                     + Html(items, depth);
            }

            // System.Drawing / UI framework / SkiaSharp colour → swatch + #AARRGGBB (matched by type name,
            // components via R/G/B/A or SkiaSharp's Red/Green/Blue/Alpha — no imaging refs needed).
            private static string? TryColor(object value, Type t)
            {
                var fn = t.FullName ?? "";
                if (fn != "System.Drawing.Color" && fn != string.Concat("Aval", "onia.Media.Color") && fn != "SkiaSharp.SKColor") return null;
                byte? Comp(string a, string b)
                {
                    if (t.GetProperty(a)?.GetValue(value) is byte x) return x;
                    if (t.GetProperty(b)?.GetValue(value) is byte y) return y;
                    return null;
                }
                var r = Comp("R", "Red"); var g = Comp("G", "Green"); var b = Comp("B", "Blue");
                var a = Comp("A", "Alpha") ?? (byte)255;
                if (r is null || g is null || b is null) return null;
                var inv = System.Globalization.CultureInfo.InvariantCulture;
                var hex = "#" + a.ToString("X2") + r.Value.ToString("X2") + g.Value.ToString("X2") + b.Value.ToString("X2");
                var css = "rgba(" + r.Value + "," + g.Value + "," + b.Value + "," + (a / 255.0).ToString("0.###", inv) + ")";
                return "<span style='display:inline-block;width:12px;height:12px;border:1px solid #888;background-color:" + css
                     + ";vertical-align:middle;margin-right:6px'></span>" + Code(hex, "~FG~");
            }

            private static readonly Dictionary<Type, string> TypeAliases = new()
            {
                [typeof(int)] = "int", [typeof(long)] = "long", [typeof(short)] = "short", [typeof(byte)] = "byte",
                [typeof(bool)] = "bool", [typeof(string)] = "string", [typeof(double)] = "double", [typeof(float)] = "float",
                [typeof(decimal)] = "decimal", [typeof(object)] = "object", [typeof(char)] = "char", [typeof(void)] = "void",
                [typeof(uint)] = "uint", [typeof(ulong)] = "ulong", [typeof(sbyte)] = "sbyte", [typeof(ushort)] = "ushort",
            };
            private static string FriendlyType(Type t)
            {
                if (Nullable.GetUnderlyingType(t) is { } u) return FriendlyType(u) + "?";
                if (t.IsArray) return FriendlyType(t.GetElementType()!) + "[" + new string(',', t.GetArrayRank() - 1) + "]";
                if (TypeAliases.TryGetValue(t, out var alias)) return alias;
                if (!t.IsGenericType) return t.Name;
                var name = t.Name; var tick = name.IndexOf('`'); if (tick > 0) name = name.Substring(0, tick);
                return name + "<" + string.Join(", ", t.GetGenericArguments().Select(FriendlyType)) + ">";
            }
            private static string MethodSig(MethodBase m)
            {
                var ps = string.Join(", ", m.GetParameters().Select(p => FriendlyType(p.ParameterType) + " " + p.Name));
                var owner = m.DeclaringType is { } d ? FriendlyType(d) + "." : "";
                var ret = m is MethodInfo mi ? FriendlyType(mi.ReturnType) + " " : "";
                return ret + owner + m.Name + "(" + ps + ")";
            }
            private static string MemberLabel(MemberInfo m)
            {
                var owner = m.DeclaringType is { } d ? FriendlyType(d) + "." : "";
                var ty = m switch { PropertyInfo p => FriendlyType(p.PropertyType) + " ", FieldInfo f => FriendlyType(f.FieldType) + " ", _ => "" };
                return ty + owner + m.Name;
            }

            private static string DumpMatch(Match m)
            {
                if (!m.Success) return "<i style='opacity:0.6'>(no match)</i>";
                var sb = new StringBuilder(Tbl).Append("<tr>").Append(Th).Append("Group</th>")
                            .Append(Th).Append("Value</th>").Append(Th).Append("Index</th></tr>");
                var r = 0;
                foreach (Group g in m.Groups)
                {
                    var td = (r++ % 2 == 1) ? TdAlt : Td;
                    sb.Append("<tr>").Append(td).Append(HtmlEsc(g.Name)).Append("</td>")
                      .Append(td).Append(g.Success ? HtmlEsc(g.Value) : "<i style='opacity:0.6'>—</i>").Append("</td>")
                      .Append(td).Append(g.Success ? g.Index.ToString() : "").Append("</td></tr>");
                }
                return sb.Append("</table>").ToString();
            }
            private static string DumpMatchCollection(MatchCollection mc, int depth)
            {
                if (mc.Count == 0) return "<i style='opacity:0.6'>(no matches)</i>";
                var sb = new StringBuilder(Tbl).Append("<tr>").Append(Th).Append("#</th>")
                            .Append(Th).Append("Value</th>").Append(Th).Append("Index</th></tr>");
                var r = 0;
                foreach (Match m in mc)
                {
                    if (r >= MaxRows) break;
                    var td = (r % 2 == 1) ? TdAlt : Td;
                    sb.Append("<tr>").Append(td).Append(r.ToString()).Append("</td>")
                      .Append(td).Append(HtmlEsc(m.Value)).Append("</td>")
                      .Append(td).Append(m.Index.ToString()).Append("</td></tr>");
                    r++;
                }
                return sb.Append("</table>").ToString();
            }

            private static string DumpHttpResponse(System.Net.Http.HttpResponseMessage r)
            {
                var sb = new StringBuilder();
                sb.Append("<div style='margin:2px 0'><b style='color:~GR~'>")
                  .Append((int)r.StatusCode).Append(' ').Append(HtmlEsc(r.StatusCode.ToString())).Append("</b> ")
                  .Append(HtmlEsc(r.ReasonPhrase ?? "")).Append("</div>");
                var hb = new StringBuilder(Tbl).Append("<tr>").Append(Th).Append("Header</th>").Append(Th).Append("Value</th></tr>");
                var rr = 0;
                void AddHeaders(IEnumerable<KeyValuePair<string, IEnumerable<string>>>? hs)
                {
                    if (hs is null) return;
                    foreach (var h in hs)
                    {
                        var td = (rr++ % 2 == 1) ? TdAlt : Td;
                        hb.Append("<tr>").Append(td).Append(HtmlEsc(h.Key)).Append("</td>")
                          .Append(td).Append(HtmlEsc(string.Join(", ", h.Value))).Append("</td></tr>");
                    }
                }
                AddHeaders(r.Headers);
                AddHeaders(r.Content?.Headers);
                if (rr > 0) sb.Append(hb.Append("</table>").ToString());
                try
                {
                    var body = r.Content?.ReadAsStringAsync().GetAwaiter().GetResult();
                    if (!string.IsNullOrEmpty(body))
                    {
                        if (body.Length > 4000) body = body.Substring(0, 4000) + " …";
                        sb.Append("<pre style='white-space:pre-wrap;margin:4px 0;color:~FG~'>").Append(HtmlEsc(body)).Append("</pre>");
                    }
                }
                catch { }
                return sb.ToString();
            }

            // Compact hex + ASCII dump for non-image bytes / streams.
            private static string HexDump(byte[] data, int len)
            {
                const int max = 1024;
                var n = Math.Min(len, max);
                var sb = new StringBuilder("<pre style='margin:2px 0;color:~FG~'>");
                for (var off = 0; off < n; off += 16)
                {
                    sb.Append(off.ToString("X8")).Append("  ");
                    var ascii = new StringBuilder();
                    for (var j = 0; j < 16; j++)
                    {
                        if (off + j < n) { var bb = data[off + j]; sb.Append(bb.ToString("X2")).Append(' '); ascii.Append(bb >= 32 && bb < 127 ? (char)bb : '.'); }
                        else sb.Append("   ");
                    }
                    sb.Append(' ').Append(HtmlEsc(ascii.ToString())).Append('\n');
                }
                if (len > max) sb.Append("… ").Append(len - max).Append(" more bytes");
                return sb.Append("</pre>").ToString();
            }
            private static string DumpStream(Stream s)
            {
                try
                {
                    if (!s.CanRead) return "<i style='opacity:0.6'>(unreadable stream)</i>";
                    long? pos = s.CanSeek ? s.Position : null;
                    var cap = s.CanSeek ? (int)Math.Min(s.Length, 1024) : 1024;
                    var buf = new byte[cap];
                    var read = s.Read(buf, 0, cap);
                    if (pos is { } p) s.Position = p;
                    var head = s.CanSeek ? "<div style='opacity:0.7;margin:2px 0'>" + s.Length + " bytes</div>" : "";
                    return head + HexDump(buf, read);
                }
                catch { return "<i style='opacity:0.6'>(stream)</i>"; }
            }

            // Side-by-side run (Util.HorizontalRun) — inline-block cells (flex isn't supported by the renderer).
            private static string RenderHorizontalRun(HRun hr, int depth)
            {
                var sb = new StringBuilder("<div>");
                foreach (var v in hr.Values)
                    sb.Append("<div style='display:inline-block;vertical-align:top;margin-right:14px'>")
                      .Append(Html(v, depth)).Append("</div>");
                return sb.Append("</div>").ToString();
            }

            // Minimal Markdown → HTML (headings, bold/italic, inline + fenced code, links, lists). Not full
            // CommonMark — enough for Dump output.
            private static string RenderMarkdown(string md)
            {
                var sb = new StringBuilder("<div style='color:~FG~'>");
                var lines = md.Replace("\r\n", "\n").Replace('\r', '\n').Split('\n');
                bool inCode = false, inList = false, ordered = false;
                var para = new StringBuilder();
                void FlushPara()
                {
                    if (para.Length == 0) return;
                    sb.Append("<p style='margin:4px 0'>").Append(MdInline(para.ToString())).Append("</p>");
                    para.Clear();
                }
                void CloseList() { if (inList) { sb.Append(ordered ? "</ol>" : "</ul>"); inList = false; } }
                foreach (var line in lines)
                {
                    if (line.TrimStart().StartsWith("```"))
                    {
                        if (!inCode) { FlushPara(); CloseList(); inCode = true; sb.Append("<pre style='white-space:pre-wrap;margin:4px 0;background-color:~RB~;padding:4px;font-family:monospace'>"); }
                        else { inCode = false; sb.Append("</pre>"); }
                        continue;
                    }
                    if (inCode) { sb.Append(HtmlEsc(line)).Append('\n'); continue; }
                    if (string.IsNullOrWhiteSpace(line)) { FlushPara(); CloseList(); continue; }

                    var h = Regex.Match(line, @"^(#{1,6})\s+(.*)$");
                    if (h.Success)
                    {
                        FlushPara(); CloseList();
                        var px = Math.Max(13, 21 - h.Groups[1].Value.Length * 2);
                        sb.Append("<div style='font-weight:bold;margin:6px 0 3px;font-size:").Append(px).Append("px'>")
                          .Append(MdInline(h.Groups[2].Value)).Append("</div>");
                        continue;
                    }
                    var ul = Regex.Match(line, @"^\s*[-*+]\s+(.*)$");
                    var ol = Regex.Match(line, @"^\s*\d+\.\s+(.*)$");
                    if (ul.Success || ol.Success)
                    {
                        FlushPara();
                        var wantOrdered = ol.Success;
                        if (inList && ordered != wantOrdered) CloseList();
                        if (!inList) { ordered = wantOrdered; sb.Append(ordered ? "<ol style='margin:4px 0 4px 20px'>" : "<ul style='margin:4px 0 4px 20px'>"); inList = true; }
                        sb.Append("<li>").Append(MdInline((ul.Success ? ul : ol).Groups[1].Value)).Append("</li>");
                        continue;
                    }
                    CloseList();
                    if (para.Length > 0) para.Append(' ');
                    para.Append(line.Trim());
                }
                FlushPara(); CloseList(); if (inCode) sb.Append("</pre>");
                return sb.Append("</div>").ToString();
            }
            private static string MdInline(string s)
            {
                s = HtmlEsc(s);
                s = Regex.Replace(s, @"`([^`]+)`", "<code style='background-color:~RB~;padding:0 3px;font-family:monospace'>$1</code>");
                s = Regex.Replace(s, @"\*\*([^*]+)\*\*", "<b>$1</b>");
                s = Regex.Replace(s, @"(?<!\*)\*(?!\*)([^*]+?)\*(?!\*)", "<i>$1</i>");
                s = Regex.Replace(s, @"\[([^\]]+)\]\(([^)]+)\)", "<a href='$2' style='color:~LK~'>$1</a>");
                return s;
            }

            private sealed class MarkdownText { public readonly string Text; public MarkdownText(string t) => Text = t; }
            private sealed class RawHtmlText { public readonly string Html; public RawHtmlText(string h) => Html = h; }
            private sealed class HRun { public readonly object?[] Values; public HRun(object?[] v) => Values = v; }
        }

        // ───────────────────────── Northwind sample data model ─────────────────────────
        // Typed EF Core model over the app-bundled Northwind SQLite DB so scripts can write LINQ-to-SQL:
        //   using var db = Util.Northwind();
        //   db.Products.Where(p => !p.Discontinued)
        //     .Select(p => new { p.ProductName, p.Category.CategoryName, p.UnitPrice }).Dump();
        // Property names match the SQLite columns 1:1; the awkward bits (the "Order Details" table name, its
        // composite key, the TEXT-stored Discontinued flag and every relationship) are configured in
        // NorthwindContext.OnModelCreating. Money columns are mapped as double, not decimal: SQLite's EF Core
        // provider stores decimal as TEXT and can't translate Sum/Average over it, which would break aggregates.
        public class Category
        {
            public int CategoryID { get; set; }
            public string? CategoryName { get; set; }
            public string? Description { get; set; }
            public byte[]? Picture { get; set; }
            public List<Product> Products { get; set; } = new();
        }

        public class Supplier
        {
            public int SupplierID { get; set; }
            public string CompanyName { get; set; } = "";
            public string? ContactName { get; set; }
            public string? ContactTitle { get; set; }
            public string? Address { get; set; }
            public string? City { get; set; }
            public string? Region { get; set; }
            public string? PostalCode { get; set; }
            public string? Country { get; set; }
            public string? Phone { get; set; }
            public string? Fax { get; set; }
            public string? HomePage { get; set; }
            public List<Product> Products { get; set; } = new();
        }

        public class Product
        {
            public int ProductID { get; set; }
            public string ProductName { get; set; } = "";
            public int? SupplierID { get; set; }
            public int? CategoryID { get; set; }
            public string? QuantityPerUnit { get; set; }
            public double? UnitPrice { get; set; }
            public int? UnitsInStock { get; set; }
            public int? UnitsOnOrder { get; set; }
            public int? ReorderLevel { get; set; }
            public bool Discontinued { get; set; }
            public Category? Category { get; set; }
            public Supplier? Supplier { get; set; }
            public List<OrderDetail> OrderDetails { get; set; } = new();
        }

        public class Customer
        {
            public string CustomerID { get; set; } = "";
            public string? CompanyName { get; set; }
            public string? ContactName { get; set; }
            public string? ContactTitle { get; set; }
            public string? Address { get; set; }
            public string? City { get; set; }
            public string? Region { get; set; }
            public string? PostalCode { get; set; }
            public string? Country { get; set; }
            public string? Phone { get; set; }
            public string? Fax { get; set; }
            public List<Order> Orders { get; set; } = new();
        }

        public class Employee
        {
            public int EmployeeID { get; set; }
            public string? LastName { get; set; }
            public string? FirstName { get; set; }
            public string? Title { get; set; }
            public string? TitleOfCourtesy { get; set; }
            public DateTime? BirthDate { get; set; }
            public DateTime? HireDate { get; set; }
            public string? Address { get; set; }
            public string? City { get; set; }
            public string? Region { get; set; }
            public string? PostalCode { get; set; }
            public string? Country { get; set; }
            public string? HomePhone { get; set; }
            public string? Extension { get; set; }
            public byte[]? Photo { get; set; }
            public string? Notes { get; set; }
            public int? ReportsTo { get; set; }
            public string? PhotoPath { get; set; }
            public List<Order> Orders { get; set; } = new();
        }

        public class Shipper
        {
            public int ShipperID { get; set; }
            public string CompanyName { get; set; } = "";
            public string? Phone { get; set; }
            public List<Order> Orders { get; set; } = new();
        }

        public class Order
        {
            public int OrderID { get; set; }
            public string? CustomerID { get; set; }
            public int? EmployeeID { get; set; }
            public DateTime? OrderDate { get; set; }
            public DateTime? RequiredDate { get; set; }
            public DateTime? ShippedDate { get; set; }
            public int? ShipVia { get; set; }
            public double? Freight { get; set; }
            public string? ShipName { get; set; }
            public string? ShipAddress { get; set; }
            public string? ShipCity { get; set; }
            public string? ShipRegion { get; set; }
            public string? ShipPostalCode { get; set; }
            public string? ShipCountry { get; set; }
            public Customer? Customer { get; set; }
            public Employee? Employee { get; set; }
            public Shipper? Shipper { get; set; }
            public List<OrderDetail> OrderDetails { get; set; } = new();
        }

        public class OrderDetail
        {
            public int OrderID { get; set; }
            public int ProductID { get; set; }
            public double UnitPrice { get; set; }
            public int Quantity { get; set; }
            public double Discount { get; set; }
            public Order? Order { get; set; }
            public Product? Product { get; set; }
        }

        public class Region
        {
            public int RegionID { get; set; }
            public string RegionDescription { get; set; } = "";
            public List<Territory> Territories { get; set; } = new();
        }

        public class Territory
        {
            public string TerritoryID { get; set; } = "";
            public string TerritoryDescription { get; set; } = "";
            public int RegionID { get; set; }
            public Region? Region { get; set; }
        }

        public class NorthwindContext : DbContext
        {
            public DbSet<Category> Categories => Set<Category>();
            public DbSet<Customer> Customers => Set<Customer>();
            public DbSet<Employee> Employees => Set<Employee>();
            public DbSet<Order> Orders => Set<Order>();
            public DbSet<OrderDetail> OrderDetails => Set<OrderDetail>();
            public DbSet<Product> Products => Set<Product>();
            public DbSet<Shipper> Shippers => Set<Shipper>();
            public DbSet<Supplier> Suppliers => Set<Supplier>();
            public DbSet<Region> Regions => Set<Region>();
            public DbSet<Territory> Territories => Set<Territory>();

            protected override void OnConfiguring(DbContextOptionsBuilder options)
                => options.UseSqlite(Util.NorthwindConnectionString);

            protected override void OnModelCreating(ModelBuilder mb)
            {
                // DbSet names already match the table names except the detail table, whose name has a space
                // and whose key is composite.
                mb.Entity<OrderDetail>(e =>
                {
                    e.ToTable("Order Details");
                    e.HasKey(d => new { d.OrderID, d.ProductID });
                });

                // Discontinued is stored as TEXT "0"/"1" (not an INTEGER bit) — convert explicitly so the CLR
                // sees a bool. (EF's stock bool↔string converter writes "True"/"False", which wouldn't match.)
                mb.Entity<Product>().Property(p => p.Discontinued).HasConversion(v => v ? "1" : "0", v => v == "1");

                // Relationships — FK properties keep their real column names so navigation joins translate to SQL.
                mb.Entity<Product>().HasOne(p => p.Category).WithMany(c => c.Products).HasForeignKey(p => p.CategoryID);
                mb.Entity<Product>().HasOne(p => p.Supplier).WithMany(s => s.Products).HasForeignKey(p => p.SupplierID);
                mb.Entity<Order>().HasOne(o => o.Customer).WithMany(c => c.Orders).HasForeignKey(o => o.CustomerID);
                mb.Entity<Order>().HasOne(o => o.Employee).WithMany(em => em.Orders).HasForeignKey(o => o.EmployeeID);
                mb.Entity<Order>().HasOne(o => o.Shipper).WithMany(s => s.Orders).HasForeignKey(o => o.ShipVia);
                mb.Entity<OrderDetail>().HasOne(d => d.Order).WithMany(o => o.OrderDetails).HasForeignKey(d => d.OrderID);
                mb.Entity<OrderDetail>().HasOne(d => d.Product).WithMany(p => p.OrderDetails).HasForeignKey(d => d.ProductID);
                mb.Entity<Territory>().HasOne(t => t.Region).WithMany(r => r.Territories).HasForeignKey(t => t.RegionID);
            }
        }
        """;

        /// <summary>Splits "<!--id-->html<!--/id-->" into (id, html); returns (null, html) when unwrapped.</summary>
        internal static (string? Marker, string Html) SplitLiveMarker(string html)
        {
            var t = html.Trim();
            if (t.StartsWith("<!--", StringComparison.Ordinal))
            {
                int end = t.IndexOf("-->", 4, StringComparison.Ordinal);
                if (end > 4)
                {
                    var id = t.Substring(4, end - 4).Trim();
                    var close = "<!--/" + id + "-->";
                    if (id.Length > 0 && !id.StartsWith("/", StringComparison.Ordinal) && t.EndsWith(close, StringComparison.Ordinal))
                    {
                        return (id, t.Substring(end + 3, t.Length - (end + 3) - close.Length));
                    }
                }
            }
            return (null, html);
        }

    /// <summary>All namespaces (that contain at least one type) reachable from the base framework
    /// references — used by the Imports &amp; References dialog to browse what can be imported.</summary>
    private static List<string> NamespacesOf(IEnumerable<MetadataReference> refs)
    {
        var probe = CSharpCompilation.Create("ns_probe", references: refs);
        var set = new SortedSet<string>(StringComparer.Ordinal);
        void Walk(INamespaceSymbol ns)
        {
            if (!ns.IsGlobalNamespace && ns.GetTypeMembers().Length > 0)
                set.Add(ns.ToDisplayString());
            foreach (var child in ns.GetNamespaceMembers())
                Walk(child);
        }
        Walk(probe.GlobalNamespace);
        return set.ToList();
    }

    public static IReadOnlyList<string> AvailableNamespaces() => NamespacesOf(References);

    // Namespaces including the LAST run's resolved references (restored #r "nuget:" packages + #r DLLs), so
    // the Imports &amp; References dialog lists a referenced package's namespaces once the script has been run
    // (restore happens on run). Falls back to the base set when nothing extra has been resolved yet.
    public IReadOnlyList<string> AvailableNamespacesWithResolvedRefs() =>
        _lastResolvedRefs.Count == 0 ? AvailableNamespaces() : NamespacesOf(References.Concat(_lastResolvedRefs));

    // Restore the #r "nuget:" packages (+ local #r DLLs) referenced by `code` WITHOUT running it, and
    // remember the resolved references (so the Imports &amp; References dialog and live diagnostics can see
    // their namespaces/types just from the directive). Best-effort: a failed restore leaves the prior refs.
    public async Task<IReadOnlyList<string>> RestoreReferencesAsync(string code, string? baseDir, CancellationToken ct = default)
    {
        try
        {
            var packages = new List<NuGetRef>();
            var dllPaths = new List<string>();
            var includes = new List<(string Name, string Text)>();
            var log = new List<string>();
            GatherSources(code, baseDir, new HashSet<string>(StringComparer.OrdinalIgnoreCase),
                          packages, dllPaths, includes, log, out _);

            var refs = new List<MetadataReference>();
            if (packages.Count > 0)
            {
                var restore = await _nuget.RestoreAsync(packages, null, ct).ConfigureAwait(false);
                if (restore.Success) refs.AddRange(restore.References);
            }
            foreach (var dll in dllPaths)
                try { refs.Add(MetadataReference.CreateFromFile(dll)); } catch { /* skip unreadable */ }

            if (refs.Count > 0) _lastResolvedRefs = refs.ToArray();
        }
        catch { /* best-effort: leave whatever was resolved before */ }
        return AvailableNamespacesWithResolvedRefs();
    }

    public async Task<RunResult> RunAsync(
        string code, string stdin = "", IProgress<string>? status = null, CancellationToken ct = default,
        IReadOnlyList<string>? imports = null, string? baseDir = null, bool debug = false, IScriptHostBridge? bridge = null)
    {
        // Resolve every #r / #load directive (recursively through .csx includes). Forms:
        //   #r "nuget: Id[, Ver]"  → restored on device (compile + runtime refs)
        //   #r "…/Lib.dll"          → local assembly (compile metadata + runtime load); "file:" prefix ok
        //   #r "…/Helpers.csx"      → another script pulled in as additional source
        //   #load "…/Helpers.csx"   → same as the #r "…csx" form (script include)
        // All directive lines are blanked (newline kept) so user line numbers still match the editor.
        var packages = new List<NuGetRef>();
        var dllPaths = new List<string>();
        var includes = new List<(string Name, string Text)>();
        var log = new List<string>();
        GatherSources(code, baseDir, new HashSet<string>(StringComparer.OrdinalIgnoreCase),
                      packages, dllPaths, includes, log, out var strippedCode);

        var extraRefs = new List<MetadataReference>();
        var runtimeDlls = new List<string>();

        if (packages.Count > 0)
        {
            status?.Report($"Restoring {packages.Count} package{(packages.Count == 1 ? "" : "s")}…");
            var restore = await _nuget.RestoreAsync(packages, status, ct).ConfigureAwait(false);
            log.AddRange(restore.Messages);
            if (!restore.Success)
            {
                // Restore failed → surface the reference log as the result; nothing was run.
                var header = new List<string> { "— references —" };
                header.AddRange(log);
                return new RunResult(false, string.Empty, header, 0);
            }
            extraRefs.AddRange(restore.References);
            runtimeDlls.AddRange(restore.RuntimeDllPaths);
        }

        // Local DLLs: compile-time metadata reference + runtime load (the alc.Resolving hook in Run
        // serves them by simple name, like restored package DLLs).
        foreach (var dll in dllPaths)
        {
            try
            {
                extraRefs.Add(MetadataReference.CreateFromFile(dll));
                runtimeDlls.Add(dll);
                log.Add($"ref: {Path.GetFileName(dll)}");
            }
            catch (Exception ex) { log.Add($"#r dll failed ({Path.GetFileName(dll)}): {ex.Message}"); }
        }

        if (packages.Count > 0 || dllPaths.Count > 0 || includes.Count > 0) status?.Report("Running…");

        // Remember these refs so the live (in-editor) diagnostics compile can see #r'd nuget/local types.
        _lastResolvedRefs = extraRefs.ToArray();

        var includeTexts = includes.Select(i => i.Text).ToList();
        var result = await Task.Run(() => Run(strippedCode, stdin, extraRefs, runtimeDlls, imports, includeTexts, debug, bridge), ct)
                               .ConfigureAwait(false);

        // Prepend the reference summary (packages restored, DLLs/csx pulled in, any errors) to the output.
        if (log.Count > 0)
        {
            var prefix = "— references —" + Environment.NewLine
                       + string.Join(Environment.NewLine, log) + Environment.NewLine + Environment.NewLine;
            result = result with { Output = prefix + result.Output };
        }
        return result;
    }

    // Matches a local (non-nuget) reference directive: #r "path" or #r "file: path". The "nuget:" form is
    // handled separately by NuGetReferenceResolver (and is already blanked before this runs).
    // Trailing "\r?" tolerates Windows CRLF line endings (see NuGetReferenceResolver.DirectiveRegex).
    private static readonly Regex LocalRefRegex =
        new("""^[ \t]*#r[ \t]+"(?<t>[^"]+)"[ \t]*\r?$""", RegexOptions.Multiline | RegexOptions.Compiled);
    // #load "script.csx" — include another script as source (same effect as the #r "…csx" form;
    // declaration-only, since this is real compilation, not C# script scope).
    private static readonly Regex LoadRegex =
        new("""^[ \t]*#load[ \t]+"(?<t>[^"]+)"[ \t]*\r?$""", RegexOptions.Multiline | RegexOptions.Compiled);

    // Recursively collects references from a source file: nuget packages, local DLL paths, and script
    // includes via #r "…csx" or #load "…" (each pulled in as extra source). `stripped` is this file's text
    // with all #r/#load lines blanked. The visited set (keyed by full path) prevents include cycles.
    private static void GatherSources(
        string code, string? baseDir, HashSet<string> visited,
        List<NuGetRef> packages, List<string> dllPaths, List<(string Name, string Text)> includes,
        List<string> log, out string stripped)
    {
        // nuget: first (blanks those lines), then the local forms on what remains.
        packages.AddRange(NuGetReferenceResolver.Parse(code, out var afterNuget));

        // Pull a script file in as additional source (used by #r "…csx" and #load "…"); recurses so the
        // included file's own #r/#load/nuget directives resolve too. Cycle-guarded via `visited`.
        void IncludeScript(string target, string kind)
        {
            var p = ResolvePath(target, baseDir);
            if (p is null || !File.Exists(p)) { log.Add($"{kind} not found: {target}"); return; }
            var full = Path.GetFullPath(p);
            if (!visited.Add(full)) return;   // already included (cycle / duplicate guard)
            try
            {
                var text = File.ReadAllText(full);
                GatherSources(text, Path.GetDirectoryName(full), visited, packages, dllPaths, includes, log, out var incStripped);
                includes.Add((Path.GetFileName(full), incStripped));   // dependencies-first order
            }
            catch (Exception ex) { log.Add($"{kind} read failed ({target}): {ex.Message}"); }
        }

        // #r "…": local DLL (compile + runtime ref) or .csx include (nuget already handled above).
        var afterR = LocalRefRegex.Replace(afterNuget, m =>
        {
            var target = m.Groups["t"].Value.Trim();
            if (target.StartsWith("nuget:", StringComparison.OrdinalIgnoreCase)) return string.Empty; // already handled
            if (target.StartsWith("file:", StringComparison.OrdinalIgnoreCase)) target = target.Substring(5).Trim();

            if (target.EndsWith(".csx", StringComparison.OrdinalIgnoreCase))
            {
                IncludeScript(target, "#r csx");
            }
            else
            {
                var path = ResolvePath(target, baseDir);
                if (path is null || !File.Exists(path)) { log.Add($"#r dll not found: {target}"); return string.Empty; }
                var full = Path.GetFullPath(path);
                if (!dllPaths.Contains(full, StringComparer.OrdinalIgnoreCase)) dllPaths.Add(full);
            }
            return string.Empty;   // blank the directive line, keep its slot
        });

        // #load "…": always a source include.
        stripped = LoadRegex.Replace(afterR, m =>
        {
            IncludeScript(m.Groups["t"].Value.Trim(), "#load");
            return string.Empty;
        });
    }

    // Absolute paths as-is; relative paths resolve against the including file's directory (baseDir), or
    // the current directory as a last resort.
    private static string? ResolvePath(string target, string? baseDir)
    {
        if (string.IsNullOrWhiteSpace(target)) return null;
        if (Path.IsPathRooted(target)) return target;
        return !string.IsNullOrEmpty(baseDir) ? Path.Combine(baseDir, target) : target;
    }

    private static RunResult Run(
        string code, string stdin,
        IReadOnlyList<MetadataReference> extraRefs, IReadOnlyList<string> runtimeDlls,
        IReadOnlyList<string>? imports = null, IReadOnlyList<string>? extraSources = null, bool debug = false, IScriptHostBridge? bridge = null)
    {
        var startTicks = Environment.TickCount64;
        long Elapsed() => Environment.TickCount64 - startTicks;

        var userTree = CSharpSyntaxTree.ParseText(code);
        // Debug run: instrument every statement with a __Dbg.Hit(...) callback (and add the shim that
        // forwards to the host). Only when breakpoints exist — a normal run is byte-for-byte unchanged.
        if (debug) userTree = DebugInstrumenter.Instrument(userTree, References);
        var utilTree = CSharpSyntaxTree.ParseText(UtilSource);
        var trees = new List<SyntaxTree> { userTree, utilTree };
        if (debug)
            trees.Add(CSharpSyntaxTree.ParseText(DebugInstrumenter.ShimSource,
                new CSharpParseOptions(LanguageVersion.Latest)));

        // Imports & References: emit the user's chosen namespaces as a synthetic `global using`
        // compilation unit so the snippet (and Util) see them without writing usings by hand.
        if (imports is { Count: > 0 })
        {
            var usings = string.Join("\n", imports
                .Where(n => !string.IsNullOrWhiteSpace(n))
                .Select(n => $"global using {n.Trim()};"));
            if (usings.Length > 0)
                trees.Add(CSharpSyntaxTree.ParseText(usings,
                    new CSharpParseOptions(LanguageVersion.Latest)));
        }

        // #r "…csx" includes → compiled as additional source trees. These should be declaration-only
        // (namespaces/classes/methods); a second file carrying top-level statements would clash with the
        // main snippet's synthesized entry point.
        if (extraSources is { Count: > 0 })
            foreach (var src in extraSources)
                trees.Add(CSharpSyntaxTree.ParseText(src, new CSharpParseOptions(LanguageVersion.Latest)));

        var allReferences = extraRefs.Count == 0 ? References : References.Concat(extraRefs);
        var compilation = CSharpCompilation.Create(
            assemblyName: "Scratch_" + Guid.NewGuid().ToString("N"),
            syntaxTrees: trees,
            references: allReferences,
            options: new CSharpCompilationOptions(
                OutputKind.ConsoleApplication,
                optimizationLevel: OptimizationLevel.Debug,
                // top-level statements synthesize an entry point named "<Main>$"
                allowUnsafe: false)
                // CS1701/CS1702: a NuGet lib references an older System.* version than the net10.0
                // runtime supplies. The runtime auto-unifies these, so the "supply runtime policy"
                // advice is moot here — suppress to keep package output clean.
                .WithSpecificDiagnosticOptions(new Dictionary<string, ReportDiagnostic>
                {
                    ["CS1701"] = ReportDiagnostic.Suppress,
                    ["CS1702"] = ReportDiagnostic.Suppress,
                    // Imports & References may apply global usings that the snippet also declares or
                    // doesn't use — these redundancies are harmless for a scratchpad, so don't surface
                    // them: CS0105 (duplicate using), CS8019 (unnecessary using), CS8933 (using already
                    // a global using).
                    ["CS0105"] = ReportDiagnostic.Suppress,
                    ["CS8019"] = ReportDiagnostic.Suppress,
                    ["CS8933"] = ReportDiagnostic.Suppress,
                }));

        using var peStream = new MemoryStream();
        var emit = compilation.Emit(peStream);

        var diagnostics = emit.Diagnostics
            .Where(d => d.Severity is DiagnosticSeverity.Warning or DiagnosticSeverity.Error)
            .OrderByDescending(d => d.Severity)
            .Select(d => d.ToString())
            .ToList();

        if (!emit.Success)
            return new RunResult(false, string.Empty, diagnostics, Elapsed());

        peStream.Seek(0, SeekOrigin.Begin);

        // Collectible context so memory is reclaimed between runs.
        var alc = new AssemblyLoadContext("scratch", isCollectible: true);
        // Resolve on demand (only fires for assemblies normal resolution can't supply, so inbox/framework
        // assemblies still load from the shared framework). First the restored #r package DLLs by path;
        // then a fallback to the default (app) context — that's how app-bundled libraries with no on-disk
        // path, e.g. Microsoft.Data.Sqlite + SQLitePCLRaw, are shared into the snippet on Android.
        alc.Resolving += (ctx, name) =>
        {
            foreach (var dll in runtimeDlls)
            {
                if (string.Equals(Path.GetFileNameWithoutExtension(dll), name.Name, StringComparison.OrdinalIgnoreCase))
                    return ctx.LoadFromAssemblyPath(dll);
            }
            try { return AssemblyLoadContext.Default.LoadFromAssemblyName(name); } catch { return null; }
        };
        var capture = new ConsoleHookWriter();
        var previousOut = Console.Out;
        var prevOutHook = AppDomain.CurrentDomain.GetData("RoslynRust.Out");
        var prevDumpObjHook = AppDomain.CurrentDomain.GetData("RoslynRust.DumpObject");
        var prevReplaceObjHook = AppDomain.CurrentDomain.GetData("RoslynRust.ReplaceOutputObject");
        var prevDebugHitHook = AppDomain.CurrentDomain.GetData("RoslynRust.DebugHit");
        var prevDumpStrHook = AppDomain.CurrentDomain.GetData("RoslynRust.Dump");
        var prevReplaceStrHook = AppDomain.CurrentDomain.GetData("RoslynRust.ReplaceOutput");
        if (bridge is not null)
        {
            AppDomain.CurrentDomain.SetData("RoslynRust.Out", new Action<string>(bridge.OnOutputText));
            AppDomain.CurrentDomain.SetData("RoslynRust.DumpObject", new Action<object?, string?>((v, lbl) => bridge.OnDump(DumpSerializer.ToNode(v, lbl))));
            AppDomain.CurrentDomain.SetData("RoslynRust.ReplaceOutputObject", new Action<string, object?>((marker, v) => bridge.OnReplaceOutput(marker, DumpSerializer.ToNode(v))));
            AppDomain.CurrentDomain.SetData("RoslynRust.DebugHit", new Action<int, string[], object[]>(bridge.OnDebugHit));
            // Legacy string hooks used by scripts such as the Analog Clock sample:
            //   AppDomain.CurrentDomain.GetData("RoslynRust.Dump") as Action<string>
            //   AppDomain.CurrentDomain.GetData("RoslynRust.ReplaceOutput") as Action<string, string>
            // The payload is raw HTML (often wrapped in <!--marker-->...<!--/marker-->).
            AppDomain.CurrentDomain.SetData("RoslynRust.Dump", new Action<string>(html =>
            {
                var (marker, inner) = SplitLiveMarker(html ?? "");
                bridge.OnDump(new DumpNode { Kind = "html", TypeName = "Html", Value = inner }, marker);
            }));
            AppDomain.CurrentDomain.SetData("RoslynRust.ReplaceOutput", new Action<string, string>((marker, html) =>
            {
                var (_, inner) = SplitLiveMarker(html ?? "");
                bridge.OnReplaceOutput(marker, new DumpNode { Kind = "html", TypeName = "Html", Value = inner });
            }));
            // Backwards-compatible aliases for scripts written against the previous hook names.
            AppDomain.CurrentDomain.SetData("RoslynDroid.Dump", AppDomain.CurrentDomain.GetData("RoslynRust.Dump"));
            AppDomain.CurrentDomain.SetData("RoslynDroid.ReplaceOutput", AppDomain.CurrentDomain.GetData("RoslynRust.ReplaceOutput"));
        }
        // NOTE: don't read Console.In here — its getter throws PlatformNotSupportedException on
        // Android (no console input reader). SetIn is fine; we reset to TextReader.Null afterwards.
        try
        {
            var assembly = alc.LoadFromStream(peStream);
            var entry = assembly.EntryPoint
                ?? throw new InvalidOperationException("No entry point (add top-level statements or a Main method).");

            Console.SetOut(capture);
            Console.SetIn(new StringReader(stdin ?? string.Empty)); // Console.ReadLine() ← Input pane
            var args = entry.GetParameters().Length == 1 ? new object?[] { Array.Empty<string>() } : null;
            var ret = entry.Invoke(null, args);

            // Unwrap async Main if present.
            if (ret is Task t)
                t.GetAwaiter().GetResult();

            return new RunResult(true, capture.ToString(), diagnostics, Elapsed());
        }
        catch (TargetInvocationException tie)
        {
            var ex = tie.InnerException ?? tie;
            return new RunResult(false, capture.ToString(),
                new[] { $"Runtime: {ex.GetType().Name}: {ex.Message}" }, Elapsed());
        }
        catch (Exception ex)
        {
            return new RunResult(false, capture.ToString(),
                new[] { $"{ex.GetType().Name}: {ex.Message}" }, Elapsed());
        }
        finally
        {
            Console.SetOut(previousOut);
            if (bridge is not null)
            {
                AppDomain.CurrentDomain.SetData("RoslynRust.Out", prevOutHook);
                AppDomain.CurrentDomain.SetData("RoslynRust.DumpObject", prevDumpObjHook);
                AppDomain.CurrentDomain.SetData("RoslynRust.ReplaceOutputObject", prevReplaceObjHook);
                AppDomain.CurrentDomain.SetData("RoslynRust.DebugHit", prevDebugHitHook);
                AppDomain.CurrentDomain.SetData("RoslynRust.Dump", prevDumpStrHook);
                AppDomain.CurrentDomain.SetData("RoslynRust.ReplaceOutput", prevReplaceStrHook);
            }
            try { Console.SetIn(TextReader.Null); } catch { /* In not supported here */ }
            alc.Unload();
        }
    }

    // Captured Console.Out for a run: accumulates the full text (for the RunResult) AND streams each
    // write to the host "RoslynRust.Out" hook so the merged Output pane can interleave console text
    // with Util.Dump() HTML in execution order.
    private sealed class ConsoleHookWriter : TextWriter
    {
        private readonly StringBuilder _all = new();
        public override Encoding Encoding => Encoding.UTF8;
        public override void Write(char value) => Write(value.ToString());
        public override void Write(string? value)
        {
            if (string.IsNullOrEmpty(value)) return;
            _all.Append(value);
            (AppDomain.CurrentDomain.GetData("RoslynRust.Out") as Action<string>)?.Invoke(value);
        }
        public override string ToString() => _all.ToString();
    }
}
