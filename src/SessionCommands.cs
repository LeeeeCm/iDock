using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using Microsoft.Win32.SafeHandles;

namespace IDock;

internal enum SessionAction { Lock, Sleep, Restart, ShutDown }

internal static class SessionCommands
{
    [DllImport("user32",SetLastError=true)]
    private static extern bool LockWorkStation();

    [DllImport("powrprof", SetLastError=true)]
    [return: MarshalAs(UnmanagedType.U1)]
    private static extern bool SetSuspendState(byte hibernate, byte force, byte disableWakeEvents);

    [StructLayout(LayoutKind.Sequential, Pack=4)]
    private struct TokenPrivilege
    {
        public uint Count;
        public long Luid;
        public uint Attributes;
    }

    [DllImport("advapi32", CharSet=CharSet.Unicode, SetLastError=true)]
    private static extern bool LookupPrivilegeValue(string? system, string name, out long luid);

    [DllImport("advapi32", SetLastError=true)]
    private static extern bool AdjustTokenPrivileges(SafeAccessTokenHandle token, bool disableAll,
        ref TokenPrivilege request, int size, out TokenPrivilege previous, out int length);

    private static bool Sleep()
    {
        // Request only the user's existing privilege for this call and restore the previous state.
        if (!LookupPrivilegeValue(null, "SeShutdownPrivilege", out long id)) return false;
        using var user=WindowsIdentity.GetCurrent(TokenAccessLevels.Query | TokenAccessLevels.AdjustPrivileges);
        var request=new TokenPrivilege { Count=1, Luid=id, Attributes=2 }; // SE_PRIVILEGE_ENABLED
        int size=Marshal.SizeOf<TokenPrivilege>();
        if (!AdjustTokenPrivileges(user.AccessToken,false,ref request,size,out var prior,out _) ||
            Marshal.GetLastPInvokeError()!=0) return false;
        try { return SetSuspendState(0,0,0); }
        finally
        {
            if (prior.Count!=0) AdjustTokenPrivileges(user.AccessToken,false,ref prior,size,out _,out _);
        }
    }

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
            if (action==SessionAction.Sleep) return await Task.Run(Sleep);
            using var request=Process.Start(ShutdownRequest(action));
            if (request==null) return false;
            await request.WaitForExitAsync();
            return request.ExitCode==0;
        }
        catch(Exception e) when (e is Win32Exception or UnauthorizedAccessException or InvalidOperationException or IOException
            or System.Security.SecurityException)
        {
            return false;
        }
    }
}
