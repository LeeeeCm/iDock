param([string]$Build='src/bin/Release/net8.0-windows',[int]$Runs=3)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName PresentationFramework,UIAutomationClient,UIAutomationTypes
$root=[System.Windows.Automation.AutomationElement]::RootElement
$dir=New-Item -ItemType Directory -Path (Join-Path "$PSScriptRoot/../.artifacts" ('startup-'+[Guid]::NewGuid().ToString('N')))
foreach ($file in 'iDock.exe','iDock.dll','IDock.Controls.dll','iDock.deps.json','iDock.runtimeconfig.json'){
    Copy-Item -LiteralPath (Join-Path $Build $file) -Destination $dir
}
"hash=$((Get-FileHash (Join-Path $dir 'iDock.dll')).Hash)"
for($i=0;$i -lt $Runs;$i++){
    $start=[Diagnostics.Stopwatch]::StartNew()
    $proc=[Diagnostics.Process]::Start((Join-Path $dir 'iDock.exe'),'--preview --timing')
    try {
        $log=Join-Path $dir "timing-$($proc.Id).log"
        $filter=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$proc.Id)
        $ready=$false
        do {
            Start-Sleep -Milliseconds 15
            if ($proc.HasExited -or $start.ElapsedMilliseconds -gt 13000) { throw 'No first glass frame' }
            if ([IO.File]::Exists($log)) {
                $file=[IO.File]::Open($log,'Open','Read','ReadWrite')
                $reader=[IO.StreamReader]::new($file)
                try { $ready=$reader.ReadToEnd() -match ' live-frame ' }finally{ $reader.Dispose() }
            }
        } until ($ready)
        $first=$start.ElapsedMilliseconds
        $dock=$root.FindAll('Children',$filter) | Where-Object { $_.Current.Name -eq 'iDock' } | Select-Object -First 1
        if(!$dock){throw 'No Dock'}
        Start-Sleep -Milliseconds 1800
        $proc.Refresh()
        $cpu=$proc.TotalProcessorTime.TotalMilliseconds
        $wait=[Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Milliseconds 2500
        $proc.Refresh()
        $used=[math]::Round(($proc.TotalProcessorTime.TotalMilliseconds-$cpu)*100/($wait.ElapsedMilliseconds*[Environment]::ProcessorCount),3)
        "run=$i firstGlassMs=$first machineCpuPercent=$used privateMiB=$([math]::Round($proc.PrivateMemorySize64/1MB,1))"
        $dock.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Close()
        if (!$proc.WaitForExit(4000) -or $proc.ExitCode -ne 0) {throw 'Preview failed to close'}
    }finally{
        if(!$proc.HasExited){$proc.Kill();[void]$proc.WaitForExit(2000)}
        $proc.Dispose()
    }
}
