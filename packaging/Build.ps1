param([switch]$SideBySide)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot/..").Path
$out=Join-Path $root 'dist\iDock'
$stage=Join-Path $root ('.artifacts\package-'+[guid]::NewGuid().ToString('N'))
dotnet publish "$root/src/iDock.csproj" -c Release --self-contained false -p:NuGetAudit=false -p:UseSharedCompilation=false -m:1 --nologo -o $stage
if ($LASTEXITCODE) { throw "Publish failed with $LASTEXITCODE" }
if ($SideBySide) {
    # Do not replace files mapped into a running taskbar or its guard.
    $version=(Get-FileHash -LiteralPath (Join-Path $stage 'iDock.dll')).Hash.Substring(0,12)
    $out=Join-Path $root "dist\iDock-$version"
    Write-Output "Package directory $out"
}
[void][IO.Directory]::CreateDirectory($out)
$runtime='iDock.exe','iDock.dll','IDock.Controls.dll','iDock.runtimeconfig.json','iDock.deps.json'
$helpers='Install-iDock.ps1','Install.cmd','Disable.cmd','Replace.cmd','Preview.cmd'
foreach ($name in $runtime) { Copy-Item -LiteralPath (Join-Path $stage $name) -Destination $out }
foreach ($name in $helpers) { Copy-Item -LiteralPath (Join-Path $PSScriptRoot $name) -Destination $out }
$versionNumber=(Get-Item -LiteralPath "$out/iDock.exe").VersionInfo.ProductVersion
if ($versionNumber -notmatch '^\d+\.\d+\.\d+$'){throw 'Invalid product version'}
$readme=[IO.File]::ReadAllText("$root/README.md")
$manual=$readme.Split(@('## '),[StringSplitOptions]::None)
[IO.File]::WriteAllText("$out/README.md", "# iDock $versionNumber - Windows x64`r`n`r`n## "+$manual[1]+"## "+$manual[2],[Text.Encoding]::UTF8)
$bundle=@(($runtime+$helpers+@('README.md')) | ForEach-Object { Join-Path $out $_ })
Compress-Archive -LiteralPath $bundle -DestinationPath "$root/dist/iDock-win-x64.zip" -Force
Get-FileHash -LiteralPath "$root/dist/iDock-win-x64.zip"
Copy-Item -LiteralPath "$root/dist/iDock-win-x64.zip" -Destination "$root/dist/iDock-$versionNumber-win-x64.zip" -Force
