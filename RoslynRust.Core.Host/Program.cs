using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Threading;
using System.Threading.Tasks;
using RoslynRust.Core;
using RoslynRust.Services;

namespace RoslynRust.Core.Host;

internal static class Program
{
    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        WriteIndented = false,
    };

    private static TextWriter s_rpcOut = null!;
    private static readonly object s_outLock = new();

    private static readonly ScratchRunner s_runner = new();
    private static readonly NuGetReferenceResolver s_nuget = new();
    private static readonly RoslynWorkspaceService s_workspace = new();

    private static readonly object s_runLock = new();
    private static CancellationTokenSource? s_runCts;
private static bool s_runActive;
    private static int s_runGeneration;

    // Debug pause gate & state
    private static readonly SemaphoreSlim s_debugResume = new(0, 1);
    private static volatile bool s_debugStop;
    private static volatile bool s_debugPaused;
    private static HashSet<int> s_breakpoints = new();

    public static async Task<int> Main(string[] args)
    {
        Console.InputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);

        var rpcIn = Console.In;
        s_rpcOut = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false)) { AutoFlush = true };
        Console.SetOut(Console.Error);

        StageNorthwindIfAvailable();

        // Util.Input / Util.InputText / Util.MessageBox: forward the request to the IDE UI and block the
        // script until the user answers (same contract as the in-process hook).
        AppDomain.CurrentDomain.SetData("RoslynRust.Input",
            new Func<Dictionary<string, object?>, Dictionary<string, object?>?>(HandleUtilInput));

        AppDomain.CurrentDomain.UnhandledException += (_, e) =>
            Console.Error.WriteLine($"[Host] UnhandledException: {e.ExceptionObject}");
        TaskScheduler.UnobservedTaskException += (_, e) =>
        {
            Console.Error.WriteLine($"[Host] UnobservedTaskException: {e.Exception}");
            e.SetObserved();
        };

        try
        {
            string? line;
            while ((line = await rpcIn.ReadLineAsync().ConfigureAwait(false)) is not null)
            {
                if (string.IsNullOrWhiteSpace(line)) continue;
                await HandleLineAsync(line).ConfigureAwait(false);
            }
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[Host] Fatal loop error: {ex}");
            return 1;
        }
        finally
        {
            CancelActiveRun();
            s_workspace.Dispose();
        }

        return 0;
    }

    private static void StageNorthwindIfAvailable()
    {
        try
        {
            var appDataDb = Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                "RoslynRust", "northwind.db");
            if (File.Exists(appDataDb))
            {
                AppDomain.CurrentDomain.SetData("RoslynRust.NorthwindPath", appDataDb);
                return;
            }
            // Fallback: locate from repo tree if running from build output
            var dir = AppContext.BaseDirectory;
            for (int i = 0; i < 6 && dir is not null; i++)
            {
                var candidate = Path.Combine(dir, "Assets", "northwind.db");
                if (!File.Exists(candidate))
                {
                    candidate = Path.Combine(dir, "RoslynRust.Core.Host", "Assets", "northwind.db");
                }
                if (File.Exists(candidate))
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(appDataDb)!);
                    File.Copy(candidate, appDataDb, overwrite: false);
                    AppDomain.CurrentDomain.SetData("RoslynRust.NorthwindPath", appDataDb);
                    return;
                }
                dir = Directory.GetParent(dir)?.FullName;
            }
        }
        catch { /* best-effort */ }
    }

    private static async Task HandleLineAsync(string line)
    {
        JsonNode? root;
        try
        {
            root = JsonNode.Parse(line);
        }
        catch (Exception ex)
        {
            SendError(null, -32700, "Parse error", ex.Message);
            return;
        }

        if (root is not JsonObject req)
        {
            SendError(null, -32600, "Invalid Request");
            return;
        }

        var idNode = req["id"]?.DeepClone();
        var method = req["method"]?.GetValue<string>();
        var paramsObj = req["params"] as JsonObject;

        if (string.IsNullOrWhiteSpace(method))
        {
            SendError(idNode, -32600, "Invalid Request: missing method");
            return;
        }

        try
        {
            object? result = method switch
            {
                "initialize" => HandleInitialize(),
                "document/update" => await HandleDocumentUpdateAsync(paramsObj).ConfigureAwait(false),
                "document/complete" => await HandleDocumentCompleteAsync(paramsObj).ConfigureAwait(false),
                "completion/description" => await HandleCompletionDescriptionAsync(paramsObj).ConfigureAwait(false),
                "document/hover" => await HandleDocumentHoverAsync(paramsObj).ConfigureAwait(false),
                "document/format" => await HandleDocumentFormatAsync(paramsObj).ConfigureAwait(false),
                "script/run" => HandleScriptRun(paramsObj),
                "script/cancel" => HandleScriptCancel(),
                "debug/continue" => HandleDebugContinue(),
                "debug/stop" => HandleDebugStop(),
                "nuget/search" => await HandleNuGetSearchAsync(paramsObj).ConfigureAwait(false),
                "nuget/versions" => await HandleNuGetVersionsAsync(paramsObj).ConfigureAwait(false),
                "nuget/readme" => await HandleNuGetReadmeAsync(paramsObj).ConfigureAwait(false),
                "nuget/cacheStats" => HandleNuGetCacheStats(),
                "nuget/clearCache" => HandleNuGetClearCache(),
                "util/codeFromData" => HandleCodeFromData(paramsObj),
                "util/inputResult" => HandleUtilInputResult(paramsObj),
                "shutdown" => new { ok = true },
                _ => throw new MethodNotFoundException(method),
            };

            if (idNode is not null)
                SendResult(idNode, result);
        }
        catch (MethodNotFoundException mnf)
        {
            if (idNode is not null)
                SendError(idNode, -32601, $"Method not found: {mnf.Method}");
        }
        catch (ArgumentException argEx)
        {
            if (idNode is not null)
                SendError(idNode, -32602, "Invalid params", argEx.Message);
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[Host] Error in {method}: {ex}");
            if (idNode is not null)
                SendError(idNode, -32603, "Internal error", ex.Message);
        }
    }

    private static object HandleInitialize()
    {
        return new
        {
            hostVersion = "0.2.0",
            runtimeVersion = RuntimeInformation.FrameworkDescription,
            defaultImports = RoslynWorkspaceService.DefaultImports,
            capabilities = new
            {
                diagnostics = true,
                completion = true,
                hover = true,
                formatting = true,
                structuredDump = true,
                nuget = true,
                codeFromData = true,
                debugging = true,
            }
        };
    }

    private static async Task<object> HandleDocumentUpdateAsync(JsonObject? p)
    {
        var uri = RequireString(p, "uri");
        var text = p?["text"]?.GetValue<string>() ?? string.Empty;
        var imports = ReadStringArray(p?["imports"]);
        var baseDir = p?["baseDir"]?.GetValue<string>();

        s_workspace.UpdateDocument(uri, text, imports, baseDir);
        var diagnostics = await s_workspace.GetDiagnosticsAsync(uri).ConfigureAwait(false);
        return new { diagnostics };
    }

    private static async Task<object> HandleDocumentCompleteAsync(JsonObject? p)
    {
        var uri = RequireString(p, "uri");
        var offset = RequireInt(p, "offset");

        var items = await s_workspace.GetCompletionsAsync(uri, offset).ConfigureAwait(false);
        return new { items };
    }

    private static async Task<object> HandleCompletionDescriptionAsync(JsonObject? p)
    {
        var uri = RequireString(p, "uri");
        var offset = RequireInt(p, "offset");
        var label = RequireString(p, "label");
        var text = await s_workspace.GetCompletionDescriptionAsync(uri, offset, label).ConfigureAwait(false);
        return new { label, text };
    }
    private static async Task<object> HandleDocumentHoverAsync(JsonObject? p)
    {
        var uri = RequireString(p, "uri");
        var offset = RequireInt(p, "offset");

        var hover = await s_workspace.GetHoverAsync(uri, offset).ConfigureAwait(false);
        if (hover is null)
            return new { sections = Array.Empty<WorkspaceHoverSection>(), text = (string?)null };

        return new { sections = hover.Sections, text = hover.Text };
    }

    private static async Task<object> HandleDocumentFormatAsync(JsonObject? p)
    {
        var uri = RequireString(p, "uri");
        var text = await s_workspace.FormatDocumentAsync(uri).ConfigureAwait(false);
        return new { text };
    }

    private static object HandleScriptRun(JsonObject? p)
    {
        var code = RequireString(p, "code");
        var stdin = p?["stdin"]?.GetValue<string>() ?? string.Empty;
        var imports = ReadStringArray(p?["imports"]) ?? RoslynWorkspaceService.DefaultImports;
        var baseDir = p?["baseDir"]?.GetValue<string>();
        var breakpoints = ReadIntSet(p?["breakpoints"]);
        var debug = (p?["debug"]?.GetValue<bool>() ?? false) || breakpoints.Count > 0;

        CancellationTokenSource cts;
        int myGen;
        lock (s_runLock)
        {
            ResetDebugGateLocked(breakpoints);
            s_runCts?.Cancel();
            s_runCts?.Dispose();
            cts = new CancellationTokenSource();
            s_runCts = cts;
            s_runActive = true;
            myGen = ++s_runGeneration;
        }

        _ = Task.Run(async () =>
        {
            var bridge = new RpcScriptBridge(myGen);
            var status = new Progress<string>(msg => bridge.OnStatus(msg));
            try
            {
                bridge.OnStatus(debug ? "Debugging..." : "Running...");
                var runTask = s_runner.RunAsync(code, stdin, status, cts.Token, imports, baseDir, debug, bridge);

                var cancelTcs = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
                using (cts.Token.Register(() => cancelTcs.TrySetResult()))
                {
                    if (await Task.WhenAny(runTask, cancelTcs.Task).ConfigureAwait(false) != runTask)
                    {
                        if (IsCurrentRun(myGen))
                        {
                            SendNotification("run/finished", new
                            {
                                success = false,
                                elapsedMs = 0L,
                                diagnostics = new[] { "Cancelled" }
                            });
                        }
                        return;
                    }
                }

                var result = await runTask.ConfigureAwait(false);

                if (s_runner.LastResolvedReferences.Count > 0)
                    s_workspace.SetExtraReferences(s_runner.LastResolvedReferences);

                if (IsCurrentRun(myGen))
                {
                    s_runActive = false;
                    SendNotification("run/finished", new
                    {
                        success = result.Success,
                        elapsedMs = result.ElapsedMs,
                        diagnostics = result.Diagnostics
                    });
                }
            }
            catch (OperationCanceledException)
            {
                if (IsCurrentRun(myGen))
                {
                    s_runActive = false;
                    SendNotification("run/finished", new
                    {
                        success = false,
                        elapsedMs = 0L,
                        diagnostics = new[] { "Cancelled" }
                    });
                }
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[Host] script/run error: {ex}");
                if (IsCurrentRun(myGen))
                {
                    s_runActive = false;
                    SendNotification("run/finished", new
                    {
                        success = false,
                        elapsedMs = 0L,
                        diagnostics = new[] { $"{ex.GetType().Name}: {ex.Message}" }
                    });
                }
            }
            finally
            {
                s_debugPaused = false;
            }
        });

        return new { started = true, runId = myGen };
    }

    private static object HandleScriptCancel()
    {
        var cancelled = CancelActiveRun();
        return new { cancelled };
    }

    private static object HandleDebugContinue()
    {
        s_debugPaused = false;
        if (s_debugResume.CurrentCount == 0)
            s_debugResume.Release();
        return new { continued = true };
    }

    private static object HandleDebugStop()
    {
        s_debugStop = true;
        s_debugPaused = false;
        if (s_debugResume.CurrentCount == 0)
            s_debugResume.Release();
        return new { stopped = true };
    }

    private static void ResetDebugGateLocked(HashSet<int> breakpoints)
    {
        s_debugStop = false;
        s_debugPaused = false;
        s_breakpoints = breakpoints;
        while (s_debugResume.CurrentCount > 0)
            s_debugResume.Wait(0);
    }

    private static bool CancelActiveRun()
    {
        lock (s_runLock)
        {
            s_debugStop = true;
            s_debugPaused = false;
            if (s_debugResume.CurrentCount == 0)
                try { s_debugResume.Release(); } catch { }

            ReleasePendingInput();
            if (s_runCts is null) return false;
            s_runGeneration++;
            try { s_runCts.Cancel(); } catch { }
            s_runCts.Dispose();
            s_runCts = null;
            if (!s_runActive)
            {
                // Nothing was running (already finished): don't report a phantom cancellation.
                return false;
            }
            s_runActive = false;
            // The cancelled run's own completion path sees a newer generation and stays silent, so report
            // the cancellation here; otherwise clients waiting for run/finished (e.g. cancelling while
            // paused at a breakpoint) never hear that the run ended.
            SendNotification("run/finished", new
            {
                success = false,
                elapsedMs = 0L,
                diagnostics = new[] { "Cancelled" }
            });
            return true;
        }
    }

    private static bool IsCurrentRun(int gen)
    {
        lock (s_runLock) return gen == s_runGeneration;
    }

    private static async Task<object> HandleNuGetSearchAsync(JsonObject? p)
    {
        var query = p?["query"]?.GetValue<string>() ?? string.Empty;
        var take = p?["take"]?.GetValue<int>() ?? 25;
        var results = await s_nuget.SearchAsync(query, Math.Clamp(take, 1, 100), CancellationToken.None).ConfigureAwait(false);
        var items = results.Select(r => new
        {
            id = r.Id,
            latestVersion = r.LatestVersion,
            description = r.Description,
            authors = r.Authors,
            downloads = r.Downloads,
            tags = r.Tags,
            frameworks = r.Frameworks,
            prefixReserved = r.PrefixReserved,
            iconUrl = r.IconUrl?.ToString(),
        }).ToList();
        return new { items };
    }

    private static async Task<object> HandleNuGetVersionsAsync(JsonObject? p)
    {
        var packageId = RequireString(p, "packageId");
        var versions = await s_nuget.GetVersionsAsync(packageId, CancellationToken.None).ConfigureAwait(false);
        return new { packageId, versions };
    }

    private static async Task<object> HandleNuGetReadmeAsync(JsonObject? p)
    {
        var packageId = RequireString(p, "packageId");
        var version = RequireString(p, "version");
        var markdown = await s_nuget.GetReadmeAsync(packageId, version, CancellationToken.None).ConfigureAwait(false);
        return new { markdown };
    }

    private static object HandleNuGetCacheStats()
    {
        var (bytes, files) = NuGetReferenceResolver.CacheStats();
        return new { packageCount = files, totalBytes = bytes };
    }

    private static object HandleNuGetClearCache()
    {
        var freed = NuGetReferenceResolver.ClearCache();
        return new { cleared = true, freedBytes = freed };
    }

    private static object HandleCodeFromData(JsonObject? p)
    {
        var format = RequireString(p, "format").Trim().ToLowerInvariant();
        var data = RequireString(p, "data");
        var rootName = p?["rootName"]?.GetValue<string>() ?? "Root";

        var code = format switch
        {
            "json" => CodeFromData.JsonToCSharp(data, rootName),
            "xml" => CodeFromData.XmlToCSharp(data, rootName),
            _ => throw new ArgumentException($"Unsupported format '{format}'. Expected 'json' or 'xml'.")
        };
        return new { code };
    }

    private sealed class RpcScriptBridge(int gen) : IScriptHostBridge
    {
        public void OnOutputText(string text)
        {
            if (!IsCurrentRun(gen)) return;
            SendNotification("output/text", new { text });
        }

        public void OnDump(DumpNode node, string? markerId = null)
        {
            if (!IsCurrentRun(gen)) return;
            SendNotification("output/dump", new { node, markerId });
        }

        public void OnReplaceOutput(string markerId, DumpNode node)
        {
            if (!IsCurrentRun(gen)) return;
            SendNotification("output/replace", new { markerId, node });
        }

        public void OnStatus(string message)
        {
            if (!IsCurrentRun(gen)) return;
            SendNotification("run/status", new { message });
        }

        public void OnDebugHit(int line, string[] names, object[] values)
        {
            if (s_debugStop || !IsCurrentRun(gen))
                throw new OperationCanceledException("Debugging stopped");

            if (!s_breakpoints.Contains(line))
                return;

            var locals = new List<DumpField>(names.Length);
            for (int i = 0; i < names.Length; i++)
            {
                var val = i < values.Length ? values[i] : null;
                var typeName = val is null ? null : DumpSerializer.FriendlyTypeName(val.GetType());
                locals.Add(new DumpField(names[i], typeName, DumpSerializer.ToNode(val)));
            }

            s_debugPaused = true;
            SendNotification("debug/paused", new { line, locals });
            s_debugResume.Wait();
            s_debugPaused = false;

            if (s_debugStop || !IsCurrentRun(gen))
                throw new OperationCanceledException("Debugging stopped");
        }
    }

    private static void SendResult(JsonNode id, object? result)
    {
        var obj = new JsonObject
        {
            ["jsonrpc"] = "2.0",
            ["id"] = id.DeepClone(),
            ["result"] = JsonSerializer.SerializeToNode(result, JsonOpts)
        };
        WriteJsonLine(obj);
    }

    private static void SendError(JsonNode? id, int code, string message, object? data = null)
    {
        var err = new JsonObject
        {
            ["code"] = code,
            ["message"] = message
        };
        if (data is not null)
            err["data"] = JsonSerializer.SerializeToNode(data, JsonOpts);

        var obj = new JsonObject
        {
            ["jsonrpc"] = "2.0",
            ["id"] = id?.DeepClone(),
            ["error"] = err
        };
        WriteJsonLine(obj);
    }

    private static void SendNotification(string method, object? @params)
    {
        var obj = new JsonObject
        {
            ["jsonrpc"] = "2.0",
            ["method"] = method,
            ["params"] = JsonSerializer.SerializeToNode(@params, JsonOpts)
        };
        WriteJsonLine(obj);
    }

    private static void WriteJsonLine(JsonObject obj)
    {
        var line = obj.ToJsonString(JsonOpts);
        lock (s_outLock)
        {
            s_rpcOut.WriteLine(line);
        }
    }

    private static string RequireString(JsonObject? obj, string name)
    {
        if (obj is null || obj[name] is null)
            throw new ArgumentException($"Missing required string parameter '{name}'.");
        return obj[name]!.GetValue<string>();
    }

    private static int RequireInt(JsonObject? obj, string name)
    {
        if (obj is null || obj[name] is null)
            throw new ArgumentException($"Missing required integer parameter '{name}'.");
        return obj[name]!.GetValue<int>();
    }

    private static IReadOnlyList<string>? ReadStringArray(JsonNode? node)
    {
        if (node is not JsonArray arr) return null;
        var list = new List<string>(arr.Count);
        foreach (var item in arr)
        {
            if (item is not null)
                list.Add(item.GetValue<string>());
        }
        return list;
    }

    private static HashSet<int> ReadIntSet(JsonNode? node)
    {
        var set = new HashSet<int>();
        if (node is not JsonArray arr) return set;
        foreach (var item in arr)
        {
            if (item is not null)
                set.Add(item.GetValue<int>());
        }
        return set;
    }

    private sealed class MethodNotFoundException(string method) : Exception($"Method not found: {method}")
    {
        public string Method { get; } = method;
    }

    // ---- Util.Input dialog bridge -------------------------------------------
    private static readonly object s_inputLock = new();
    private static int s_inputSeq;
    private static readonly Dictionary<int, (TaskCompletionSource<Dictionary<string, object?>?> Tcs, string Type)> s_pendingInputs = new();

    private static Dictionary<string, object?>? HandleUtilInput(Dictionary<string, object?> request)
    {
        var tcs = new TaskCompletionSource<Dictionary<string, object?>?>(TaskCreationOptions.RunContinuationsAsynchronously);
        int id;
        lock (s_inputLock)
        {
            id = ++s_inputSeq;
            s_pendingInputs[id] = (tcs, request.TryGetValue("type", out var tv) ? tv as string ?? "string" : "string");
        }
        var payload = new Dictionary<string, object?>(request) { ["id"] = id };
        // Dates travel as ISO strings.
        foreach (var key in new[] { "default" })
        {
            if (payload.TryGetValue(key, out var v))
            {
                payload[key] = v switch
                {
                    DateTime dt => dt.ToString("o"),
                    DateOnly d => d.ToString("yyyy-MM-dd"),
                    DateTimeOffset dto => dto.ToString("o"),
                    _ => v,
                };
            }
        }
        SendNotification("util/input", payload);
        return tcs.Task.GetAwaiter().GetResult();
    }

    private static object? HandleUtilInputResult(JsonObject? p)
    {
        if (p is null) return new { ok = false };
        var id = p["id"]?.GetValue<int>() ?? -1;
        TaskCompletionSource<Dictionary<string, object?>?>? tcs;
        string reqType;
        lock (s_inputLock)
        {
            if (!s_pendingInputs.Remove(id, out var pending)) return new { ok = false };
        tcs = pending.Tcs;
        reqType = pending.Type;
        }
        var result = new Dictionary<string, object?>
        {
            ["ok"] = p["ok"]?.GetValue<bool>() ?? false,
            ["button"] = p["button"]?.GetValue<string>(),
        };
        var val = p["value"];
        if (val is JsonValue jv)
        {
            if (jv.TryGetValue<bool>(out var b)) result["value"] = b;
            else if (jv.TryGetValue<string>(out var str)) result["value"] = str;
            else if (jv.TryGetValue<long>(out var l)) result["value"] = l;
            else if (jv.TryGetValue<double>(out var d)) result["value"] = d;
        }
        if (result.TryGetValue("value", out var rv) && rv is string rs)
        {
            var inv = System.Globalization.CultureInfo.InvariantCulture;
            if (reqType == "date" && DateTime.TryParse(rs, inv, System.Globalization.DateTimeStyles.None, out var pd))
                result["value"] = DateOnly.FromDateTime(pd);
            else if (reqType == "datetime" && DateTime.TryParse(rs, inv, System.Globalization.DateTimeStyles.None, out var pdt))
                result["value"] = pdt;
        }
        tcs!.TrySetResult(result);
        return new { ok = true };
    }

    private static void ReleasePendingInput()
    {
        List<TaskCompletionSource<Dictionary<string, object?>?>> all;
        lock (s_inputLock)
        {
            all = s_pendingInputs.Values.Select(x => x.Tcs).ToList();
            s_pendingInputs.Clear();
        }
        foreach (var t in all) t.TrySetResult(null);
    }
}
