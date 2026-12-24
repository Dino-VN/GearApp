$ErrorActionPreference = 'Stop'

if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path ([System.IO.Path]::GetTempPath()) 'gearapp-target'
}

$cargoArgs = @('run')
if ($env:GEARAPP_FAST_RELEASE -eq '1') {
    $cargoArgs += @('--profile', 'release-fast')
}
$cargoArgs += $args

& cargo @cargoArgs
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}
