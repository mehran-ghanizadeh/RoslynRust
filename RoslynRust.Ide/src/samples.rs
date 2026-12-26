use crate::output_view::OutputItem;
use crate::protocol::DumpNode;
use serde_json::Value;

pub const STARTING_SAMPLE: &str = r#"using System;
using System.Linq;

// Reference NuGet packages with a directive at the top, e.g.:
//   #r "nuget: Newtonsoft.Json, 13.0.3"

var squares = Enumerable.Range(1, 5).Select(n => n * n);
Console.WriteLine("Squares: " + string.Join(", ", squares));
Console.WriteLine($"Now-ish tick: {Environment.TickCount64}");
"#;

pub const NORTHWIND_SAMPLE: &str = r#"using System;
using System.Linq;
using Microsoft.EntityFrameworkCore;

// LINQ-to-SQL over the bundled Northwind SQLite database. Util.Northwind() returns a typed EF Core
// DbContext; every query below is translated to SQL and run against the embedded northwind.db.
using var db = Util.Northwind();

// 1 — filter + project + join through a navigation property
db.Products
  .Where(p => !p.Discontinued && p.UnitPrice > 20)
  .OrderByDescending(p => p.UnitPrice)
  .Select(p => new { p.ProductName, Category = p.Category.CategoryName, p.UnitPrice, p.UnitsInStock })
  .Take(10)
  .ToList()
  .Dump("Top 10 priciest active products (over $20)");

// 2 — group + aggregate
db.Orders
  .GroupBy(o => o.ShipCountry)
  .Select(g => new { Country = g.Key, Orders = g.Count(), Freight = g.Sum(o => o.Freight) })
  .OrderByDescending(x => x.Orders)
  .Take(10)
  .ToList()
  .Dump("Orders & total freight by ship country (top 10)");

// 3 — revenue per category, aggregated through two navigation hops
db.Categories
  .Select(c => new {
      c.CategoryName,
      Products = c.Products.Count,
      Revenue  = c.Products.SelectMany(p => p.OrderDetails).Sum(d => d.UnitPrice * d.Quantity)
  })
  .OrderByDescending(x => x.Revenue)
  .ToList()
  .Dump("Revenue by category");
"#;

pub const ANALOG_CLOCK_SAMPLE: &str = r#"using System;
using System.IO;
using System.IO.Compression;
using System.Threading;

// Analog clock with a white face + dark border and hour/minute/second hands. Drawn at SS x the output
// resolution, then box-downsampled so the edges are anti-aliased (not pixelated). Re-rendered in place
// every second for one minute.
const int R = 42;                  // clock-face radius (output px) — small so it fits phone screens
const int Pad = 8;                 // room for the border/hands
const int Size = (R + Pad) * 2;    // output image is Size x Size
const int SS = 3;                  // supersample factor (anti-aliasing)
const int BSize = Size * SS;       // supersampled buffer is BSize x BSize
double cx = BSize / 2.0, cy = BSize / 2.0;
var sup = new byte[BSize * BSize * 4];   // supersampled RGBA, all-zero = transparent
var px  = new byte[Size * Size * 4];     // downsampled output RGBA

void Set(int x, int y, byte r, byte g, byte b)
{
    if ((uint)x >= (uint)BSize || (uint)y >= (uint)BSize) return;
    int i = (y * BSize + x) * 4;
    sup[i] = r; sup[i + 1] = g; sup[i + 2] = b; sup[i + 3] = 255;
}

void Face()
{
    int br = R * SS, edge = 2 * SS;   // radius + 2px border, in buffer px
    for (int y = 0; y < BSize; y++)
        for (int x = 0; x < BSize; x++)
        {
            double d = Math.Sqrt((x - cx) * (x - cx) + (y - cy) * (y - cy));
            if (d <= br - edge) Set(x, y, 255, 255, 255);   // white face
            else if (d <= br) Set(x, y, 40, 40, 40);        // border
        }
}

// A hand from the centre; fraction is 0..1 clockwise from 12 o'clock. length/thick are in output px.
void Hand(double fraction, double length, int thick, byte r, byte g, byte b)
{
    double ang = fraction * 2 * Math.PI - Math.PI / 2;
    double len = length * SS; int th = Math.Max(1, thick * SS);
    double ex = cx + Math.Cos(ang) * len, ey = cy + Math.Sin(ang) * len;
    int steps = (int)(len * 2) + 1;
    for (int s = 0; s <= steps; s++)
    {
        double tx = cx + (ex - cx) * s / steps, ty = cy + (ey - cy) * s / steps;
        for (int o = 0; o < th; o++)
            for (int q = 0; q < th; q++)
                Set((int)Math.Round(tx) + o - th / 2, (int)Math.Round(ty) + q - th / 2, r, g, b);
    }
}

// Box-downsample sup -> px: colour = average of covered samples, alpha = coverage. Averaging only the
// covered samples (not the transparent ones) keeps edges from darkening, giving clean anti-aliasing.
void Downsample()
{
    for (int y = 0; y < Size; y++)
        for (int x = 0; x < Size; x++)
        {
            int sr = 0, sg = 0, sb = 0, cov = 0;
            for (int dy = 0; dy < SS; dy++)
                for (int dx = 0; dx < SS; dx++)
                {
                    int si = ((y * SS + dy) * BSize + (x * SS + dx)) * 4;
                    if (sup[si + 3] == 0) continue;
                    sr += sup[si]; sg += sup[si + 1]; sb += sup[si + 2]; cov++;
                }
            int o = (y * Size + x) * 4;
            if (cov == 0) { px[o] = px[o + 1] = px[o + 2] = px[o + 3] = 0; continue; }
            px[o] = (byte)(sr / cov); px[o + 1] = (byte)(sg / cov); px[o + 2] = (byte)(sb / cov);
            px[o + 3] = (byte)(cov * 255 / (SS * SS));
        }
}

uint Crc(byte[] type, byte[] data)
{
    uint c = 0xFFFFFFFF;
    void Upd(byte[] a) { foreach (var bb in a) { c ^= bb; for (int k = 0; k < 8; k++) c = (c & 1) != 0 ? 0xEDB88320 ^ (c >> 1) : c >> 1; } }
    Upd(type); Upd(data);
    return c ^ 0xFFFFFFFF;
}

byte[] EncodePng()
{
    using var ms = new MemoryStream();
    void Be(Stream s, uint v) { s.WriteByte((byte)(v >> 24)); s.WriteByte((byte)(v >> 16)); s.WriteByte((byte)(v >> 8)); s.WriteByte((byte)v); }
    void Chunk(string type, byte[] data)
    {
        Be(ms, (uint)data.Length);
        var tb = System.Text.Encoding.ASCII.GetBytes(type);
        ms.Write(tb, 0, 4); ms.Write(data, 0, data.Length);
        Be(ms, Crc(tb, data));
    }
    ms.Write(new byte[] { 137, 80, 78, 71, 13, 10, 26, 10 }, 0, 8);   // PNG signature
    var ihdr = new byte[13];
    void Put(int o, int v) { ihdr[o] = (byte)(v >> 24); ihdr[o + 1] = (byte)(v >> 16); ihdr[o + 2] = (byte)(v >> 8); ihdr[o + 3] = (byte)v; }
    Put(0, Size); Put(4, Size); ihdr[8] = 8; ihdr[9] = 6;   // 8-bit RGBA
    Chunk("IHDR", ihdr);

    var raw = new byte[(Size * 4 + 1) * Size];   // one filter byte (0) per row + pixels
    int p = 0;
    for (int y = 0; y < Size; y++) { raw[p++] = 0; Array.Copy(px, y * Size * 4, raw, p, Size * 4); p += Size * 4; }

    byte[] zlib;
    using (var z = new MemoryStream())
    {
        z.WriteByte(0x78); z.WriteByte(0x9C);   // zlib header
        using (var df = new DeflateStream(z, CompressionLevel.Optimal, true)) df.Write(raw, 0, raw.Length);
        uint a = 1, b = 0; foreach (var by in raw) { a = (a + by) % 65521; b = (b + a) % 65521; }   // Adler-32
        uint adler = (b << 16) | a;
        z.WriteByte((byte)(adler >> 24)); z.WriteByte((byte)(adler >> 16)); z.WriteByte((byte)(adler >> 8)); z.WriteByte((byte)adler);
        zlib = z.ToArray();
    }
    Chunk("IDAT", zlib);
    Chunk("IEND", Array.Empty<byte>());
    return ms.ToArray();
}

string Frame(DateTime t)
{
    Array.Clear(sup, 0, sup.Length);
    Face();
    Hand((t.Hour % 12 + t.Minute / 60.0) / 12.0, R * 0.5, 3, 30, 30, 30);   // hour hand
    Hand((t.Minute + t.Second / 60.0) / 60.0, R * 0.72, 2, 30, 30, 30);     // minute hand
    Hand(t.Second / 60.0, R * 0.82, 2, 210, 30, 30);                        // second hand (red)
    Downsample();
    // width/height pin the layout box (== the PNG size) so the pane doesn't reflow on each update — less flicker.
    return "<img width='" + Size + "' height='" + Size + "' src='data:image/png;base64,"
         + Convert.ToBase64String(EncodePng()) + "' />";
}

// Update one Output region in place each second (the host re-renders the pane while a run is live).
var dump = AppDomain.CurrentDomain.GetData("RoslynRust.Dump") as Action<string>;
var replace = AppDomain.CurrentDomain.GetData("RoslynRust.ReplaceOutput") as Action<string, string>;
const string M = "liveclock";

Console.WriteLine("Analog clock — updating every second for 60s (press Cancel-build to stop sooner):");
dump?.Invoke("<!--" + M + "-->" + Frame(DateTime.Now) + "<!--/" + M + "-->");
for (int i = 0; i < 60; i++)   // finite: a running script can't be force-cancelled, so don't loop forever
{
    Thread.Sleep(1000);
    replace?.Invoke(M, Frame(DateTime.Now));
}
"#;

pub fn export_output_tables_csv(items: &[OutputItem]) -> Option<String> {
    let mut csv = String::new();
    let mut found = false;

    for item in items {
        if let OutputItem::Dump { node, .. } = item {
            if node.kind == "table" {
                if found {
                    csv.push('\n');
                }
                found = true;
                if let Some(cols) = &node.columns {
                    csv.push_str(&cols.iter().map(|c| csv_escape(c)).collect::<Vec<_>>().join(","));
                    csv.push('\n');
                }
                if let Some(rows) = &node.rows {
                    for row in rows {
                        let line = row
                            .iter()
                            .map(|cell| csv_escape(&dump_node_flat_text(cell)))
                            .collect::<Vec<_>>()
                            .join(",");
                        csv.push_str(&line);
                        csv.push('\n');
                    }
                }
            }
        }
    }

    if found { Some(csv) } else { None }
}

pub fn dump_node_flat_text(node: &DumpNode) -> String {
    match node.kind.as_str() {
        "null" => "null".into(),
        "primitive" | "string" | "error" | "html" => match &node.value {
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        },
        _ => serde_json::to_string(node).unwrap_or_default(),
    }
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

// ---------------------------------------------------------------------------
// Excel (.xlsx) export of dumped tables
// ---------------------------------------------------------------------------

/// Collect top-level dumped tables from the Output pane (same set the CSV export uses).
fn output_tables(items: &[OutputItem]) -> Vec<&DumpNode> {
    items
        .iter()
        .filter_map(|item| match item {
            OutputItem::Dump { node, .. } if node.kind == "table" => Some(node),
            _ => None,
        })
        .collect()
}

/// Turn a table label into a valid Excel sheet name: strips the characters Excel forbids,
/// trims apostrophes and whitespace, limits to 31 characters, and falls back to "Table N".
pub fn sanitize_sheet_name(raw: &str, index: usize) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if matches!(c, '\\' | '/' | '?' | '*' | '[' | ']' | ':') || c.is_control() { ' ' } else { c })
        .collect();
    let mut name: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    name = name.trim_matches('\'').trim().to_string();
    if name.chars().count() > 31 {
        name = name.chars().take(31).collect::<String>().trim().to_string();
    }
    if name.is_empty() || name.eq_ignore_ascii_case("History") {
        name = format!("Table {}", index + 1);
    }
    name
}

/// Make base unique among used (case-insensitive, as Excel compares sheet names),
/// appending " (2)", " (3)", ... while staying within 31 characters.
pub fn unique_sheet_name(base: &str, used: &[String]) -> String {
    let taken = |n: &str| used.iter().any(|u| u.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_string();
    }
    let mut k = 2usize;
    loop {
        let suffix = format!(" ({k})");
        let keep = 31usize.saturating_sub(suffix.chars().count());
        let stem: String = base.chars().take(keep).collect::<String>().trim_end().to_string();
        let candidate = format!("{stem}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
        k += 1;
    }
}

#[derive(Debug, PartialEq)]
enum XlsxCell {
    Blank,
    Number(f64),
    Bool(bool),
    Text(String),
}

/// Map a dumped cell to a native Excel type: JSON numbers/bools directly, numeric or
/// true/false strings parsed, everything else as text.
fn xlsx_cell(node: &DumpNode) -> XlsxCell {
    match node.kind.as_str() {
        "null" => XlsxCell::Blank,
        "primitive" | "string" => match &node.value {
            Some(Value::Number(n)) => n.as_f64().map(XlsxCell::Number).unwrap_or_else(|| XlsxCell::Text(n.to_string())),
            Some(Value::Bool(b)) => XlsxCell::Bool(*b),
            Some(Value::String(s)) => {
                if node.kind == "string" {
                    return XlsxCell::Text(s.clone());
                }
                let t = s.trim();
                if t.eq_ignore_ascii_case("true") {
                    return XlsxCell::Bool(true);
                }
                if t.eq_ignore_ascii_case("false") {
                    return XlsxCell::Bool(false);
                }
                // Keep identifiers with leading zeros (e.g. "007") as text.
                let digits = t.trim_start_matches(['-', '+']);
                let leading_zero = digits.len() > 1
                    && digits.starts_with('0')
                    && digits.as_bytes().get(1).is_some_and(|c| c.is_ascii_digit());
                if !t.is_empty() && !leading_zero {
                    if let Ok(i) = t.parse::<i64>() {
                        return XlsxCell::Number(i as f64);
                    }
                    if let Ok(f) = t.parse::<f64>() {
                        if f.is_finite() {
                            return XlsxCell::Number(f);
                        }
                    }
                }
                XlsxCell::Text(s.clone())
            }
            Some(other) => XlsxCell::Text(other.to_string()),
            None => XlsxCell::Blank,
        },
        _ => XlsxCell::Text(dump_node_flat_text(node)),
    }
}

/// Export every dumped table in items as its own worksheet of an .xlsx workbook.
/// Returns the number of exported tables (sheets); Ok(0) when there are none (no file written).
pub fn export_output_tables_xlsx(items: &[OutputItem], path: &std::path::Path) -> Result<usize, String> {
    use rust_xlsxwriter::{Color, Format, FormatBorder, Workbook};

    let tables = output_tables(items);
    if tables.is_empty() {
        return Ok(0);
    }

    let header = Format::new()
        .set_bold()
        .set_font_color(Color::RGB(0x1F2933))
        .set_background_color(Color::RGB(0xDCE6F1))
        .set_border_bottom(FormatBorder::Thin)
        .set_border_bottom_color(Color::RGB(0x9FB3C8));

    let mut workbook = Workbook::new();
    let mut used: Vec<String> = Vec::new();
    for (i, table) in tables.iter().enumerate() {
        let raw = table
            .label
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(table.type_name.as_deref())
            .unwrap_or("");
        let name = unique_sheet_name(&sanitize_sheet_name(raw, i), &used);
        used.push(name.clone());

        let ws = workbook.add_worksheet();
        ws.set_name(&name).map_err(|e| e.to_string())?;

        let cols = table.columns.clone().unwrap_or_default();
        for (c, col) in cols.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, col, &header)
                .map_err(|e| e.to_string())?;
        }
        if let Some(rows) = &table.rows {
            for (r, row) in rows.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    let (row_n, col_n) = ((r + 1) as u32, c as u16);
                    match xlsx_cell(cell) {
                        XlsxCell::Blank => {}
                        XlsxCell::Number(n) => {
                            ws.write_number(row_n, col_n, n).map_err(|e| e.to_string())?;
                        }
                        XlsxCell::Bool(b) => {
                            ws.write_boolean(row_n, col_n, b).map_err(|e| e.to_string())?;
                        }
                        XlsxCell::Text(s) => {
                            ws.write_string(row_n, col_n, &s).map_err(|e| e.to_string())?;
                        }
                    }
                }
            }
        }
        ws.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
        ws.autofit();
    }
    workbook.save(path).map_err(|e| e.to_string())?;
    Ok(tables.len())
}

#[cfg(test)]
mod xlsx_tests {
    use super::*;
    use serde_json::json;
    use std::io::Read;

    fn node(v: serde_json::Value) -> DumpNode {
        serde_json::from_value(v).unwrap()
    }

    fn table(label: &str, cols: &[&str], rows: Vec<Vec<serde_json::Value>>) -> OutputItem {
        OutputItem::Dump {
            node: node(json!({
                "kind": "table",
                "label": label,
                "columns": cols,
                "rows": rows,
            })),
            marker_id: None,
        }
    }

    fn prim(v: serde_json::Value) -> serde_json::Value {
        json!({ "kind": "primitive", "value": v })
    }

    fn read_entry(path: &std::path::Path, name: &str) -> Option<String> {
        let file = std::fs::File::open(path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut f = zip.by_name(name).ok()?;
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        Some(s)
    }

    #[test]
    fn xlsx_export_writes_one_sheet_per_table_with_typed_cells() {
        let items = vec![
            OutputItem::Text("hello".into()),
            table(
                "Customers",
                &["Id", "Name", "Active", "Score"],
                vec![vec![prim(json!(1)), prim(json!("Ana")), prim(json!(true)), prim(json!(9.5))]],
            ),
            table(
                "Orders",
                &["Qty", "Paid"],
                vec![vec![
                    json!({ "kind": "primitive", "value": "42" }),
                    json!({ "kind": "primitive", "value": "false" }),
                ]],
            ),
        ];
        let path = std::env::temp_dir().join(format!("rd_xlsx_test_{}.xlsx", std::process::id()));
        let n = export_output_tables_xlsx(&items, &path).unwrap();
        assert_eq!(n, 2);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");

        let s1 = read_entry(&path, "xl/worksheets/sheet1.xml").expect("sheet1");
        let s2 = read_entry(&path, "xl/worksheets/sheet2.xml").expect("sheet2");
        assert!(read_entry(&path, "xl/worksheets/sheet3.xml").is_none());
        assert!(s1.contains("<v>1</v>"), "{s1}");
        assert!(s1.contains("<v>9.5</v>"), "{s1}");
        assert!(s1.contains("t=\"b\""), "{s1}");
        assert!(s1.contains("<pane "), "frozen header: {s1}");
        assert!(s2.contains("<v>42</v>"), "{s2}");
        assert!(s2.contains("t=\"b\""), "{s2}");

        let wb = read_entry(&path, "xl/workbook.xml").unwrap();
        assert!(wb.contains("name=\"Customers\""), "{wb}");
        assert!(wb.contains("name=\"Orders\""), "{wb}");
        let shared = read_entry(&path, "xl/sharedStrings.xml").unwrap_or_default();
        let inline = format!("{s1}{s2}");
        for h in ["Id", "Name", "Active", "Score", "Qty", "Paid", "Ana"] {
            assert!(shared.contains(h) || inline.contains(h), "missing header {h}");
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn xlsx_sheet_names_are_sanitized_truncated_and_deduplicated() {
        assert_eq!(sanitize_sheet_name("A/B\\C?D*E[F]G:H", 0), "A B C D E F G H");
        assert_eq!(sanitize_sheet_name("", 2), "Table 3");
        assert_eq!(sanitize_sheet_name("///", 0), "Table 1");
        let long = sanitize_sheet_name("A very long table label that exceeds the limit", 0);
        assert!(long.chars().count() <= 31, "{long}");

        let mut used = Vec::new();
        for base in ["Sales", "sales", "Sales"] {
            let n = unique_sheet_name(base, &used);
            used.push(n);
        }
        assert_eq!(used, vec!["Sales", "sales (2)", "Sales (3)"]);
        let long_base = "X".repeat(31);
        let dup = unique_sheet_name(&long_base, &[long_base.clone()]);
        assert!(dup.chars().count() <= 31 && dup.ends_with(" (2)"), "{dup}");

        let items = vec![table("Dup:1", &["A"], vec![]), table("Dup/1", &["A"], vec![])];
        let path = std::env::temp_dir().join(format!("rd_xlsx_dup_{}.xlsx", std::process::id()));
        assert_eq!(export_output_tables_xlsx(&items, &path).unwrap(), 2);
        let wb = read_entry(&path, "xl/workbook.xml").unwrap();
        assert!(wb.contains("name=\"Dup 1\""), "{wb}");
        assert!(wb.contains("name=\"Dup 1 (2)\""), "{wb}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn xlsx_export_without_tables_returns_zero_and_writes_nothing() {
        let items = vec![OutputItem::Text("no tables".into()), OutputItem::Diagnostic("warn".into())];
        let path = std::env::temp_dir().join(format!("rd_xlsx_empty_{}.xlsx", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(export_output_tables_xlsx(&items, &path).unwrap(), 0);
        assert_eq!(export_output_tables_xlsx(&[], &path).unwrap(), 0);
        assert!(!path.exists());
    }
}
