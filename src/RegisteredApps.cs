using System.IO;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;

namespace IDock;

internal static class RegisteredApps
{
    private const string Prefix=@"shell:AppsFolder\";
    internal static bool Valid(string? id) => id is { Length:<=160 } &&
        Regex.IsMatch(id,@"\A[A-Za-z0-9.-]+_[a-zA-Z0-9]{13}![\w.-]+\z");
    internal static bool IsEntry(string path) => path.StartsWith(Prefix,StringComparison.Ordinal) && Valid(path[Prefix.Length..]);
    internal static string Source(string id) => Valid(id) ? Prefix+id : throw new ArgumentException(nameof(id));

    // Keep shell objects on the catalog worker. Only canonical packaged app
    // identities cross back to the UI, never command lines or arbitrary URIs.
    private static readonly object gate=new();
    private static Task<ProgramList>? loading;
    private static long expires;
    internal static Task<ProgramList> Catalog()
    {
        lock (gate)
        {
            if (loading==null || loading.IsCompleted && (loading.IsFaulted || Environment.TickCount64>=expires))
            {
                expires=Environment.TickCount64+15000;
                loading=Task.Run(()=>Read(CancellationToken.None));
            }
            return loading;
        }
    }

    internal static ProgramList Read(CancellationToken token)
    {
        var entries=new List<ProgramEntry>();
        bool partial=false;
        object? shell=null,folder=null,items=null;
        try
        {
            shell=Activator.CreateInstance(Type.GetTypeFromProgID("Shell.Application",true)!);
            folder=((dynamic)shell!).NameSpace("shell:AppsFolder");
            items=((dynamic)folder!).Items();
            int count=((dynamic)items!).Count;
            for(int i=0;i<count;i++)
            {
                token.ThrowIfCancellationRequested();
                object? item=null;
                try
                {
                    item=((dynamic)items).Item(i);
                    if (item==null || ((dynamic)item).Path is not string id || !Valid(id)) continue;
                    string name=((dynamic)item).Name;
                    if (string.IsNullOrWhiteSpace(name)) continue;
                    string source=Source(id);
                    entries.Add(new(name,source,new(source)));
                }
                catch (COMException) { partial=true; }
                finally { Release(item); }
            }
        }
        catch (Exception e) when (e is COMException or UnauthorizedAccessException or
            Microsoft.CSharp.RuntimeBinder.RuntimeBinderException or TypeLoadException) { partial=true; }
        finally { Release(items); Release(folder); Release(shell); }
        return new(entries.DistinctBy(e=>e.Path,StringComparer.OrdinalIgnoreCase).ToArray(),partial);
    }

    // Packaged desktop links have an app identity instead of an executable.
    // Only use the validated identity for artwork, never as a launch command.
    internal static string? LinkArtwork(string path)
    {
        object? shell=null,folder=null,item=null;
        try
        {
            shell=Activator.CreateInstance(Type.GetTypeFromProgID("Shell.Application",true)!);
            folder=((dynamic)shell!).NameSpace(Path.GetDirectoryName(path));
            if (folder==null) return null;
            item=((dynamic)folder).ParseName(Path.GetFileName(path));
            if (item!=null && ((dynamic)item).ExtendedProperty("System.Link.TargetParsingPath") is string id && Valid(id))
                return Source(id);
        }
        catch (Exception e) when (e is COMException or UnauthorizedAccessException or
            Microsoft.CSharp.RuntimeBinder.RuntimeBinderException or TypeLoadException) { }
        finally { Release(item); Release(folder); Release(shell); }
        return null;
    }

    private static void Release(object? value)
    {
        if (value!=null && Marshal.IsComObject(value)) Marshal.ReleaseComObject(value);
    }

    // Legacy user pins can contain a versioned WindowsApps path. Only migrate
    // when there is exactly one registered launch entry for that package.
    internal static string? Family(string path)
    {
        string root=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"WindowsApps")+Path.DirectorySeparatorChar;
        if (!path.StartsWith(root,StringComparison.OrdinalIgnoreCase)) return null;
        var parts=path[root.Length..].Split(Path.DirectorySeparatorChar,2)[0].Split('_');
        return parts.Length==5 && Version.TryParse(parts[1],out _) ? parts[0]+"_"+parts[4]+"!" : null;
    }
}
