param([int]$TestId,[int]$X,[int]$Y)
$ErrorActionPreference='Stop'
. "$PSScriptRoot/dock-probe.ps1"
$instance = Get-CimInstance Win32_Process -Filter "ProcessId=$TestId"
if ($instance.ExecutablePath -ne (Resolve-Path "$PSScriptRoot/../target/release/iDock.exe").Path -or
    $instance.CommandLine -notmatch ' --replace --volatile-preferences$' -or $X -le 0 -or $Y -le 0) {
    throw 'Requires a temporary test instance and the control center coordinates in its primary menu bar.'
}
if (-not ('DockPanelProbe' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class DockPanelProbe {
    delegate bool Callback(IntPtr w, IntPtr arg);
    [StructLayout(LayoutKind.Sequential)] struct R {public int X,Y,Right,Bottom;}
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback cb, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w,out int id);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w,StringBuilder c,int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w,out R r);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr w,int msg,IntPtr key,IntPtr arg);
    public static IntPtr Locate(int pid,string cls) {
        IntPtr h=IntPtr.Zero;
        EnumWindows((w,arg)=>{
            int id; GetWindowThreadProcessId(w,out id);
            if (id!=pid || !IsWindowVisible(w)) return true;
            var name=new StringBuilder(128);GetClassName(w,name,128);
            R r;
            if (name.ToString()!=cls || !GetWindowRect(w,out r) || r.X<0) return true;
            h=w; return false;
        },IntPtr.Zero);
        return h;
    }
    public static bool Open(int pid,int x,int y) {
        var h=Locate(pid,"iDockMenuBarWnd"); R r;
        if (h==IntPtr.Zero || !GetWindowRect(h,out r) || x>=r.Right-r.X || y>=r.Bottom-r.Y) return false;
        return PostMessage(h,513,(IntPtr)1,(IntPtr)(x|(y<<16))) && PostMessage(h,514,IntPtr.Zero,(IntPtr)(x|(y<<16)));
    }
    public static bool Dismiss(int pid) {
        var h=Locate(pid,"iDockBarPanelWnd");
        return h!=IntPtr.Zero && PostMessage(h,256,(IntPtr)27,IntPtr.Zero);
    }
}
"@
}
function Measure-Phase([string]$Label) {
    $ids = @(Get-DockGroupIds @($TestId))
    $row = Measure-DockGroup $ids
    $row | Add-Member -NotePropertyName Phase -NotePropertyValue $Label
    $row | Add-Member -NotePropertyName Magnification -NotePropertyValue ('magnification.dll' -in (Get-Process -Id $ids).Modules.ModuleName) -PassThru
}
foreach ($round in 1..3) {
    if (![DockPanelProbe]::Open($TestId,$X,$Y)) { throw 'Cannot locate test menu bar' }
    Start-Sleep -Milliseconds 1100
    if ([DockPanelProbe]::Locate($TestId,'iDockBarPanelWnd') -eq [intptr]::Zero) { throw 'Panel did not open' }
    Measure-Phase "open-$round"
    if (![DockPanelProbe]::Dismiss($TestId)) { throw 'Cannot dismiss panel' }
    Start-Sleep -Milliseconds 650
    if ([DockPanelProbe]::Locate($TestId,'iDockBarPanelWnd') -ne [intptr]::Zero) { throw 'Panel still open' }
}
Measure-Phase 'closed-650ms'
Start-Sleep -Seconds 3
Measure-Phase 'idle-4s'
Start-Sleep -Seconds 11
Measure-Phase 'idle-15s'
