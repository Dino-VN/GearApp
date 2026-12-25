# Builds dist\GearApp-<version>-windows-x64-setup.exe.
# -Blood: a command that runs `blood` with the MSVC tools, clang and static hidapi.lib and sodium.lib
#         (vcpkg triplet x64-windows-static-md) in LIB, so gearapp.exe needs no DLL of its own.
# -Trial: an installer that lives beside an installed GearApp, to try the packaging itself.
param([string]$Blood = 'blood', [string]$Iscc = 'iscc.exe', [string]$Python = 'python', [switch]$Trial, [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$out = "$root\dist\windows"
$version = [regex]::Match([IO.File]::ReadAllText("$root\package.blood"), 'version: "([^"]+)"').Groups[1].Value
if (-not [IO.File]::ReadAllText("$root\src\app\updater.blood").Contains("CURRENT_VERSION: str = `"$version`"")) { throw 'package.blood and app/updater.blood disagree about the version' }
$null = New-Item -ItemType Directory -Force $out

if (-not $SkipBuild) {
    $shares = "$root\native\vault_shares.inc"
    Push-Location $root
    try {
        & $Python scripts\vault-key.py
        if ($LASTEXITCODE) { throw 'no key for the 3D models' }
        & $Blood build gearapp.main --release -o "$out\gearapp.exe"
        if ($LASTEXITCODE) { throw 'blood build failed' }
    } finally {
        Pop-Location
        if (Test-Path $shares) { Remove-Item $shares }
    }
    & "$PSScriptRoot\brand.ps1" -Exe "$out\gearapp.exe" -Icon "$root\assets\icons\gearapp.ico" -Version $version
}

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$runtime = & $vswhere -latest -products * -find 'VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\vcruntime140.dll' | Sort-Object { [version]($_ -replace '.*\\MSVC\\([\d.]+)\\.*', '$1') } | Select-Object -Last 1
if (-not $runtime) { throw 'vcruntime140.dll not found' }
Copy-Item $runtime $out

$options = @("/DMyAppVersion=$version", '/Qp')
if ($Trial) { $options += '/DTrial' }
& $Iscc $options "$PSScriptRoot\gearapp.iss"
if ($LASTEXITCODE) { throw 'Inno Setup failed' }
