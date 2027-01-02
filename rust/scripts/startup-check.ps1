param(
    [switch]$LowMemory,
    [switch]$AllMonitors,
    [ValidateRange(1, 1000)][int]$Runs = 3
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$exeDir = Join-Path $root 'target\release'
$exe = Join-Path $exeDir 'iDock.exe'
if (-not (Test-Path $exe)) { throw "Build release first: cargo build --release --workspace" }

. "$PSScriptRoot/dock-probe.ps1"
$cliArgs = @('--preview', '--timing')
if ($LowMemory) { $cliArgs += '--low-memory' }
if ($AllMonitors) { $cliArgs += '--all-monitors' }

$samples = @()
for ($i = 1; $i -le $Runs; $i++) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process -FilePath $exe -ArgumentList $cliArgs -PassThru
    try {
        $log = Join-Path $exeDir ("timing-" + $p.Id + ".log")
        $wallMs = $null
        $deadline = [DateTime]::UtcNow.AddSeconds(6)
        while ([DateTime]::UtcNow -lt $deadline -and -not $p.HasExited) {
            if (Test-Path $log) {
                $txt = Get-Content $log -Raw -ErrorAction SilentlyContinue
                if ($txt -match 'live-frame') { $wallMs = $sw.ElapsedMilliseconds; break }
            }
            Start-Sleep -Milliseconds 10
        }
        Start-Sleep -Milliseconds 250
    } finally { Close-TestInstance $p }
    Start-Sleep -Milliseconds 200

    $qpcMs = $null
    if (Test-Path $log) {
        $lines = Get-Content $log
        $freq = 10000000.0; $t0 = $null; $tg = $null
        foreach ($l in $lines) {
            $sp = $l -split '\s+'
            if ($sp[1] -eq 'frequency') { $freq = [double]$sp[2]; $t0 = [double]$sp[0] }
            if ($sp[1] -eq 'live-frame' -and $null -eq $tg) { $tg = [double]$sp[0] }
        }
        if ($t0 -and $tg) { $qpcMs = [Math]::Round(($tg - $t0) * 1000.0 / $freq, 1) }
        Remove-Item $log -Force -ErrorAction SilentlyContinue
    }
    Write-Output "Run ${i}: firstGlassQpc=${qpcMs}ms wall=${wallMs}ms"
    if ($null -ne $qpcMs) { $samples += $qpcMs }
}
if ($samples.Count -gt 0) {
    $sorted = @($samples | Sort-Object)
    $median = ($sorted[[Math]::Floor(($samples.Count - 1) / 2)] + $sorted[[Math]::Floor($samples.Count / 2)]) / 2
    $p95 = $sorted[[Math]::Ceiling($samples.Count * 0.95) - 1]
    Write-Output "Median firstGlassQpc=${median}ms min=$($sorted[0])ms max=$($sorted[-1])ms p95=${p95}ms success=$($samples.Count)/$Runs (args: $($cliArgs -join ' '))"
}
if ($samples.Count -ne $Runs) { throw "Missing live-frame: $($samples.Count)/$Runs" }
