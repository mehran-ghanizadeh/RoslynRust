using System.Text;
using RoslynRust.Core;
using RoslynRust.Services;

namespace RoslynRust.Android.Services;

/// <summary>
/// Exports structured DumpNode tables (and HTML tables) from the Output pane to CSV or multi-sheet .xlsx
/// using RoslynRust.Core's zero-dependency OpenXML writer.
/// </summary>
public static class OutputExporter
{
    public static List<List<List<string>>> CollectTables(IEnumerable<DumpNode> nodes)
    {
        var tables = new List<List<List<string>>>();
        foreach (var node in nodes)
            CollectFromNode(node, tables);
        return tables;
    }

    private static void CollectFromNode(DumpNode node, List<List<List<string>>> tables)
    {
        if (node.Kind == "table" && node.Columns != null && node.Rows != null)
        {
            var grid = new List<List<string>> { node.Columns.ToList() };
            foreach (var row in node.Rows)
                grid.Add(row.Select(FlattenCell).ToList());
            tables.Add(grid);
        }
        else if (node.Kind == "object" && node.Fields != null && node.Fields.Count > 0)
        {
            var grid = new List<List<string>> { new() { "Property", "Value" } };
            foreach (var f in node.Fields)
                grid.Add(new List<string> { f.Name, FlattenCell(f.Value) });
            tables.Add(grid);
        }
        else if (node.Kind == "html" && node.Value is string html)
        {
            var extracted = TableExport.ExtractTables(html);
            tables.AddRange(extracted);
        }
        else if (node.Kind == "list" && node.Items != null)
        {
            var grid = new List<List<string>> { new() { "#", "Value" } };
            for (int i = 0; i < node.Items.Count; i++)
                grid.Add(new List<string> { i.ToString(), FlattenCell(node.Items[i]) });
            tables.Add(grid);
        }
    }

    private static string FlattenCell(DumpNode n) => n.Kind switch
    {
        "null" => "null",
        "string" or "primitive" or "error" => n.Value?.ToString() ?? "",
        "table" => $"[Table {n.Rows?.Count ?? 0}x{n.Columns?.Count ?? 0}]",
        "list" => $"[List ({n.Items?.Count ?? 0})]",
        "object" => n.TypeName ?? "{object}",
        "html" => "[HTML]",
        _ => n.Value?.ToString() ?? ""
    };

    public static string? ExportCsv(IEnumerable<DumpNode> nodes)
    {
        var tables = CollectTables(nodes);
        return tables.Count == 0 ? null : TableExport.ToCsv(tables);
    }

    public static byte[]? ExportXlsx(IEnumerable<DumpNode> nodes)
    {
        var tables = CollectTables(nodes);
        return tables.Count == 0 ? null : TableExport.ToXlsx(tables);
    }
}
