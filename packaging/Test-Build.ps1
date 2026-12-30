param([string]$RequestedVersion)
$ErrorActionPreference='Stop'
$version=([xml](Get-Content src/iDock.csproj -Raw)).Project.PropertyGroup.Version
if ($version -notmatch '^\d+\.\d+\.\d+$' -or ($RequestedVersion -and $RequestedVersion -cne $version)) {throw 'Version mismatch'}
if (([xml](Get-Content src/Controls/IDock.Controls.csproj -Raw)).Project.PropertyGroup.Version -ne $version -or
    ([xml](Get-Content src/iDock.csproj -Raw)).Project.PropertyGroup.InformationalVersion -ne $version -or
    ([xml](Get-Content src/app.manifest -Raw)).assembly.assemblyIdentity.version -ne "$version.0") {throw 'Mismatched product versions'}
$metadata = cargo metadata --manifest-path rust/Cargo.toml --locked --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE -or ($metadata.packages | Where-Object { $_.version -ne $version })) {throw 'Rust version mismatch'}
cargo test --manifest-path rust/Cargo.toml --workspace --locked -j 2 -- --test-threads=1
if ($LASTEXITCODE) {throw 'Rust tests failed'}
dotnet build tests/DockChecks.csproj -c Release -p:UseSharedCompilation=false
if($LASTEXITCODE){throw 'Build failed'}
& tests/bin/Release/net8.0-windows/DockChecks.exe --tray-panels
if($LASTEXITCODE){throw 'Tray panel tests failed'}
& tests/bin/Release/net8.0-windows/DockChecks.exe --shell-artwork
if($LASTEXITCODE){throw 'Shell artwork tests failed'}
& tests/bin/Release/net8.0-windows/DockChecks.exe --update-signature
if($LASTEXITCODE){throw 'Signature tests failed'}
& tests/bin/Release/net8.0-windows/DockChecks.exe --login-startup
if($LASTEXITCODE){throw 'Startup switch tests failed'}
dotnet run --project tests/Controls/IDock.Controls.Tests.csproj -c Release
if($LASTEXITCODE){throw 'Dock control checks failed'}
