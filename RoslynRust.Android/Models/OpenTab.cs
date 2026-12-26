namespace RoslynRust.Android.Models;

public sealed class OpenTab
{
    public string Id { get; } = Guid.NewGuid().ToString("N");
    public string Title { get; set; }
    public string Code { get; set; }
    public string? FilePath { get; set; }
    public string? ContentUri { get; set; }
    public bool IsDirty { get; set; }
    public int SelectionStart { get; set; }
    public int SelectionEnd { get; set; }
    public HashSet<int> Breakpoints { get; } = new();

    public OpenTab(string title, string code)
    {
        Title = title;
        Code = code;
    }

    public string Uri => $"file:///{Id}.csx";
}
