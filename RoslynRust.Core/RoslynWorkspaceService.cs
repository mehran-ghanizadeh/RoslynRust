using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Collections.Immutable;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using Basic.Reference.Assemblies;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.Completion;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Formatting;
using Microsoft.CodeAnalysis.Host.Mef;
using Microsoft.CodeAnalysis.QuickInfo;
using Microsoft.CodeAnalysis.Text;
using RoslynRust.Services;

namespace RoslynRust.Core;

public sealed record WorkspaceDiagnostic(
    int Line,
    int Column,
    int Offset,
    int Length,
    string Severity,
    string Id,
    string Message);

public sealed record WorkspaceCompletionItem(
    string Label,
    string InsertText,
    string Kind,
    string? Detail,
    string FilterText);

public sealed record WorkspaceHoverSection(
    string Tag,
    string Text);

public sealed record WorkspaceHoverResult(
    IReadOnlyList<WorkspaceHoverSection> Sections,
    string Text);

/// <summary>
/// Headless Roslyn language-service host for C# scripts (no UI framework dependency).
/// Maintains an <see cref="AdhocWorkspace"/> with BCL + Util + script references and supports
/// diagnostics, completions, quick-info hover, and document formatting.
/// </summary>
public sealed class RoslynWorkspaceService : IDisposable
{
    public static readonly IReadOnlyList<string> DefaultImports = new[]
    {
        "System",
        "System.Collections.Generic",
        "System.Linq",
        "System.Text",
        "System.Threading.Tasks",
        "System.IO",
        "Microsoft.EntityFrameworkCore",
        "Microsoft.Data.Sqlite",
    };

    private static readonly Regex DirectiveBlankRegex =
        new(@"^[ 	]*#(?:r|load)[ 	]+""[^""]*""[ 	]*
?$", RegexOptions.Multiline | RegexOptions.Compiled);

    private static readonly CSharpCompilationOptions DefaultCompilationOptions =
        new CSharpCompilationOptions(
            OutputKind.ConsoleApplication,
            optimizationLevel: OptimizationLevel.Debug,
            allowUnsafe: false)
            .WithSpecificDiagnosticOptions(new Dictionary<string, ReportDiagnostic>
            {
                ["CS1701"] = ReportDiagnostic.Suppress,
                ["CS1702"] = ReportDiagnostic.Suppress,
                ["CS0105"] = ReportDiagnostic.Suppress,
                ["CS8019"] = ReportDiagnostic.Suppress,
                ["CS8933"] = ReportDiagnostic.Suppress,
            });

    private static readonly CSharpParseOptions DefaultParseOptions =
        new(LanguageVersion.Latest, DocumentationMode.Parse, SourceCodeKind.Regular);

    private readonly object _gate = new();
    private readonly AdhocWorkspace _workspace;
    private readonly ImmutableArray<MetadataReference> _baseReferences;
    private readonly ConcurrentDictionary<string, DocEntry> _documents = new(StringComparer.Ordinal);
    private IReadOnlyList<MetadataReference> _extraReferences = Array.Empty<MetadataReference>();

    private sealed class DocEntry
    {
        public required ProjectId ProjectId { get; init; }
        public required DocumentId DocumentId { get; init; }
        public required DocumentId UsingsDocumentId { get; init; }
        public string RawText { get; set; } = string.Empty;
        public string? BaseDir { get; set; }
    }

    public RoslynWorkspaceService()
    {
        var assemblies = MefHostServices.DefaultAssemblies
            .Concat(new[]
            {
                typeof(CompletionService).Assembly,
                typeof(CSharpSyntaxTree).Assembly,
                typeof(Formatter).Assembly,
            })
            .Distinct()
            .ToArray();

        _workspace = new AdhocWorkspace(MefHostServices.Create(assemblies));

        var refs = new List<MetadataReference>(Net100.References.All);
        refs.AddRange(ScratchRunner.ScriptReferences());
        if (ScratchRunner.UtilReference() is { } utilRef)
            refs.Add(utilRef);
        _baseReferences = refs.ToImmutableArray();
    }

    public void SetExtraReferences(IReadOnlyList<MetadataReference> extraReferences)
    {
        lock (_gate)
        {
            _extraReferences = extraReferences ?? Array.Empty<MetadataReference>();
            foreach (var entry in _documents.Values)
            {
                var proj = _workspace.CurrentSolution.GetProject(entry.ProjectId);
                if (proj is null) continue;
                var updated = proj.WithMetadataReferences(_baseReferences.Concat(_extraReferences));
                _workspace.TryApplyChanges(updated.Solution);
            }
        }
    }

    public void UpdateDocument(string uri, string text, IReadOnlyList<string>? imports = null, string? baseDir = null)
    {
        text ??= string.Empty;
        var effectiveImports = BuildGlobalUsings(imports);
        var sanitized = BlankDirectives(text);

        lock (_gate)
        {
            if (!_documents.TryGetValue(uri, out var entry))
            {
                var projectId = ProjectId.CreateNewId(debugName: uri);
                var docId = DocumentId.CreateNewId(projectId, debugName: uri);
                var usingsDocId = DocumentId.CreateNewId(projectId, debugName: "__GlobalUsings.g.cs");

                var projectInfo = ProjectInfo.Create(
                    projectId,
                    VersionStamp.Create(),
                    name: $"Script_{_documents.Count + 1}",
                    assemblyName: $"Script_{_documents.Count + 1}",
                    language: LanguageNames.CSharp,
                    compilationOptions: DefaultCompilationOptions,
                    parseOptions: DefaultParseOptions,
                    metadataReferences: _baseReferences.Concat(_extraReferences));

                var solution = _workspace.CurrentSolution
                    .AddProject(projectInfo)
                    .AddDocument(docId, "Script.cs", SourceText.From(sanitized, Encoding.UTF8))
                    .AddDocument(usingsDocId, "__GlobalUsings.g.cs", SourceText.From(effectiveImports, Encoding.UTF8));

                _workspace.TryApplyChanges(solution);

                entry = new DocEntry
                {
                    ProjectId = projectId,
                    DocumentId = docId,
                    UsingsDocumentId = usingsDocId,
                    RawText = text,
                    BaseDir = baseDir
                };
                _documents[uri] = entry;
            }
            else
            {
                entry.RawText = text;
                entry.BaseDir = baseDir;
                var solution = _workspace.CurrentSolution
                    .WithDocumentText(entry.DocumentId, SourceText.From(sanitized, Encoding.UTF8))
                    .WithDocumentText(entry.UsingsDocumentId, SourceText.From(effectiveImports, Encoding.UTF8));
                _workspace.TryApplyChanges(solution);
            }
        }
    }

    public async Task<IReadOnlyList<WorkspaceDiagnostic>> GetDiagnosticsAsync(string uri, CancellationToken ct = default)
    {
        var doc = GetDocument(uri);
        if (doc is null) return Array.Empty<WorkspaceDiagnostic>();

        var compilation = await doc.Project.GetCompilationAsync(ct).ConfigureAwait(false);
        var tree = await doc.GetSyntaxTreeAsync(ct).ConfigureAwait(false);
        if (compilation is null || tree is null) return Array.Empty<WorkspaceDiagnostic>();

        var result = new List<WorkspaceDiagnostic>();
        foreach (var d in compilation.GetDiagnostics(ct))
        {
            if (d.IsSuppressed) continue;
            if (d.Severity is not (DiagnosticSeverity.Error or DiagnosticSeverity.Warning or DiagnosticSeverity.Info))
                continue;
            if (d.Location is not { IsInSource: true } loc || loc.SourceTree != tree)
                continue;

            var lineSpan = loc.GetLineSpan();
            var span = loc.SourceSpan;
            var severity = d.Severity switch
            {
                DiagnosticSeverity.Error => "error",
                DiagnosticSeverity.Warning => "warning",
                _ => "info"
            };
            result.Add(new WorkspaceDiagnostic(
                Line: lineSpan.StartLinePosition.Line + 1,
                Column: lineSpan.StartLinePosition.Character + 1,
                Offset: span.Start,
                Length: span.Length,
                Severity: severity,
                Id: d.Id,
                Message: d.GetMessage()));
        }
        return result;
    }

    public async Task<IReadOnlyList<WorkspaceCompletionItem>> GetCompletionsAsync(string uri, int offset, CancellationToken ct = default)
    {
        var doc = GetDocument(uri);
        if (doc is null) return Array.Empty<WorkspaceCompletionItem>();

        var text = await doc.GetTextAsync(ct).ConfigureAwait(false);
        var clampedOffset = Math.Clamp(offset, 0, text.Length);

        var service = CompletionService.GetService(doc);
        if (service is null) return Array.Empty<WorkspaceCompletionItem>();

        var completions = await service.GetCompletionsAsync(doc, clampedOffset, cancellationToken: ct).ConfigureAwait(false);
        if (completions is null || completions.ItemsList.Count == 0)
            return Array.Empty<WorkspaceCompletionItem>();

        var list = new List<WorkspaceCompletionItem>(Math.Min(completions.ItemsList.Count, 200));
        foreach (var item in completions.ItemsList.Take(200))
        {
            var label = item.DisplayTextPrefix + item.DisplayText + item.DisplayTextSuffix;
            var insertText = item.Properties.TryGetValue("InsertionText", out var ins) && !string.IsNullOrEmpty(ins)
                ? ins
                : item.DisplayText;
            var kind = MapCompletionKind(item.Tags);
            var detail = string.IsNullOrWhiteSpace(item.InlineDescription) ? null : item.InlineDescription;
            var filterText = string.IsNullOrEmpty(item.FilterText) ? item.DisplayText : item.FilterText;

            list.Add(new WorkspaceCompletionItem(label, insertText, kind, detail, filterText));
        }
        return list;
    }

    public async Task<string?> GetCompletionDescriptionAsync(string uri, int offset, string label, CancellationToken ct = default)
    {
        var doc = GetDocument(uri);
        if (doc is null) return null;

        var text = await doc.GetTextAsync(ct).ConfigureAwait(false);
        var clampedOffset = Math.Clamp(offset, 0, text.Length);

        var service = CompletionService.GetService(doc);
        if (service is null) return null;

        var completions = await service.GetCompletionsAsync(doc, clampedOffset, cancellationToken: ct).ConfigureAwait(false);
        if (completions is null) return null;

        var item = completions.ItemsList.FirstOrDefault(i =>
            string.Equals(i.DisplayTextPrefix + i.DisplayText + i.DisplayTextSuffix, label, StringComparison.Ordinal)
            || string.Equals(i.DisplayText, label, StringComparison.Ordinal));
        if (item is null) return null;

        var description = await service.GetDescriptionAsync(doc, item, ct).ConfigureAwait(false);
        if (description is null) return null;
        var sb = new StringBuilder();
        foreach (var part in description.TaggedParts)
        {
            sb.Append(part.Text);
        }
        var result = sb.ToString().Trim();
        return result.Length == 0 ? null : result;
    }
    public async Task<WorkspaceHoverResult?> GetHoverAsync(string uri, int offset, CancellationToken ct = default)
    {
        var doc = GetDocument(uri);
        if (doc is null) return null;

        var text = await doc.GetTextAsync(ct).ConfigureAwait(false);
        var clampedOffset = Math.Clamp(offset, 0, text.Length);

        var service = QuickInfoService.GetService(doc);
        if (service is null) return null;

        var info = await service.GetQuickInfoAsync(doc, clampedOffset, ct).ConfigureAwait(false);
        if (info is null || info.Sections.Length == 0) return null;

        var sections = new List<WorkspaceHoverSection>();
        var plain = new StringBuilder();

        foreach (var section in info.Sections)
        {
            if (section.TaggedParts.Length == 0) continue;
            if (plain.Length > 0) plain.AppendLine();

            foreach (var part in section.TaggedParts)
            {
                sections.Add(new WorkspaceHoverSection(part.Tag, part.Text));
                plain.Append(part.Text);
            }
        }

        return sections.Count == 0 ? null : new WorkspaceHoverResult(sections, plain.ToString());
    }

    public async Task<string?> FormatDocumentAsync(string uri, CancellationToken ct = default)
    {
        DocEntry? entry;
        Document? doc;
        lock (_gate)
        {
            if (!_documents.TryGetValue(uri, out entry)) return null;
            doc = _workspace.CurrentSolution.GetDocument(entry.DocumentId);
        }
        if (doc is null) return null;

        // Preserve #r / #load directive lines (which were blanked in the workspace document).
        var rawLines = entry.RawText.Replace("\r\n", "\n").Split('\n');
        var directiveLines = new Dictionary<int, string>();
        for (int i = 0; i < rawLines.Length; i++)
        {
            if (DirectiveBlankRegex.IsMatch(rawLines[i]))
                directiveLines[i] = rawLines[i];
        }

        var formattedDoc = await Formatter.FormatAsync(doc, cancellationToken: ct).ConfigureAwait(false);
        var formattedText = (await formattedDoc.GetTextAsync(ct).ConfigureAwait(false)).ToString();

        if (directiveLines.Count > 0)
        {
            var fmtLines = formattedText.Replace("\r\n", "\n").Split('\n').ToList();
            foreach (var (lineIdx, directive) in directiveLines)
            {
                if (lineIdx < fmtLines.Count && string.IsNullOrWhiteSpace(fmtLines[lineIdx]))
                    fmtLines[lineIdx] = directive;
            }
            formattedText = string.Join("\n", fmtLines);
        }

        return formattedText;
    }

    private Document? GetDocument(string uri)
    {
        lock (_gate)
        {
            return _documents.TryGetValue(uri, out var entry)
                ? _workspace.CurrentSolution.GetDocument(entry.DocumentId)
                : null;
        }
    }

    private static string BlankDirectives(string code) =>
        DirectiveBlankRegex.Replace(code, m => new string(' ', m.Value.Length));

    private static string BuildGlobalUsings(IReadOnlyList<string>? imports)
    {
        var merged = new HashSet<string>(DefaultImports, StringComparer.Ordinal);
        if (imports is not null)
        {
            foreach (var imp in imports)
            {
                if (!string.IsNullOrWhiteSpace(imp))
                    merged.Add(imp.Trim());
            }
        }
        return string.Join("\n", merged.Select(n => $"global using {n};"));
    }

    private static string MapCompletionKind(ImmutableArray<string> tags)
    {
        foreach (var tag in tags)
        {
            switch (tag)
            {
                case "Method":
                case "ExtensionMethod":
                    return "method";
                case "Property":
                    return "property";
                case "Field":
                    return "field";
                case "Event":
                    return "event";
                case "Class":
                    return "class";
                case "Structure":
                    return "struct";
                case "Interface":
                    return "interface";
                case "Enum":
                    return "enum";
                case "EnumMember":
                    return "enumMember";
                case "Delegate":
                    return "delegate";
                case "Namespace":
                    return "namespace";
                case "Keyword":
                    return "keyword";
                case "Local":
                case "Parameter":
                    return "variable";
                case "Constant":
                    return "constant";
                case "Snippet":
                    return "snippet";
                case "TypeParameter":
                    return "typeParameter";
            }
        }
        return "text";
    }

    public void Dispose() => _workspace.Dispose();
}
