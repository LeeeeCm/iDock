using System.IO;
using System.Runtime.InteropServices;
using IDock;
using Microsoft.Win32;

internal static class LoginStartupChecks
{
    internal static void Run()
    {
        string id=Guid.NewGuid().ToString("N");
        string root=Path.GetFullPath(Path.Combine(".artifacts","login-"+id));
        string programs=Directory.CreateDirectory(Path.Combine(root,"Programs")).FullName;
        string startup=Path.Combine(root,"Startup");
        string link=Path.Combine(startup,"iDock.lnk");
        string preference=@"Software\iDock.Tests\"+id;
        string program=Path.Combine(programs,"iDock.lnk");
        string executable=Environment.ProcessPath!;
        LoginStartup Open()=>new(executable,programs,startup,preference);
        void Require(bool ok,string label)
        {
            if(!ok) throw new Exception(label);
            Console.WriteLine("PASS "+label);
        }

        try
        {
            var app=Open();
            Require(!app.Read().Editable && !app.Set(true).Enabled && !File.Exists(link),"uninstalled build cannot register itself");
            dynamic shell=Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
            dynamic shortcut=shell.CreateShortcut(program);
            shortcut.TargetPath=executable;
            shortcut.Arguments="--replace";
            shortcut.WorkingDirectory=Path.GetDirectoryName(executable);
            shortcut.Save();
            Marshal.FinalReleaseComObject(shortcut);
            Marshal.FinalReleaseComObject(shell);
            Require(app.Set(true).Enabled && Open().Read().Enabled,"enable and read after restart");
            Require(ProgramsCatalog.Read(link) is {Argument:"--replace"} target && target.FileName==executable,"registered command");
            Require(!app.Set(false).Enabled && !File.Exists(link) && !Open().Read().Enabled,"disable persists across restart");
            using (var settings=Registry.CurrentUser.OpenSubKey(preference))
                Require(settings?.GetValue("LoginDisabled") as string=="1","installer opt-out recorded");
            Require(app.Set(true).Enabled && app.Set(true).Enabled && Directory.GetFiles(startup).Length==1,"single login link");
            using (var settings=Registry.CurrentUser.OpenSubKey(preference))
                Require(settings?.GetValue("LoginDisabled")==null,"opt-out cleared on re-enable");
            var unrelated=new LoginStartup(Path.Combine(root,"other.exe"),programs,startup,preference);
            Require(!unrelated.Set(false).Editable && File.Exists(link),"foreign shortcut preserved");
            File.Delete(link);
            Require(!Open().Read().Enabled && File.Exists(program),"external removal reflected, Start menu unchanged");
        }
        finally
        {
            Registry.CurrentUser.DeleteSubKey(preference,false);
            if(File.Exists(link)) File.Delete(link);
            if(File.Exists(program)) File.Delete(program);
            if(Directory.Exists(startup)) Directory.Delete(startup);
            Directory.Delete(programs);
            Directory.Delete(root);
        }
    }
}
