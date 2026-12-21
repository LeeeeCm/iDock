param([ValidateRange(4,40)][int]$Trials=12)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,WindowsBase
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Diagnostics;
using System.Threading;
public static class Latency {
 [StructLayout(LayoutKind.Sequential)] public struct Point { public int x,y; }
 [DllImport("user32")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32")] public static extern bool GetCursorPos(out Point p);
 [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
 [DllImport("user32")] public static extern short GetAsyncKeyState(int key);
 [DllImport("user32")] static extern void mouse_event(uint flags,int x,int y,int data,UIntPtr extra);
 public static bool Unmodified() {
    foreach(int key in new[]{1,2,4,16,17,18,91,92}) if(GetAsyncKeyState(key)<0) return false;
    return true;
 }
 public static double ClickFixture(int x,int y,IntPtr h) {
    Point p;
    if(!GetCursorPos(out p) || p.x!=x || p.y!=y || !Unmodified() || !IsIconic(h)) return -1;
    var timer=Stopwatch.StartNew();
    mouse_event(2,0,0,0,UIntPtr.Zero);
    mouse_event(4,0,0,0,UIntPtr.Zero);
    while(timer.ElapsedMilliseconds<900) {
       if(!IsIconic(h) && GetForegroundWindow()==h) return timer.Elapsed.TotalMilliseconds;
       if(timer.ElapsedMilliseconds<90) Thread.Yield(); else Thread.Sleep(1);
    }
    return 0;
 }
 [DllImport("user32")] public static extern bool IsIconic(IntPtr h);
 [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls,string title);
 public static bool WaitFor(IntPtr hwnd,bool minimized) {
   var watch=Stopwatch.StartNew();
   while (watch.ElapsedMilliseconds<1500) {
     if(IsIconic(hwnd)==minimized && (minimized || GetForegroundWindow()==hwnd)) return true;
     Thread.Sleep(1);
   }
   return false;
 }
}
'@
$exe=(Resolve-Path "$PSScriptRoot/../src/bin/Release/net8.0-windows/iDock.exe").Path
$check=(Resolve-Path "$PSScriptRoot/bin/Release/net8.0-windows/DockChecks.exe").Path
if (Get-Process -Name 'DockChecks','iDock' -ErrorAction SilentlyContinue) { throw 'Close existing instances before measuring' }
$desktop=[System.Windows.Automation.AutomationElement]::RootElement
function Get-WindowOfProcess($process) {
    $filter=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$process.Id)
    for($i=0;$i -lt 100;$i++) {
        if ($process.HasExited) { throw "Process $($process.Id) exited $($process.ExitCode)" }
        $win=$desktop.FindFirst('Children',$filter)
        if ($win -and $process.ProcessName -eq 'DockChecks' -and $win.Current.NativeWindowHandle) { return $win }
        if ($win -and $win.Current.Name -in 'iDock','iDockLatencyFixture') { return $win }
        foreach($candidate in $desktop.FindAll('Children',$filter)) {
            if ($candidate.Current.Name -in 'iDock','iDockLatencyFixture') {return $candidate}
        }
        Start-Sleep -Milliseconds 100
    }
    throw "Window did not appear $($process.ProcessName)"
}
function Find-Fixture($root,$test) {
    $buttons=[System.Windows.Automation.Condition]::TrueCondition
    foreach ($button in $root.FindAll('Descendants',$buttons)) {
        if (& $test $button.Current) {
            return $button
        }
    }
}
function Report-Sample($name,$values) {
    if (!$values.Count) { "$name no usable trials"; return }
    $sorted=@($values | Sort-Object)
    "$name n=$($values.Count) p50=$($sorted[[math]::Ceiling(.50*$sorted.Count)-1]) ms p95=$($sorted[[math]::Ceiling(.95*$sorted.Count)-1]) ms all_ms=$($values -join ',')"
}
$fixture=$null; $dock=$null
$oldDpi=[Latency]::SetThreadDpiAwarenessContext(-4)
$saved=New-Object Latency+Point
[void][Latency]::GetCursorPos([ref]$saved)
$last=$saved
function Check-Pointer {
    $now=New-Object Latency+Point
    if (![Latency]::GetCursorPos([ref]$now) -or $now.x -ne $last.x -or $now.y -ne $last.y -or ![Latency]::Unmodified()) { throw "Pointer or modifier changed, stopping trial round=$round target=$kind" }
}
try {
    $fixture=[Diagnostics.Process]::Start($check,'--latency-window')
    $sample=Get-WindowOfProcess $fixture
    $hwnd=$sample.Current.NativeWindowHandle
    "Fixture id=$($fixture.Id) hwnd=$hwnd title=$($sample.Current.Name)"
    $window=$sample.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
    $dock=[Diagnostics.Process]::Start($exe,'--preview')
    $bar=Get-WindowOfProcess $dock
    "iDock id=$($dock.Id)"
    $native=[System.Windows.Automation.AutomationElement]::FromHandle([Latency]::FindWindow('Shell_TrayWnd',$null))
    Start-Sleep -Milliseconds 1700
    $idle=$false
    for ($i=0;$i -lt 6;$i++) {
        $prev=New-Object Latency+Point
        [void][Latency]::GetCursorPos([ref]$prev)
        Start-Sleep -Milliseconds 1350
        [void][Latency]::GetCursorPos([ref]$saved)
        if ($prev.x -eq $saved.x -and $prev.y -eq $saved.y -and [Latency]::Unmodified()) { $idle=$true;break }
    }
    if (!$idle) { throw 'Desktop not idle, skipping physical input' }
    $last=$saved
    $measured=@{ iDock=@(); Explorer=@() }
    $failed=@{ iDock=0; Explorer=0 }
    $expected="Running-$($fixture.Id)-$hwnd"
    for ($round=0;$round -le $Trials;$round++) {
        $order=if ($round%2) { 'Explorer','iDock' } else { 'iDock','Explorer' }
        foreach ($kind in $order) {
            $window.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Minimized)
            if (![Latency]::WaitFor($hwnd,$true)) { throw 'Could not minimize the test window' }
            Start-Sleep -Milliseconds 350
            $button=if ($kind -eq 'iDock') {
                Find-Fixture $bar { param($info) $info.AutomationId -eq $expected }
            } else {
                Find-Fixture $native { param($info) $info.ClassName -eq 'Taskbar.TaskListButtonAutomationPeer' -and ($info.Name -match 'iDockLatencyFixture|DockChecks' -or $info.AutomationId -match 'DockChecks|iDockLatencyFixture') }
            }
            if (!$button) {
                $native.FindAll('Descendants',[System.Windows.Automation.Condition]::TrueCondition) | Group-Object { $_.Current.ClassName } | Sort-Object Count -Descending | Select-Object -First 10 Count,Name | Format-Table
                throw "Missing unambiguous UIA button for $kind"
            }
            $r=$button.Current.BoundingRectangle
            if ($r.IsEmpty -or $r.Width -lt 8 -or $r.Height -lt 8) { throw 'Offscreen button' }
            $center=New-Object Windows.Point ([int]($r.X+$r.Width/2)),([int]($r.Y+$r.Height/2))
            Check-Pointer
            if (![Latency]::SetCursorPos($center.X,$center.Y)) { throw 'Could not position pointer' }
            $last=New-Object Latency+Point
            $last.x=$center.X; $last.y=$center.Y
            Start-Sleep -Milliseconds 125
            $hit=[System.Windows.Automation.AutomationElement]::FromPoint($center)
            for($i=0;$i -lt 5 -and $hit -and !$hit.Equals($button);$i++) { $hit=[System.Windows.Automation.TreeWalker]::RawViewWalker.GetParent($hit) }
            if (!$hit -or !$hit.Equals($button)) { throw "$kind hit test mismatch, no click" }
            $duration=[Latency]::ClickFixture($center.X,$center.Y,$hwnd)
            if ($duration -lt 0) { throw 'Fixture lost focus conditions, no click' }
            if (!$duration) { $failed[$kind]++; if ($failed[$kind] -ge 2) { throw "$kind could not restore and foreground the test window" } }
            elseif ($round -gt 0) { $measured[$kind]+=([math]::Round($duration,2)) }
            Start-Sleep -Milliseconds 220
        }
    }
    foreach ($kind in 'Explorer','iDock') { Report-Sample $kind $measured[$kind]; "failed=$($failed[$kind])" }
} finally {
    $now=New-Object Latency+Point
    if ([Latency]::GetCursorPos([ref]$now) -and $now.x -eq $last.x -and $now.y -eq $last.y) { [void][Latency]::SetCursorPos($saved.x,$saved.y) }
    [void][Latency]::SetThreadDpiAwarenessContext($oldDpi)
    foreach($p in $dock,$fixture) {
        if ($p) {
            if (!$p.HasExited) { [void]$p.CloseMainWindow(); if (!$p.WaitForExit(2200)) { $p.Kill(); [void]$p.WaitForExit(2000) } }
            $p.Dispose()
        }
    }
}
