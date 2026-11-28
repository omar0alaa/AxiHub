<#
.SYNOPSIS
  Trust a self-signed package-signing certificate (.cer, public part only) on this computer, so a
  package signed with it can be registered. CHANGES SYSTEM STATE: adds the certificate to a
  Trusted People store.

.DESCRIPTION
  Microsoft's identity-package guide: "When using a self-signed certificate ... you must add its
  public certificate to the Trusted People certificate store before Add-AppxPackage will accept
  it" - Cert:\CurrentUser\TrustedPeople for a per-user install (no elevation), or
  Cert:\LocalMachine\TrustedPeople (elevated) for every user. Never the Root store.

  What trusting means: Windows will accept any package signed with this certificate's private key
  for this user. Whoever holds the .pfx can sign packages this computer will install without
  further questions, so trust only a certificate whose key you control or whose owner you trust.

.PARAMETER Cer
  The public certificate file.

.PARAMETER Scope
  CurrentUser (default) or LocalMachine (run elevated).
#>
param(
    [Parameter(Mandatory = $true)][string]$Cer,
    [ValidateSet('CurrentUser', 'LocalMachine')][string]$Scope = 'CurrentUser'
)
$ErrorActionPreference = 'Stop'
if ([System.IO.Path]::GetExtension($Cer) -ieq '.pfx') { throw 'Pass the .cer (public part), never the .pfx.' }
$c = Import-Certificate -FilePath $Cer -CertStoreLocation "Cert:\$Scope\TrustedPeople"
Write-Host "Trusted $($c.Subject) (thumbprint $($c.Thumbprint)) in Cert:\$Scope\TrustedPeople"
Write-Host "Undo: Remove-Item Cert:\$Scope\TrustedPeople\$($c.Thumbprint)"
