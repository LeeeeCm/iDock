# PowerShell 7, .NET 8 SDK and WiX 5
param([string]$Wix='wix', [string]$Bal='WixToolset.BootstrapperApplications.wixext', [switch]$LegacyWpf, [string]$Runtime='8.0.34')
$ErrorActionPreference='Stop'
if (!$LegacyWpf) {
    & "$PSScriptRoot/Build-RustInstaller.ps1" -Wix $Wix -Bal $Bal
    return
}
$root=(Resolve-Path "$PSScriptRoot/..").Path
$work=Join-Path $root ('.artifacts/installer-'+[guid]::NewGuid().ToString('N'))
$payload=Join-Path $work 'payload'
$version=([xml](Get-Content "$root/src/iDock.csproj" -Raw)).Project.PropertyGroup.Version
$msi=Join-Path $work 'iDock.msi'
$setup=Join-Path $root "dist/iDock-$version-Setup-x64.exe"
New-Item -ItemType Directory -Path "$root/dist" -Force |Out-Null
New-Item -ItemType Directory -Path $payload -Force | Out-Null
dotnet publish "$root/src/iDock.csproj" -c Release -r win-x64 --self-contained true "-p:RuntimeFrameworkVersion=$Runtime" -p:SatelliteResourceLanguages=zh-Hans -p:UseSharedCompilation=false -o $payload -v:q
if($LASTEXITCODE){throw 'Publish failed'}
$cache=(dotnet nuget locals global-packages --list --force-english-output) -replace '^global-packages: ',''
$core=Join-Path $cache "microsoft.netcore.app.runtime.win-x64/$Runtime"
Copy-Item "$root/LICENSE" "$payload/iDock-LICENSE.txt"
Copy-Item "$core/LICENSE.TXT","$core/THIRD-PARTY-NOTICES.TXT" -Destination $payload
Copy-Item "$cache/microsoft.windowsdesktop.app.runtime.win-x64/$Runtime/LICENSE" "$payload/Desktop-Runtime-License.txt"

# Each per-user component uses a stable HKCU key so repair and uninstall are local to this account.
$rows=foreach($file in Get-ChildItem $payload -Recurse -File | Sort-Object FullName) {
    $relative=[IO.Path]::GetRelativePath($payload,$file.FullName)
    $directory=switch (Split-Path $relative -Parent) {
        '' {'AppFiles'}
        'zh-Hans' {'Chinese'}
        default {throw "Unmapped payload path $relative"}
    }
    $hash=[Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("iDock/desktop/$relative"))
    $guid=[guid]::new([byte[]]$hash[0..15])
    $id='f'+$guid.ToString('N')
    $path=[Security.SecurityElement]::Escape($file.FullName)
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
"@ |Set-Content "$work/Payload.wxs" -Encoding utf8NoBOM
& $Wix build "$PSScriptRoot/iDock.wxs" "$work/Payload.wxs" -d "Version=$version" -d "Brand=$root/src/Assets/iDock.ico" -arch x64 -intermediateFolder "$work/obj" -pdbtype none -out $msi
if($LASTEXITCODE){throw 'MSI build failed'}
& $Wix build "$PSScriptRoot/Setup.wxs" -ext $Bal -arch x64 -d "Version=$version" -d "Brand=$root/src/Assets/iDock.ico" -d "Logo=$root/assets/brand/iDock-256.png" -d "Theme=$PSScriptRoot/SetupTheme.xml" -d "Package=$msi" -intermediateFolder "$work/bundle" -pdbtype none -out $setup
if($LASTEXITCODE){throw 'EXE build failed'}
$sum=(Get-FileHash $setup).Hash.ToLowerInvariant()
"$sum  $(Split-Path $setup -Leaf)" | Set-Content "$setup.sha256" -Encoding ascii
"Payload $payload"
"Installer $setup"
"SHA256 $sum"
