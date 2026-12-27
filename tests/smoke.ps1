param(
    [ValidateRange(5,180)][int]$TimeoutSeconds = 65,
    [ValidateSet('None','BeforePid','Stall')][string]$Fault = 'None',
    [switch]$Worker
)
$ErrorActionPreference = 'Stop'
if (!$Worker) {
    # No UIA calls on the supervisor thread. The child cannot start a Dock until assigned.
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.ComponentModel;
public static class SmokeJob {
    [DllImport("kernel32.dll", SetLastError=true)] static extern IntPtr CreateJobObject(IntPtr a, string name);
    [DllImport("kernel32.dll", SetLastError=true)] static extern bool SetInformationJobObject(IntPtr job, int info, byte[] data, int size);
    [DllImport("kernel32.dll", SetLastError=true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr job);
    public static IntPtr Own(IntPtr process) {
        var job = CreateJobObject(IntPtr.Zero, null);
        if (job == IntPtr.Zero) throw new Win32Exception();
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION starts with two LARGE_INTEGER time limits.
        var data = new byte[IntPtr.Size == 8 ? 144 : 112];
        BitConverter.GetBytes(0x2000).CopyTo(data, 16); // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if (!SetInformationJobObject(job, 9, data, data.Length) || !AssignProcessToJobObject(job, process)) {
            var error = new Win32Exception();
            CloseHandle(job);
            throw error;
        }
        return job;
    }
}
'@
    $start = [Diagnostics.ProcessStartInfo]::new("$PSHOME/powershell.exe", ('-NoProfile -NonInteractive -STA -File "{0}" -Worker -Fault {1}' -f $PSCommandPath,$Fault))
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $workerProcess = [Diagnostics.Process]::Start($start)
    $job = [IntPtr]::Zero
    try {
        $job = [SmokeJob]::Own($workerProcess.Handle)
        $workerProcess.StandardInput.WriteLine('assigned')
        $workerProcess.StandardInput.Close()
        if (!$workerProcess.WaitForExit($TimeoutSeconds * 1000)) {
            Write-Output "Smoke watchdog timeout after $TimeoutSeconds seconds"
            $result = 124
        } else { $result = $workerProcess.ExitCode }
    } finally {
        if ($job -ne [IntPtr]::Zero) { [void][SmokeJob]::CloseHandle($job) }
        elseif (!$workerProcess.HasExited) { $workerProcess.Kill() }
        [void]$workerProcess.WaitForExit(3000)
        $workerProcess.Dispose()
    }
    exit $result
}
if ([Console]::ReadLine() -ne 'assigned') { throw 'Missing supervisor' }
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,PresentationFramework
$exe = (Resolve-Path "$PSScriptRoot/../src/bin/Release/net8.0-windows/iDock.exe").Path
$desktop = [System.Windows.Automation.AutomationElement]::RootElement
function Find-Element($root, $scope, $property, $value) {
    $condition = [System.Windows.Automation.PropertyCondition]::new($property, $value)
    for ($i=0; $i -lt 50; $i++) {
        $element = $root.FindFirst($scope, $condition)
        if ($element) { return $element }
        Start-Sleep -Milliseconds 100
    }
    throw "Missing UI element $value"
}
function Find-Button($window, $name) {
    Find-Element $window Descendants ([System.Windows.Automation.AutomationElement]::AutomationIdProperty) $name
}
function Invoke-Button($button) {
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Find-Choice($dockId, $sampleId, $handle) {
    $filter = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $dockId)
    $item = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty, "Window-$sampleId-$handle")
    for ($i=0; $i -lt 25; $i++) {
        foreach ($root in $desktop.FindAll('Children', $filter)) {
            $entry = $root.FindFirst('Descendants',$item)
            if ($entry) { return $entry }
        }
        Start-Sleep -Milliseconds 100
    }
    throw "Missing choice $sampleId-$handle"
}
function Assert-Exited($process) {
    if (!$process.WaitForExit(4000) -or $process.ExitCode -ne 0) { throw "Exit failed $($process.Id) code=$($process.ExitCode)" }
    "Exited PID=$($process.Id) code=$($process.ExitCode)"
}
function Find-Dock($processId) {
    $filter = [System.Windows.Automation.AndCondition]::new(
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $processId),
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, 'iDock'))
    for ($n=0; $n -lt 60; $n++) {
        $candidate = $desktop.FindFirst('Children', $filter)
        if ($candidate) { return $candidate }
        Start-Sleep -Milliseconds 100
    }
    throw "Missing iDock window for $processId"
}
function Exit-Dock($window) {
    Invoke-Button (Find-Button $window ControlCenter)
    if ($mode -eq '--preview') { Invoke-Button (Find-Button $window DockSettings) }
    Invoke-Button (Find-Button $window Quit)
}
foreach ($mode in @('--preview', '--probe --timing --reduce-motion')) {
    $initialArea = [System.Windows.SystemParameters]::WorkArea
    $dock = [Diagnostics.Process]::Start($exe, $mode)
    $child = $null
    $other = $null
    try {
        $window = Find-Dock $dock.Id
        $bounds = $window.Current.BoundingRectangle
        $area = [System.Windows.SystemParameters]::WorkArea
        $log = Join-Path (Split-Path $exe) "timing-$($dock.Id).log"
        "Dock PID=$($dock.Id) mode=$mode title=$($window.Current.Name) bounds(px)=$bounds workArea(DIP)=$area"
        if ($window.Current.Name -ne 'iDock' -or $window.Current.IsOffscreen) { throw 'Dock not visible' }
        if ($mode -like '--probe*' -and $window.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Current.IsTopmost) { throw 'Probe unexpectedly topmost' }
        foreach ($id in 'Start','Launchpad','Files','ControlCenter') {
            $button = Find-Button $window $id
            if (!$button.Current.IsEnabled -or !$button.Current.Name -or $button.Current.IsOffscreen) { throw "Invalid button $id" }
            "$id $($button.Current.Name)"
        }
        if ($mode -like '--probe*') {
            Invoke-Button (Find-Button $window Launchpad)
            Invoke-Button (Find-Button $window AppsTab)
            foreach ($id in 'PickFiles','PickNotes','PickCalculator') { $null = Find-Button $window $id }
            Invoke-Button (Find-Button $window Cancel)
            Start-Sleep -Milliseconds 200
            Invoke-Button (Find-Button $window Launchpad)
            Invoke-Button (Find-Button $window AppsTab)
            Invoke-Button (Find-Button $window PickSample)
            $wait = [Diagnostics.Stopwatch]::StartNew()
            do {
                if ($dock.HasExited) { throw 'Probe exited during startup' }
                Start-Sleep -Milliseconds 60
                $trace = Get-Content $log -Raw
            } while ($trace -notmatch '(?s)started \d+.*draw-recorded' -and $wait.ElapsedMilliseconds -lt 10000)
            "Start event wait ms=$($wait.ElapsedMilliseconds)"
            $trace
            if ($Fault -eq 'BeforePid') { throw 'Injected failure before PID resolution' }
            if ($Fault -eq 'Stall') { Start-Sleep -Seconds 240 }
            if ($trace -notmatch 'started (\d+)') { throw 'No start event' }
            $candidate = Get-Process -Id $Matches[1]
            if ($candidate.Path -ne $exe) { throw 'Unexpected executable' }
            $child = $candidate
            $null = $child.Handle
            $sample = Find-Element $desktop Children ([System.Windows.Automation.AutomationElement]::ProcessIdProperty) $child.Id
            "Sample PID=$($child.Id) title=$($sample.Current.Name)"
            if ($sample.Current.IsOffscreen -or $trace -notmatch '(?s)static .*input-click .*state .*draw-begin .*draw-recorded ') { throw 'Missing render or sample' }
            Start-Sleep -Milliseconds 500
            if ((Get-Content $log -Raw) -ne $trace) { throw 'Unexpected idle events' }
            $pattern = $sample.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
            $pattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Minimized)
            Start-Sleep -Milliseconds 300
            if ($pattern.Current.WindowVisualState -ne 'Minimized') { throw 'Sample not minimized' }
            Invoke-Button (Find-Button $window Sample)
            Start-Sleep -Milliseconds 800
            $events = Get-Content $log -Raw
            $starts = [regex]::Matches($events,'started (\d+)')
            "after second click starts=$($starts.Count) state=$($pattern.Current.WindowVisualState)"
            if ($starts.Count -ne 1 -or $pattern.Current.WindowVisualState -ne 'Normal') { throw 'Duplicate launch or failed restore' }
            if ($events -notmatch ' (Active|Denied) ') { throw 'Missing foreground outcome' }
            "Foreground=$($Matches[1])"
            $other = [Diagnostics.Process]::Start($exe, "--sample=$($dock.Id)")
            $second = Find-Element $desktop Children ([System.Windows.Automation.AutomationElement]::ProcessIdProperty) $other.Id
            $handle = $second.Current.NativeWindowHandle
            $secondPattern = $second.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
            $secondPattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Minimized)
            Start-Sleep -Milliseconds 250
            Invoke-Button (Find-Button $window Sample)
            $null = Find-Choice $dock.Id $child.Id $sample.Current.NativeWindowHandle
            Invoke-Button (Find-Choice $dock.Id $other.Id $handle)
            Start-Sleep -Milliseconds 600
            if ($secondPattern.Current.WindowVisualState -ne 'Normal') { throw 'Choice did not restore second sample' }
            "Selected PID=$($other.Id) restored"
            Invoke-Button (Find-Button $window Sample)
            $stale = Find-Choice $dock.Id $other.Id $handle
            $secondPattern.Close()
            Assert-Exited $other
            Invoke-Button $stale
            Start-Sleep -Milliseconds 400
            $events = Get-Content $log -Raw
            if ($events -notmatch ' Stale ' -or [regex]::Matches($events,'started (\d+)').Count -ne 1) { throw 'Stale selection retried' }
            'Stale selection rejected, no duplicate launch'
        } else {
            if (Test-Path $log) { throw 'Unexpected trace in preview mode' }
            Invoke-Button (Find-Button $window Launchpad)
            $null = Find-Button $window DesktopTab
            Invoke-Button (Find-Button $window Cancel)
            Invoke-Button (Find-Button $window ControlCenter)
            Invoke-Button (Find-Button $window DockSettings)
            Start-Sleep -Milliseconds 250
            foreach ($edge in 'AtLeft','AtTop','AtRight','AtBottom') {
                Invoke-Button (Find-Button $window $edge)
                Start-Sleep -Milliseconds 250
                if ([System.Windows.SystemParameters]::WorkArea -ne $initialArea) { throw "Edge changed work area $edge" }
                $startBounds = (Find-Button $window Start).Current.BoundingRectangle
                $centerBounds = (Find-Button $window ControlCenter).Current.BoundingRectangle
                $vertical = $edge -in 'AtLeft','AtRight'
                if ($vertical -and $centerBounds.Y -le $startBounds.Y) { throw "Invalid vertical orientation $edge" }
                if (!$vertical -and $centerBounds.X -le $startBounds.X) { throw "Invalid horizontal orientation $edge" }
            }
            'All four positions kept original area'
            Invoke-Button (Find-Button $window Behavior)
            Start-Sleep -Milliseconds 260
            foreach($id in 'AutoDock','MaximizeHide','AllowFullscreen','RunningDots','Recents','WindowsMode'){
                $setting=(Find-Button $window $id).GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
                $oldValue=$setting.Current.ToggleState
                $setting.Toggle()
                if ($setting.Current.ToggleState -eq $oldValue) {throw "Toggle failed $id"}
                $setting.Toggle()
            }
            foreach($id in 'AlwaysHide','NeverHide','DesktopOnly','FullOnly'){
                Invoke-Button (Find-Button $window $id)
                Start-Sleep -Milliseconds 100
                if (!(Find-Button $window $id).Current.ItemStatus) {throw "Missing selected state $id"}
            }
            Invoke-Button (Find-Button $window Behavior)
            'Independent Dock and menu controls OK'
            foreach ($id in 'SizeSlider','RoundSlider','LensSlider') {
                $element=Find-Button $window $id
                $range=$element.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern)
                if (!$element.Current.Name -or $range.Current.IsReadOnly) { throw "Slider not accessible $id" }
                $original=$range.Current.Value
                $range.SetValue($range.Current.Minimum)
                Start-Sleep -Milliseconds 120
                if ([System.Windows.SystemParameters]::WorkArea -ne $initialArea) { throw "Slider changed work area $id" }
                if ($range.Current.Value -ne $range.Current.Minimum) { throw "Minimum failed $id" }
                $range.SetValue($original)
            }
            'Accessible slider ranges OK'
            foreach ($style in 'Frost','Black','ClearLook','Mist','Graphite','FollowTheme','Liquid') {
                Invoke-Button (Find-Button $window $style)
                Start-Sleep -Milliseconds 300
                if ($dock.HasExited) { throw "Crashed on theme $style" }
            }
            $toggle = (Find-Button $window MenuSwitch).GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern)
            $toggle.Toggle()
            Start-Sleep -Milliseconds 250
            if ([System.Windows.SystemParameters]::WorkArea -ne $initialArea) { throw 'Menu toggle changed work area' }
            $toggle.Toggle()
            Start-Sleep -Milliseconds 250
            $filter = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty, $dock.Id)
            $bars = @($desktop.FindAll('Children',$filter) | Where-Object { $_.Current.Name -like 'iDock *' })
            if ($bars.Count -ne 1) { throw "Preview menu count=$($bars.Count)" }
            foreach ($id in 'Home','Current','Windows','Tray','Clock','Center') { $null = Find-Button $bars[0] $id }
            if ([System.Windows.SystemParameters]::WorkArea -ne $initialArea) { throw 'Menu changed work area' }
            "Preview themes and menu OK bounds=$($bars[0].Current.BoundingRectangle)"
            Invoke-Button (Find-Button $window CloseSettings)
            Start-Sleep -Milliseconds 220
            foreach($id in 'Start','Center','Network','Volume','Clock','Tray','Desktop','Search') {
                if ($id -eq 'Start') { Invoke-Button (Find-Button $window Start) }
                else { Invoke-Button (Find-Button $bars[0] $id) }
                if ($id -eq 'Desktop') {
                    $picker=Find-Button $window Results
                    Start-Sleep -Milliseconds 420
                    $bounds=$picker.Current.BoundingRectangle
                    if ($bounds.Width -lt 500 -or $bounds.Height -lt 360) {throw "Desktop overlay too small $bounds"}
                    if ([System.Windows.SystemParameters]::WorkArea -ne $initialArea) {throw 'Desktop changed work area'}
                    Invoke-Button (Find-Button $window Cancel)
                    Start-Sleep -Milliseconds 220
                    continue
                }
                $panel=$null
                $match=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty, 'Dismiss')
                for($i=0;$i -lt 36 -and !$panel;$i++) {
                    Start-Sleep -Milliseconds 85
                    foreach ($candidate in $desktop.FindAll('Children',$filter)) {
                        $close=$candidate.FindFirst('Descendants',$match)
                        if ($close) {
                            $panel=[System.Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($close)
                            while ($panel -and $panel.Current.ControlType -ne [System.Windows.Automation.ControlType]::Window) {
                                $panel=[System.Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($panel)
                            }
                            if ($panel) { break }
                        }
                    }
                }
                if (!$panel) {throw "Missing detached panel $id"}
                Start-Sleep -Milliseconds 220
                $panelBounds=$panel.Current.BoundingRectangle
                if ($panelBounds.Top -lt $bars[0].Current.BoundingRectangle.Bottom-1 -or $panelBounds.Width -lt 100) {throw "Panel placement $id $panelBounds"}
                if ($id -eq 'Start' -and $panelBounds.Bottom -gt $centerBounds.Y) {throw 'Start panel covered bottom Dock'}
                if ([System.Windows.SystemParameters]::WorkArea -ne $initialArea) {throw "Panel changed work area $id"}
                "Panel $id bounds=$panelBounds"
                Invoke-Button (Find-Button $panel Dismiss)
                Start-Sleep -Milliseconds 200
            }
        }
        Exit-Dock $window
        Assert-Exited $dock
        if ($child) {
            if ((Get-Content $log -Raw) -notmatch ' exit ') { throw 'Missing exit event' }
            if ($child.HasExited) { throw 'Dock terminated launched app' }
            $sample.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Close()
            Assert-Exited $child
        }
    } finally {
        foreach ($p in @($dock,$child,$other)) {
            if ($p -and !$p.HasExited) { $p.Kill(); $p.WaitForExit() }
            if ($p) { $p.Dispose() }
        }
    }
}

$interrupted = [Diagnostics.Process]::Start($exe, '--probe --timing')
try {
    $null = Find-Element $desktop Children ([System.Windows.Automation.AutomationElement]::ProcessIdProperty) $interrupted.Id
    $interrupted.Kill()
    if (!$interrupted.WaitForExit(4000)) { throw 'Interruption failed' }
    $path = Join-Path (Split-Path $exe) "timing-$($interrupted.Id).log"
    [IO.File]::Open($path, 'Open', 'Read', 'None').Dispose()
    "Interrupted PID=$($interrupted.Id) code=$($interrupted.ExitCode) trace unlocked"
} finally {
    if (!$interrupted.HasExited) { $interrupted.Kill() }
    $interrupted.Dispose()
}

$restart = [Diagnostics.Process]::Start($exe, '--probe')
try {
    $window = Find-Element $desktop Children ([System.Windows.Automation.AutomationElement]::ProcessIdProperty) $restart.Id
    "Restarted PID=$($restart.Id)"
    Exit-Dock $window
    Assert-Exited $restart
} finally {
    if (!$restart.HasExited) { $restart.Kill() }
    $restart.Dispose()
}
