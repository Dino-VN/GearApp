# Builds dist\GearApp-<version>-windows-x64-setup.exe and the archive of the updater, dist\GearApp-windows-x64.zip.
# The updater replaces gearapp.exe and nothing beside it, so that one file has to be the whole program.
# -Blood: a command that runs `blood` with the MSVC tools, clang and static hidapi.lib and sodium.lib
#         (vcpkg triplet x64-windows-static-md) in LIB, so gearapp.exe needs no DLL of its own,
#         and before those of MSVC what static-runtime.ps1 makes.
# Both files are signed with the key packaging\make-signing-cert.sh left in ~\gearapp-signing.
# -Trial: an installer that lives beside an installed GearApp, to try the packaging itself. Not signed.
# -SkipBuild: packs the program that is there, once its version and signature are found right.
param([string]$Blood = 'blood', [string]$Iscc = 'iscc.exe', [string]$Python = 'python', [switch]$Trial, [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
# An unsigned trial must not lie where the next release takes its program from.
$out = if ($Trial) { "$root\dist\windows-trial" } else { "$root\dist\windows" }
$version = [regex]::Match([IO.File]::ReadAllText("$root\package.blood"), 'version: "([^"]+)"').Groups[1].Value
if (-not [IO.File]::ReadAllText("$root\src\app\updater.blood").Contains("CURRENT_VERSION: str = `"$version`"")) { throw 'package.blood and app/updater.blood disagree about the version' }
$null = New-Item -ItemType Directory -Force $out

if (-not $SkipBuild) {
    $shares = "$root\native\common\vault_shares.inc"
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
    if (-not $Trial) { & "$PSScriptRoot\sign-windows.ps1" "$out\gearapp.exe" }
}

$built = (Get-Item "$out\gearapp.exe").VersionInfo.ProductVersion
if ($built -ne $version) { throw "$out\gearapp.exe is version $built, not $version" }
if (-not $Trial) { & "$PSScriptRoot\sign-windows.ps1" -Check "$out\gearapp.exe" }

# The names of the DLLs are in the file as plain text.
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$out\gearapp.exe"))
if ($text -match '(?i)(vcruntime|msvcp|hidapi|libsodium)[\w-]*\.dll') { throw "gearapp.exe needs $($Matches[0]), which the updater does not bring" }
if (-not $Trial) { Compress-Archive -Force -Path "$out\gearapp.exe" -DestinationPath "$root\dist\GearApp-windows-x64.zip" }

$options = @("/DMyAppVersion=$version", "/DProgram=$out\gearapp.exe", '/Qp')
if ($Trial) { $options += '/DTrial' }
& $Iscc $options "$PSScriptRoot\gearapp.iss"
if ($LASTEXITCODE) { throw 'Inno Setup failed' }
if (-not $Trial) { & "$PSScriptRoot\sign-windows.ps1" "$root\dist\GearApp-$version-windows-x64-setup.exe" }
