# Interactive replacement benchmark. Run with iDock closed on an idle desktop.
param([string]$Build='dist/iDock',[int]$Runs=1,[ValidateRange(0,600)][int]$ExtraIdleSeconds=0,[switch]$LowMemory,[switch]$Gpu)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework,UIAutomationClient,UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class MemoryDisplay {
    static System.Threading.Thread watch;
    static volatile bool stop;
    public static long Peak;
    public static int Samples;
    // Include invocation, transitions and close intervals skipped by the
    // phase summaries. Keep all counter reads outside the product.
    public static void Start(int main, int guard) {
        stop=false;
        Peak=0;
        Samples=0;
        watch=new System.Threading.Thread(delegate() {
            try {
                using (var a=System.Diagnostics.Process.GetProcessById(main))
                using (var b=System.Diagnostics.Process.GetProcessById(guard)) {
                    while (!stop) {
                        a.Refresh();
                        b.Refresh();
                        Peak=Math.Max(Peak,a.PrivateMemorySize64+b.PrivateMemorySize64);
                        Samples++;
                        System.Threading.Thread.Sleep(25);
                    }
                }
            } catch (InvalidOperationException) { } catch (ArgumentException) { }
        });
        watch.IsBackground=true;
        watch.Start();
    }
    public static void Stop() {
        stop=true;
        if (watch!=null) watch.Join();
        watch=null;
    }
    [StructLayout(LayoutKind.Sequential)]public struct Rect{public int Left,Top,Right,Bottom;}
    [DllImport("user32")]public static extern bool GetWindowRect(IntPtr h,out Rect area);
    [DllImport("user32")]public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
    [DllImport("kernel32")]public static extern bool GetExitCodeProcess(IntPtr handle,out uint code);
}
'@
[void][MemoryDisplay]::SetThreadDpiAwarenessContext(-4)
$root=[System.Windows.Automation.AutomationElement]::RootElement
$dir=(Resolve-Path $Build).Path
$exe=Join-Path $dir 'iDock.exe'
function Invoke-LocalControl($owner,$name) {
    $match=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::AutomationIdProperty,$name)
    $control=$owner.FindFirst('Descendants',$match)
    if (!$control) {throw "No $name control"}
    $control.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Measure-Usage([string]$stage,[int]$ms,[IntPtr]$dockHandle=0) {
    $timer=[Diagnostics.Stopwatch]::StartNew()
    $rows=[Collections.Generic.List[double]]::new()
    $main.Refresh()
    $guard.Refresh()
    $cpu0=$main.TotalProcessorTime.TotalMilliseconds+$guard.TotalProcessorTime.TotalMilliseconds
    do {
        Start-Sleep -Milliseconds 60
        $main.Refresh()
        $guard.Refresh()
        if ($main.HasExited -or $guard.HasExited) {throw 'Lost iDock or guard'}
        $rows.Add(($main.PrivateMemorySize64+$guard.PrivateMemorySize64)/1MB)
    } while ($timer.ElapsedMilliseconds -lt $ms)
    $cpu=($main.TotalProcessorTime.TotalMilliseconds+$guard.TotalProcessorTime.TotalMilliseconds-$cpu0)*100/$timer.ElapsedMilliseconds/[Environment]::ProcessorCount
    $rows.Sort()
    if ($Gpu) {
        $sum=0
        foreach ($counter in $gpuCounters){$sum+=$counter.RawValue}
        "graphics=$stage gpuCommitMiB=$([math]::Round($sum/1MB,1)) mainWorkingSetMiB=$([math]::Round($main.WorkingSet64/1MB,1))"
    }
    if ($dockHandle -ne [IntPtr]::Zero) {
        $rect=[MemoryDisplay+Rect]::new()
        if (![MemoryDisplay]::GetWindowRect($dockHandle,[ref]$rect)){throw 'Lost settings window'}
        $width=$rect.Right-$rect.Left
        $height=$rect.Bottom-$rect.Top
        "host=$stage width=$width height=$height pixels=$($width*$height)"
    }
    'run={0} phase={1} main={2:F1} guard={3:F1} end={4:F1} median={5:F1} peak={6:F1} cpu={7:F3} handles={8}' -f $run,$stage,($main.PrivateMemorySize64/1MB),($guard.PrivateMemorySize64/1MB),(($main.PrivateMemorySize64+$guard.PrivateMemorySize64)/1MB),$rows[[int][math]::Floor($rows.Count/2)],$rows[$rows.Count-1],$cpu,($main.HandleCount+$guard.HandleCount)
}
"hash=$((Get-FileHash -LiteralPath (Join-Path $dir 'iDock.dll')).Hash) units=MiB(private) cpu=machinePercent"
for ($run=1;$run -le $Runs;$run++) {
    if(Get-Process -Name iDock -ErrorAction SilentlyContinue) {throw 'Close iDock first'}
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $arguments='--replace --timing'
    if ($LowMemory) { $arguments+=' --low-memory' }
    $main=[Diagnostics.Process]::Start($exe,$arguments)
    $guard=$null
    $gpuCounters=@()
    try {
        $log=Join-Path $dir "timing-$($main.Id).log"
        $ready=$false
        do {
            Start-Sleep -Milliseconds 30
            if ($main.HasExited -or $clock.ElapsedMilliseconds -gt 15000){throw 'No first glass frame'}
            if([IO.File]::Exists($log)){
                $stream=[IO.File]::Open($log,'Open','Read','ReadWrite')
                $reader=[IO.StreamReader]::new($stream)
                try {$ready=$reader.ReadToEnd() -match ' live-frame '}finally{$reader.Dispose()}
            }
        } until ($ready)
        "run=$run firstGlassMs=$($clock.ElapsedMilliseconds)"
        $guard=Get-Process -Name iDock | Where-Object {$_.Id -ne $main.Id -and $_.Path -eq $exe} | Select-Object -First 1
        if(!$guard){throw 'Missing guard'}
        # Preserve the handle while the process is alive. Get-Process did not
        # launch the guard, so ExitCode can otherwise be null after it exits.
        $guardHandle=$guard.Handle
        Start-Sleep -Milliseconds 1800
        if ($Gpu) {
            $category=[Diagnostics.PerformanceCounterCategory]::new('GPU Process Memory')
            $gpuCounters=@(foreach($key in $category.GetInstanceNames()){
                if ($key -like "pid_$($main.Id)_*"){
                    [Diagnostics.PerformanceCounter]::new('GPU Process Memory','Total Committed',$key,$true)
                }
            })
            "activeGpuInstances=$($gpuCounters.Count)"
        }
        [MemoryDisplay]::Start($main.Id,$guard.Id)
        Measure-Usage 'idle' 3600
        $filter=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$main.Id)
        $windows=$root.FindAll('Children',$filter)
        $bars=@($windows | Where-Object {$_.Current.Name -like 'iDock *'} | Sort-Object {$_.Current.BoundingRectangle.Left})
        $docks=@($windows | Where-Object {$_.Current.Name -eq 'iDock'} | Sort-Object {$_.Current.BoundingRectangle.Left})
        if (!$bars.Count -or $bars.Count -ne $docks.Count) {throw 'Incomplete display pairs'}
        for ($i=0;$i -lt $bars.Count;$i++) {
            foreach ($page in 'Center','Clock','Tray') {
                Invoke-LocalControl $bars[$i] $page
                Measure-Usage "$i-$page" 620
                Invoke-LocalControl $bars[$i] Dismiss
                Start-Sleep -Milliseconds 260
            }
            Invoke-LocalControl $docks[$i] ControlCenter
            Invoke-LocalControl $docks[$i] DockSettings
            Measure-Usage "$i-Settings" 850 $docks[$i].Current.NativeWindowHandle
            Invoke-LocalControl $docks[$i] CloseSettings
            # Let the previous screen finish its auto-hide grace interval and
            # retreat before activating a panel on another screen.
            Start-Sleep -Milliseconds 900
        }
        Measure-Usage 'settle' 3000
        Measure-Usage 'rest' 5500
        if ($ExtraIdleSeconds) {Measure-Usage 'extended' ($ExtraIdleSeconds*1000)}
        [MemoryDisplay]::Stop()
        if (![MemoryDisplay]::Samples) {throw 'No continuous memory samples'}
        'run={0} samples={1} continuousPeakMiB={2:F1}' -f $run,[MemoryDisplay]::Samples,([MemoryDisplay]::Peak/1MB)
        Invoke-LocalControl $docks[0] ControlCenter
        Invoke-LocalControl $docks[0] DockSettings
        Start-Sleep -Milliseconds 310
        Invoke-LocalControl $docks[0] Quit
        if (!$main.WaitForExit(5000) -or $main.ExitCode -ne 0) { throw 'Failed normal exit' }
        $trace=Get-Content -LiteralPath $log
        $trace | Select-String ' (sample-buffers|sample-pixels|managed-allocated|software-composition) ' | ForEach-Object { $_.Line }
        $textures=@($trace | Select-String ' glass-bitmap ')
        if ($textures.Count) { "displayBitmaps=$($textures.Count)" }
    } finally {
        [MemoryDisplay]::Stop()
        foreach ($counter in $gpuCounters){$counter.Dispose()}
        if (!$main.HasExited) { $main.Kill(); [void]$main.WaitForExit(3000) }
        $main.Dispose()
        if ($guard) {
            try {
                [uint32]$code=0
                if (!$guard.WaitForExit(5000) -or ![MemoryDisplay]::GetExitCodeProcess($guardHandle,[ref]$code) -or $code -ne 0) {
                    throw "Guard exit verification failed (code=$code)"
                }
                "run=$run guardExit=$code"
            } finally { $guard.Dispose() }
        }
        Start-Sleep -Milliseconds 900
    }
}
