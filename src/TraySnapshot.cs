using Microsoft.Win32;
using System.IO;
using System.Text.RegularExpressions;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace IDock;

// Only enrich known notification items. Never run a path or construct
// command callbacks from registry data.
internal sealed class TraySnapshot
{
    private readonly List<(string Tip,string File,string Key,string Path,string Product)> items = [];
    private readonly WindowsPin[] pins;
    private readonly Dictionary<string,(byte[] Data,ImageSource Image)> cache = [];
    private const string Root = @"Control Panel\NotifyIconSettings";
    private static string ArtworkLabel(RegistryKey? item,string path)
    {
        var tip=item?.GetValue("InitialTooltip") as string;
        if (!string.IsNullOrWhiteSpace(tip)) return tip;
        // GUID-based items often have no initial tooltip. Prefer the exact
        // product directory over a shared prefix of two different products.
        if (item?.GetValue("IconGuid") is not string || string.IsNullOrEmpty(path)) return "";
        var folder=Path.GetFileName(Path.GetDirectoryName(path));
        return folder is { Length:>=3 } && !folder.StartsWith('{') ? folder : "";
    }

    // Some already-running apps send just NIF_ICON without first adding
    // their icon again. Resolve a label once for matching an existing UIA
    // tile. This lookup cannot grant permission to send native callbacks.
    internal static string InitialName(int pid,uint id,Guid guid)
    {
        try
        {
            using var process=System.Diagnostics.Process.GetProcessById(pid);
            var file=process.ProcessName;
            using var root=Registry.CurrentUser.OpenSubKey(Root);
            if (root==null) return "";
            string? found=null;
            foreach (var key in root.GetSubKeyNames())
            {
                using var item=root.OpenSubKey(key);
                if (item==null) continue;
                string tip=ArtworkLabel(item,item.GetValue("ExecutablePath") as string??"");
                if (tip.Length==0) continue;
                if (guid!=Guid.Empty)
                {
                    if (Guid.TryParse(item.GetValue("IconGuid") as string,out var other) && guid==other) return tip;
                    continue;
                }
                if (item.GetValue("UID") is not int uid || (uint)uid!=id ||
                    item.GetValue("ExecutablePath") is not string path ||
                    !file.Equals(Path.GetFileNameWithoutExtension(path),StringComparison.OrdinalIgnoreCase)) continue;
                if (found!=null && found!=tip) return "";
                found=tip;
            }
            return found??"";
        }
        catch (Exception e) when (Unavailable(e) || e is System.ComponentModel.Win32Exception) { return ""; }
    }

    public TraySnapshot(WindowsPin[] pins)
    {
        this.pins = pins;
        try
        {
            using var root = Registry.CurrentUser.OpenSubKey(Root);
            if (root == null) return;
            foreach (var key in root.GetSubKeyNames())
            {
                using var item = root.OpenSubKey(key);
                string file = item?.GetValue("ExecutablePath") as string ?? "";
                string tip = ArtworkLabel(item,file);
                var folder=Path.GetDirectoryName(file);
                var product=string.Equals(Path.GetFileName(folder),"Application",StringComparison.OrdinalIgnoreCase)
                    ? Normalize(Path.GetFileName(Path.GetDirectoryName(folder))??"") : "";
                items.Add((Normalize(tip),Normalize(Path.GetFileNameWithoutExtension(file)),key,file,product));
            }
        }
        catch (Exception e) when (Unavailable(e)) { }
    }

    private static bool Unavailable(Exception e) => e is IOException or UnauthorizedAccessException or
        System.Security.SecurityException or ArgumentException or NotSupportedException or InvalidOperationException or
        FormatException or System.Runtime.InteropServices.COMException;
    private static string Normalize(string s) => Regex.Replace(s,@"[^\p{L}\p{N}]","").ToLowerInvariant();

    private static int Match(string name,string candidate)
    {
        if (candidate.Length<2) return 0;
        if (candidate==name) return 10000;
        int i=0;
        while(i<Math.Min(name.Length,candidate.Length) && name[i]==candidate[i]) i++;
        return i>=4 || i>=2 && i==Math.Min(name.Length,candidate.Length) ? i : 0;
    }

    internal string? ExactPath(string label)
    {
        string name=Normalize(label.Split('\n')[0]);
        if (name.Length<2) return null;
        var paths=items.Where(i=>i.Tip==name || i.File==name).Select(i=>i.Path)
            .Distinct(StringComparer.OrdinalIgnoreCase).Take(2).ToArray();
        return paths.Length==1 && Path.IsPathFullyQualified(paths[0]) && !paths[0].StartsWith(@"\\") &&
            paths[0].EndsWith(".exe",StringComparison.OrdinalIgnoreCase) ? paths[0] : null;
    }

    // A Chromium install may register "Product\Application\product.exe"
    // with no tooltip. Use this identity only to check an incoming popup.
    internal string? PanelPath(string label)
    {
        string name=Normalize(label.Split('\n')[0]);
        if (name.Length<2) return null;
        var paths=items.Where(i=>i.Tip==name || i.File==name || i.Product==name)
            .Select(i=>TrayService.ExpandTrayPath(i.Path)).Distinct(StringComparer.OrdinalIgnoreCase).Take(2).ToArray();
        return paths.Length==1 && Path.IsPathFullyQualified(paths[0]) && !paths[0].StartsWith(@"\\") &&
            paths[0].EndsWith(".exe",StringComparison.OrdinalIgnoreCase) ? paths[0] : null;
    }

    internal ImageSource? Find(string label)
    {
        string name = Normalize(label);
        var hit = items.Select(x=>(x.Key,Score:Math.Max(Match(name,x.Tip),Match(name,x.File))))
            .OrderByDescending(x=>x.Score).FirstOrDefault();
        var pin = pins.Select(p=>(p.Icon,Score:Match(name,Normalize(p.Name)))).OrderByDescending(x=>x.Score).FirstOrDefault();
        if (pin.Score>hit.Score && pin.Icon!=null) return pin.Icon;
        if (hit.Score>0)
        {
            try
            {
                using var item = Registry.CurrentUser.OpenSubKey(Root+@"\"+hit.Key);
                if (item?.GetValue("IconSnapshot") is byte[] { Length: >24 and <1048576 } bytes &&
                    bytes.AsSpan(0,8).SequenceEqual(new byte[] {137,80,78,71,13,10,26,10}) &&
                    System.Buffers.Binary.BinaryPrimitives.ReadUInt32BigEndian(bytes.AsSpan(16)) <= 512 &&
                    System.Buffers.Binary.BinaryPrimitives.ReadUInt32BigEndian(bytes.AsSpan(20)) <= 512)
                {
                    if (cache.TryGetValue(hit.Key,out var previous) && bytes.AsSpan().SequenceEqual(previous.Data))
                        return previous.Image;
                    using var stream = new MemoryStream(bytes,false);
                    var bitmap = new PngBitmapDecoder(stream,BitmapCreateOptions.IgnoreColorProfile,BitmapCacheOption.OnLoad).Frames[0];
                    bitmap.Freeze();
                    cache[hit.Key]=(bytes,bitmap);
                    return bitmap;
                }
            }
            catch (Exception e) when (Unavailable(e)) { }
        }
        return pin.Score > 0 ? pin.Icon : null;
    }
}
