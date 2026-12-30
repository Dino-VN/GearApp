# Sets up a Windows machine of GitHub to build GearApp: Blood, the static C libraries, and the tools of MSVC in the
# environment of the steps that follow. -Release: links the C runtime into the program too, see static-runtime.ps1.
param([switch]$Release)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$work = "$env:RUNNER_TEMP\gearapp-tools"
$null = New-Item -ItemType Directory -Force $work, "$work\lib"

# The same version as everywhere else. Its installer checks what it downloads.
$pinned = [IO.File]::ReadAllText("$root\scripts\install-blood.sh")
$version = [regex]::Match($pinned, '(?m)^VERSION=(\S+)').Groups[1].Value
$sum = [regex]::Match($pinned, 'WINDOWS_SUM=(\w+)').Groups[1].Value
Invoke-WebRequest -UseBasicParsing "https://raw.githubusercontent.com/anomalyco/blood/v$version/tools/install/install.ps1" -OutFile "$work\install.ps1"
if ((Get-FileHash "$work\install.ps1" -Algorithm SHA256).Hash -ne $sum) { throw 'unexpected installer of Blood' }
$ErrorActionPreference = 'Continue'
powershell -NoProfile -ExecutionPolicy Bypass -File "$work\install.ps1" -Version $version -InstallRoot "$work\blood" -NoPathUpdate
if ($LASTEXITCODE) { throw 'Blood was not installed' }

& "$env:VCPKG_INSTALLATION_ROOT\vcpkg.exe" install hidapi libsodium --triplet x64-windows-static-md --clean-after-build
if ($LASTEXITCODE) { throw 'vcpkg failed' }
$ErrorActionPreference = 'Stop'
$libs = "$env:VCPKG_INSTALLATION_ROOT\installed\x64-windows-static-md"
Copy-Item "$libs\lib\hidapi.lib" "$work\lib\hidapi.lib"
Copy-Item "$libs\lib\libsodium.lib" "$work\lib\sodium.lib"

$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$set = @{}
cmd /c "`"$vs\VC\Auxiliary\Build\vcvars64.bat`" >nul && set" | ForEach-Object { $name, $value = $_ -split '=', 2; if ($name) { $set[$name.ToUpper()] = $value } }
if (-not $set['VCTOOLSINSTALLDIR']) { throw 'no MSVC' }
$lib = "$work\lib;$($set['LIB'])"
if ($Release) {
    $env:VCToolsInstallDir = $set['VCTOOLSINSTALLDIR'].TrimEnd('\')
    & "$PSScriptRoot\static-runtime.ps1" -Out "$work\runtime"
    $lib = "$work\runtime;$lib"
}
@("LIB=$lib", "INCLUDE=$libs\include;$($set['INCLUDE'])", "VCToolsInstallDir=$($set['VCTOOLSINSTALLDIR'])", "WindowsSdkDir=$($set['WINDOWSSDKDIR'])", "WindowsSDKVersion=$($set['WINDOWSSDKVERSION'])") | Out-File -Append -Encoding utf8 $env:GITHUB_ENV
# In front, so that clang is that of LLVM and link.exe not the one of Git.
@("$($set['VCTOOLSINSTALLDIR'].TrimEnd('\'))\bin\Hostx64\x64", "$env:ProgramFiles\LLVM\bin", "$work\blood\bin") | Out-File -Append -Encoding utf8 $env:GITHUB_PATH
Push-Location $root
try { & "$work\blood\bin\blood.exe" pkg fetch; if ($LASTEXITCODE) { throw 'the packages were not downloaded' } } finally { Pop-Location }
