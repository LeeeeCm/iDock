param(
    [switch]$LowMemory,
    [switch]$AllMonitors,
    [int]$WarmupSeconds = 5,
    [int]$SampleSeconds = 4
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$exe = Join-Path $root 'target\release\iDock.exe'
$chk = Join-Path $root 'target\release\idock-checks.exe'
if (-not (Test-Path $exe)) { throw "Build release first: cargo build --release --workspace" }

function Get-PrivateWorkingSetMiB([int]$TargetPid, [string]$ProcName) {
    try {
        $c = Get-Counter "\Process($ProcName*)\Working Set - Private" -ErrorAction SilentlyContinue
        foreach ($s in $c.CounterSamples) {
            $pidPath = $s.Path -replace 'Working Set - Private', 'ID Process'
            $pidVal = (Get-Counter $pidPath -ErrorAction SilentlyContinue).CounterSamples[0].CookedValue
            if ([int]$pidVal -eq $TargetPid) { return [Math]::Round($s.CookedValue / 1MB, 2) }
        }
    } catch {}
    return $null
}

$cliArgs = @('--preview')
if ($LowMemory) { $cliArgs += '--low-memory' }
if ($AllMonitors) { $cliArgs += '--all-monitors' }

$p = Start-Process -FilePath $exe -ArgumentList $cliArgs -PassThru
Start-Sleep -Seconds $WarmupSeconds
$p.Refresh()
$cpu0 = $p.TotalProcessorTime.TotalMilliseconds
$sw = [System.Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Seconds $SampleSeconds
$p.Refresh()
$cpu1 = $p.TotalProcessorTime.TotalMilliseconds
$cpuPct = [Math]::Round((($cpu1 - $cpu0) / ($sw.ElapsedMilliseconds * [Environment]::ProcessorCount)) * 100.0, 3)
$wsPriv = Get-PrivateWorkingSetMiB $p.Id $p.ProcessName
$ws = [Math]::Round($p.WorkingSet64 / 1MB, 2)
$priv = [Math]::Round($p.PrivateMemorySize64 / 1MB, 2)
$mods = @($p.Modules | ForEach-Object { $_.ModuleName.ToLowerInvariant() })
Write-Output ("Live ({0}): WorkingSetPrivate={1}MiB WS={2}MiB PrivateCommit={3}MiB IdleCPU={4}% Threads={5} Handles={6} d3d11={7} dcomp={8} d2d1={9}" -f ($cliArgs -join ' '), $wsPriv, $ws, $priv, $cpuPct, $p.Threads.Count, $p.HandleCount, ($mods -contains 'd3d11.dll'), ($mods -contains 'dcomp.dll'), ($mods -contains 'd2d1.dll'))
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue

# Helper process zero-graphics check
$h = Start-Process -FilePath $exe -ArgumentList @('--sample=mem-check') -PassThru
Start-Sleep -Milliseconds 400
$h.Refresh()
$hWsPriv = Get-PrivateWorkingSetMiB $h.Id $h.ProcessName
$hMods = @($h.Modules | ForEach-Object { $_.ModuleName.ToLowerInvariant() })
Write-Output ("Helper (--sample): WorkingSetPrivate={0}MiB WS={1:N2}MiB PrivateCommit={2:N2}MiB d3d11={3} d2d1={4} dwrite={5} dcomp={6}" -f $hWsPriv, ($h.WorkingSet64/1MB), ($h.PrivateMemorySize64/1MB), ($hMods -contains 'd3d11.dll'), ($hMods -contains 'd2d1.dll'), ($hMods -contains 'dwrite.dll'), ($hMods -contains 'dcomp.dll'))
Stop-Process -Id $h.Id -Force -ErrorAction SilentlyContinue

# Panel-lab reclamation check
if (Test-Path $chk) {
    $labArgs = @('--panel-lab')
    if ($LowMemory) { $labArgs += '--low-memory' }
    & $chk @labArgs
    if ($LASTEXITCODE -ne 0) { throw 'panel-lab failed' }
}
