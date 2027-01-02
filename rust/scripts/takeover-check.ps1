param(
    [switch]$Switch,
    [switch]$Exercise,
    [int]$ControlX,
    [int]$ControlY,
    [ValidateRange(1, 1500)][int]$Samples = 4,
    [ValidateRange(1, 600)][int]$IntervalSeconds = 5
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/dock-probe.ps1"
if (-not ('DockTrayState' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DockTrayState {
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32")] static extern bool GetLayeredWindowAttributes(IntPtr hwnd, out uint key, out byte alpha, out uint flags);
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int L,T,R,B; }
    [StructLayout(LayoutKind.Sequential)] struct Info { public int Size; public Rect Screen,Work; public int Flags; }
    delegate bool MonitorCallback(IntPtr monitor, IntPtr dc, IntPtr rect, IntPtr data);
    [DllImport("user32")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, MonitorCallback callback, IntPtr data);
    [DllImport("user32")] static extern bool GetMonitorInfoW(IntPtr monitor, ref Info info);
    [DllImport("user32")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    public static string Areas() {
        var areas = new System.Collections.Generic.List<string>();
        var old = SetThreadDpiAwarenessContext(new IntPtr(-4));
        try {
            if (!EnumDisplayMonitors(IntPtr.Zero,IntPtr.Zero,(monitor,dc,rect,data)=>{
                var info = new Info { Size = Marshal.SizeOf<Info>() };
                if (!GetMonitorInfoW(monitor,ref info)) return false;
                var r=info.Work;
                areas.Add($"{r.L},{r.T},{r.R-r.L},{r.B-r.T}");
                return true;
            },IntPtr.Zero) || areas.Count==0) throw new InvalidOperationException("Cannot read live monitor work areas");
            areas.Sort(StringComparer.Ordinal);
            return String.Join(";",areas);
        } finally { SetThreadDpiAwarenessContext(old); }
    }
    public static string Read(string cls) {
        var hwnd = FindWindow(cls, null);
        if (hwnd == IntPtr.Zero) return "absent";
        uint key, flags;
        byte alpha;
        var layered = GetLayeredWindowAttributes(hwnd, out key, out alpha, out flags);
        return IsWindowVisible(hwnd) + "/" + (layered && (flags & 2) != 0 ? alpha : 255);
    }
}
'@
}
function Get-Layout {
    [pscustomobject]@{
        PrimaryTray = [DockTrayState]::Read('Shell_TrayWnd')
        SecondaryTray = [DockTrayState]::Read('Shell_SecondaryTrayWnd')
        WorkAreas = [DockTrayState]::Areas()
    }
}
function Get-DockProcesses {
    Get-CimInstance Win32_Process -Filter "Name='iDock.exe' OR Name='MacDock.exe' OR Name='MacDockIsland.exe'"
}
function Get-Pair([int]$MainId) {
    $pair = @(Get-DockProcesses)
    $main = @($pair | Where-Object ProcessId -eq $MainId)
    $guard = @($pair | Where-Object { $_.ParentProcessId -eq $MainId -and $_.CommandLine -match " --taskbar-guard $MainId$" })
    $compat = @($pair | Where-Object { $_.ParentProcessId -eq $MainId -and $_.CommandLine -match ' --glass-compat$' -and $_.ExecutablePath -eq $main[0].ExecutablePath })
    if ($pair.Count -ne 2 + $compat.Count -or $main.Count -ne 1 -or $guard.Count -ne 1 -or
        $main[0].ExecutablePath -ne $guard[0].ExecutablePath) {
        throw 'Expected only one iDock instance and its taskbar guard.'
    }
    $main
    $guard
    $compat
}
$exe = (Resolve-Path "$PSScriptRoot/../target/release/iDock.exe").Path
$original = @(Get-DockProcesses | Where-Object { $_.Name -eq 'iDock.exe' -and $_.CommandLine -match ' --replace$' })
if ($original.Count -ne 1) { throw 'Requires one installed iDock --replace instance' }
$old = $original[0]
if ($old.CommandLine -ne ('"' + $old.ExecutablePath + '" --replace') -or $old.ExecutablePath -eq $exe) {
    throw 'Unknown launch arguments or test build already running'
}
$before = Get-Pair $old.ProcessId
$layout = Get-Layout
$layout
$config = Join-Path $env:LOCALAPPDATA 'iDock/desktop-v1.json'
$hash = (Get-FileHash -LiteralPath $config).Hash
Measure-DockGroup $before.ProcessId
if (-not $Switch) { return }

# Refuse older binaries that would silently ignore the option and persist settings.
$check = Start-Process -FilePath $exe -ArgumentList '--probe','--check-volatile-preferences' -WindowStyle Hidden -PassThru -Wait
if ($check.ExitCode -ne 42) {
    throw 'Rebuild iDock with volatile preferences support first'
}
$test = $null
try {
    $start = [Diagnostics.ProcessStartInfo]::new($exe, '--replace --volatile-preferences')
    $start.UseShellExecute = $false
    $null = Get-Pair $old.ProcessId
    Close-TestInstance (Get-Process -Id $old.ProcessId)
    if (@(Get-DockProcesses).Count) { throw 'Previous Dock did not leave' }
    $native = Get-Layout
    $native
    if ($native.PrimaryTray -notmatch '^True/(?!0$)' -or ($native.SecondaryTray -ne 'absent' -and $native.SecondaryTray -notmatch '^True/(?!0$)')) { throw 'Native taskbar unavailable' }
    $test = [Diagnostics.Process]::Start($start)
    Start-Sleep -Seconds 5
    $group = Get-Pair $test.Id
    if ($group[0].ExecutablePath -ne $exe) { throw "Wrong test image" }
    Get-Layout
    & "$PSScriptRoot/memory-check.ps1" -ObserveIds @($test.Id) -Samples $Samples -SampleSeconds $IntervalSeconds
    if ($Exercise) {
        & "$PSScriptRoot/panel-probe.ps1" -TestId $test.Id -X $ControlX -Y $ControlY
    }
} finally {
    try {
        if ($test -and -not $test.HasExited) { Close-TestInstance $test }
    } finally {
        if (@(Get-DockProcesses).Count -eq 0) {
            # The installed desktop app must outlive the benchmark's process tree.
            $restored = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{
                CommandLine = $old.CommandLine
                CurrentDirectory = Split-Path $old.ExecutablePath
            }
            if ($restored.ReturnValue -ne 0) { throw "Restore failed: $($restored.ReturnValue)" }
            Start-Sleep -Seconds 5
            $null = Get-Pair $restored.ProcessId
            $after = Get-Layout
            $after
            if (($after | ConvertTo-Json) -ne ($layout | ConvertTo-Json)) {
                Write-Warning 'Work area or taskbar state differs. Check foreground maximization.'
            }
        }
        if ((Get-FileHash -LiteralPath $config).Hash -ne $hash) { throw 'Installed configuration changed' }
    }
}
