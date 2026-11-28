<#
.SYNOPSIS
  Register a signed AxiHub.PhoneLine package for the current user, pointing it at the folder that
  holds axihub-phoneline-host.exe. No administrator rights and no Developer Mode needed, provided
  the signing certificate is trusted. CHANGES SYSTEM STATE (a per-user package registration);
  undo with .\unregister.ps1.

.DESCRIPTION
  This is the command Microsoft documents for identity packages in a per-user installer:
    Add-AppxPackage -Path <signed .msix> -ExternalLocation <install folder>
  The desktop app does the same through PackageManager.AddPackageByUriAsync
  (axihub_phoneline::package::register) when the user turns calls on.

  If it fails with 0x800B0109 (CERT_E_UNTRUSTEDROOT), the certificate is self-signed and not
  trusted here: see .\trust-certificate.ps1 and README.md, "Signing".

.PARAMETER Msix
  The signed AxiHub.PhoneLine.msix.

.PARAMETER ExternalLocation
  The folder with axihub-phoneline-host.exe (for an installed AxiHub, its install folder).
#>
param(
    [Parameter(Mandatory = $true)][string]$Msix,
    [Parameter(Mandatory = $true)][string]$ExternalLocation
)
$ErrorActionPreference = 'Stop'
$Msix = (Resolve-Path $Msix).Path
$ExternalLocation = (Resolve-Path $ExternalLocation).Path.TrimEnd('\')
if (-not (Test-Path (Join-Path $ExternalLocation 'axihub-phoneline-host.exe'))) {
    throw "$ExternalLocation does not contain axihub-phoneline-host.exe."
}
$sig = Get-AuthenticodeSignature $Msix
if ($sig.Status -eq 'NotSigned') {
    throw 'The package is not signed. Build it with -CertificatePath, or use .\register-dev.ps1 with Developer Mode.'
}
$old = @(Get-AppxPackage -Name 'AxiHub.PhoneLine' -ErrorAction SilentlyContinue)
if ($old.Count -gt 0) {
    throw "AxiHub.PhoneLine is already registered ($($old.PackageFullName -join ', ')). Run .\unregister.ps1 first, or build a higher version."
}
Add-AppxPackage -Path $Msix -ExternalLocation $ExternalLocation
$pkg = Get-AppxPackage -Name 'AxiHub.PhoneLine'
Write-Host "Registered $($pkg.PackageFullName) with external location $ExternalLocation" -ForegroundColor Green
