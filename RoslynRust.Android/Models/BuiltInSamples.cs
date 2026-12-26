namespace RoslynRust.Android.Models;

public static class BuiltInSamples
{
    public const string StartingSampleName = "Sample.csx";
    public const string NorthwindSampleName = "Northwind LINQ.csx";
    public const string AnalogClockSampleName = "Analog Clock.csx";

    public const string StartingSample = """"""
using System;
using System.Linq;

// Reference NuGet packages with a directive at the top, e.g.:
//   #r "nuget: Newtonsoft.Json, 13.0.3"

var squares = Enumerable.Range(1, 5).Select(n => n * n);
Console.WriteLine("Squares: " + string.Join(", ", squares));
Console.WriteLine($"Now-ish tick: {Environment.TickCount64}");

"""""";

    public const string NorthwindSample = """"""
using System;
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

"""""";

    public const string AnalogClockSample = """"""
using System;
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

"""""";
}
