param(
  [Parameter(Mandatory = $true)]
  [string[]]$Files,
  [string]$CertSubject = "CN=GearApp Self-Signed"
)

$ErrorActionPreference = "Stop"

$cert = $null

# 1. Optional persistent PFX from CI secret (GEARAPP_WIN_PFX_BASE64 + GEARAPP_WIN_PFX_PASSWORD)
if ($env:GEARAPP_WIN_PFX_BASE64) {
  $pfxPath = Join-Path $env:TEMP "gearapp-codesign.pfx"
  [IO.File]::WriteAllBytes($pfxPath, [Convert]::FromBase64String($env:GEARAPP_WIN_PFX_BASE64))
  $pass = if ($env:GEARAPP_WIN_PFX_PASSWORD) { $env:GEARAPP_WIN_PFX_PASSWORD } else { "" }
  $flags = [Security.Cryptography.X509Certificates.X509KeyStorageFlags]::Exportable
  $cert = New-Object Security.Cryptography.X509Certificates.X509Certificate2($pfxPath, $pass, $flags)
  Remove-Item -Force $pfxPath -ErrorAction SilentlyContinue
}

# 2. Reuse existing user self-signed cert in Cert:\CurrentUser\My if present
if (-not $cert) {
  $cert = Get-ChildItem -Path Cert:\CurrentUser\My -CodeSigningCert -ErrorAction SilentlyContinue |
    Where-Object { $_.Subject -eq $CertSubject } |
    Sort-Object NotAfter -Descending |
    Select-Object -First 1
}

# 3. Create a self-signed Code Signing certificate in Cert:\CurrentUser\My
if (-not $cert) {
  Write-Host "Creating self-signed Windows Code Signing certificate ($CertSubject)..."
  $cert = New-SelfSignedCertificate `
    -Type CodeSigningCert `
    -Subject $CertSubject `
    -CertStoreLocation "Cert:\CurrentUser\My" `
    -NotAfter (Get-Date).AddYears(10)
}

foreach ($f in $Files) {
  if (Test-Path $f) {
    Write-Host "Signing $f with $($cert.Subject) ($($cert.Thumbprint))..."
    $res = Set-AuthenticodeSignature -FilePath $f -Certificate $cert -HashAlgorithm SHA256
    if (-not $res.SignerCertificate) {
      throw "Authenticode signing failed for ${f}: $($res.StatusMessage)"
    }
    Write-Host "  Signed by: $($res.SignerCertificate.Subject) (Status: $($res.Status))"
  }
}
