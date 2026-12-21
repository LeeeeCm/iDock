using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;

namespace IDock;

internal enum SessionAction { Lock, Restart, ShutDown }

internal static class SessionCommands
{
    [DllImport("user32",SetLastError=true)]
    private static extern bool LockWorkStation();

    internal static ProcessStartInfo ShutdownRequest(SessionAction action)
    {
        string option=action switch
        {
            SessionAction.Restart=>"/r",
            SessionAction.ShutDown=>"/s",
            _=>throw new ArgumentOutOfRangeException(nameof(action))
        };
        // A non-zero timeout would implicitly force applications to close.
        return new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"shutdown.exe"))
        {
            UseShellExecute=false,CreateNoWindow=true,
            ArgumentList={option,"/t","0"}
        };
    }

    internal static async Task<bool> Execute(SessionAction action)
    {
        try
        {
            if (action==SessionAction.Lock) return LockWorkStation();
            using var request=Process.Start(ShutdownRequest(action));
            if (request==null) return false;
            await request.WaitForExitAsync();
            return request.ExitCode==0;
        }
        catch(Exception e) when (e is Win32Exception or UnauthorizedAccessException or InvalidOperationException or IOException)
        {
            return false;
        }
    }
}
