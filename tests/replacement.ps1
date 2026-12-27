# Explicit, temporary real-shell check. Do not run as part of normal smoke tests.
param([ValidateSet('Exit','Interrupt','Hotkey','Maximize','Edges','GuardExit')][string]$Mode = 'Exit')
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework,UIAutomationClient,UIAutomationTypes,System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TaskbarCheck {
 static System.Threading.Thread monitor;
 static volatile bool stop;
 public static int Samples,Reveals;
 public static void Watch(IntPtr[] windows) {
    monitor=new System.Threading.Thread(delegate() {
        while(!stop) {
            Samples++;
            foreach(var window in windows) if(IsWindowVisible(window)) Reveals++;
            System.Threading.Thread.Sleep(3);
        }
    });
    monitor.IsBackground=true;
    monitor.Start();
 }
 public static void Finish() {
    stop=true;
    if(monitor!=null) monitor.Join();
 }
 [DllImport("user32",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr p,IntPtr after,string cls,string name);
 [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h,out int pid);
 [DllImport("user32")] public static extern bool ShowWindowAsync(IntPtr h,int cmd);
 [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
 [DllImport("user32")] public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
 [StructLayout(LayoutKind.Sequential)] public struct Rect {public int l,t,r,b;}
 [StructLayout(LayoutKind.Sequential)] struct Info {public int size;public Rect screen,work;public int flags;}
 [DllImport("user32")] static extern bool GetMonitorInfo(IntPtr h, ref Info data);
 public static string Work(IntPtr h) {
   Info info = new Info(); info.size=Marshal.SizeOf(info);
   if (!GetMonitorInfo(h,ref info)) throw new Exception("monitor unavailable");
   Rect a=info.work; return String.Format("{0},{1},{2},{3}",a.l,a.t,a.r,a.b);
 }
 [DllImport("user32")] public static extern IntPtr MonitorFromWindow(IntPtr h,uint opts);
 [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr hwnd);
 [DllImport("user32")] public static extern int GetWindowLongW(IntPtr hwnd,int index);
 [DllImport("user32")] static extern bool GetLayeredWindowAttributes(IntPtr hwnd,out uint key,out byte alpha,out uint flags);
 public static string Layer(IntPtr hwnd) {
    if ((GetWindowLongW(hwnd,-20)&0x80000)==0) return "normal";
    uint key,flags;byte alpha;
    if (!GetLayeredWindowAttributes(hwnd,out key,out alpha,out flags)) return "unknown";
    return flags+"/"+alpha+"/"+key;
 }
 [DllImport("dwmapi")] public static extern int DwmGetWindowAttribute(IntPtr h,int attr,out Rect rect,int size);
 [StructLayout(LayoutKind.Sequential)] struct AppBar {public int size; public IntPtr hwnd; public uint callback,edge; public Rect rc; public IntPtr state;}
 [DllImport("shell32")] static extern UIntPtr SHAppBarMessage(int code,ref AppBar data);
 public static string Mode(IntPtr handle){
    var data=new AppBar {size=Marshal.SizeOf(typeof(AppBar)),hwnd=handle};
    uint state=SHAppBarMessage(4,ref data).ToUInt32();
    if(SHAppBarMessage(5,ref data)==UIntPtr.Zero)throw new Exception("Cannot read shell position");
    return data.edge+"/"+(state&1);
 }
}
'@
function Get-TraySnapshot {
    foreach ($type in 'Shell_TrayWnd','Shell_SecondaryTrayWnd') {
        $handle=[IntPtr]::Zero
        while (($handle=[TaskbarCheck]::FindWindowEx(0,$handle,$type,$null)) -ne 0) {
            $explorerPid=0
            [void][TaskbarCheck]::GetWindowThreadProcessId($handle,[ref]$explorerPid)
            if ((Get-Process -Id $explorerPid).ProcessName -ne 'explorer') { throw 'Unexpected taskbar owner' }
            $monitor=[TaskbarCheck]::MonitorFromWindow($handle,2)
            [pscustomobject]@{ Handle=$handle; Shell=$explorerPid; Type=$type; Visible=[TaskbarCheck]::IsWindowVisible($handle); Monitor=$monitor; Work=[TaskbarCheck]::Work($monitor) }
        }
    }
}
function Get-Status($before) {
    ($before | ForEach-Object { "$($_.Handle) visible=$([TaskbarCheck]::IsWindowVisible($_.Handle)) layer=$([TaskbarCheck]::Layer($_.Handle)) area=$([TaskbarCheck]::Work($_.Monitor))" }) -join ' | '
}
function Test-Topmost($window) {
    # Layered tool windows do not always expose the UIA WindowPattern.
    return ([TaskbarCheck]::GetWindowLongW($window.Current.NativeWindowHandle,-20) -band 8) -ne 0
}
function Invoke-Control($window,$id) {
    $property=[System.Windows.Automation.AutomationElement]::AutomationIdProperty
    $condition=[System.Windows.Automation.PropertyCondition]::new($property,$id)
    for($i=0;$i -lt 20;$i++) {
        $button=$window.FindFirst('Descendants',$condition)
        if ($button) { $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke(); return }
        Start-Sleep -Milliseconds 100
    }
    throw "Missing $id"
}
$exe=(Resolve-Path "$PSScriptRoot/../src/bin/Release/net8.0-windows/iDock.exe").Path
if (Get-Process -Name iDock -ErrorAction SilentlyContinue) { throw 'An iDock process is already running' }
$oldDpi=[TaskbarCheck]::SetThreadDpiAwarenessContext(-4)
$original=@(Get-TraySnapshot)
if ($original.Count -lt 1 -or !$original[0].Visible) { throw 'Cannot verify a visible primary Explorer taskbar' }
$baseline=Get-Status $original
$originalMode=[TaskbarCheck]::Mode($original[0].Handle)
"Before $baseline"
$proc=$null
$sampleProcess=$null
try {
    $arguments=if ($Mode -eq 'Edges') { '--timing' } else { '--replace --timing' }
    $proc=[Diagnostics.Process]::Start($exe,$arguments)
    $deadline=[Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 100
        if ($proc.HasExited) { throw "Dock exited code=$($proc.ExitCode)" }
        $visible=@($original | Where-Object { [TaskbarCheck]::IsWindowVisible($_.Handle) })
    } while ($visible.Count -gt 0 -and $deadline.ElapsedMilliseconds -lt 8000)
    Start-Sleep -Milliseconds 1300
    "Active $(Get-Status $original)"
    if (@($original | Where-Object {[TaskbarCheck]::Layer($_.Handle) -ne '2/0/0'}).Count) { throw 'Missing zero-alpha fallback' }
    $takeoverMode=[TaskbarCheck]::Mode($original[0].Handle)
    "Windows edge/autohide before=$originalMode active=$takeoverMode"
    if ($takeoverMode -ne '3/1') {throw "Native bar mode $takeoverMode"}
    [TaskbarCheck]::Watch([IntPtr[]]$original.Handle)
    $activeWork=@{}
    $reveals = 0
    for ($sample=0;$sample -lt 30;$sample++) {
        foreach ($bar in $original) {
            if ([TaskbarCheck]::IsWindowVisible($bar.Handle)) { $reveals++; "Revealed $($bar.Type) sample=$sample elapsed=$($deadline.ElapsedMilliseconds)" }
        }
        Start-Sleep -Milliseconds 40
    }
    "Visible samples=$reveals"
    $root=[System.Windows.Automation.AutomationElement]::RootElement
    $filter=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$proc.Id)
    $all=@($root.FindAll('Children',$filter) | Where-Object {
        $_.Current.Name -like 'iDock*' -and [TaskbarCheck]::IsWindowVisible($_.Current.NativeWindowHandle) -and
        $_.Current.BoundingRectangle.Width -gt 0
    })
    $docks=@($all | Where-Object { $_.Current.Name -eq 'iDock' })
    foreach($item in $all){ "Window bounds=$($item.Current.BoundingRectangle) topmost=$(Test-Topmost $item)" }
    if (@($original | Where-Object { [TaskbarCheck]::IsWindowVisible($_.Handle) }).Count -gt 0) { throw 'Some taskbars are still visible' }
    if ($docks.Count -ne [Windows.Forms.Screen]::AllScreens.Count) { throw 'Missing screen dock' }
    $menus=@($all | Where-Object { $_.Current.Name -like 'iDock *' })
    if ($menus.Count -ne $docks.Count) {throw 'Missing monitor menu'}
    foreach($dockWindow in $docks) {
        $screen=[TaskbarCheck]::MonitorFromWindow($dockWindow.Current.NativeWindowHandle,0)
        $attached=@($menus | Where-Object { [TaskbarCheck]::MonitorFromWindow($_.Current.NativeWindowHandle,0) -eq $screen })
        if ($attached.Count -ne 1) {throw 'Menu not paired with monitor'}
        $rect=$attached[0].Current.BoundingRectangle
        $activeWork[$screen]=[TaskbarCheck]::Work($screen)
        $bounds=[Windows.Forms.Screen]::FromHandle($attached[0].Current.NativeWindowHandle).Bounds
        $expected="$($bounds.Left),$([int]$rect.Bottom),$($bounds.Right),$($bounds.Bottom)"
        "Menu reservation=$expected work=$($activeWork[$screen])"
        if ($rect.Top -ne $bounds.Top -or $activeWork[$screen] -ne $expected) {throw "Menu not reserved exactly on $screen"}
        if ($Mode -eq 'Edges') {
            $previous=[Windows.Forms.Cursor]::Position
            try {
                foreach ($fraction in 0.18,0.5,0.88) {
                    $target=[Drawing.Point]::new([int]($bounds.X+$bounds.Width*$fraction),$bounds.Bottom-1)
                    [Windows.Forms.Cursor]::Position=$target
                    for($j=0;$j -lt 55;$j++) {
                        Start-Sleep -Milliseconds 15
                        foreach($nativeBar in $original) {
                            if ([TaskbarCheck]::IsWindowVisible($nativeBar.Handle)) { $reveals++ }
                        }
                    }
                    "Bottom edge $target cumulative native reveals=$reveals"
                }
            } finally {
                if ([Windows.Forms.Cursor]::Position -eq $target) { [Windows.Forms.Cursor]::Position=$previous }
            }
        }
        if ($Mode -eq 'Maximize') {
            Invoke-Control $attached[0] Center
            Start-Sleep -Milliseconds 440
            $match=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty,'Dismiss')
            $close=$attached[0].FindFirst('Descendants',$match)
            if (!$close) {throw "Missing control center monitor=$screen"}
            $closeRect=$close.Current.BoundingRectangle
            if ($closeRect.X -lt $rect.Left -or $closeRect.Right -gt $rect.Right -or $closeRect.Y -lt $rect.Bottom) {throw "Panel on wrong monitor $screen"}
            "Menu and panel matched monitor=$screen close=$closeRect"
            $close.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
            Start-Sleep -Milliseconds 180
            Invoke-Control $attached[0] Tray
            $buttons=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Button)
            for ($index=0;$index -lt 22;$index++) {
                Start-Sleep -Milliseconds 75
                $native=[TaskbarCheck]::FindWindowEx(0,0,'TopLevelWindowForOverflowXamlIsland',$null)
                if ([TaskbarCheck]::IsWindowVisible($native)) {throw 'Unexpected native tray popup'}
                $tiles=@($attached[0].FindAll('Descendants',$buttons) | Where-Object {$_.Current.AutomationId -like 'TrayItem-*'})
                if ($tiles.Count -gt 0 -and $index -ge 7) {break}
            }
            if (!$tiles.Count) {throw "No custom tray buttons on $screen"}
            $self=@($tiles | Where-Object { $_.Current.Name -eq 'iDock' })
            $direct=@($tiles | Where-Object { $_.Current.AutomationId -like 'TrayItem-live-*' })
            "iDock logo buttons=$($self.Count) registered callbacks=$($direct.Count) total=$($tiles.Count)"
            if ($self.Count -ne 1 -or $self[0].Current.AutomationId -notlike 'TrayItem-live-*') {throw 'Missing or duplicated iDock tray icon'}
            foreach ($tile in $tiles) {
                $hit=$tile.Current.BoundingRectangle
                if ($tile.Current.ProcessId -ne $proc.Id -or $hit.X -lt $rect.Left -or $hit.Right -gt $rect.Right -or $hit.Y -lt $rect.Bottom) {
                    throw "Invalid tray tile on $screen at $hit"
                }
            }
            "Custom tray monitor=$screen tiles=$($tiles.Count) process=iDock nativeVisible=false"
            Invoke-Control $attached[0] Dismiss
            Start-Sleep -Milliseconds 240
            Invoke-Control $dockWindow Start
            Start-Sleep -Milliseconds 920
            $dismiss=$dockWindow.FindFirst('Descendants',$match)
            if (!$dismiss) {throw "Missing start panel on $screen"}
            $start=$dismiss
            while ($start -and $start.Current.ControlType -ne [System.Windows.Automation.ControlType]::Window) {
                $start=[System.Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($start)
            }
            $startRect=$start.Current.BoundingRectangle
            $work=[TaskbarCheck]::Work($screen).Split(',')
            if ($startRect.Left -lt $rect.Left -or $startRect.Right -gt $rect.Right -or $startRect.Top -lt $rect.Bottom -or
                $startRect.Bottom -gt [int]$work[3]) {throw "Start overflow on $screen at $startRect"}
            "Loaded start panel monitor=$screen bounds=$startRect"
            $dismiss.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
            Start-Sleep -Milliseconds 210
        }
    }
    $primary=$docks | Where-Object { [TaskbarCheck]::MonitorFromWindow($_.Current.NativeWindowHandle,0) -eq $original[0].Monitor } | Select-Object -First 1
    if (!$primary) { throw 'No Dock on primary monitor' }
    if ($Mode -eq 'Maximize') {
        $sampleProcess=[Diagnostics.Process]::Start((Resolve-Path "$PSScriptRoot/bin/Release/net8.0-windows/DockChecks.exe").Path,'--latency-window')
        $condition=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$sampleProcess.Id)
        $sample=$null
        for($i=0;$i -lt 60 -and !$sample;$i++){
            Start-Sleep -Milliseconds 100
            $sampleProcess.Refresh()
            $sample=$root.FindAll('Children',$condition) | Where-Object { $_.Current.NativeWindowHandle -eq $sampleProcess.MainWindowHandle.ToInt32() -and $_.Current.NativeWindowHandle -ne 0 } | Select-Object -First 1
        }
        if (!$sample) { throw 'No fixture window' }
        $sampleWindow=$sample.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
        if ([TaskbarCheck]::GetForegroundWindow() -ne $sample.Current.NativeWindowHandle) {
            if (![TaskbarCheck]::SetForegroundWindow($sample.Current.NativeWindowHandle)) { $sample.SetFocus() }
        }
        Start-Sleep -Milliseconds 350
        $mon=[TaskbarCheck]::MonitorFromWindow($sample.Current.NativeWindowHandle,0)
        $fixtureBar=[pscustomobject]@{Work=$activeWork[$mon]}
        $normal=[TaskbarCheck]::Work($mon)
        $others=@($all | Where-Object { [TaskbarCheck]::MonitorFromWindow($_.Current.NativeWindowHandle,0) -ne $mon })
        $unaffected=@($others | ForEach-Object { (Test-Topmost $_) })
        $sampleWindow.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Maximized)
        Start-Sleep -Milliseconds 650
        $freed=[TaskbarCheck]::Work($mon)
        $trace=Get-Content (Join-Path (Split-Path $exe) "timing-$($proc.Id).log") -Raw
        "Maximize fixture monitor=$mon normal=$normal maximized=$freed expected=$($fixtureBar.Work)"
        $frame=New-Object 'TaskbarCheck+Rect'
        if ([TaskbarCheck]::DwmGetWindowAttribute($sample.Current.NativeWindowHandle,9,[ref]$frame,16) -ne 0) {throw 'Cannot measure visible window'}
        $expectedTop=[int]$freed.Split(',')[1]
        "DWM visible frame top=$($frame.t) menu bottom=$expectedTop"
        if ([Math]::Abs($frame.t-$expectedTop) -gt 1) {throw 'Maximized window overlaps the menu or leaves a gap'}
        if ([TaskbarCheck]::GetForegroundWindow() -ne $sample.Current.NativeWindowHandle) { throw 'Fixture not in foreground' }
        $fixtureDock = $docks | Where-Object { [TaskbarCheck]::MonitorFromWindow($_.Current.NativeWindowHandle,0) -eq $mon } | Select-Object -First 1
        $fixtureMenu=$all | Where-Object { $_.Current.Name -like 'iDock *' -and [TaskbarCheck]::MonitorFromWindow($_.Current.NativeWindowHandle,0) -eq $mon } | Select-Object -First 1
        if ($normal -ne $freed -or $freed -ne $fixtureBar.Work -or $trace -notmatch "overlay-maximize $mon" -or !(Test-Topmost $fixtureMenu) -or (Test-Topmost $fixtureDock)) {throw 'Maximization changed work area, left Dock visible or did not preserve menu'}
        for($k=0;$k -lt $others.Count;$k++) {
            if ((Test-Topmost $others[$k]) -ne $unaffected[$k]) {throw 'Maximization changed a different display'}
        }
        'Maximized application hid Dock and kept menu visible'
        if ($original.Count -eq 2) {
            $secondMonitor=($original | Where-Object { $_.Monitor -ne $mon }).Monitor
            foreach($step in 1,2,3,2,3,2,4,5) {
                if (![TaskbarCheck]::PostMessage($sample.Current.NativeWindowHandle,0x804E,$secondMonitor,$step)) { throw 'Peer request failed' }
                Start-Sleep -Milliseconds 620
                $focus=[TaskbarCheck]::MonitorFromWindow([TaskbarCheck]::GetForegroundWindow(),0)
                $hidden=@($docks | Where-Object { !(Test-Topmost $_) })
                "Peer step=$step focus=$focus hidden=$($hidden.Count)"
                if ($step -eq 4 -and $hidden.Count -ne 1) {
                    foreach ($dockElement in $docks) {
                        $h=$dockElement.Current.NativeWindowHandle
                        "At 620ms screen=$([TaskbarCheck]::MonitorFromWindow($h,0)) nativeTopmost=$(([TaskbarCheck]::GetWindowLongW($h,-20) -band 8) -ne 0)"
                    }
                    $settle=[Diagnostics.Stopwatch]::StartNew()
                    do {
                        Start-Sleep -Milliseconds 40
                        $hidden=@($docks | Where-Object { !(Test-Topmost $_) })
                    } while ($hidden.Count -ne 1 -and $settle.ElapsedMilliseconds -lt 1100)
                    "Additional restore delay=$($settle.ElapsedMilliseconds)ms hidden=$($hidden.Count)"
                }
                if ($step -le 3) {
                    if ($focus -ne $(if($step -eq 2){$mon}else{$secondMonitor})) { throw 'Peer focus did not switch' }
                    if ($hidden.Count -ne 2) {throw 'Switching displays revealed a covered Dock'}
                    if (@($menus|Where-Object {!(Test-Topmost $_)}).Count) {throw 'Lost maximized menu'}
                }
                if ($step -eq 4 -and ($hidden.Count -ne 1 -or [TaskbarCheck]::MonitorFromWindow($hidden[0].Current.NativeWindowHandle,0) -ne $mon)) {throw 'Restoring peer disturbed wrong display'}
            }
        }
        $sampleWindow.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Normal)
        Start-Sleep -Milliseconds 400
        "Unmaximize restored=$([TaskbarCheck]::Work($mon))"
        if ([TaskbarCheck]::Work($mon) -ne $normal) {throw 'Work area changed on restore'}
        $timingPath=Join-Path (Split-Path $exe) "timing-$($proc.Id).log"
        $beforeMin=(Get-Content $timingPath -Raw).Length
        $sampleWindow.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Minimized)
        Start-Sleep -Milliseconds 450
        if ($sampleWindow.Current.WindowVisualState -ne 'Minimized') {throw 'Fixture did not minimize'}
        [void][TaskbarCheck]::ShowWindowAsync($sample.Current.NativeWindowHandle,9)
        Start-Sleep -Milliseconds 640
        if ($sampleWindow.Current.WindowVisualState -ne 'Normal') {throw 'Fixture did not restore'}
        $targetTrace=(Get-Content $timingPath -Raw).Substring($beforeMin)
        $targets=@([regex]::Matches($targetTrace,' window-target (-?\d+)')|ForEach-Object {[int]$_.Groups[1].Value})
        "Minimize/restore queries=$([regex]::Matches($targetTrace,' window-query ').Count) destinations y=$targets"
        if ($targets.Count -lt 2) {throw 'Missing native animation destination'}
        if ([TaskbarCheck]::GetForegroundWindow() -ne $sample.Current.NativeWindowHandle) { [void][TaskbarCheck]::SetForegroundWindow($sample.Current.NativeWindowHandle) }
        if (![TaskbarCheck]::PostMessage($sample.Current.NativeWindowHandle,0x804D,$mon,0)) {throw 'Fixture fullscreen request failed'}
        Start-Sleep -Milliseconds 700
        $newTrace=Get-Content (Join-Path (Split-Path $exe) "timing-$($proc.Id).log") -Raw
        if ([TaskbarCheck]::GetForegroundWindow() -ne $sample.Current.NativeWindowHandle) {throw 'Fullscreen fixture lost focus'}
        if ($newTrace.Substring($trace.Length) -notmatch "overlay-hide $mon") {throw 'Fullscreen detection failed'}
        if ([TaskbarCheck]::Work($mon) -ne $normal) {throw 'Work area changed on fullscreen'}
        "Borderless fullscreen detected, bounds=$($sample.Current.BoundingRectangle)"
        $sampleWindow.Close()
        if (!$sampleProcess.WaitForExit(3000)) {throw 'Fixture exit failed'}
        Start-Sleep -Milliseconds 550
    }
    [TaskbarCheck]::Finish()
    "During $Mode independent samples=$([TaskbarCheck]::Samples) native-visible=$([TaskbarCheck]::Reveals)"
    if ([TaskbarCheck]::Reveals -ne 0) {throw 'Taskbar resurfaced during interaction'}
    if ($Mode -eq 'Interrupt') {
        $proc.Kill()
    } else {
        if ($Mode -eq 'GuardExit') {
            $workers=@(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($proc.Id)" | Where-Object {
                $_.ExecutablePath -eq $exe -and $_.CommandLine -match "--taskbar-guard\s+$($proc.Id)$"
            })
            if ($workers.Count -ne 1 -or $proc.HasExited) {throw 'Guard not uniquely identified'}
            $testGuard=Get-Process -Id $workers[0].ProcessId
            if ($testGuard.Path -ne $exe) {throw 'Unrelated process'}
            $testGuard.Kill()
            if (!$testGuard.WaitForExit(3000)) {throw 'Guard fixture did not exit'}
            for($i=0;$i -lt 50 -and (Get-Status $original) -ne $baseline;$i++) {Start-Sleep -Milliseconds 80}
            if ((Get-Status $original) -ne $baseline -or $proc.HasExited) {throw 'Parent failed to restore work areas or native bars'}
            "PASS parent fallback restored both work areas and taskbars"
            if (@($root.FindAll('Children',$filter) | Where-Object { $_.Current.Name -like 'iDock *' }).Count) {throw 'Menu still covers windows after guard failure'}
            'PASS no unreserved menu after guard failure'
        }
        if ($Mode -eq 'Hotkey') {
            if (![TaskbarCheck]::PostMessage($primary.Current.NativeWindowHandle,0x312,0x1D0C,0)) { throw 'Post failed' }
            $watch=[Diagnostics.Stopwatch]::StartNew()
            do {
                Start-Sleep -Milliseconds 40
            } while (@($original | Where-Object { $_.Visible -ne [TaskbarCheck]::IsWindowVisible($_.Handle) }).Count -and $watch.ElapsedMilliseconds -lt 4500)
            "Rescue ms=$($watch.ElapsedMilliseconds), $(Get-Status $original)"
            if (@($original | Where-Object { $_.Visible -ne [TaskbarCheck]::IsWindowVisible($_.Handle) }).Count) { throw 'Rescue did not restore' }
            'Rescue message restored visibility'
        }
        Invoke-Control $primary ControlCenter
        Invoke-Control $primary DockSettings
        Invoke-Control $primary Quit
    }
    if (!$proc.WaitForExit(5000)) { throw 'Dock exit timeout' }
    "Mode=$Mode ExitCode=$($proc.ExitCode)"
    if ($reveals) { throw 'Native taskbar did not stay hidden' }
    if ($Mode -ne 'Interrupt' -and $proc.ExitCode -ne 0) { throw 'Nonzero exit' }
} finally {
    [TaskbarCheck]::Finish()
    if ($proc -and !$proc.HasExited) { $proc.Kill(); [void]$proc.WaitForExit(3000) }
    if ($proc) { $proc.Dispose() }
    if ($sampleProcess) {
        if (!$sampleProcess.HasExited) { [void]$sampleProcess.CloseMainWindow(); if (!$sampleProcess.WaitForExit(2000)) { $sampleProcess.Kill() } }
        $sampleProcess.Dispose()
    }
    for($i=0;$i -lt 50;$i++) {
        Start-Sleep -Milliseconds 100
        if ((Get-Status $original) -eq $baseline -and !(Get-Process -Name iDock -ErrorAction SilentlyContinue)) { break }
    }
    $after=Get-Status $original
    "After $after"
    if ([TaskbarCheck]::Mode($original[0].Handle) -ne $originalMode) { throw 'Taskbar configuration was not restored' }
    if ($after -ne $baseline) {
        $current=@(Get-TraySnapshot)
        foreach($bar in $original) {
            if ($bar.Visible -and ($current | Where-Object { $_.Handle -eq $bar.Handle -and $_.Shell -eq $bar.Shell -and $_.Type -eq $bar.Type -and !$_.Visible })) {
                [void][TaskbarCheck]::ShowWindowAsync($bar.Handle,8)
            }
        }
        throw 'Taskbar visibility or work area did not recover automatically'
    }
    [void][TaskbarCheck]::SetThreadDpiAwarenessContext($oldDpi)
}
