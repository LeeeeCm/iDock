param(
    [switch]$LowMemory,
    [switch]$AllMonitors,
    [int]$Runs = 3
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$exeDir = Join-Path $root 'target\release'
$exe = Join-Path $exeDir 'iDock.exe'
if (-not (Test-Path $exe)) { throw "Build release first: cargo build --release --workspace" }

$cliArgs = @('--preview', '--timing')
if ($LowMemory) { $cliArgs += '--low-memory' }
if ($AllMonitors) { $cliArgs += '--all-monitors' }

$samples = @()
for ($i = 1; $i -le $Runs; $i++) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process -FilePath $exe -ArgumentList $cliArgs -PassThru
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
    Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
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
    $sorted = $samples | Sort-Object
    $median = $sorted[[int][Math]::Floor($sorted.Count / 2)]
    Write-Output "Median firstGlassQpc=${median}ms (args: $($cliArgs -join ' '))"
}
