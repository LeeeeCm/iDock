param([ValidatePattern('^iDock(-[A-Fa-f0-9]{12})?$')][string]$Package='iDock')
$ErrorActionPreference='Stop'
$dir=New-Item -ItemType Directory -Path "$PSScriptRoot/../.artifacts/install-$([guid]::NewGuid().ToString('N'))"
$install=(Resolve-Path "$PSScriptRoot/../dist/$Package/Install-iDock.ps1").Path
& $install -TestRoot $dir.FullName
& $install -TestRoot $dir.FullName
$version=Get-ChildItem -LiteralPath "$dir/Local/Programs/iDock" -Directory | Select-Object -First 1
$target=Join-Path $version.FullName 'iDock.exe'
foreach($file in "$dir/Programs/iDock.lnk","$dir/Startup/iDock.lnk") {
    $shortcut=(New-Object -ComObject WScript.Shell).CreateShortcut($file)
    if ($shortcut.IconLocation -ne "$target,0") { throw 'Wrong iDock shortcut artwork' }
    if ($shortcut.TargetPath -ne $target -or $shortcut.Arguments -ne '--replace') { throw 'Unexpected install shortcut' }
}
& $install -TestRoot $dir.FullName -Remove
if ((Test-Path "$dir/Programs/iDock.lnk") -or (Test-Path "$dir/Startup/iDock.lnk") -or !(Test-Path $target)) { throw 'Disconnect failed' }
'PASS install, re-install, shortcuts and disconnect using fixture roots'
