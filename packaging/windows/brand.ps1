# Puts the icon, the version and the 3D models into gearapp.exe: Blood links no resource files.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Icon, [Parameter(Mandatory)][string]$Version, [string]$Models, [switch]$PrivateModels)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace GearApp -Name Res -MemberDefinition @'
[DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] public static extern IntPtr BeginUpdateResourceW(string file, bool delete);
[DllImport("kernel32", SetLastError = true)] public static extern bool UpdateResourceW(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, int size);
[DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true, EntryPoint = "UpdateResourceW")] public static extern bool UpdateNamedResourceW(IntPtr h, IntPtr type, string name, ushort lang, byte[] data, int size);
[DllImport("kernel32", SetLastError = true)] public static extern bool EndUpdateResourceW(IntPtr h, bool discard);
'@

function Join-Bytes([object[]]$Parts) { $all = New-Object Collections.Generic.List[byte]; foreach ($p in $Parts) { $all.AddRange([byte[]]$p) }; , $all.ToArray() }
function Get-Word([int]$N) { , [BitConverter]::GetBytes([uint16]$N) }
function Get-Text([string]$S) { , [Text.Encoding]::Unicode.GetBytes($S + "`0") }
function Get-Padded([byte[]]$B) { , [byte[]]($B + (New-Object byte[] ((4 - $B.Length % 4) % 4))) }
# One node of a version block: length, length of the value, whether it is text, name, value, children.
function New-Node([string]$Name, [byte[]]$Value, [int]$ValueLength, [int]$IsText, [object[]]$Children) {
    $head = Get-Padded (Join-Bytes @((Get-Word 0), (Get-Word $ValueLength), (Get-Word $IsText), (Get-Text $Name)))
    $node = Join-Bytes @($head, $Value)
    foreach ($c in $Children) { $node = Join-Bytes @((Get-Padded $node), $c) }
    [BitConverter]::GetBytes([uint16]$node.Length).CopyTo($node, 0)
    , $node
}

$n = [int[]]($Version.Split('.') + '0')
$fixed = Join-Bytes (@(4277077181, 0x10000, ($n[0] * 65536 + $n[1]), ($n[2] * 65536), ($n[0] * 65536 + $n[1]), ($n[2] * 65536), 0x3f, 0, 0x40004, 1, 0, 0, 0) | ForEach-Object { , [BitConverter]::GetBytes([uint32]$_) })
$strings = foreach ($s in @(@('CompanyName', 'Dino-VN'), @('FileDescription', 'GearApp'), @('FileVersion', $Version), @('InternalName', 'gearapp'), @('OriginalFilename', 'gearapp.exe'), @('ProductName', 'GearApp'), @('ProductVersion', $Version))) {
    , (New-Node $s[0] (Get-Text $s[1]) ($s[1].Length + 1) 1 @())
}
$none = [byte[]]@()
$table = New-Node '040904b0' $none 0 1 $strings
$language = New-Node 'Translation' ([byte[]](9, 4, 0xb0, 4)) 4 0 @()
$block = New-Node 'VS_VERSION_INFO' $fixed 52 0 @((New-Node 'StringFileInfo' $none 0 1 @(, $table)), (New-Node 'VarFileInfo' $none 0 1 @(, $language)))

$ico = [IO.File]::ReadAllBytes((Resolve-Path $Icon))
$count = [BitConverter]::ToUInt16($ico, 4)
$h = [GearApp.Res]::BeginUpdateResourceW((Resolve-Path $Exe).Path, $false)
if ($h -eq [IntPtr]::Zero) { throw "cannot open $Exe" }
$ok = $true
$group = [byte[]]$ico[0..5]
for ($i = 0; $i -lt $count; $i++) {
    $at = 6 + 16 * $i
    $size = [BitConverter]::ToInt32($ico, $at + 8)
    $from = [BitConverter]::ToInt32($ico, $at + 12)
    $image = New-Object byte[] $size
    [Array]::Copy($ico, $from, $image, 0, $size)
    $ok = $ok -and [GearApp.Res]::UpdateResourceW($h, [IntPtr]3, [IntPtr]($i + 1), 1033, $image, $size)
    $group += $ico[$at..($at + 11)] + [BitConverter]::GetBytes([uint16]($i + 1))
}
$ok = $ok -and [GearApp.Res]::UpdateResourceW($h, [IntPtr]14, [IntPtr]1, 1033, $group, $group.Length)
$ok = $ok -and [GearApp.Res]::UpdateResourceW($h, [IntPtr]16, [IntPtr]1, 1033, $block, $block.Length)
# Named after the model, in capitals as FindResourceW wants them. native/vault.c reads them.
# Those of shark-* are private copies, see .gitignore: only a build for this computer takes them.
$named = if ($Models) { @(Get-ChildItem "$Models\*.gm3d.enc" | Where-Object { $PrivateModels -or $_.Name -notlike 'shark-*' }) } else { @() }
foreach ($m in $named) {
    $data = [IO.File]::ReadAllBytes($m.FullName)
    $ok = $ok -and [GearApp.Res]::UpdateNamedResourceW($h, [IntPtr]10, $m.Name.Replace('.gm3d.enc', '').ToUpperInvariant(), 1033, $data, $data.Length)
}
if (-not [GearApp.Res]::EndUpdateResourceW($h, -not $ok) -or -not $ok) { throw "cannot write the resources of $Exe" }
"brand: $count icon sizes, version $Version, $($named.Count) models"
