<#
.SYNOPSIS
  Register the unsigned AxiHub.PhoneLine package from out\ for the current user, with Developer
  Mode. For the developer's own machine only. CHANGES SYSTEM STATE (a per-user package
  registration); undo with .\unregister.ps1.

.DESCRIPTION
  Runs, with absolute paths (relative ones fail with "Invalid URI", seen in spike S5):
    Add-AppxPackage -Register out\layout\AppxManifest.xml -ExternalLocation out\ext
  After it, out\ext\axihub-phoneline.exe and out\ext\axihub-phoneline-host.exe run with package
  identity, from any terminal.

  It does not turn Developer Mode on, and it does not touch any other package. If spike S5's
  package still holds a phone's calls, the new package will get "access denied" for that phone
  until the spike releases it (`s5calls unregister`); this script only warns about that.
#>
$ErrorActionPreference = 'Stop'
$out = Join-Path $PSScriptRoot 'out'
$manifest = Join-Path $out 'layout\AppxManifest.xml'
$ext = Join-Path $out 'ext'

if (-not (Test-Path $manifest) -or -not (Test-Path (Join-Path $ext 'axihub-phoneline-host.exe'))) {
    throw 'Nothing built yet. Run .\build-package.ps1 first.'
}
$dev = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense
if ($dev -ne 1) {
    throw 'Developer Mode is off. A loose, unsigned registration needs it (Settings > System > For developers > Developer Mode). Or build a signed package and use .\register.ps1.'
}
if ((Select-String -Path $manifest -Pattern 'Publisher="CN=' -Quiet) -eq $false) {
    throw 'The manifest has no plain-CN publisher; rebuild with .\build-package.ps1.'
}

$spike = @(Get-AppxPackage -Name 'AxiHub.S5CallsSpike*' -ErrorAction SilentlyContinue)
if ($spike.Count -gt 0) {
    Write-Warning ("Spike S5's package ($($spike.Name -join ', ')) is registered. If it still holds the phone's calls, AxiHub.PhoneLine will be denied access " +
        "to that phone. Release it first with: s5calls unregister   (the spike package itself can stay).")
}

$old = @(Get-AppxPackage -Name 'AxiHub.PhoneLine' -ErrorAction SilentlyContinue)
if ($old.Count -gt 0) {
    throw "AxiHub.PhoneLine is already registered ($($old.PackageFullName -join ', ')). Run .\unregister.ps1 first."
}

Add-AppxPackage -Register $manifest -ExternalLocation $ext
$pkg = Get-AppxPackage -Name 'AxiHub.PhoneLine'
Write-Host "Registered $($pkg.PackageFullName)" -ForegroundColor Green
Write-Host "Check identity with:  & `"$ext\axihub-phoneline.exe`" env"
