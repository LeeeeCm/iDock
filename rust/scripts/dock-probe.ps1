if (-not ('DockProbe' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class DockProbe {
    delegate bool Callback(IntPtr hwnd, IntPtr param);
    [DllImport("user32")] static extern bool EnumWindows(Callback cb, IntPtr param);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder name, int size);
    [DllImport("user32")] static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32")] public static extern uint GetGuiResources(IntPtr process, uint kind);
    public static int Windows(int pid, bool close) {
        int n = 0;
        EnumWindows((h, _) => {
            int owner;
            GetWindowThreadProcessId(h, out owner);
            if (owner != pid) return true;
            n++;
            if (close) {
                var name = new StringBuilder(128);
                GetClassName(h, name, name.Capacity);
                if (name.ToString()=="iDockDockWnd" || name.ToString()=="iDockSampleWnd")
                    PostMessage(h, 16, IntPtr.Zero, IntPtr.Zero);
            }
            return true;
        }, IntPtr.Zero);
        return n;
    }
}
'@
}

function Close-TestInstance($Process) {
    if ($Process.HasExited) { throw "Test process exited early: $($Process.ExitCode)" }
    $null = $Process.Handle
    [void][DockProbe]::Windows($Process.Id, $true)
    if (-not $Process.WaitForExit(15000)) { throw "WM_CLOSE timed out: $($Process.Id)" }
    if ($null -ne $Process.ExitCode -and $Process.ExitCode -ne 0) { throw "Exit code $($Process.ExitCode)" }
}

function Measure-DockGroup([int[]]$Ids) {
    $rows = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object IDProcess -in $Ids)
    if ($rows.Count -ne $Ids.Count) { throw 'Incomplete process group' }
    $gpu = @(Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^pid_(\d+)_' -and [int]$Matches[1] -in $Ids })
    $processes = @(Get-Process -Id $Ids)
    $gdi = $user = $windows = $threads = 0
    foreach ($proc in $processes) {
        $gdi += [DockProbe]::GetGuiResources($proc.Handle, 0)
        $user += [DockProbe]::GetGuiResources($proc.Handle, 1)
        $windows += [DockProbe]::Windows($proc.Id, $false)
        $threads += $proc.Threads.Count
    }
    [pscustomobject]@{
        Timestamp = [DateTime]::UtcNow.ToString('o')
        Pids = $Ids -join ','
        WorkingSetPrivateMiB = ($rows | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB
        WorkingSetMiB = ($rows | Measure-Object WorkingSet -Sum).Sum / 1MB
        PrivateCommitMiB = ($rows | Measure-Object PrivateBytes -Sum).Sum / 1MB
        CpuSeconds = ($processes | Measure-Object CPU -Sum).Sum
        Handles = ($processes | Measure-Object HandleCount -Sum).Sum
        Threads = $threads
        GDI = $gdi
        USER = $user
        TopLevelHWND = $windows
        GpuDedicatedMiB = if ($gpu.Count) { ($gpu | Measure-Object DedicatedUsage -Sum).Sum / 1MB }
        GpuSharedMiB = if ($gpu.Count) { ($gpu | Measure-Object SharedUsage -Sum).Sum / 1MB }
    }
}

# Always include live renderers and guards even if spawned after the first sample.
function Get-DockGroupIds([int[]]$RootIds) {
    $rows = @(Get-CimInstance Win32_Process -Filter "Name='iDock.exe'")
    $members = @($rows | Where-Object {
        $_.ProcessId -in $RootIds -or ($_.ParentProcessId -in $RootIds -and $_.CommandLine -match ' --(glass-compat|taskbar-guard [0-9]+)$')
    })
    $members.ProcessId | Sort-Object -Unique
}
