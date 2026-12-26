namespace RoslynRust.Core;

/// <summary>
/// Decoupled host callback interface for running C# scripts outside a UI framework.
/// </summary>
public interface IScriptHostBridge
{
    void OnOutputText(string text);
    void OnDump(DumpNode node, string? markerId = null);
    void OnReplaceOutput(string markerId, DumpNode node);
    void OnStatus(string message);
    void OnDebugHit(int line, string[] names, object[] values) { }
}
