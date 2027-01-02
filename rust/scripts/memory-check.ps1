param(
    [int[]]$ObserveIds,
    [switch]$ObserveRunning,
    [ValidateRange(1, 100000)][int]$Samples = 1,
    [switch]$LowMemory,
    [switch]$AllMonitors,
    [switch]$CompareCapture,
    [int]$WarmupSeconds = 5,
    [ValidateRange(1, 86400)][int]$SampleSeconds = 4
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$exe = Join-Path $root 'target\release\iDock.exe'
$chk = Join-Path $root 'target\release\idock-checks.exe'

. "$PSScriptRoot/dock-probe.ps1"
if ($ObserveIds -or $ObserveRunning) {
    if ($ObserveIds -and $ObserveRunning) { throw 'Select one observation mode' }
    $previous = $null
    for ($i = 0; $i -lt $Samples; $i++) {
        if ($i) { Start-Sleep -Seconds $SampleSeconds }
        $ids = if ($ObserveRunning) { @(Get-Process -Name iDock).Id } else { $ObserveIds }
        $row = Measure-DockGroup @(Get-DockGroupIds $ids)
        $cpu = $null
        if ($previous -and $previous.Pids -eq $row.Pids) {
            $seconds = ([DateTimeOffset]::Parse($row.Timestamp) - [DateTimeOffset]::Parse($previous.Timestamp)).TotalSeconds
            if ($seconds -gt 0 -and $row.CpuSeconds -ge $previous.CpuSeconds) {
                $cpu = [Math]::Round(100 * ($row.CpuSeconds - $previous.CpuSeconds) / ($seconds * [Environment]::ProcessorCount), 3)
            }
        }
        $row | Add-Member NoteProperty CpuPercent $cpu
        $row
        $previous = $row
    }
    return
}
if (-not (Test-Path $exe)) { throw "Build release first: cargo build --release --workspace" }
function Measure-PreviewCapture([switch]$Legacy) {
    $cliArgs = @('--preview')
    if ($Legacy) { $cliArgs += '--legacy-capture' }
    if ($LowMemory) { $cliArgs += '--low-memory' }
    if ($AllMonitors) { $cliArgs += '--all-monitors' }

    $p = Start-Process -FilePath $exe -ArgumentList $cliArgs -WindowStyle Hidden -PassThru
    try {
        Start-Sleep -Seconds $WarmupSeconds
        $p.Refresh()
        $first = @(Get-DockGroupIds @($p.Id))
        $cpu0 = (Get-Process -Id $first | Measure-Object CPU -Sum).Sum
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        Start-Sleep -Seconds $SampleSeconds
        $p.Refresh()
        $last = @(Get-DockGroupIds @($p.Id))
        $cpu1 = (Get-Process -Id $last | Measure-Object CPU -Sum).Sum
        $cpuPct = if (($first -join ',') -eq ($last -join ',')) {
            [Math]::Round((($cpu1 - $cpu0) / ($sw.Elapsed.TotalSeconds * [Environment]::ProcessorCount)) * 100.0, 3)
        } else { 'group changed' }
        $snapshot = Measure-DockGroup $last
        $snapshot | Add-Member -NotePropertyName Capture -NotePropertyValue $(if($Legacy){'Legacy'}else{'Visible'})
        $snapshot
        $wsPriv = $snapshot.WorkingSetPrivateMiB
        $ws = [Math]::Round($snapshot.WorkingSetMiB, 2)
        $priv = [Math]::Round($snapshot.PrivateCommitMiB, 2)
        $mods = @((Get-Process -Id $last).Modules | ForEach-Object { $_.ModuleName.ToLowerInvariant() })
        Write-Output ("Capture ({0}): magnification={1} d3d9={2} warp={3}" -f $snapshot.Capture, ($mods -contains 'magnification.dll'), ($mods -contains 'd3d9.dll'), ($mods -contains 'd3d10warp.dll'))
        Write-Output ("Live ({0}): WorkingSetPrivate={1}MiB WS={2}MiB PrivateCommit={3}MiB IdleCPU={4}% Threads={5} Handles={6} d3d11={7} dcomp={8} d2d1={9}" -f ($cliArgs -join ' '), $wsPriv, $ws, $priv, $cpuPct, $snapshot.Threads, $snapshot.Handles, ($mods -contains 'd3d11.dll'), ($mods -contains 'dcomp.dll'), ($mods -contains 'd2d1.dll'))
    } finally { Close-TestInstance $p }
}
$visible = @(Measure-PreviewCapture)
$visible
if ($CompareCapture) {
    $legacy = @(Measure-PreviewCapture -Legacy)
    $legacy
    if ($visible[0].TopLevelHWND -ne $legacy[0].TopLevelHWND) {
        Write-Warning 'Different window counts. Check which surfaces and sampler hosts were visible.'
    }
    Write-Output ("Visible minus legacy: WorkingSetPrivate={0:N2}MiB PrivateCommit={1:N2}MiB" -f
        ($visible[0].WorkingSetPrivateMiB - $legacy[0].WorkingSetPrivateMiB),
        ($visible[0].PrivateCommitMiB - $legacy[0].PrivateCommitMiB))
}

# Helper process zero-graphics check
$h = Start-Process -FilePath $exe -ArgumentList @('--sample=mem-check') -WindowStyle Hidden -PassThru
try {
    Start-Sleep -Milliseconds 400
    $h.Refresh()
    $hWsPriv = (Measure-DockGroup @($h.Id)).WorkingSetPrivateMiB
    $hMods = @($h.Modules | ForEach-Object { $_.ModuleName.ToLowerInvariant() })
    Write-Output ("Helper (--sample): WorkingSetPrivate={0}MiB WS={1:N2}MiB PrivateCommit={2:N2}MiB d3d11={3} d2d1={4} dwrite={5} dcomp={6}" -f $hWsPriv, ($h.WorkingSet64/1MB), ($h.PrivateMemorySize64/1MB), ($hMods -contains 'd3d11.dll'), ($hMods -contains 'd2d1.dll'), ($hMods -contains 'dwrite.dll'), ($hMods -contains 'dcomp.dll'))
} finally { Close-TestInstance $h }

# Panel-lab reclamation check
if (Test-Path $chk) {
    $labArgs = @('--panel-lab')
    if ($LowMemory) { $labArgs += '--low-memory' }
    & $chk @labArgs
    if ($LASTEXITCODE -ne 0) { throw 'panel-lab failed' }
}
