param(
    [ValidateSet('single','dual','bar','liquid','stage','clear','black','frost','vertical')]
    [string[]]$Scenes=@('single','dual','bar','liquid','stage','clear','black','frost','vertical'),
    [switch]$LowMemory,
    [switch]$ReducedMotion
)
$ErrorActionPreference='Stop'
$original=@($env:IDOCK_TEST_SCENE,$env:IDOCK_TEST_SOFTWARE,$env:IDOCK_TEST_REDUCED)
Push-Location "$PSScriptRoot/.."
try {
    $env:IDOCK_TEST_SOFTWARE=if ($LowMemory) { '1' } else { $null }
    $env:IDOCK_TEST_REDUCED=if ($ReducedMotion) { '1' } else { $null }
    foreach ($scene in $Scenes) {
        $env:IDOCK_TEST_SCENE=$scene
        $output = & cargo test --release --offline -q -p idock-ui live_resource_cycle -- --ignored --nocapture
        if ($LASTEXITCODE -or !($output -match "^scene=$scene ") -or !($output -match '1 passed')) {
            $output
            throw "Failed scene $scene"
        }
        $output -match '^(scene=|seconds=|cycle=)'
    }
} finally {
    $env:IDOCK_TEST_SCENE,$env:IDOCK_TEST_SOFTWARE,$env:IDOCK_TEST_REDUCED=$original
    Pop-Location
}
