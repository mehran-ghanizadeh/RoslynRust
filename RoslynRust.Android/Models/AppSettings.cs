using System.Text.Json;
using RoslynRust.Core;

namespace RoslynRust.Android.Models;

public enum IoDockMode { Sensor, Bottom, Right }
public enum TabsBarMode { Scrollable, Wrapped, Hidden }

public sealed class AppSettings
{
    public string ThemeName { get; set; } = "VS Dark+";
    public float EditorFontSizeSp { get; set; } = 13.5f;
    public float OutputFontSizeSp { get; set; } = 12.5f;
    public bool ShowLineNumbers { get; set; } = true;
    public bool WordWrap { get; set; } = false;
    public int TabSize { get; set; } = 4;
    public bool ShowOutputPane { get; set; } = true;
    public bool ShowVirtualKeyboard { get; set; } = true;
    public bool FullScreen { get; set; } = false;
    public IoDockMode IoDock { get; set; } = IoDockMode.Sensor;
    public TabsBarMode TabsMode { get; set; } = TabsBarMode.Scrollable;
    public float OutputPaneRatio { get; set; } = 0.36f;
    public List<string> Imports { get; set; } = new(RoslynWorkspaceService.DefaultImports);

    private static readonly JsonSerializerOptions JsonOpts = new() { WriteIndented = true };

    public static AppSettings Load(string path)
    {
        try
        {
            if (File.Exists(path))
            {
                var loaded = JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(path));
                if (loaded != null)
                {
                    if (loaded.Imports == null || loaded.Imports.Count == 0)
                        loaded.Imports = new(RoslynWorkspaceService.DefaultImports);
                    loaded.EditorFontSizeSp = Math.Clamp(loaded.EditorFontSizeSp, 9f, 28f);
                    loaded.OutputFontSizeSp = Math.Clamp(loaded.OutputFontSizeSp, 9f, 24f);
                    loaded.OutputPaneRatio = Math.Clamp(loaded.OutputPaneRatio, 0.15f, 0.75f);
                    return loaded;
                }
            }
        }
        catch { }
        return new AppSettings();
    }

    public void Save(string path)
    {
        try
        {
            var dir = Path.GetDirectoryName(path);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            File.WriteAllText(path, JsonSerializer.Serialize(this, JsonOpts));
        }
        catch { }
    }

    public void ResetDefaults()
    {
        ThemeName = "VS Dark+";
        EditorFontSizeSp = 13.5f;
        OutputFontSizeSp = 12.5f;
        ShowLineNumbers = true;
        WordWrap = false;
        TabSize = 4;
        ShowOutputPane = true;
        ShowVirtualKeyboard = true;
        FullScreen = false;
        IoDock = IoDockMode.Sensor;
        TabsMode = TabsBarMode.Scrollable;
        OutputPaneRatio = 0.36f;
        Imports = new(RoslynWorkspaceService.DefaultImports);
    }
}
