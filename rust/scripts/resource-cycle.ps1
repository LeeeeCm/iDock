param(
    [ValidateSet(2,12,100)][int]$Cycles=2,
    [switch]$LowMemory,
    [switch]$Passive,
    [switch]$Covered
)
$ErrorActionPreference='Stop'
$originalPassive=$env:IDOCK_TEST_PASSIVE
$originalCovered=$env:IDOCK_TEST_COVERED
$originalCycles=$env:IDOCK_LAB_CYCLES
$originalSoftware=$env:IDOCK_TEST_SOFTWARE
function Get-Distribution([string]$Name,[double[]]$Values) {
    if (-not $Values.Count) { throw "Missing samples: $Name" }
    $ordered=@($Values | Sort-Object)
    $n=$ordered.Count
    [pscustomobject]@{
        Metric=$Name
        Samples=$n
        Min=$ordered[0]
        Median=($ordered[[Math]::Floor(($n-1)/2)] + $ordered[[Math]::Floor($n/2)])/2
        P95=$ordered[[Math]::Ceiling($n*0.95)-1]
        Max=$ordered[-1]
        Last=$Values[-1]
    }
}
Push-Location "$PSScriptRoot/.."
try {
    $env:IDOCK_TEST_PASSIVE=if ($Passive -or $Covered) { "1" } else { $null }
    $env:IDOCK_TEST_COVERED=if ($Covered) { "1" } else { $null }
    if ($LowMemory) { $env:IDOCK_TEST_SOFTWARE='1' } else { $env:IDOCK_TEST_SOFTWARE=$null }
    $env:IDOCK_LAB_CYCLES="$Cycles"
    $observed=@()
    $deltas=@{}
    $stats=@()
    $watch=[Diagnostics.Stopwatch]::StartNew()
    & cargo test --release --offline -p idock-ui live_resource_cycle -- --ignored --nocapture | ForEach-Object {
        if ($_ -match '^cycle=(\d+) elapsed_ms=(\d+) commit=([0-9.]+) handles=(\d+) gdi=(\d+) user=(\d+) glass_bytes=(\d+).*surface_chains=(\d+) bitmaps=(\d+) bitmap_bytes=(\d+)') {
            $observed += [pscustomobject]@{ Cycle=[int]$Matches[1]; Elapsed=[int]$Matches[2]; Commit=[double]$Matches[3]
                Handles=[int]$Matches[4]; GDI=[int]$Matches[5]; USER=[int]$Matches[6]; Glass=[int]$Matches[7]
                Chains=[int]$Matches[8]; Bitmaps=[int]$Matches[9]; BitmapBytes=[int]$Matches[10] }
        } elseif ($_ -match '^post_(\w+)_delta=([+-]?[0-9.]+)') {
            $deltas[$Matches[1]]=[double]$Matches[2]
            Write-Host $_
        } elseif ($_ -match '^seconds=') {
            $stats += $_
        } else { Write-Host $_ }
    }
    if ($LASTEXITCODE -or $observed.Count -lt $Cycles+2 -or !$deltas.ContainsKey('500ms')) { throw 'Incomplete resource cycle' }
    if ($Cycles -ge 12 -and (!$deltas.ContainsKey('15s') -or !$deltas.ContainsKey('60s'))) { throw 'Missing cooldown' }
    $data=$observed[1..$Cycles]
    $times=foreach ($i in 1..$Cycles) {
        if ($observed[$i].Cycle -ne $i) { throw "Missing cycle $i" }
        $observed[$i].Elapsed-$observed[$i-1].Elapsed
    }
    Write-Host "cycles=$Cycles/$Cycles errors=0 total_seconds=$($watch.Elapsed.TotalSeconds) software=$LowMemory"
    Write-Host $stats[1]
    Write-Host $stats[$Cycles]
    Write-Host $stats[-1]
    $observed[0,-1] | Format-Table -AutoSize
    $summary=@(
        Get-Distribution CycleMs $times
        foreach ($metric in 'Commit','Handles','GDI','USER','Glass','Chains','Bitmaps','BitmapBytes') {
            Get-Distribution $metric $data.$metric
        }
    )
    $summary | Format-Table -AutoSize
    if (($Cycles -eq 100 -and $deltas['500ms'] -gt 5) -or ($Cycles -eq 12 -and $deltas['500ms'] -gt 6)) {
        throw 'Commit budget exceeded at 500 ms'
    }
} finally {
    Pop-Location
    $env:IDOCK_TEST_PASSIVE=$originalPassive
    $env:IDOCK_TEST_COVERED=$originalCovered
    $env:IDOCK_LAB_CYCLES=$originalCycles
    $env:IDOCK_TEST_SOFTWARE=$originalSoftware
}
