# Requires Rust toolchain and WiX 5 (reuses exact per-user UpgradeCode from packaging/iDock.wxs & Setup.wxs)
param([string]$Wix = 'wix', [string]$Bal = 'WixToolset.BootstrapperApplications.wixext')
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$rustDir = Join-Path $root 'rust'
$work = Join-Path $root ('.artifacts/installer-rust-' + [guid]::NewGuid().ToString('N'))
$payload = Join-Path $work 'payload'

$cargoToml = Get-Content -LiteralPath (Join-Path $rustDir 'Cargo.toml') -Raw
if ($cargoToml -match 'version\s*=\s*"(\d+\.\d+\.\d+)"') {
    $version = $Matches[1]
} else {
    throw 'Could not parse workspace version from rust/Cargo.toml'
}

$msi = Join-Path $work 'iDock.msi'
$setup = Join-Path $root "dist/iDock-$version-Setup-x64.exe"
New-Item -ItemType Directory -Path "$root/dist" -Force | Out-Null
New-Item -ItemType Directory -Path $payload -Force | Out-Null

Push-Location $rustDir
try {
    cargo build --locked --release -j 2 -p idock-app
    if ($LASTEXITCODE) { throw 'Cargo release build failed' }
} finally {
    Pop-Location
}

Copy-Item "$rustDir/target/release/iDock.exe" "$payload/iDock.exe" -Force
Copy-Item "$rustDir/crates/idock-ui/fonts/inter/OFL.txt" "$payload/Inter-OFL.txt"
Copy-Item "$root/LICENSE" "$payload/iDock-LICENSE.txt" -Force

# Each per-user component uses a stable HKCU key matching packaging/Build-Installer.ps1
$rows = foreach ($file in Get-ChildItem $payload -Recurse -File | Sort-Object FullName) {
    $relative = [IO.Path]::GetRelativePath($payload, $file.FullName)
    $directory = 'AppFiles'
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $hash = $sha.ComputeHash([Text.Encoding]::UTF8.GetBytes("iDock/desktop/$relative"))
    } finally {
        $sha.Dispose()
    }
    $guid = [guid]::new([byte[]]$hash[0..15])
    $id = 'f' + $guid.ToString('N')
    $path = [Security.SecurityElement]::Escape($file.FullName)
    @"
    <Component Id="c$id" Directory="$directory" Guid="$guid">
      <RegistryValue Root="HKCU" Key="Software\iDock\Installer\Files" Name="$id" Value="1" Type="integer" KeyPath="yes"/>
      <File Id="$id" Source="$path"/>
    </Component>
"@
}

@"
<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">
  <Fragment><ComponentGroup Id="Payload">
$($rows -join [Environment]::NewLine)
  </ComponentGroup></Fragment>
</Wix>
"@ | Set-Content "$work/Payload.wxs" -Encoding UTF8

& $Wix build "$PSScriptRoot/iDock.wxs" "$work/Payload.wxs" -d "Version=$version" -d "Brand=$root/src/Assets/iDock.ico" -arch x64 -intermediateFolder "$work/obj" -pdbtype none -out $msi
if ($LASTEXITCODE) { throw 'MSI build failed' }
& $Wix build "$PSScriptRoot/Setup.wxs" -ext $Bal -arch x64 -d "Version=$version" -d "Brand=$root/src/Assets/iDock.ico" -d "Logo=$root/assets/brand/iDock-256.png" -d "Theme=$PSScriptRoot/SetupTheme.xml" -d "Package=$msi" -intermediateFolder "$work/bundle" -pdbtype none -out $setup
if ($LASTEXITCODE) { throw 'EXE build failed' }

$sum = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
"$sum  $(Split-Path $setup -Leaf)" | Set-Content "$setup.sha256" -Encoding ascii
"Payload $payload"
"Installer $setup"
"SHA256 $sum"
