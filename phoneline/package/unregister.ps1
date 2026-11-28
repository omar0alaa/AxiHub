<#
.SYNOPSIS
  Remove the AxiHub.PhoneLine package for the current user. CHANGES SYSTEM STATE.

.DESCRIPTION
  Removing the package also drops any phone's hands-free registration it holds (seen in spike
  S5), so another app (Phone Link) can take that phone's calls again. To release a phone but
  keep the package, run `axihub-phoneline unregister` instead.
  Spike S5's own packages (AxiHub.S5CallsSpike*) are not touched.
#>
$ErrorActionPreference = 'Stop'
$pkgs = @(Get-AppxPackage -Name 'AxiHub.PhoneLine' -ErrorAction SilentlyContinue)
if ($pkgs.Count -eq 0) {
    Write-Host 'AxiHub.PhoneLine is not registered for this user.'
    return
}
foreach ($p in $pkgs) {
    Remove-AppxPackage -Package $p.PackageFullName
    Write-Host "Removed $($p.PackageFullName)"
}
