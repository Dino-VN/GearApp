# Installs the finished installer, starts the app the ways it is started and takes pictures. For the CI: it ends
# and removes GearApp, so it does nothing where one is installed.
# Usage: smoke.ps1 -Setup <setup.exe> -Zip <GearApp-windows-x64.zip> -Out <folder>
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Zip, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$env:GEARAPP_TRY_REPORTS = 'off'
$null = New-Item -ItemType Directory -Force $Out
$version = [regex]::Match([IO.File]::ReadAllText("$PSScriptRoot\..\..\package.blood"), 'version: "([^"]+)"').Groups[1].Value
$app = "$env:LOCALAPPDATA\Programs\GearApp\gearapp.exe"
if ((Test-Path $app) -or (Test-Path "$env:APPDATA\GearApp") -or (Get-Process gearapp -ErrorAction SilentlyContinue) -or
    (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -like 'GearApp*' })) { throw 'there is a GearApp on this computer' }
$failed = @()
function Run-App([string[]]$With, [int]$Most = 60) {
    $p = Start-Process $app -ArgumentList $With -PassThru
    $null = $p.Handle
    if (-not $p.WaitForExit($Most * 1000)) { $p.Kill(); return 'did not end' }
    $p.ExitCode
}
function Save-Screen([string]$Name) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    try {
        $b = [Windows.Forms.SystemInformation]::VirtualScreen
        $m = New-Object Drawing.Bitmap $b.Width, $b.Height
        $g = [Drawing.Graphics]::FromImage($m)
        $g.CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
        $m.Save("$Out\$Name.png")
    } catch { "no picture: $_" | Out-Host }
}

& "$PSScriptRoot\sign-windows.ps1" -Check $Setup
$null = New-Item -ItemType Directory -Force "$Out\zip"
Expand-Archive $Zip "$Out\zip"
& "$PSScriptRoot\sign-windows.ps1" -Check "$Out\zip\gearapp.exe"

$p = Start-Process $Setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/TASKS=startup' -PassThru -Wait
if ($p.ExitCode) { throw "the installer ended with $($p.ExitCode)" }
if ((Get-FileHash $app).Hash -ne (Get-FileHash "$Out\zip\gearapp.exe").Hash) { throw 'the installer and the archive have different programs' }
Remove-Item -Recurse "$Out\zip"
$has = (Get-Item $app).VersionInfo.ProductVersion
if ($has -ne $version) { throw "installed is $has, not $version" }

# What an update asks of the new version before it replaces the old one.
$probe = Run-App '--probe'
"probe: $probe"
if ($probe -ne 0) { $failed += 'probe' }
$check = Run-App '--check'
"check: $check"
$told = "$env:TEMP\gearapp-check.txt"
if (Test-Path $told) { Get-Content $told; Copy-Item $told $Out } else { $failed += 'check' }

$env:GEARAPP_TRY_REPORTS = 'crash'
"crash: $(Run-App '--demo')"
$log = Get-ChildItem $env:APPDATA, $env:LOCALAPPDATA -Recurse -Filter last-run.log -ErrorAction SilentlyContinue | Where-Object FullName -Match gearapp | Select-Object -First 1
if ($log -and (Select-String -Quiet 'gearapp crash: 0xc0000005 at gearapp.exe\+0x' $log.FullName)) { Get-Content $log.FullName -TotalCount 12 } else { $failed += 'crash report' }
$env:GEARAPP_TRY_REPORTS = 'off'

# With sample devices, on a first start, and as Windows starts it with the user.
foreach ($way in @('demo', '--demo'), @('first-start', ''), @('background', '--background')) {
    if ($way[0] -eq 'demo') { $env:GEARAPP_FORCE_DEMO = '1' } else { Remove-Item Env:GEARAPP_FORCE_DEMO -ErrorAction SilentlyContinue }
    $p = if ($way[1]) { Start-Process $app -ArgumentList $way[1] -PassThru } else { Start-Process $app -PassThru }
    $null = $p.Handle
    Start-Sleep 12
    Save-Screen $way[0]
    $p.Refresh()
    if ($p.HasExited) { "$($way[0]): ended by itself with $($p.ExitCode)"; $failed += $way[0] } else {
        "$($way[0]): running, $([int]($p.WorkingSet64 / 1MB)) MB, window '$($p.MainWindowTitle)'"
        $p.Kill(); $p.WaitForExit()
    }
}
$run = (Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run -ErrorAction SilentlyContinue).GearApp
"starts with Windows: $run"

$p = Start-Process "$env:LOCALAPPDATA\Programs\GearApp\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru -Wait
Start-Sleep 3
if (Test-Path $app) { $failed += 'uninstall' }
if ($failed) { throw "failed: $($failed -join ', ')" }
'all right'
