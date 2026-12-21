# Per-user installation. Invoke with -Remove to disconnect this installation.
param([switch]$Remove, [string]$TestRoot)
$ErrorActionPreference='Stop'
if ($TestRoot) {
    $root=[IO.Path]::GetFullPath($TestRoot)
    $programs=Join-Path $root 'Programs'
    $startup=Join-Path $root 'Startup'
    $homeDir=Join-Path $root 'Local'
} else {
    $programs=[Environment]::GetFolderPath('Programs')
    $startup=[Environment]::GetFolderPath('Startup')
    $homeDir=[Environment]::GetFolderPath('LocalApplicationData')
}
if (!$programs -or !$startup -or !$homeDir) { throw 'Cannot locate user folders.' }
$base=Join-Path $homeDir 'Programs\iDock'
$links=@((Join-Path $programs 'iDock.lnk'),(Join-Path $startup 'iDock.lnk'))
$disabled=if ($TestRoot) { Test-Path -LiteralPath (Join-Path $root 'LoginDisabled') } else {
    (Get-ItemProperty -LiteralPath 'HKCU:\Software\iDock\Preferences' -ErrorAction SilentlyContinue).LoginDisabled -eq '1'
}
if ($disabled -and !$Remove) { $links=@($links[0]) }
$flag='iDock desktop v1'
$shell=New-Object -ComObject WScript.Shell
foreach($file in $links) {
    if (!(Test-Path -LiteralPath $file)) { continue }
    $link=$shell.CreateShortcut($file)
    if ($link.Description -ne $flag -or !$link.TargetPath.StartsWith(($base+'\'),[StringComparison]::OrdinalIgnoreCase)) {
        throw "Unrelated shortcut, left untouched: $file"
    }
}
if ($Remove) {
    foreach ($file in $links) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
    }
    "Startup and Start menu disconnected. Exit iDock to restore the Windows taskbar. Files retained in $base"
    return
}
$files=@('iDock.exe','iDock.dll','iDock.deps.json','iDock.runtimeconfig.json','IDock.Controls.dll','LICENSE')
$hashes=foreach ($name in $files) { (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot $name)).Hash }
$version=Join-Path $base ($hashes[1].Substring(0,12)+'-'+$hashes[4].Substring(0,8)+'-'+$hashes[0].Substring(0,8))
foreach($dir in @($version,$programs,$startup)) { [void][IO.Directory]::CreateDirectory($dir) }
for($i=0;$i -lt $files.Length;$i++) {
    $dest=Join-Path $version $files[$i]
    if (!(Test-Path -LiteralPath $dest)) {
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot $files[$i]) -Destination $dest
    }
    if ((Get-FileHash -LiteralPath $dest).Hash -ne $hashes[$i]) { throw "File mismatch: $dest" }
}
$exe=Join-Path $version 'iDock.exe'
foreach($file in $links) {
    $link=$shell.CreateShortcut($file)
    $link.TargetPath=$exe
    $link.IconLocation="$exe,0"
    $link.WorkingDirectory=$version
    $link.Description=$flag
    $link.Arguments='--replace'
    $link.Save()
    $check=$shell.CreateShortcut($file)
    if ($check.TargetPath -ne $exe -or $check.Arguments -ne '--replace') { throw "Shortcut verification failed: $file" }
}
"Installed for this user. Open iDock from Start. Path $exe"
