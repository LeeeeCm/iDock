#requires -Version 7.0
[CmdletBinding()]
param([string]$Executable)
$ErrorActionPreference = 'Stop'

function Sync-PreviewLinks([string]$Target, [string[]]$Paths) {
    # Paths are ordered desktop, Start menu, Startup. LoginStartup::read uses
    # the Startup link, not LoginDisabled, as the source of truth.
    $shell = New-Object -ComObject WScript.Shell
    $work = Split-Path $Target
    $changes = @()
    $enabled = $false
    foreach ($path in $Paths) {
        $original = $null
        if (Test-Path -LiteralPath $path) {
            $file = Get-Item -LiteralPath $path -Force
            if ($file.PSIsContainer -or $file.LinkType) { throw "Unsafe link: $path" }
            $original = [IO.File]::ReadAllBytes($path)
            $link = $shell.CreateShortcut($path)
            if ([IO.Path]::GetFileName($link.TargetPath) -ne 'iDock.exe' -or $link.Arguments.Trim() -ne '--replace') {
                throw "Unrecognized shortcut, left unchanged: $path"
            }
            if ($path -eq $Paths[2]) { $enabled = $true }
            if ($link.TargetPath -eq $Target -and $link.WorkingDirectory.TrimEnd('\') -eq $work) { continue }
        } elseif ($path -eq $Paths[2]) {
            continue
        }
        $changes += [pscustomobject]@{ Path = $path; Original = $original }
    }

    $applied = [Collections.Generic.Stack[object]]::new()
    $template = Join-Path ([IO.Path]::GetTempPath()) ("idock-" + [guid]::NewGuid() + ".lnk")
    try {
        if ($changes.Count) {
            $link = $shell.CreateShortcut($template)
            $link.TargetPath = $Target
            $link.WorkingDirectory = $work
            $link.IconLocation = "$Target,0"
            $link.Arguments = '--replace'
            $link.Save()
            $bytes = [IO.File]::ReadAllBytes($template)
        }
        foreach ($change in $changes) {
            $path = $change.Path
            [void][IO.Directory]::CreateDirectory((Split-Path $path))
            # Never expose a second runnable .lnk in the Startup directory.
            $stage = "$path.$([guid]::NewGuid()).tmp"
            try {
                [IO.File]::WriteAllBytes($stage, $bytes)
                if ($null -eq $change.Original) {
                    [IO.File]::Move($stage, $path)
                } else {
                    if (![Linq.Enumerable]::SequenceEqual([byte[]]$change.Original, [IO.File]::ReadAllBytes($path))) {
                        throw "Shortcut changed during update: $path"
                    }
                    [IO.File]::Move($stage, $path, $true)
                }
                $applied.Push($change)
            } finally { [IO.File]::Delete($stage) }
        }
        foreach ($path in $Paths) {
            if ($path -eq $Paths[2] -and !$enabled) {
                if (Test-Path -LiteralPath $path) { throw 'Startup state changed during update' }
                continue
            }
            $link = $shell.CreateShortcut($path)
            if ($link.TargetPath -ne $Target -or $link.Arguments.Trim() -ne '--replace' -or
                $link.WorkingDirectory.TrimEnd('\') -ne $work) { throw "Verification failed: $path" }
        }
        [pscustomobject]@{ Executable = $Target; StartupEnabled = $enabled; Changed = $changes.Count }
    } catch {
        $failure = $_
        foreach ($change in $applied) {
            try {
                if (![Linq.Enumerable]::SequenceEqual($bytes, [IO.File]::ReadAllBytes($change.Path))) {
                    throw 'Shortcut changed externally'
                }
                if ($null -eq $change.Original) { [IO.File]::Delete($change.Path) }
                else { [IO.File]::WriteAllBytes($change.Path, $change.Original) }
            } catch { Write-Warning "Rollback failed for $($change.Path): $_" }
        }
        throw $failure
    } finally { [IO.File]::Delete($template) }
}

if ($MyInvocation.InvocationName -eq '.') { return }
if (!$Executable) {
    Push-Location "$PSScriptRoot\..\rust"
    try {
        cargo build --release --locked -j 2 -p idock-app
        if ($LASTEXITCODE) { throw 'Build failed. No shortcuts changed.' }
        $Executable = (Resolve-Path -LiteralPath 'target\release\iDock.exe').Path
    } finally { Pop-Location }
}
$source = Get-Item -LiteralPath $Executable
if ($source.Name -ne 'iDock.exe' -or !$source.Length) { throw 'Expected a built iDock.exe' }
$hash = (Get-FileHash -LiteralPath $source.FullName).Hash
$folder = Join-Path $env:LOCALAPPDATA "Programs\iDock\Preview-$($hash.Substring(0,10))"
$target = Join-Path $folder 'iDock.exe'
$programs = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$paths = @(
    (Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'iDock.lnk')
    (Join-Path $programs 'iDock.lnk')
    (Join-Path $programs 'Startup\iDock.lnk')
)
$created = $false
$newFolder = !(Test-Path -LiteralPath $folder)
try {
    if (!(Test-Path -LiteralPath $target)) {
        [void][IO.Directory]::CreateDirectory($folder)
        [IO.File]::Copy($source.FullName, $target)
        $created = $true
    }
    if ((Get-FileHash -LiteralPath $target).Hash -ne $hash) { throw "Preview hash mismatch: $target" }
    Sync-PreviewLinks $target $paths
} catch {
    if ($created) {
        $shell = New-Object -ComObject WScript.Shell
        $inUse = $paths | Where-Object {
            [IO.File]::Exists($_) -and $shell.CreateShortcut($_).TargetPath -eq $target
        }
        if (!$inUse) { [IO.File]::Delete($target) }
        if ($newFolder -and ![IO.Directory]::GetFileSystemEntries($folder).Length) {
            [IO.Directory]::Delete($folder)
        }
    }
    throw
}
