param(
    [switch]$Switch,
    [ValidateRange(1,720)][int]$Minutes=120,
    [ValidateRange(1,60)][int]$IntervalSeconds=60,
    [string]$OutputFile
)
$ErrorActionPreference='Stop'
if (!$Switch) {
    & "$PSScriptRoot/takeover-check.ps1"
    return
}
if ($OutputFile -and (Test-Path -LiteralPath $OutputFile)) { throw 'Choose a new destination for this run' }
$count=[int][Math]::Ceiling(60.0*$Minutes/$IntervalSeconds)+1
if ($count -gt 1500) { throw 'Increase the sampling interval (maximum 1500 samples)' }
$records=[Collections.Generic.List[object]]::new()
$group=$null
& "$PSScriptRoot/takeover-check.ps1" -Switch -Samples $count -IntervalSeconds $IntervalSeconds | ForEach-Object {
    if (!$_.PSObject.Properties['CpuPercent']) {
        Write-Host ($_ | ConvertTo-Json -Compress)
    } else {
        if (!$group) { $group=$_.Pids }
        if ($_.Pids -ne $group) {throw 'PID group changed'}
        $records.Add($_)
        if ($OutputFile) {
            if ($records.Count -eq 1) {
                $_ | Export-Csv -LiteralPath $OutputFile -NoTypeInformation -NoClobber
            } else {
                $_ | Export-Csv -LiteralPath $OutputFile -NoTypeInformation -Append
            }
        }
        if ($records.Count -eq 1 -or $records.Count -eq $count -or $records.Count%10 -eq 0) {
            Write-Host ("sample={0}/{1} private_ws={2:F2} commit={3:F2} handles={4} GDI={5} USER={6} HWND={7}" -f $records.Count,$count,$_.WorkingSetPrivateMiB,$_.PrivateCommitMiB,$_.Handles,$_.GDI,$_.USER,$_.TopLevelHWND)
        }
    }
}
if ($records.Count -ne $count) {throw 'Incomplete sample series'}
$elapsed=([DateTimeOffset]::Parse($records[-1].Timestamp)-[DateTimeOffset]::Parse($records[0].Timestamp)).TotalSeconds
if ($elapsed -lt 60*$Minutes) { throw 'Observation window too short' }
Write-Host ("seconds={0:N1} samples={1} errors=0" -f $elapsed,$records.Count)
foreach ($metric in 'WorkingSetPrivateMiB','PrivateCommitMiB','WorkingSetMiB','CpuPercent','Handles','Threads','GDI','USER','TopLevelHWND','GpuDedicatedMiB','GpuSharedMiB') {
    $values=@($records | ForEach-Object { if ($null -ne $_.$metric) { [double]$_.$metric } })
    if (!$values.Count) {Write-Warning "Missing $metric"; continue}
    $ordered=@($values|Sort-Object)
    $n=$ordered.Count
    [pscustomobject]@{
        Metric=$metric
        N=$n
        First=$values[0]
        Min=$ordered[0]
        Median=($ordered[[Math]::Floor(($n-1)/2)]+$ordered[[Math]::Floor($n/2)])/2
        P95=$ordered[[Math]::Ceiling($n*0.95)-1]
        Max=$ordered[-1]
        Last=$values[-1]
    }
}
