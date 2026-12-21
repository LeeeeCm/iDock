using Microsoft.Win32;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows.Media;

namespace IDock;

internal sealed record WindowsPin(string Id, string Name, string Source, string? AppId,
    LaunchTarget? Target, ImageSource? Icon)
{
    public bool Matches(RunningApp app) => AppId != null
        ? AppId.Equals(app.AppId,StringComparison.OrdinalIgnoreCase)
        : Target != null && Target.FileName.Equals(app.Id,StringComparison.OrdinalIgnoreCase);
}

internal static class WindowsPins
{
    [DllImport("shell32")]
    private static extern int SHGetNameFromIDList(byte[] list, uint type, [MarshalAs(UnmanagedType.LPWStr)] out string? name);

    // Explorer's order is a private, version-dependent sequence of length-prefixed
    // absolute item lists. Reject truncated records before calling the Shell.
    internal static IEnumerable<byte[]> Entries(byte[] data)
    {
        for (int i=0;i<data.Length-4 && data[i]==0;)
        {
            int length = BitConverter.ToInt32(data,i+1);
            i += 5;
            if (length < 4 || length > 65536 || length > data.Length-i) yield break;
            int end = i+length;
            int offset = i;
            while (offset <= end-2)
            {
                int part = BitConverter.ToUInt16(data,offset);
                if (part == 0)
                {
                    if (offset == end-2) yield return data[i..end];
                    break;
                }
                if (part < 3 || part > end-offset-2) break;
                offset += part;
            }
            i = end;
        }
    }

    private static bool Unavailable(Exception ex) => ex is IOException or ArgumentException or COMException or
        UnauthorizedAccessException or NotSupportedException or System.Security.SecurityException;

    internal static WindowsPin[] Read()
    {
        var pins = new List<WindowsPin>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        void Add(string path, string name)
        {
            try
            {
                string? app = null;
                LaunchTarget? target = null;
                if (path.Length <= 160 && Regex.IsMatch(path,@"\A[A-Za-z0-9.-]+_[a-zA-Z0-9]{13}![\w.-]+\z"))
                {
                    app = path;
                    path = @"shell:AppsFolder\" + app;
                }
                else
                {
                    if (!path.EndsWith(".lnk",StringComparison.OrdinalIgnoreCase) ||
                        !ProgramsCatalog.Local(path) || !File.Exists(path) ||
                        Path.GetFileName(path).Equals("File Explorer.lnk",StringComparison.OrdinalIgnoreCase)) return;
                    try { target = ProgramsCatalog.Read(path); }
                    catch (Exception e) when (Unavailable(e)) { }
                    if (target?.FileName.Equals(LaunchTarget.Files.FileName,StringComparison.OrdinalIgnoreCase) == true &&
                        target.Argument == null) return;
                }
                if (!seen.Add(path)) return;
                string id = "Win-" + Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(
                    Encoding.UTF8.GetBytes(path.ToUpperInvariant())))[..32];
                var icon = ShellArtwork.Load(path) ?? NativeWindows.IconFor(target?.FileName ?? path);
                pins.Add(new(id,name,path,app,target,icon));
            }
            catch (Exception ex) when (Unavailable(ex)) { }
        }
        try
        {
            if (Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband",
                "Favorites",null) is byte[] { Length: <= 4194304 } data)
            {
                foreach (var entry in Entries(data))
                {
                    if (SHGetNameFromIDList(entry,0x80028000,out string? path) != 0 || string.IsNullOrEmpty(path)) continue;
                    SHGetNameFromIDList(entry,0,out string? label);
                    Add(path,string.IsNullOrWhiteSpace(label) ? Path.GetFileNameWithoutExtension(path) : label);
                }
            }
        }
        catch (Exception ex) when (Unavailable(ex)) { }
        if (pins.Count == 0)
        {
            try
            {
                string root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
                    @"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
                if (ProgramsCatalog.Local(root))
                    foreach (string file in Directory.EnumerateFiles(root,"*.lnk"))
                        Add(file,Path.GetFileNameWithoutExtension(file));
            }
            catch (Exception ex) when (Unavailable(ex)) { }
        }
        return pins.ToArray();
    }

    internal static SavedPin[] Merge(SavedPin[]? saved, string[]? known, WindowsPin[] windows)
    {
        var result = (saved ?? [new("Files")]).Where(p => p.Id is not ("Notes" or "Calculator")).ToList();
        if (known == null && result.All(p=>p.Id != "Files")) result.Insert(0,new("Files"));
        foreach (var pin in windows)
        {
            if (known?.Contains(pin.Id) == true || result.Any(p => p.Id == pin.Id ||
                p.Path != null && (p.Path.Equals(pin.Source,StringComparison.OrdinalIgnoreCase) ||
                p.Path.Equals(pin.Target?.FileName,StringComparison.OrdinalIgnoreCase)))) continue;
            result.Add(new(pin.Id));
        }
        return result.ToArray();
    }
}
