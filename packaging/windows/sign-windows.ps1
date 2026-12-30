# Signs files with the certificate of packaging\signing-cert.sha1, the same one for every version. -Check: only looks whether they are.
# It is GearApp's own: Windows shows who made the file only as unverified, and SmartScreen still asks.
param([Parameter(Mandatory = $true)][string[]]$Files, [string]$Key = "$env:USERPROFILE\gearapp-signing", [switch]$Check)
$ErrorActionPreference = 'Stop'
$wanted = [IO.File]::ReadAllText("$PSScriptRoot\..\signing-cert.sha1").Trim()
function Assert-Signed([string]$File) {
    $s = Get-AuthenticodeSignature $File
    # UnknownError: whole, but by nobody Windows knows.
    if (-not $s.SignerCertificate -or $s.SignerCertificate.Thumbprint -ne $wanted -or $s.Status -notin 'Valid', 'UnknownError') { throw "${File}: not signed by $wanted, $($s.StatusMessage)" }
    if (-not $s.TimeStamperCertificate) { throw "${File}: the signature has no time" }
}
if ($Check) { foreach ($f in $Files) { Assert-Signed $f; Write-Host "signature is right: $f" }; return }
if (-not (Test-Path "$Key\gearapp.p12")) { throw "no key to sign with in $Key" }
$cert = New-Object Security.Cryptography.X509Certificates.X509Certificate2("$Key\gearapp.p12", [IO.File]::ReadAllText("$Key\password.txt"))
if ($cert.Thumbprint -ne $wanted) { throw "the key in $Key is $($cert.Thumbprint), not $wanted" }
foreach ($f in $Files) {
    # When it was signed, as said by somebody else; they see a hash and not the file.
    foreach ($clock in 'http://timestamp.digicert.com', 'http://timestamp.sectigo.com', 'http://timestamp.globalsign.com/tsa/r6advanced1') {
        try { $null = Set-AuthenticodeSignature -FilePath $f -Certificate $cert -HashAlgorithm SHA256 -TimestampServer $clock } catch { Write-Host "${clock}: $_" }
        $now = Get-AuthenticodeSignature $f
        if ($now.TimeStamperCertificate) { break }
    }
    if (-not $now.TimeStamperCertificate) { throw "${f}: no time from any server" }
    Assert-Signed $f
    Write-Host "signed $f"
}
