using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace RoslynRust.Services;

/// <summary>
/// Exports the Output pane's Dump tables to CSV or XLSX. Tables are pulled out of the rendered HTML
/// (the same markup Dump emits); each top-level &lt;table&gt; becomes a CSV block / XLSX sheet, and a
/// cell that contains a nested table is flattened to its text. XLSX is written as minimal OOXML
/// (inline strings) via System.IO.Compression — no external spreadsheet library.
/// </summary>
public static class TableExport
{
    // Pull top-level tables out of HTML as rows of cell-text. Nested-table markup inside a cell is
    // flattened into that cell's text (its tags are dropped, its text kept).
    public static List<List<List<string>>> ExtractTables(string html)
    {
        var tables = new List<List<List<string>>>();
        List<List<string>>? table = null;
        List<string>? row = null;
        var cell = new StringBuilder();
        int depth = 0; bool inCell = false;

        foreach (Match tok in Regex.Matches(html, "<[^>]+>|[^<]+"))
        {
            var s = tok.Value;
            if (s[0] != '<')                       // text node
            {
                if (inCell) cell.Append(WebUnescape(s));
                continue;
            }
            var tag = s.ToLowerInvariant();
            if (tag.StartsWith("<table")) { depth++; if (depth == 1) table = new(); }
            else if (tag.StartsWith("</table")) { if (depth == 1 && table is { Count: > 0 }) tables.Add(table); if (depth == 1) table = null; depth--; }
            else if (depth == 1 && tag.StartsWith("<tr")) row = new();
            else if (depth == 1 && tag.StartsWith("</tr")) { if (row is { Count: > 0 }) table!.Add(row); row = null; }
            else if (depth == 1 && (tag.StartsWith("<td") || tag.StartsWith("<th"))) { inCell = true; cell.Clear(); }
            else if (depth == 1 && (tag.StartsWith("</td") || tag.StartsWith("</th"))) { if (inCell) row?.Add(cell.ToString().Trim()); inCell = false; }
        }
        return tables;
    }

    public static string ToCsv(List<List<List<string>>> tables)
    {
        var sb = new StringBuilder();
        foreach (var table in tables)
        {
            foreach (var r in table) sb.Append(string.Join(",", r.Select(CsvField))).Append("\r\n");
            sb.Append("\r\n");   // blank line between tables
        }
        return sb.ToString().TrimEnd('\r', '\n') + "\r\n";
    }

    private static string CsvField(string s) =>
        s.IndexOfAny([',', '"', '\n', '\r']) >= 0 ? "\"" + s.Replace("\"", "\"\"") + "\"" : s;

    public static byte[] ToXlsx(List<List<List<string>>> tables)
    {
        if (tables.Count == 0) tables = new() { new() };   // a single empty sheet
        using var ms = new MemoryStream();
        using (var zip = new ZipArchive(ms, ZipArchiveMode.Create, leaveOpen: true))
        {
            void Write(string path, string content)
            {
                var e = zip.CreateEntry(path, CompressionLevel.Optimal);
                using var w = new StreamWriter(e.Open(), new UTF8Encoding(false));
                w.Write(content);
            }

            var ct = new StringBuilder();
            ct.Append("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>")
              .Append("<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">")
              .Append("<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>")
              .Append("<Default Extension=\"xml\" ContentType=\"application/xml\"/>")
              .Append("<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>");
            var sheets = new StringBuilder();
            var wbRels = new StringBuilder("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
            for (var s = 0; s < tables.Count; s++)
            {
                var n = s + 1;
                ct.Append($"<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>");
                sheets.Append($"<sheet name=\"Sheet{n}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>");
                wbRels.Append($"<Relationship Id=\"rId{n}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>");
                Write($"xl/worksheets/sheet{n}.xml", SheetXml(tables[s]));
            }
            ct.Append("</Types>");
            wbRels.Append("</Relationships>");
            Write("[Content_Types].xml", ct.ToString());
            Write("_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>");
            Write("xl/workbook.xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>" + sheets + "</sheets></workbook>");
            Write("xl/_rels/workbook.xml.rels", wbRels.ToString());
        }
        return ms.ToArray();
    }

    private static string SheetXml(List<List<string>> table)
    {
        var sb = new StringBuilder("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>");
        for (var r = 0; r < table.Count; r++)
        {
            sb.Append($"<row r=\"{r + 1}\">");
            var cols = table[r];
            for (var c = 0; c < cols.Count; c++)
                sb.Append($"<c r=\"{Col(c)}{r + 1}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{XmlEsc(cols[c])}</t></is></c>");
            sb.Append("</row>");
        }
        return sb.Append("</sheetData></worksheet>").ToString();
    }

    private static string Col(int i)
    {
        var s = ""; i++;
        while (i > 0) { i--; s = (char)('A' + i % 26) + s; i /= 26; }
        return s;
    }

    private static string XmlEsc(string s) => s
        .Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;").Replace("\"", "&quot;");

    private static string WebUnescape(string s) => s
        .Replace("&lt;", "<").Replace("&gt;", ">").Replace("&quot;", "\"").Replace("&#39;", "'").Replace("&amp;", "&");
}
