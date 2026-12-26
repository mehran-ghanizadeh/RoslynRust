using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace RoslynRust.Services;

/// <summary>
/// Rewrites a user script so a host callback fires before every statement (debug runs only).
/// Pipeline: annotate each statement with its ORIGINAL editor line → normalize embedded
/// statements to blocks → inject <c>__Dbg.Hit(line, names, values)</c> before each statement,
/// capturing only definitely-assigned, in-scope locals/params (so the result still compiles).
/// </summary>
public static class DebugInstrumenter
{
    public const string ShimSource = @"
internal static class __Dbg
{
    static __Dbg()
    {
        // Expose the run's Util.ValueHtml(object) renderer to the host's Locals pane. Reflection so this
        // shim has no compile-time dependency on Util; falls back to ToString if Util isn't present.
        System.AppDomain.CurrentDomain.SetData(""RoslynRust.RenderValue"",
            (System.Func<object, string, string>)((v, label) =>
            {
                try
                {
                    var m = typeof(__Dbg).Assembly.GetType(""Util"")?.GetMethod(""ValueHtml"");
                    if (m != null) return (string)m.Invoke(null, new object[] { v, label });
                }
                catch { }
                return v == null ? ""null"" : v.ToString();
            }));
    }
    public static void Hit(int line, string[] names, object[] values)
    {
        var cb = System.AppDomain.CurrentDomain.GetData(""RoslynRust.DebugHit"")
                 as System.Action<int, string[], object[]>;
        cb?.Invoke(line, names, values);
    }
}";

    private const string LineAnnotationKind = "dbgline";

    public static SyntaxTree Instrument(SyntaxTree original, IEnumerable<MetadataReference> references)
    {
        var parseOpts = (CSharpParseOptions)original.Options;
        var root0 = original.GetRoot();

        // 1) Annotate every statement with its original (1-based) editor line.
        var annotated = new LineAnnotator().Visit(root0);

        // 2) Normalize embedded (brace-less) statements into blocks so they're instrumentable.
        var normalized = new BlockNormalizer().Visit(annotated);
        var tree1 = CSharpSyntaxTree.Create((CSharpSyntaxNode)normalized!, parseOpts);

        // 3) Build a throwaway compilation to get a semantic model for data-flow analysis.
        var comp = CSharpCompilation.Create("dbg_model", new[] { tree1 }, references,
            new CSharpCompilationOptions(OutputKind.ConsoleApplication, allowUnsafe: true));
        var model = comp.GetSemanticModel(tree1);

        // 4) Inject the Hit calls.
        var injected = new HitInjector(model).Visit(tree1.GetRoot());
        return CSharpSyntaxTree.Create((CSharpSyntaxNode)injected!, parseOpts);
    }

    private sealed class LineAnnotator : CSharpSyntaxRewriter
    {
        public override SyntaxNode? Visit(SyntaxNode? node)
        {
            var visited = base.Visit(node);
            if (visited is StatementSyntax && node is StatementSyntax and not BlockSyntax)
            {
                int line = node.GetLocation().GetLineSpan().StartLinePosition.Line + 1; // 1-based
                return visited.WithAdditionalAnnotations(
                    new SyntaxAnnotation(LineAnnotationKind, line.ToString()));
            }
            return visited;
        }
    }

    private sealed class BlockNormalizer : CSharpSyntaxRewriter
    {
        private static StatementSyntax Wrap(StatementSyntax s) =>
            s is BlockSyntax ? s : SyntaxFactory.Block(s);

        public override SyntaxNode? VisitIfStatement(IfStatementSyntax n)
        {
            n = (IfStatementSyntax)base.VisitIfStatement(n)!;
            return n.WithStatement(Wrap(n.Statement));
        }
        public override SyntaxNode? VisitElseClause(ElseClauseSyntax n)
        {
            n = (ElseClauseSyntax)base.VisitElseClause(n)!;
            return n.Statement is IfStatementSyntax ? n : n.WithStatement(Wrap(n.Statement));
        }
        public override SyntaxNode? VisitForStatement(ForStatementSyntax n)
        { n = (ForStatementSyntax)base.VisitForStatement(n)!; return n.WithStatement(Wrap(n.Statement)); }
        public override SyntaxNode? VisitForEachStatement(ForEachStatementSyntax n)
        { n = (ForEachStatementSyntax)base.VisitForEachStatement(n)!; return n.WithStatement(Wrap(n.Statement)); }
        public override SyntaxNode? VisitWhileStatement(WhileStatementSyntax n)
        { n = (WhileStatementSyntax)base.VisitWhileStatement(n)!; return n.WithStatement(Wrap(n.Statement)); }
        public override SyntaxNode? VisitDoStatement(DoStatementSyntax n)
        { n = (DoStatementSyntax)base.VisitDoStatement(n)!; return n.WithStatement(Wrap(n.Statement)); }
        public override SyntaxNode? VisitUsingStatement(UsingStatementSyntax n)
        { n = (UsingStatementSyntax)base.VisitUsingStatement(n)!; return n.Statement is UsingStatementSyntax ? n : n.WithStatement(Wrap(n.Statement)); }
        public override SyntaxNode? VisitLockStatement(LockStatementSyntax n)
        { n = (LockStatementSyntax)base.VisitLockStatement(n)!; return n.WithStatement(Wrap(n.Statement)); }
    }

    private sealed class HitInjector : CSharpSyntaxRewriter
    {
        private readonly SemanticModel _model;
        public HitInjector(SemanticModel model) => _model = model;

        public override SyntaxNode? VisitBlock(BlockSyntax node)
        {
            var rewritten = new List<StatementSyntax>();
            foreach (var stmt in node.Statements)
            {
                if (MakeHit(stmt) is { } hit) rewritten.Add(hit);
                rewritten.Add((StatementSyntax)Visit(stmt)!);
            }
            return node.WithStatements(SyntaxFactory.List(rewritten));
        }

        public override SyntaxNode? VisitCompilationUnit(CompilationUnitSyntax node)
        {
            var members = new List<MemberDeclarationSyntax>();
            foreach (var m in node.Members)
            {
                if (m is GlobalStatementSyntax gs && MakeHit(gs.Statement) is { } hit)
                    members.Add(SyntaxFactory.GlobalStatement(hit));
                members.Add((MemberDeclarationSyntax)Visit(m)!);
            }
            return node.WithMembers(SyntaxFactory.List(members));
        }

        private StatementSyntax? MakeHit(StatementSyntax stmt)
        {
            var ann = stmt.GetAnnotations(LineAnnotationKind).FirstOrDefault();
            if (ann is null) return null;
            int line = int.Parse(ann.Data!);

            // Definitely-assigned, in-scope locals/params at the start of this statement.
            var names = new List<string>();
            var flow = _model.AnalyzeDataFlow(stmt);
            if (flow is { Succeeded: true })
            {
                var inScope = _model.LookupSymbols(stmt.SpanStart)
                    .Where(s => s is ILocalSymbol or IParameterSymbol)
                    .ToHashSet(SymbolEqualityComparer.Default);
                foreach (var sym in flow.DefinitelyAssignedOnEntry)
                {
                    if (!inScope.Contains(sym)) continue;
                    // Only capture symbols DECLARED before this statement. Consts (and block-scoped locals)
                    // are "in scope" + "definitely assigned" even before their textual declaration, so
                    // referencing them in the Hit injected ahead of that declaration is a use-before-
                    // declaration error (CS0841). Parameters declare ahead of the body, so they still pass.
                    bool declaredBefore = false;
                    foreach (var r in sym.DeclaringSyntaxReferences)
                        if (r.SyntaxTree == stmt.SyntaxTree && r.Span.Start < stmt.SpanStart) { declaredBefore = true; break; }
                    if (!declaredBefore) continue;
                    var type = sym switch
                    {
                        ILocalSymbol l => l.Type,
                        IParameterSymbol p => p.Type,
                        _ => null
                    };
                    if (type is null || type.IsRefLikeType || type.TypeKind == TypeKind.Pointer) continue;
                    if (!names.Contains(sym.Name)) names.Add(sym.Name);
                }
            }

            var namesArr = names.Count == 0
                ? "new string[0]"
                : "new string[]{" + string.Join(", ", names.Select(n => "\"" + n + "\"")) + "}";
            var valuesArr = names.Count == 0
                ? "new object[0]"
                : "new object[]{" + string.Join(", ", names) + "}";
            return SyntaxFactory.ParseStatement($"global::__Dbg.Hit({line}, {namesArr}, {valuesArr});");
        }
    }
}
