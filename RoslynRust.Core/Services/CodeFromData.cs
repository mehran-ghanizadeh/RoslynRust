using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Xml.Linq;

namespace RoslynRust.Services;

/// <summary>
/// Generates C# class definitions from a JSON or XML sample — the "Paste JSON/XML as classes" feature.
/// Best-effort, like Visual Studio's Paste Special: types are inferred from sample values, nested objects
/// become nested classes, and repeated elements become <c>List&lt;T&gt;</c>.
/// </summary>
public static class CodeFromData
{
    private sealed class ClassDef
    {
        public string Name = "";
        public readonly List<(string Prop, string Type, string? Attr)> Props = new();
    }

    // ---- JSON ---------------------------------------------------------------

    public static string JsonToCSharp(string json, string rootName = "Root")
    {
        using var doc = JsonDocument.Parse(json);
        var classes = new List<ClassDef>();
        var used = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var rootType = JsonType(doc.RootElement, rootName, classes, used);

        var sb = new StringBuilder();
        sb.Append("// Generated from JSON (root: ").Append(rootType).Append(")\n");
        sb.Append("// Needs: using System.Collections.Generic; using System.Text.Json.Serialization;\n\n");
        foreach (var c in classes) EmitClass(sb, c);
        return sb.ToString();
    }

    private static string JsonType(JsonElement el, string nameHint, List<ClassDef> classes, HashSet<string> used) => el.ValueKind switch
    {
        JsonValueKind.Object => EmitJsonClass(el, nameHint, classes, used),
        JsonValueKind.Array  => $"List<{JsonArrayElemType(el, Singular(nameHint), classes, used)}>",
        JsonValueKind.String => "string",
        JsonValueKind.Number => el.TryGetInt32(out _) ? "int" : el.TryGetInt64(out _) ? "long" : "double",
        JsonValueKind.True or JsonValueKind.False => "bool",
        _ => "object",
    };

    private static string JsonArrayElemType(JsonElement arr, string nameHint, List<ClassDef> classes, HashSet<string> used)
    {
        var items = arr.EnumerateArray().ToList();
        if (items.Count == 0) return "object";
        // If every element is an object, merge their shapes into one class.
        if (items.All(e => e.ValueKind == JsonValueKind.Object))
        {
            // Synthesise a merged object element so all keys across items are represented.
            var merged = MergeObjects(items);
            return EmitJsonClass(merged.RootElement, nameHint, classes, used);
        }
        // Otherwise infer from the first element.
        return JsonType(items[0], nameHint, classes, used);
    }

    // Merge a set of JSON objects into one object document holding the union of keys (first value wins
    // per key) so the generated class covers every property seen across array elements.
    private static JsonDocument MergeObjects(List<JsonElement> objects)
    {
        var seen = new Dictionary<string, JsonElement>();
        foreach (var o in objects)
            foreach (var p in o.EnumerateObject())
                if (!seen.ContainsKey(p.Name) || seen[p.Name].ValueKind is JsonValueKind.Null)
                    seen[p.Name] = p.Value;
        using var ms = new System.IO.MemoryStream();
        using (var w = new Utf8JsonWriter(ms))
        {
            w.WriteStartObject();
            foreach (var kv in seen) { w.WritePropertyName(kv.Key); kv.Value.WriteTo(w); }
            w.WriteEndObject();
        }
        return JsonDocument.Parse(ms.ToArray());
    }

    private static string EmitJsonClass(JsonElement obj, string nameHint, List<ClassDef> classes, HashSet<string> used)
    {
        var cls = new ClassDef { Name = UniqueName(Pascal(nameHint), used) };
        classes.Add(cls);   // add before recursing so nested classes follow
        foreach (var p in obj.EnumerateObject())
        {
            var type = JsonType(p.Value, p.Name, classes, used);
            var prop = Pascal(p.Name);
            var attr = prop == p.Name ? null : $"[JsonPropertyName(\"{p.Name}\")]";
            cls.Props.Add((prop, type, attr));
        }
        return cls.Name;
    }

    // ---- XML ----------------------------------------------------------------

    public static string XmlToCSharp(string xml, string rootName = "Root")
    {
        var root = XDocument.Parse(xml).Root ?? throw new InvalidOperationException("No XML root element.");
        var classes = new List<ClassDef>();
        var used = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var rootType = EmitXmlClass(root, root.Name.LocalName, classes, used);

        var sb = new StringBuilder();
        sb.Append("// Generated from XML (root: ").Append(rootType).Append(")\n");
        sb.Append("// Needs: using System.Collections.Generic; using System.Xml.Serialization;\n\n");
        foreach (var c in classes) EmitClass(sb, c);
        return sb.ToString();
    }

    private static string EmitXmlClass(XElement el, string nameHint, List<ClassDef> classes, HashSet<string> used)
    {
        var cls = new ClassDef { Name = UniqueName(Pascal(nameHint), used) };
        classes.Add(cls);

        foreach (var a in el.Attributes())
        {
            if (a.IsNamespaceDeclaration) continue;
            cls.Props.Add((Pascal(a.Name.LocalName), GuessScalar(a.Value), $"[XmlAttribute(\"{a.Name.LocalName}\")]"));
        }

        // Group child elements by name; a name seen more than once becomes a List<T>.
        foreach (var grp in el.Elements().GroupBy(e => e.Name.LocalName))
        {
            var sample = grp.First();
            var repeated = grp.Count() > 1;
            string type;
            if (sample.HasElements || sample.HasAttributes)
                type = EmitXmlClass(sample, grp.Key, classes, used);   // complex child → nested class
            else
                type = GuessScalar(sample.Value);                       // leaf element → scalar
            cls.Props.Add((Pascal(grp.Key), repeated ? $"List<{type}>" : type, $"[XmlElement(\"{grp.Key}\")]"));
        }
        return cls.Name;
    }

    // ---- shared -------------------------------------------------------------

    private static void EmitClass(StringBuilder sb, ClassDef c)
    {
        sb.Append("public class ").Append(c.Name).Append("\n{\n");
        foreach (var (prop, type, attr) in c.Props)
        {
            if (attr != null) sb.Append("    ").Append(attr).Append('\n');
            sb.Append("    public ").Append(type).Append(' ').Append(prop).Append(" { get; set; }\n");
        }
        sb.Append("}\n\n");
    }

    private static string GuessScalar(string v)
    {
        if (bool.TryParse(v, out _)) return "bool";
        if (int.TryParse(v, out _)) return "int";
        if (long.TryParse(v, out _)) return "long";
        if (double.TryParse(v, System.Globalization.NumberStyles.Any, System.Globalization.CultureInfo.InvariantCulture, out _)) return "double";
        return "string";
    }

    // PascalCase a JSON key / XML name into a valid C# identifier.
    private static string Pascal(string raw)
    {
        var parts = raw.Split(new[] { '_', '-', '.', ' ', ':' }, StringSplitOptions.RemoveEmptyEntries);
        var sb = new StringBuilder();
        foreach (var p in parts)
            sb.Append(char.ToUpperInvariant(p[0])).Append(p.Length > 1 ? p.Substring(1) : "");
        var name = sb.Length == 0 ? "Value" : sb.ToString();
        if (!char.IsLetter(name[0]) && name[0] != '_') name = "_" + name;
        return name;
    }

    private static string Singular(string name) =>
        name.Length > 1 && name.EndsWith("s", StringComparison.OrdinalIgnoreCase) ? name.Substring(0, name.Length - 1) : name + "Item";

    private static string UniqueName(string baseName, HashSet<string> used)
    {
        var name = baseName;
        for (var i = 2; !used.Add(name); i++) name = baseName + i;
        return name;
    }
}
