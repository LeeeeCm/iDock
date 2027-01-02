# A temporary Win32 window only. No display mode or user preference changes.
$ErrorActionPreference='Stop'
. "$PSScriptRoot/dock-probe.ps1"
Add-Type -AssemblyName System.Windows.Forms
if (-not ('DockDisplayCheck' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class DockDisplayCheck {
    [DllImport("user32",CharSet=CharSet.Unicode)] public static extern IntPtr CreateWindowExW(
        uint ex,string name,string title,uint style,int x,int y,int w,int h,IntPtr parent,IntPtr menu,IntPtr module,IntPtr param);
    [DllImport("user32")] public static extern bool ShowWindow(IntPtr w,int cmd);
    [DllImport("user32")] public static extern bool DestroyWindow(IntPtr w);
    [DllImport("user32")] static extern int SetWindowLongW(IntPtr w,int index,int value);
    [DllImport("user32")] static extern bool SetWindowPos(IntPtr w,IntPtr z,int x,int y,int cx,int cy,uint flags);
    public static void Place(IntPtr w,int x,int y,int width,int height,bool full) {
        SetWindowLongW(w,-16,full?unchecked((int)0x90000000):0x10cf0000);
        if (!SetWindowPos(w,new IntPtr(-1),x,y,width,height,0x60)) throw new InvalidOperationException("Place fixture");
    }
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("kernel32")] static extern uint GetCurrentThreadId();
    [DllImport("user32")] static extern bool AttachThreadInput(uint local,uint foreign,bool attach);
    public static void Activate(IntPtr w) {
        var local=GetCurrentThreadId();
        int owner;
        var foreign=GetWindowThreadProcessId(GetForegroundWindow(),out owner);
        var attached=foreign!=0 && foreign!=local && AttachThreadInput(local,foreign,true);
        try { SetForegroundWindow(w); }
        finally { if(attached) AttachThreadInput(local,foreign,false); }
    }
    delegate bool Callback(IntPtr w,IntPtr data);
    [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32")] static extern bool EnumWindows(Callback proc,IntPtr param);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr w,out int pid);

    [DllImport("user32")] static extern IntPtr MonitorFromWindow(IntPtr w,uint flags);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w,StringBuilder name,int size);
    public static string State(int pid,IntPtr fixture) {
        var monitor=MonitorFromWindow(fixture,0);
        int dock=0, bar=0, island=0, other=0;
        EnumWindows((w,_)=>{
            int owner;
            GetWindowThreadProcessId(w,out owner);
            if (owner!=pid || !IsWindowVisible(w)) return true;
            var name=new StringBuilder(128);
            GetClassName(w,name,name.Capacity);
            if (MonitorFromWindow(w,0)==monitor) {
                switch(name.ToString()) {
                    case "iDockDockWnd": dock++;break;
                    case "iDockMenuBarWnd": bar++;break;
                    case "iDockIslandWnd": island++;break;
                }
            } else if (name.ToString()=="iDockIslandWnd") other++;
            return true;
        },IntPtr.Zero);
        return dock+"/"+bar+"/"+island+"/"+other;
    }
}
"@
}
function Wait-DockDisplay([string]$Phase,[string]$Expected) {
    [DockDisplayCheck]::Activate($form)
    $watch=[Diagnostics.Stopwatch]::StartNew()
    do {
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 20
        $state=[DockDisplayCheck]::State($app.Id,$form)
        if ($watch.ElapsedMilliseconds -ge 350 -and $state -eq $Expected) { break }
    } while ($watch.ElapsedMilliseconds -lt 5500 -and !$app.HasExited)
    $dpi=[DockDisplayCheck]::GetDpiForWindow($form)
    Write-Output "$Phase dpi=$dpi dock/bar/island/otherIslands=$state wait_ms=$($watch.ElapsedMilliseconds) foreground=$([DockDisplayCheck]::GetForegroundWindow() -eq $form)"
    if ($state -ne $Expected) { throw "Expected $Expected on $Phase" }
}
$old=[DockDisplayCheck]::SetThreadDpiAwarenessContext(-4)
$front=[DockDisplayCheck]::GetForegroundWindow()
$app=$null
$form=$null
try {
    $screens=[Windows.Forms.Screen]::AllScreens
    $others=$screens.Length-1
    $app=Start-Process -FilePath "$PSScriptRoot/../target/release/iDock.exe" -ArgumentList '--preview','--all-monitors' -PassThru -WindowStyle Hidden
    Start-Sleep -Milliseconds 1300
    $form=[DockDisplayCheck]::CreateWindowExW(0x40008,'STATIC','iDock 显示器检查',0xcf0000,100,100,640,420,0,0,0,0)
    if (!$form) { throw 'Cannot create fixture' }
    foreach ($screen in $screens) {
        $b=$screen.Bounds
        [DockDisplayCheck]::Place($form,$b.Left+100,$b.Top+100,640,420,$false)
        Wait-DockDisplay 'windowed' "1/1/1/$others"
        [void][DockDisplayCheck]::ShowWindow($form,3)
        Wait-DockDisplay 'maximized' "0/1/1/$others"
        [void][DockDisplayCheck]::ShowWindow($form,9)
        Wait-DockDisplay 'restore' "1/1/1/$others"
        [DockDisplayCheck]::Place($form,$b.Left,$b.Top,$b.Width,$b.Height,$true)
        Wait-DockDisplay 'fullscreen' "0/0/0/$others"
        [DockDisplayCheck]::Place($form,$b.Left+100,$b.Top+100,640,420,$false)
        Wait-DockDisplay 'exit-fullscreen' "1/1/1/$others"
    }
} finally {
    if ([DockDisplayCheck]::GetForegroundWindow() -eq $form) { [void][DockDisplayCheck]::SetForegroundWindow($front) }
    if ($form) { [void][DockDisplayCheck]::DestroyWindow($form) }
    [void][DockDisplayCheck]::SetThreadDpiAwarenessContext($old)
    if ($app) { Close-TestInstance $app }
}
