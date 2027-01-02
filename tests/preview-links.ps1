#requires -Version 7.0
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../packaging/Update-Preview.ps1"
$root = [IO.Directory]::CreateTempSubdirectory('idock-links-').FullName
$ws = New-Object -ComObject WScript.Shell
try {
    $folders = @{}
    foreach ($name in 'Desktop','Programs','Startup','Old','New') {
        $folders[$name] = [IO.Directory]::CreateDirectory((Join-Path $root $name)).FullName
    }
    $paths = @('Desktop','Programs','Startup' | ForEach-Object { Join-Path $folders[$_] 'iDock.lnk' })
    $old = Join-Path $folders.Old 'iDock.exe'
    $new = Join-Path $folders.New 'iDock.exe'
    [IO.File]::WriteAllText($old, 'old')
    [IO.File]::WriteAllText($new, 'new')
    function Set-FixtureLink($path, $target) {
        $link = $ws.CreateShortcut($path)
        $link.TargetPath = $target
        $link.Arguments = '--replace'
        $link.WorkingDirectory = Split-Path $target
        $link.Save()
    }
    function Assert-Links($enabled) {
        if ([IO.File]::Exists($paths[2]) -ne $enabled) { throw 'Startup state changed' }
        foreach ($path in $paths) {
            if ($path -eq $paths[2] -and !$enabled) { continue }
            $link = $ws.CreateShortcut($path)
            if ($link.TargetPath -ne $new -or $link.Arguments -ne '--replace' -or $link.WorkingDirectory -ne $folders.New) {
                throw "Incorrect shortcut $path"
            }
        }
    }
    Set-FixtureLink $paths[0] $new
    Set-FixtureLink $paths[1] $old
    Set-FixtureLink $paths[2] $old
    $first = Sync-PreviewLinks $new $paths
    Assert-Links $true
    if ($first.Changed -ne 2) { throw 'Expected repair of two stale links' }
    if ((Sync-PreviewLinks $new $paths).Changed -ne 0) { throw 'Repeated run rewrote links' }
    'PASS enabled, mixed versions and repeat update'
    [IO.File]::Delete($paths[2])
    Set-FixtureLink $paths[0] $old
    [IO.File]::Delete($paths[1])
    $null = Sync-PreviewLinks $new $paths
    Assert-Links $false
    'PASS disabled and missing Start menu'
    foreach ($path in $paths) { Set-FixtureLink $path $old }
    $before = (Get-FileHash -LiteralPath $paths).Hash -join ','
    $lock = [IO.File]::Open($paths[2], 'Open', 'Read', 'Read')
    try {
        $failed = $false
        try { Sync-PreviewLinks $new $paths } catch { $failed = $true }
        if (!$failed) { throw 'Locked startup link should fail' }
    } finally { $lock.Dispose() }
    if (((Get-FileHash -LiteralPath $paths).Hash -join ',') -ne $before) { throw 'Rollback failed' }
    'PASS locked startup link, original bytes restored'
    Set-FixtureLink $paths[2] (Join-Path $root 'other.exe')
    $failed = $false
    try { Sync-PreviewLinks $new $paths } catch { $failed = $true }
    if (!$failed -or $ws.CreateShortcut($paths[0]).TargetPath -ne $old) { throw 'Conflict not caught' }
    if (@(Get-ChildItem $root -File -Recurse -Force).Count -ne 5) { throw 'Temporary files left behind' }
    'PASS unrelated link protected and no residual files'
} finally {
    if ([IO.Path]::GetDirectoryName($root) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        [IO.Path]::GetFileName($root).StartsWith('idock-links-')) {
        [IO.Directory]::Delete($root, $true)
    }
}
