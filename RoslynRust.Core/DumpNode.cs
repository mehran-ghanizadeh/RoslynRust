using System;
using System.Collections;
using System.Collections.Generic;
using System.Data;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Xml.Linq;

namespace RoslynRust.Core;

public sealed record DumpField(
    [property: JsonPropertyName("name")] string Name,
    [property: JsonPropertyName("typeName")] string? TypeName,
    [property: JsonPropertyName("value")] DumpNode Value);

public sealed record DumpNode
{
    /// <summary>One of: "null", "primitive", "string", "object", "table", "list", "error", "html".</summary>
    [JsonPropertyName("kind")]
    public required string Kind { get; init; }

    [JsonPropertyName("label")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? Label { get; init; }

    [JsonPropertyName("typeName")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? TypeName { get; init; }

    [JsonPropertyName("value")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public object? Value { get; init; }

    [JsonPropertyName("columns")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<string>? Columns { get; init; }

    [JsonPropertyName("rows")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<IReadOnlyList<DumpNode>>? Rows { get; init; }

    [JsonPropertyName("fields")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<DumpField>? Fields { get; init; }

    [JsonPropertyName("items")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<DumpNode>? Items { get; init; }

    [JsonPropertyName("truncated")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public bool? Truncated { get; init; }

    [JsonPropertyName("totalCount")]
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public int? TotalCount { get; init; }
}

public static class DumpSerializer
{
    public const int MaxRows = 200;
    public const int MaxDepth = 6;
    public const int MaxStringLength = 16_384;

    public static DumpNode ToNode(object? value, string? label = null)
    {
        var seen = new HashSet<object>(ReferenceEqualityComparer.Instance);
        return ConvertValue(value, label, 0, seen);
    }

    private static DumpNode ConvertValue(object? value, string? label, int depth, HashSet<object> seen)
    {
        if (value is null)
            return new DumpNode { Kind = "null", Label = label };

        if (value is string s)
            return MakeStringNode(s, label, "string");

        if (value is bool or byte or sbyte or short or ushort or int or uint or long or ulong or float or double or decimal)
        {
            object? jsonVal = value switch
            {
                double d when double.IsNaN(d) || double.IsInfinity(d) => d.ToString(),
                float f when float.IsNaN(f) || float.IsInfinity(f) => f.ToString(),
                _ => value
            };
            return new DumpNode
            {
                Kind = "primitive",
                Label = label,
                TypeName = FriendlyTypeName(value.GetType()),
                Value = jsonVal
            };
        }

        if (value is char c)
            return new DumpNode { Kind = "primitive", Label = label, TypeName = "char", Value = c.ToString() };

        var type = value.GetType();

        if (type.IsEnum || value is DateTime or DateTimeOffset or TimeSpan or DateOnly or TimeOnly or Guid or Uri)
        {
            return new DumpNode
            {
                Kind = "primitive",
                Label = label,
                TypeName = FriendlyTypeName(type),
                Value = value.ToString()
            };
        }

        // Script-embedded helper wrappers (Util.RawHtml / Util.Markdown / Util.HorizontalRun)
        if (type.Name == "RawHtmlText" && type.GetField("Html") is { } htmlField)
        {
            return new DumpNode
            {
                Kind = "html",
                Label = label,
                TypeName = "Html",
                Value = htmlField.GetValue(value) as string ?? string.Empty
            };
        }
        if (type.Name == "MarkdownText" && type.GetField("Text") is { } mdField)
        {
            return MakeStringNode(mdField.GetValue(value) as string ?? string.Empty, label, "Markdown");
        }
        if (type.Name == "HRun" && type.GetField("Values") is { } hrunField && hrunField.GetValue(value) is object?[] arr)
        {
            var items = arr.Select(v => ConvertValue(v, null, depth + 1, seen)).ToList();
            return new DumpNode { Kind = "list", Label = label, TypeName = "HorizontalRun", Items = items };
        }

        if (value is Exception ex)
        {
            var fields = new List<DumpField>
            {
                new("Message", "string", MakeStringNode(ex.Message, null, "string")),
            };
            if (!string.IsNullOrWhiteSpace(ex.StackTrace))
                fields.Add(new("StackTrace", "string", MakeStringNode(ex.StackTrace, null, "string")));
            if (ex.InnerException is not null && depth < MaxDepth)
                fields.Add(new("InnerException", FriendlyTypeName(ex.InnerException.GetType()), ConvertValue(ex.InnerException, null, depth + 1, seen)));

            return new DumpNode
            {
                Kind = "error",
                Label = label,
                TypeName = FriendlyTypeName(type),
                Value = $"{ex.GetType().Name}: {ex.Message}",
                Fields = fields
            };
        }

        if (value is JsonElement je)
            return MakeStringNode(je.GetRawText(), label, "JsonElement");

        if (value is JsonNode jn)
            return MakeStringNode(jn.ToJsonString(new JsonSerializerOptions { WriteIndented = true }), label, "JsonNode");

        if (value is XObject xo)
            return MakeStringNode(xo.ToString() ?? string.Empty, label, FriendlyTypeName(type));

        if (depth >= MaxDepth)
        {
            return new DumpNode
            {
                Kind = "string",
                Label = label,
                TypeName = FriendlyTypeName(type),
                Value = SafeToString(value),
                Truncated = true
            };
        }

        if (!type.IsValueType && !seen.Add(value))
        {
            return new DumpNode
            {
                Kind = "string",
                Label = label,
                TypeName = FriendlyTypeName(type),
                Value = "<circular reference>"
            };
        }

        try
        {
            if (value is DataTable dt)
                return ConvertDataTable(dt, label, depth, seen);

            if (value is byte[] bytes)
            {
                var preview = Convert.ToHexString(bytes.AsSpan(0, Math.Min(bytes.Length, 64)));
                return new DumpNode
                {
                    Kind = "primitive",
                    Label = label,
                    TypeName = $"byte[{bytes.Length}]",
                    Value = bytes.Length > 64 ? $"0x{preview}..." : $"0x{preview}",
                    Truncated = bytes.Length > 64 ? true : null,
                    TotalCount = bytes.Length
                };
            }

            if (value is IDictionary dict)
                return ConvertDictionary(dict, label, type, depth, seen);

            if (value is IEnumerable enumerable)
                return ConvertEnumerable(enumerable, label, type, depth, seen);

            return ConvertObject(value, label, type, depth, seen);
        }
        finally
        {
            if (!type.IsValueType)
                seen.Remove(value);
        }
    }

    private static DumpNode MakeStringNode(string text, string? label, string typeName)
    {
        if (text.Length > MaxStringLength)
        {
            return new DumpNode
            {
                Kind = "string",
                Label = label,
                TypeName = typeName,
                Value = text[..MaxStringLength],
                Truncated = true,
                TotalCount = text.Length
            };
        }
        return new DumpNode
        {
            Kind = "string",
            Label = label,
            TypeName = typeName,
            Value = text
        };
    }

    private static DumpNode ConvertDataTable(DataTable dt, string? label, int depth, HashSet<object> seen)
    {
        var cols = dt.Columns.Cast<DataColumn>().Select(c => c.ColumnName).ToList();
        var rows = new List<IReadOnlyList<DumpNode>>();
        int count = Math.Min(dt.Rows.Count, MaxRows);
        for (int r = 0; r < count; r++)
        {
            var dr = dt.Rows[r];
            var row = new List<DumpNode>(cols.Count);
            for (int c = 0; c < cols.Count; c++)
            {
                var cell = dr[c];
                row.Add(ConvertValue(cell is DBNull ? null : cell, null, depth + 1, seen));
            }
            rows.Add(row);
        }
        return new DumpNode
        {
            Kind = "table",
            Label = label ?? (string.IsNullOrEmpty(dt.TableName) ? null : dt.TableName),
            TypeName = "DataTable",
            Columns = cols,
            Rows = rows,
            Truncated = dt.Rows.Count > MaxRows ? true : null,
            TotalCount = dt.Rows.Count
        };
    }

    private static DumpNode ConvertDictionary(IDictionary dict, string? label, Type type, int depth, HashSet<object> seen)
    {
        var rows = new List<IReadOnlyList<DumpNode>>();
        int seenCount = 0;
        bool truncated = false;
        foreach (DictionaryEntry entry in dict)
        {
            if (seenCount >= MaxRows)
            {
                truncated = true;
                break;
            }
            rows.Add(new[]
            {
                ConvertValue(entry.Key, null, depth + 1, seen),
                ConvertValue(entry.Value, null, depth + 1, seen)
            });
            seenCount++;
        }
        return new DumpNode
        {
            Kind = "table",
            Label = label,
            TypeName = FriendlyTypeName(type),
            Columns = new[] { "Key", "Value" },
            Rows = rows,
            Truncated = truncated ? true : null,
            TotalCount = dict.Count
        };
    }

    private static DumpNode ConvertEnumerable(IEnumerable enumerable, string? label, Type type, int depth, HashSet<object> seen)
    {
        int? totalCount = enumerable is ICollection col ? col.Count : null;
        var sample = new List<object?>();
        bool truncated = false;
        foreach (var item in enumerable)
        {
            if (sample.Count >= MaxRows)
            {
                truncated = true;
                break;
            }
            sample.Add(item);
        }

        // Decide between "table" (sequence of structured objects) and "list" (primitives/strings/nested collections/empty).
        var nonNull = sample.Where(x => x is not null).ToList();
        if (nonNull.Count > 0 && nonNull.All(x => IsTabularRowCandidate(x!.GetType())))
        {
            var colNames = new List<string>();
            var colSet = new HashSet<string>(StringComparer.Ordinal);
            foreach (var item in nonNull.Take(16))
            {
                foreach (var (name, _, _) in GetReadableMembers(item!.GetType()))
                {
                    if (colSet.Add(name))
                        colNames.Add(name);
                }
            }

            if (colNames.Count > 0)
            {
                var rows = new List<IReadOnlyList<DumpNode>>(sample.Count);
                foreach (var item in sample)
                {
                    if (item is null)
                    {
                        rows.Add(colNames.Select(_ => new DumpNode { Kind = "null" }).ToList());
                        continue;
                    }
                    var memberMap = GetReadableMembers(item.GetType())
                        .ToDictionary(m => m.Name, m => m.Getter, StringComparer.Ordinal);
                    var row = new List<DumpNode>(colNames.Count);
                    foreach (var colName in colNames)
                    {
                        if (memberMap.TryGetValue(colName, out var getter))
                        {
                            object? val;
                            try { val = getter(item); }
                            catch (Exception ex) { val = ex; }
                            row.Add(ConvertValue(val, null, depth + 1, seen));
                        }
                        else
                        {
                            row.Add(new DumpNode { Kind = "null" });
                        }
                    }
                    rows.Add(row);
                }

                return new DumpNode
                {
                    Kind = "table",
                    Label = label,
                    TypeName = FriendlyTypeName(type),
                    Columns = colNames,
                    Rows = rows,
                    Truncated = truncated ? true : null,
                    TotalCount = totalCount
                };
            }
        }

        var items = sample.Select(x => ConvertValue(x, null, depth + 1, seen)).ToList();
        return new DumpNode
        {
            Kind = "list",
            Label = label,
            TypeName = FriendlyTypeName(type),
            Items = items,
            Truncated = truncated ? true : null,
            TotalCount = totalCount
        };
    }

    private static DumpNode ConvertObject(object value, string? label, Type type, int depth, HashSet<object> seen)
    {
        var members = GetReadableMembers(type);
        if (members.Count == 0)
            return MakeStringNode(SafeToString(value), label, FriendlyTypeName(type));

        var fields = new List<DumpField>(members.Count);
        foreach (var (name, memberType, getter) in members)
        {
            object? memberVal;
            try { memberVal = getter(value); }
            catch (TargetInvocationException tie) { memberVal = tie.InnerException ?? tie; }
            catch (Exception ex) { memberVal = ex; }

            fields.Add(new DumpField(
                name,
                FriendlyTypeName(memberType),
                ConvertValue(memberVal, null, depth + 1, seen)));
        }

        return new DumpNode
        {
            Kind = "object",
            Label = label,
            TypeName = FriendlyTypeName(type),
            Fields = fields
        };
    }

    private static bool IsScalar(Type t)
    {
        var u = Nullable.GetUnderlyingType(t) ?? t;
        return u.IsPrimitive || u.IsEnum || u == typeof(string) || u == typeof(decimal)
            || u == typeof(DateTime) || u == typeof(DateTimeOffset) || u == typeof(TimeSpan)
            || u == typeof(DateOnly) || u == typeof(TimeOnly) || u == typeof(Guid) || u == typeof(Uri);
    }

    private static bool IsTabularRowCandidate(Type t)
    {
        if (IsScalar(t)) return false;
        if (typeof(IEnumerable).IsAssignableFrom(t)) return false;
        if (typeof(Exception).IsAssignableFrom(t)) return false;
        if (t == typeof(JsonElement) || typeof(JsonNode).IsAssignableFrom(t) || typeof(XObject).IsAssignableFrom(t)) return false;
        return GetReadableMembers(t).Count > 0;
    }

    private static List<(string Name, Type MemberType, Func<object, object?> Getter)> GetReadableMembers(Type type)
    {
        var list = new List<(string, Type, Func<object, object?>)>();
        foreach (var prop in type.GetProperties(BindingFlags.Public | BindingFlags.Instance))
        {
            if (!prop.CanRead || prop.GetIndexParameters().Length > 0) continue;
            list.Add((prop.Name, prop.PropertyType, obj => prop.GetValue(obj)));
        }
        foreach (var field in type.GetFields(BindingFlags.Public | BindingFlags.Instance))
        {
            list.Add((field.Name, field.FieldType, obj => field.GetValue(obj)));
        }
        return list;
    }

    private static string SafeToString(object value)
    {
        try { return value.ToString() ?? string.Empty; }
        catch (Exception ex) { return $"<ToString threw {ex.GetType().Name}>"; }
    }

    public static string FriendlyTypeName(Type t)
    {
        if (t == typeof(int)) return "int";
        if (t == typeof(long)) return "long";
        if (t == typeof(short)) return "short";
        if (t == typeof(byte)) return "byte";
        if (t == typeof(bool)) return "bool";
        if (t == typeof(double)) return "double";
        if (t == typeof(float)) return "float";
        if (t == typeof(decimal)) return "decimal";
        if (t == typeof(string)) return "string";
        if (t == typeof(char)) return "char";
        if (t == typeof(object)) return "object";
        if (t.Name.StartsWith("<>f__AnonymousType", StringComparison.Ordinal)) return "Anonymous";

        if (Nullable.GetUnderlyingType(t) is { } underlying)
            return FriendlyTypeName(underlying) + "?";

        if (t.IsArray)
            return FriendlyTypeName(t.GetElementType()!) + "[]";

        if (t.IsGenericType)
        {
            var tick = t.Name.IndexOf('`');
            var baseName = tick >= 0 ? t.Name[..tick] : t.Name;
            var args = string.Join(", ", t.GetGenericArguments().Select(FriendlyTypeName));
            return $"{baseName}<{args}>";
        }
        return t.Name;
    }
}
