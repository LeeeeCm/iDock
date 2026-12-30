$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$exe = Join-Path $root 'target\release\iDock.exe'
$chk = Join-Path $root 'target\release\idock-checks.exe'

Push-Location $root
try {
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
    cargo build --release --workspace
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }
} finally {
    Pop-Location
}

& $chk --update-key; if ($LASTEXITCODE -ne 0) { throw 'update-key failed' }
& $chk --rays; if ($LASTEXITCODE -ne 0) { throw 'rays failed' }
& $chk --window-actions; if ($LASTEXITCODE -ne 0) { throw 'window-actions failed' }
& $chk --login-startup; if ($LASTEXITCODE -ne 0) { throw 'login-startup failed' }
& $chk --panel-lab; if ($LASTEXITCODE -ne 0) { throw 'panel-lab hw failed' }
& $chk --panel-lab --low-memory; if ($LASTEXITCODE -ne 0) { throw 'panel-lab low-mem failed' }
& $chk --displays; if ($LASTEXITCODE -ne 0) { throw 'displays failed' }

# Verify --probe runs cleanly and exposes a real Win32 window without crashing
$p = Start-Process -FilePath $exe -ArgumentList @('--probe') -PassThru
Start-Sleep -Seconds 2
if ($p.HasExited) { throw "iDock --probe exited unexpectedly with code $($p.ExitCode)" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Write-Output 'RUST SMOKE CHECK PASSED!'
