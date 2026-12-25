# Makes libraries that link the C runtime of MSVC into gearapp.exe, which else needs vcruntime140.dll beside it.
# Blood asks for msvcrt.lib and vcruntime.lib, so the static ones get those names; the rest stays in the
# ucrtbase.dll of Windows. Put -Out before the folders of MSVC in LIB.
param([Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
function Find-Last([string[]]$Paths) { $Paths | Sort-Object { [version]([regex]::Matches($_, '\\(\d+\.\d+[\d.]*)\\') | Select-Object -Last 1).Groups[1].Value } | Select-Object -Last 1 }
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$msvc = if ($env:VCToolsInstallDir) { "$env:VCToolsInstallDir\lib\x64\libcmt.lib" } else { Find-Last (& $vswhere -latest -products * -find 'VC\Tools\MSVC\*\lib\x64\libcmt.lib') }
$ucrt = Find-Last (Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\Lib\*\ucrt\x64\ucrt.lib").FullName
if (-not $msvc -or -not $ucrt) { throw 'the libraries of MSVC or the Windows SDK are missing' }
$null = New-Item -ItemType Directory -Force $Out
Copy-Item $msvc "$Out\msvcrt.lib"
Copy-Item "$(Split-Path $msvc)\libvcruntime.lib" "$Out\vcruntime.lib"
Copy-Item $ucrt "$Out\libucrt.lib"
"static-runtime: $msvc"
