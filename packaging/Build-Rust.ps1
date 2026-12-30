param([switch]$SideBySide)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath "$PSScriptRoot/..").Path
$rustDir = Join-Path $root 'rust'

Push-Location $rustDir
try {
    cargo build --release -p idock-app
    if ($LASTEXITCODE) { throw "Cargo release build failed with $LASTEXITCODE" }
} finally {
    Pop-Location
}

$exeSrc = Join-Path $rustDir 'target\release\iDock.exe'
if (-not (Test-Path -LiteralPath $exeSrc)) { throw "Missing built binary $exeSrc" }

$cargoToml = Get-Content -LiteralPath (Join-Path $rustDir 'Cargo.toml') -Raw
if ($cargoToml -match 'version\s*=\s*"(\d+\.\d+\.\d+)"') {
    $versionNumber = $Matches[1]
} else {
    throw 'Could not parse workspace version from rust/Cargo.toml'
}

$out = Join-Path $root 'dist\iDock-rust'
if ($SideBySide) {
    $hashTag = (Get-FileHash -LiteralPath $exeSrc -Algorithm SHA256).Hash.Substring(0, 12)
    $out = Join-Path $root "dist\iDock-rust-$hashTag"
    Write-Output "Package directory $out"
}
[void][IO.Directory]::CreateDirectory($out)

Copy-Item -LiteralPath $exeSrc -Destination (Join-Path $out 'iDock.exe') -Force
$helpers = 'Install-iDock.ps1', 'Install.cmd', 'Disable.cmd', 'Replace.cmd', 'Preview.cmd'
foreach ($name in $helpers) {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $name) -Destination $out -Force
}
Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $out 'LICENSE') -Force

$guide = "# iDock $versionNumber (Rust Native) · Windows 11 x64`r`n`r`n单文件原生程序，无需安装 .NET 运行时。运行 Preview.cmd 可预览，Replace.cmd 接管任务栏，Ctrl + Alt + Shift + D 恢复。Install.cmd 开启登录启动，Disable.cmd 移除入口。"
[IO.File]::WriteAllText((Join-Path $out 'README.md'), $guide, [Text.Encoding]::UTF8)

$bundle = @((@('iDock.exe') + $helpers + @('README.md', 'LICENSE')) | ForEach-Object { Join-Path $out $_ })
$zipLatest = Join-Path $root 'dist\iDock-rust-win-x64.zip'
$zipVer = Join-Path $root "dist\iDock-$versionNumber-rust-win-x64.zip"
Compress-Archive -LiteralPath $bundle -DestinationPath $zipLatest -Force
Copy-Item -LiteralPath $zipLatest -Destination $zipVer -Force
$h = Get-FileHash -LiteralPath $zipLatest -Algorithm SHA256
$sz = (Get-Item -LiteralPath $zipLatest).Length
Write-Output ("Rust portable package: {0} ({1:N2} MiB) SHA256={2}" -f $zipVer, ($sz / 1MB), $h.Hash.ToLowerInvariant())
