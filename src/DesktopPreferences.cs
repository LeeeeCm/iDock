using System.IO;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace IDock;

internal enum Finish { Liquid, Frost, Black, Clear }
internal enum PanelTone { System, Mist, Graphite }
internal enum MenuHiding { FullScreen, Always, Desktop, Never }
internal sealed record SavedPin(string Id, string? Path = null, bool Folder = false,
    string? LinkedApp = null, bool Separate = false, string? PackageId = null);

internal sealed record DesktopPreferences
{
    public int Version { get; init; } = 1;
    public Finish Finish { get; init; } = Finish.Liquid;
    public PanelTone Tone { get; init; } = PanelTone.System;
    public DockEdge Edge { get; init; } = DockEdge.Bottom;
    public bool TopBar { get; init; } = true;
    public MenuHiding MenuHide { get; init; } = MenuHiding.FullScreen;
    public bool AutoHideDock { get; init; }
    public bool HideMenuOnMaximize { get; init; }
    public bool AllowInFullscreen { get; init; }
    public bool WindowPreviews { get; init; } = true;
    public bool AppSwitcher { get; init; }
    public bool WindowOverview { get; init; }
    public bool StageManager { get; init; }
    public bool WindowsClick { get; init; }
    public bool Indicators { get; init; } = true;
    public bool RecentApps { get; init; } = true;
    public bool Magnify { get; init; } = true;
    public bool LowMemory { get; init; }
    public double IconSize { get; init; } = 48;
    public double Roundness { get; init; } = 58;
    public double Refraction { get; init; } = 78;
    public double Spacing { get; init; } = 10;
    public double Zoom { get; init; } = 32;
    public double Response { get; init; } = DockWindow.HoverRate;
    public bool Search { get; init; }
    public bool TaskView { get; init; }
    public bool RecycleBin { get; init; }
    public SavedPin[]? Pins { get; init; }
    public string[]? KnownWindowsPins { get; init; }
}

internal sealed class PreferencesStore(string path)
{
    private static readonly JsonSerializerOptions Json = new() { WriteIndented = true, Converters = { new JsonStringEnumConverter() } };
    public static PreferencesStore User() => new(Path.Combine(Environment.GetFolderPath(
        Environment.SpecialFolder.LocalApplicationData), "iDock", "desktop-v1.json"));

    public bool ReadOnly { get; private set; }

    public DesktopPreferences Load()
    {
        try
        {
            if (!File.Exists(path)) return new();
            var value = JsonSerializer.Deserialize<DesktopPreferences>(File.ReadAllText(path), Json);
            if (value is not { Version: 1 } || !Enum.IsDefined(value.Finish) || !Enum.IsDefined(value.Edge) || !Enum.IsDefined(value.MenuHide) || !Enum.IsDefined(value.Tone) ||
                value.Pins?.Any(p => p == null || string.IsNullOrEmpty(p.Id) ||
                    p.LinkedApp!=null && !LauncherLinks.LocalExecutable(p.LinkedApp) ||
                    (p.Path == null ? p.Id is not ("Files" or "Notes" or "Calculator") &&
                     !(p.Id.StartsWith("Win-",StringComparison.Ordinal) && Guid.TryParseExact(p.Id[4..],"N",out _)) :
                     !Guid.TryParseExact(p.Id, "N", out _) || !Path.IsPathFullyQualified(p.Path))) == true ||
                value.Pins?.DistinctBy(p => p.Id).Count() != value.Pins?.Length) throw new JsonException();
            return value with
            {
                IconSize = Math.Clamp(value.IconSize, 24, 96),
                Roundness = Math.Clamp(value.Roundness, 0, 100),
                Refraction = Math.Clamp(value.Refraction, 0, 100),
                Spacing = Math.Clamp(value.Spacing, 6, 24),
                Zoom = Math.Clamp(value.Zoom, 10, 52),
                Response = Math.Clamp(value.Response, 38, 100)
            };
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or ArgumentException)
        {
            ReadOnly = true; // Preserve unknown versions and damaged settings.
            return new();
        }
    }

    public bool Save(DesktopPreferences value)
    {
        if (ReadOnly) return false;
        string temp = path + "." + Guid.NewGuid().ToString("N") + ".tmp";
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.WriteAllText(temp, JsonSerializer.Serialize(value, Json));
            File.Move(temp, path, true);
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            try { File.Delete(temp); } catch (IOException) { } catch (UnauthorizedAccessException) { }
            return false;
        }
    }
}
