using Android.Media;
using RoslynRust.Core;
using RoslynRust.Services;

namespace RoslynRust.Android.Services;

public sealed record DebugLocalItem(string Name, DumpNode Value);

/// <summary>
/// Manages script execution, live output bridging, interactive Util.Input / MessageBox dialogs,
/// audio Beep/Alarm hooks, Northwind DB path registration, and SemaphoreSlim-based breakpoint debugging.
/// </summary>
public sealed class ScriptExecutionHost : IScriptHostBridge
{
    private readonly ScratchRunner _runner = new();
    private CancellationTokenSource? _runCts;
    private readonly SemaphoreSlim _debugGate = new(0, 1);
    private HashSet<int> _activeBreakpoints = new();
    private bool _isDebugging;
    private bool _isPaused;
    private static ToneGenerator? _tone;

    public bool IsRunning { get; private set; }
    public bool IsPaused => _isPaused;

    public event Action<string>? OutputTextReceived;
    public event Action<DumpNode, string?>? DumpReceived;
    public event Action<string, DumpNode>? ReplaceOutputReceived;
    public event Action<string>? StatusChanged;
    public event Action<int, IReadOnlyList<DebugLocalItem>>? DebugPaused;
    public event Action? DebugResumed;
    public event Action<bool>? RunningStateChanged;

    /// <summary>
    /// Host callback invoked on background thread when script calls Util.Input / Util.InputText / Util.MessageBox.
    /// Must marshal to UI thread and block until the user answers.
    /// </summary>
    public Func<Dictionary<string, object?>, Dictionary<string, object?>?>? InputDialogHandler { get; set; }

    public static void EnsureNorthwindExtracted(global::Android.Content.Context context)
    {
        try
        {
            var dir = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                "RoslynRust");
            Directory.CreateDirectory(dir);
            var targetPath = Path.Combine(dir, "northwind.db");
            if (!File.Exists(targetPath) || new FileInfo(targetPath).Length < 1024)
            {
                using var asset = context.Assets!.Open("northwind.db");
                using var fs = File.Create(targetPath);
                asset.CopyTo(fs);
            }
            AppDomain.CurrentDomain.SetData("RoslynRust.NorthwindPath", targetPath);
        }
        catch (Exception ex)
        {
            System.Diagnostics.Debug.WriteLine($"Northwind extract failed: {ex.Message}");
        }
    }

    public void RegisterPlatformHooks()
    {
        AppDomain.CurrentDomain.SetData("RoslynRust.Input",
            new Func<Dictionary<string, object?>, Dictionary<string, object?>>(req =>
                InputDialogHandler?.Invoke(req) ?? new Dictionary<string, object?> { ["ok"] = false }));

        AppDomain.CurrentDomain.SetData("RoslynRust.Beep", new Action(() =>
        {
            try
            {
                _tone ??= new ToneGenerator(global::Android.Media.Stream.Music, 80);
                _tone.StartTone(Tone.PropBeep, 150);
            }
            catch { }
        }));

        AppDomain.CurrentDomain.SetData("RoslynRust.Alarm", new Action<long, double>((ms, freq) =>
        {
            try
            {
                _tone ??= new ToneGenerator(global::Android.Media.Stream.Music, 90);
                _tone.StartTone(Tone.CdmaAlertCallGuard, (int)Math.Clamp(ms, 100, 3000));
            }
            catch { }
        }));
    }

    public async Task<RunResult> RunAsync(
        string code,
        string stdin,
        IReadOnlyList<string> imports,
        string? baseDir,
        bool debug,
        IEnumerable<int> breakpoints)
    {
        Stop();
        RegisterPlatformHooks();

        _runCts = new CancellationTokenSource();
        _isDebugging = debug;
        _isPaused = false;
        _activeBreakpoints = new HashSet<int>(breakpoints);
        IsRunning = true;
        RunningStateChanged?.Invoke(true);

        // Drain any leftover permit
        while (_debugGate.CurrentCount > 0) _debugGate.Wait(0);

        var progress = new Progress<string>(msg => StatusChanged?.Invoke(msg));
        try
        {
            return await _runner.RunAsync(
                code: code,
                stdin: stdin,
                status: progress,
                ct: _runCts.Token,
                imports: imports,
                baseDir: baseDir,
                debug: debug,
                bridge: this);
        }
        finally
        {
            IsRunning = false;
            _isPaused = false;
            _isDebugging = false;
            DebugResumed?.Invoke();
            RunningStateChanged?.Invoke(false);
        }
    }

    public void UpdateBreakpoints(IEnumerable<int> breakpoints)
    {
        _activeBreakpoints = new HashSet<int>(breakpoints);
    }

    public void Continue()
    {
        if (_isPaused)
        {
            _isPaused = false;
            DebugResumed?.Invoke();
            if (_debugGate.CurrentCount == 0) _debugGate.Release();
        }
    }

    public void Stop()
    {
        try { _runCts?.Cancel(); } catch { }
        if (_isPaused)
        {
            _isPaused = false;
            DebugResumed?.Invoke();
            if (_debugGate.CurrentCount == 0) _debugGate.Release();
        }
    }

    // IScriptHostBridge implementation
    public void OnOutputText(string text) => OutputTextReceived?.Invoke(text);

    public void OnDump(DumpNode node, string? markerId = null) => DumpReceived?.Invoke(node, markerId);

    public void OnReplaceOutput(string markerId, DumpNode node) => ReplaceOutputReceived?.Invoke(markerId, node);

    public void OnStatus(string message) => StatusChanged?.Invoke(message);

    public void OnDebugHit(int line, string[] names, object[] values)
    {
        if (!_isDebugging) return;
        if (_runCts?.IsCancellationRequested == true)
            throw new OperationCanceledException();

        // Only pause if the user set a breakpoint on this 1-based line
        if (_activeBreakpoints.Count > 0 && !_activeBreakpoints.Contains(line))
            return;

        var locals = new List<DebugLocalItem>(names.Length);
        for (int i = 0; i < names.Length; i++)
        {
            object? val = i < values.Length ? values[i] : null;
            locals.Add(new DebugLocalItem(names[i], DumpSerializer.ToNode(val, names[i])));
        }

        _isPaused = true;
        DebugPaused?.Invoke(line, locals);
        StatusChanged?.Invoke($"Paused at line {line} — tap Continue or Stop");

        try
        {
            _debugGate.Wait(_runCts!.Token);
        }
        catch (OperationCanceledException)
        {
            _isPaused = false;
            DebugResumed?.Invoke();
            throw;
        }
    }
}
