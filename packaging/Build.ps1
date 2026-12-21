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
Copy-Item -LiteralPath "$root/LICENSE" -Destination "$out/LICENSE"
$guide="# iDock $versionNumber · Windows x64`r`n`r`n需要 .NET 8 桌面运行时。运行 Preview.cmd 可预览，Replace.cmd 接管任务栏，Ctrl + Alt + Shift + D 恢复。Install.cmd 开启登录启动，Disable.cmd 移除入口。"
[IO.File]::WriteAllText("$out/README.md",$guide,[Text.Encoding]::UTF8)
$bundle=@(($runtime+$helpers+@('README.md','LICENSE')) | ForEach-Object { Join-Path $out $_ })
Compress-Archive -LiteralPath $bundle -DestinationPath "$root/dist/iDock-win-x64.zip" -Force
Get-FileHash -LiteralPath "$root/dist/iDock-win-x64.zip"
Copy-Item -LiteralPath "$root/dist/iDock-win-x64.zip" -Destination "$root/dist/iDock-$versionNumber-win-x64.zip" -Force
