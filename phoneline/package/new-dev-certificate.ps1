<#
.SYNOPSIS
  Create a self-signed code-signing certificate for the identity package, and export it as a
  .pfx (private key; keep it secret, never in the repository) and a .cer (public part, what a
  computer trusts). CHANGES STATE: the certificate is created in Cert:\CurrentUser\My.

.DESCRIPTION
  Follows Microsoft's "Create a certificate for package signing": a code-signing EKU and an empty
  Basic Constraints extension. The Subject becomes the package publisher, so build with
    .\build-package.ps1 -Publisher '<Subject>' -CertificatePath <pfx> -CertificatePassword <pwd>

  A self-signed certificate is only trusted where someone imports the .cer (trust-certificate.ps1).
  See README.md, "Signing", for what that means for people installing a release.

.PARAMETER Subject
  For example 'CN=AxiHub Dev'.

.PARAMETER OutDir
  Where the .pfx and .cer go. Choose a folder outside the repository.
#>
param(
    [Parameter(Mandatory = $true)][string]$Subject,
    [Parameter(Mandatory = $true)][string]$OutDir,
    [int]$Years = 3
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$full = [System.IO.Path]::GetFullPath($OutDir)
if ($full.StartsWith($repo, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to write a private key inside the repository ($repo). Choose another -OutDir."
}
New-Item -ItemType Directory -Force $full | Out-Null
$cert = New-SelfSignedCertificate -Type Custom -Subject $Subject -KeyUsage DigitalSignature -FriendlyName 'AxiHub phone-line package signing' `
    -CertStoreLocation 'Cert:\CurrentUser\My' -NotAfter (Get-Date).AddYears($Years) `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
$pwd = Read-Host -AsSecureString 'Password for the .pfx'
$name = ($Subject -replace '^CN=', '' -replace '[^A-Za-z0-9._-]', '_')
Export-PfxCertificate -Cert $cert -FilePath (Join-Path $full "$name.pfx") -Password $pwd | Out-Null
Export-Certificate -Cert $cert -FilePath (Join-Path $full "$name.cer") | Out-Null
Write-Host "Created $Subject (thumbprint $($cert.Thumbprint)) in Cert:\CurrentUser\My"
Write-Host "  private: $(Join-Path $full "$name.pfx")"
Write-Host "  public:  $(Join-Path $full "$name.cer")"
