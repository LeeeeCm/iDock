# Independent probe. Build in an x64 VS developer shell or locate Build Tools.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/dock-probe.ps1"
if (-not (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $vs) { throw 'MSVC x64 Build Tools required' }
    Import-Module "$vs\Common7\Tools\Microsoft.VisualStudio.DevShell.dll"
    Enter-VsDevShell -VsInstallPath $vs -SkipAutomaticLocation -DevCmdArguments "-arch=x64 -host_arch=x64"
}
$dir = Join-Path ([IO.Path]::GetTempPath()) ("idock-backdrop-" + [guid]::NewGuid())
$null = New-Item -Path $dir -ItemType Directory
Push-Location $dir
try {
    & cl.exe /nologo /EHsc /O2 /std:c++20 /utf-8 "$PSScriptRoot/backdrop-lab.cpp" /link windowsapp.lib user32.lib gdi32.lib dwmapi.lib CoreMessaging.lib
    if ($LASTEXITCODE) { throw 'Backdrop build failed' }
    $probe = Start-Process -FilePath "$dir/backdrop-lab.exe" -NoNewWindow -PassThru
    try {
        Start-Sleep -Milliseconds 600
        if (-not $probe.HasExited) {
            $start = $probe.TotalProcessorTime
            $clock = [Diagnostics.Stopwatch]::StartNew()
            $row = Measure-DockGroup @($probe.Id)
            $row
            if (-not $probe.HasExited) {
                $probe.Refresh()
                "CPU during counter query = {0:N3}%" -f (100 * ($probe.TotalProcessorTime-$start).TotalSeconds / ($clock.Elapsed.TotalSeconds * [Environment]::ProcessorCount))
            }
        }
    } finally {
        $probe.WaitForExit()
        if ($probe.ExitCode) { throw "Probe exited $($probe.ExitCode)" }
    }
} finally {
    Pop-Location
    foreach ($file in 'backdrop-lab.obj','backdrop-lab.exe') {
        $item = Join-Path $dir $file
        if (Test-Path -LiteralPath $item) { Remove-Item -LiteralPath $item }
    }
    [IO.Directory]::Delete($dir)
}
