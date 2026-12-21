using System.IO;
using System.Runtime.InteropServices;
using System.Security;
using Microsoft.Win32;

namespace IDock;

// The installer and the switch share a single current-user Startup shortcut.
// Its presence controls login. An explicit opt-out also survives a reinstall.
internal sealed class LoginStartup(string executable,string programs,string startup,string preferenceKey)
{
    private const string Disabled="LoginDisabled";
    private const string LinkName="iDock.lnk";
    internal readonly record struct State(bool Enabled,bool Editable,string? Help=null);

    internal static LoginStartup ForUser() => new(Environment.ProcessPath!,
        Environment.GetFolderPath(Environment.SpecialFolder.Programs,Environment.SpecialFolderOption.DoNotVerify),
        Environment.GetFolderPath(Environment.SpecialFolder.Startup,Environment.SpecialFolderOption.DoNotVerify),
        @"Software\iDock\Preferences");

    private bool Matches(string link)
    {
        if (!File.Exists(link) || File.GetAttributes(link).HasFlag(FileAttributes.ReparsePoint)) return false;
        return ProgramsCatalog.Read(link) is { Argument:"--replace" } target &&
            string.Equals(target.FileName,executable,StringComparison.OrdinalIgnoreCase);
    }

    private static bool Unavailable(Exception e) => e is IOException or UnauthorizedAccessException or
        COMException or ArgumentException or SecurityException or NotSupportedException;

    internal State Read()
    {
        try
        {
            if (!Path.IsPathFullyQualified(startup) || !Path.IsPathFullyQualified(programs))
                return new(false,false,"无法访问启动目录");
            string link=Path.Combine(startup,LinkName);
            if (File.Exists(link))
                return Matches(link) ? new(true,true) : new(false,false,"启动目录中已有其他同名快捷方式");
            return Matches(Path.Combine(programs,LinkName)) ? new(false,true) :
                new(false,false,"请先安装 iDock，再设置开机自启动");
        }
        catch(Exception ex) when (Unavailable(ex)) { return new(false,false,"无法读取启动项，请检查权限"); }
    }

    internal State Set(bool enable)
    {
        var initial=Read();
        if (!initial.Editable || initial.Enabled==enable) return initial;
        string destination=Path.Combine(startup,LinkName);
        try
        {
            using var key=Registry.CurrentUser.CreateSubKey(preferenceKey);
            if (enable)
            {
                string source=Path.Combine(programs,LinkName);
                if (!Matches(source)) throw new IOException();
                Directory.CreateDirectory(startup);
                File.Copy(source,destination,false);
                try
                {
                    if (!Matches(destination)) throw new IOException();
                    key.DeleteValue(Disabled,false);
                }
                catch
                {
                    if (Matches(destination)) File.Delete(destination);
                    throw;
                }
            }
            else
            {
                if (!Matches(destination)) throw new IOException();
                key.SetValue(Disabled,"1",RegistryValueKind.String);
                try { File.Delete(destination); }
                catch { key.DeleteValue(Disabled,false); throw; }
            }
            return Read();
        }
        catch(Exception ex) when (Unavailable(ex))
        {
            return Read() with { Help="未能更改启动项，请检查权限后重试" };
        }
    }
}
