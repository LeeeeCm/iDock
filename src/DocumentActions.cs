using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace IDock;

internal sealed record DocumentActions(LaunchTarget Target,string? AppId)
{
    private static readonly HashSet<string> Documents=new(
        (".txt .md .log .json .xml .yaml .yml .csv .tsv .rtf .pdf .doc .docx .xls .xlsx .ppt .pptx .odt .ods .odp "+
         ".png .jpg .jpeg .webp .gif .bmp .tif .tiff .heic .svg .psd .ai .fig .ico .raw .avif .dwg .dxf .blend "+
         ".mp4 .mkv .mov .avi .webm .mp3 .flac .wav .m4a .ogg .zip .7z .rar .epub .html .css .cs .cpp .rs .ts .tsx").Split(),
        StringComparer.OrdinalIgnoreCase);

    internal static bool AcceptsFiles(LaunchTarget target) =>
        LauncherLinks.LocalExecutable(target.FileName) && target.Argument==null &&
        Path.GetFileNameWithoutExtension(target.FileName).ToLowerInvariant() is not
            ("cmd" or "powershell" or "pwsh" or "cscript" or "wscript" or "mshta" or "rundll32" or "regsvr32" or "msiexec" or "wsl" or "bash");

    internal static bool IsDocument(string path) => Path.IsPathFullyQualified(path) &&
        !path.StartsWith(@"\\",StringComparison.Ordinal) && Documents.Contains(Path.GetExtension(path));

    [DllImport("shlwapi",CharSet=CharSet.Unicode)]
    private static extern int AssocQueryString(uint flags,uint kind,string ext,string? verb,StringBuilder result,ref uint count);
    private bool Associated(string extension)
    {
        var text=new StringBuilder(4096);
        uint size=(uint)text.Capacity;
        if (AssocQueryString(0,AppId==null ? 2u : 21u,extension,null,text,ref size)!=0) return false;
        return text.ToString().Equals(AppId ?? Target.FileName,StringComparison.OrdinalIgnoreCase);
    }

    private static readonly Dictionary<string,string[]> opened=new(StringComparer.OrdinalIgnoreCase);
    private string Key=>AppId ?? Target.FileName;

    internal string[] Recent(CancellationToken token)
    {
        var results=new List<string>();
        var associations=new Dictionary<string,bool>(StringComparer.OrdinalIgnoreCase);
        try
        {
            var path=Environment.GetFolderPath(Environment.SpecialFolder.Recent);
            if (!ProgramsCatalog.Local(path)) return [];
            lock(opened) results.AddRange(opened.GetValueOrDefault(Key) ?? []);
            foreach (var link in new DirectoryInfo(path).EnumerateFiles("*.lnk").OrderByDescending(f=>f.LastWriteTimeUtc).Take(80))
            {
                token.ThrowIfCancellationRequested();
                try
                {
                    if (ProgramsCatalog.RecentTarget(link.FullName) is not string file) continue;
                    string ext=Path.GetExtension(file);
                    if (!associations.TryGetValue(ext,out bool match)) associations[ext]=match=Associated(ext);
                    if (match) results.Add(file);
                    if (results.Count>=16) break;
                }
                catch (Exception e) when (Unavailable(e)) { }
            }
        }
        catch (Exception e) when (Unavailable(e)) { }
        return results.Distinct(StringComparer.OrdinalIgnoreCase).Where(File.Exists).Take(6).ToArray();
    }

    private static bool Unavailable(Exception ex)=>ex is IOException or UnauthorizedAccessException or COMException
        or Win32Exception or ArgumentException or NotSupportedException or InvalidOperationException or System.Security.SecurityException;

    internal bool Open(string[] paths)
    {
        try
        {
            if (paths.Length is 0 or >32 || paths.Any(p=>!IsDocument(p) || !ProgramsCatalog.Local(p) || !File.Exists(p))) return false;
            if (AppId!=null)
            {
                if (!RegisteredApps.Valid(AppId) || !Activate(AppId,paths)) return false;
            }
            else
            {
                if (!AcceptsFiles(Target) || !ProgramsCatalog.Local(Target.FileName)) return false;
                var start=new ProcessStartInfo(Target.FileName) { UseShellExecute=false,
                    WorkingDirectory=Target.WorkingDirectory ?? Path.GetDirectoryName(Target.FileName)! };
                foreach (string file in paths) start.ArgumentList.Add(file);
                using var process=Process.Start(start);
                if (process==null) return false;
            }
            lock(opened) opened[Key]=paths.Concat(opened.GetValueOrDefault(Key) ?? [])
                .Distinct(StringComparer.OrdinalIgnoreCase).Take(6).ToArray();
            return true;
        }
        catch (Exception e) when (Unavailable(e)) { return false; }
    }

    [ComImport,Guid("2e941141-7f97-4756-ba1d-9decde894a3d"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IActivationManager
    {
        void ActivateApplication();
        [PreserveSig] int ActivateForFile([MarshalAs(UnmanagedType.LPWStr)]string id,nint items,
            [MarshalAs(UnmanagedType.LPWStr)]string verb,out uint pid);
    }
    [DllImport("shell32",CharSet=CharSet.Unicode,ExactSpelling=true)]
    private static extern int SHParseDisplayName(string path,nint context,out nint pidl,uint mask,out uint flags);
    [DllImport("shell32")]
    private static extern int SHCreateShellItemArrayFromIDLists(uint count,nint[] ids,out nint items);
    private static bool Activate(string id,string[] paths)
    {
        var manager=(IActivationManager)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("45ba127d-10a8-46ea-8ab7-56ea9078943c"),true)!)!;
        var ids=new nint[paths.Length];
        nint items=0;
        try
        {
            for (int i=0;i<paths.Length;i++)
                if (SHParseDisplayName(paths[i],0,out ids[i],0,out _)!=0) return false;
            return SHCreateShellItemArrayFromIDLists((uint)ids.Length,ids,out items)==0 &&
                manager.ActivateForFile(id,items,"open",out _)==0;
        }
        finally
        {
            if (items!=0) Marshal.Release(items);
            foreach (var pidl in ids) Marshal.FreeCoTaskMem(pidl);
            Marshal.ReleaseComObject(manager);
        }
    }
}
