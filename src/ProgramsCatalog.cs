using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

namespace IDock;

internal record ProgramEntry(string Name, string Path, LaunchTarget Target);
internal record ProgramList(ProgramEntry[] Items, bool Incomplete = false);

internal static class ProgramsCatalog
{
    public static Task<ProgramList> Load(CancellationToken token) => Task.Run(async () =>
    {
        var packages=RegisteredApps.Catalog();
        var links=Scan([Environment.GetFolderPath(Environment.SpecialFolder.Programs, Environment.SpecialFolderOption.DoNotVerify),
              Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms, Environment.SpecialFolderOption.DoNotVerify)], token);
        var registered=await packages.WaitAsync(token).ConfigureAwait(false);
        return new ProgramList(links.Items.Concat(registered.Items)
            .OrderBy(e=>e.Name,StringComparer.CurrentCultureIgnoreCase).ToArray(),links.Incomplete || registered.Incomplete);
    }, token);

    private static bool Unavailable(Exception e) => e is IOException or UnauthorizedAccessException
        or COMException or ArgumentException or NotSupportedException or System.Security.SecurityException;

    // Check all ancestors before entering the directory, including a redirected Programs root.
    internal static bool Local(string path)
    {
        if (!Path.IsPathFullyQualified(path) || !Path.IsPathRooted(path) || path.Length < 3 ||
            path[1] != ':' || new DriveInfo(path[..3]).DriveType != DriveType.Fixed) return false;
        string current = path[..3];
        foreach (var segment in path[3..].Split(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar))
        {
            if (segment.Length == 0) continue;
            if (segment is "." or "..") return false;
            current = Path.Combine(current, segment);
            if (File.GetAttributes(current).HasFlag(FileAttributes.ReparsePoint)) return false;
        }
        return true;
    }

    internal static ProgramList Scan(IEnumerable<string> roots, CancellationToken token)
    {
        var found = new List<ProgramEntry>();
        var visited = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var pending = new Queue<string>(roots);
        bool partial = false;
        while (pending.TryDequeue(out var folder))
        {
            token.ThrowIfCancellationRequested();
            try
            {
                if (!visited.Add(folder)) continue;
                if (!Local(folder)) { partial = true; continue; }
                foreach (string child in Directory.EnumerateDirectories(folder))
                {
                    token.ThrowIfCancellationRequested();
                    pending.Enqueue(child);
                }
                foreach (string link in Directory.EnumerateFiles(folder, "*.lnk"))
                {
                    token.ThrowIfCancellationRequested();
                    try
                    {
                        if (Read(link) is { } target)
                            found.Add(new(Path.GetFileNameWithoutExtension(link), link, target));
                        else partial = true;
                    }
                    catch (Exception e) when (Unavailable(e)) { partial = true; }
                }
            }
            catch (Exception e) when (Unavailable(e)) { partial = true; }
        }
        return new(found.OrderBy(x => x.Name, StringComparer.CurrentCultureIgnoreCase)
            .ThenBy(x => x.Path, StringComparer.OrdinalIgnoreCase)
            .DistinctBy(x => (x.Name.ToUpperInvariant(), x.Target.FileName.ToUpperInvariant(),
                x.Target.Argument, x.Target.WorkingDirectory?.ToUpperInvariant())).ToArray(), partial);
    }

    internal static bool Current(ProgramEntry entry)
    {
        if (RegisteredApps.IsEntry(entry.Path)) return entry.Target==new LaunchTarget(entry.Path);
        try { return Read(entry.Path) == entry.Target; }
        catch (Exception e) when (Unavailable(e)) { return false; }
    }

    // IPersistFile.Load in read-only mode. Do not call Resolve, Save or ShellExecute on a link.
    internal static LaunchTarget? Read(string link) => ReadLink(link,false);
    internal static string? RecentTarget(string link) => ReadLink(link,true)?.FileName;
    private static LaunchTarget? ReadLink(string link,bool document)
    {
        if (!link.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase) || !Local(link)) return null;
        var shell = (IShellLinkW)Activator.CreateInstance(Type.GetTypeFromCLSID(
            new Guid("00021401-0000-0000-C000-000000000046"), true)!)!;
        try
        {
            ((IPersistFile)shell).Load(link, 0);
            var buffer = new StringBuilder(32768);
            shell.GetPath(buffer, buffer.Capacity, 0, 4);
            var exe = Environment.ExpandEnvironmentVariables(buffer.ToString());
            if (document) return DocumentActions.IsDocument(exe) && Local(exe) && File.Exists(exe) ? new(exe) : null;
            if (!exe.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ||
                !Local(exe) || !File.Exists(exe)) return null;
            shell.GetArguments(buffer.Clear(), buffer.Capacity);
            string args = buffer.ToString();
            shell.GetWorkingDirectory(buffer.Clear(), buffer.Capacity);
            string cwd = Environment.ExpandEnvironmentVariables(buffer.ToString());
            return new(exe, args.Length == 0 ? null : args,
                cwd.Length > 0 && Local(cwd) && Directory.Exists(cwd) ? cwd : null);
        }
        finally { Marshal.FinalReleaseComObject(shell); }
    }

    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellLinkW
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int size, nint data, int flags);
        void GetIDList(out nint id);
        void SetIDList(nint id);
        void GetDescription(nint text, int size);
        void SetDescription(nint text);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int size);
        void SetWorkingDirectory(nint path);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder arguments, int size);
    }
}
