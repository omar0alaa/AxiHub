<#
.SYNOPSIS
  Build the AxiHub.PhoneLine identity package and the two programs that carry its identity.
  Changes nothing outside phoneline\package\out: it registers, installs and trusts nothing.

.DESCRIPTION
  Output, under phoneline\package\out:
    layout\                  AppxManifest.xml (publisher and version filled in) + phoneline-assets\
    ext\                     the external location: axihub-phoneline-host.exe and axihub-phoneline.exe
                             with the identity manifest embedded, + phoneline-assets\
    AxiHub.PhoneLine.msix    layout\ packed (signed when -CertificatePath is given)

  Then, once per user (see README.md, "One-time setup"):
    Developer Mode on:  .\register-dev.ps1               (loose registration, no signing)
    otherwise:          .\register.ps1 -Msix ...\AxiHub.PhoneLine.msix -ExternalLocation <folder>

.PARAMETER Publisher
  The package publisher. Must equal the Subject of the signing certificate exactly. The default
  suits a Developer Mode registration (unsigned, plain CN).

.PARAMETER Version
  Four-part package version. Defaults to the crate version with a .0 revision. Raise it for every
  rebuild that has to replace a registered package.

.PARAMETER CertificatePath
  A .pfx to sign the .msix with (signtool). Its Subject must equal -Publisher.

.PARAMETER CertificatePassword
  The .pfx password, as a SecureString (Read-Host -AsSecureString).

.PARAMETER SkipCargo
  Reuse phoneline\target\release\*.exe as they are.
#>
param(
    [string]$Publisher = 'CN=AxiHub Dev',
    [string]$Version,
    [string]$CertificatePath,
    [securestring]$CertificatePassword,
    [switch]$SkipCargo
)

$ErrorActionPreference = 'Stop'
$pkgDir = $PSScriptRoot
$crate = Split-Path $pkgDir -Parent
$out = Join-Path $pkgDir 'out'
$layout = Join-Path $out 'layout'
$ext = Join-Path $out 'ext'
$msix = Join-Path $out 'AxiHub.PhoneLine.msix'

# The newest Windows SDK that has the tools.
function Find-SdkTool([string]$name) {
    $root = 'C:\Program Files (x86)\Windows Kits\10\bin'
    $hit = Get-ChildItem $root -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^10\.' } | Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName "x64\$name" } | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $hit) { throw "$name not found. Install the Windows SDK (it ships makeappx, mt and signtool)." }
    $hit
}

# Run a native tool; its stderr is output, not a terminating error (Windows PowerShell 5.1).
function Invoke-Native([string]$what, [scriptblock]$cmd) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try { & $cmd 2>&1 | ForEach-Object { "  $_" } } finally { $ErrorActionPreference = $prev }
    if ($LASTEXITCODE -ne 0) { throw "$what failed (exit $LASTEXITCODE)" }
}

function Escape-Xml([string]$s) { [System.Security.SecurityElement]::Escape($s) }

# 0. Checks.
if ($Publisher -match 'OID\.2\.25\.311729368913984317654407730594956997722') {
    throw 'The unsigned-package OID publisher cannot be used: Windows refuses to start an exe whose embedded manifest names it (spike S5). Use a plain CN, or the Subject of your signing certificate.'
}
if ($Publisher -notmatch '^CN=') { throw "-Publisher must be a distinguished name starting with CN= (got '$Publisher')." }
if (-not $Version) {
    $line = Select-String -Path (Join-Path $crate 'Cargo.toml') -Pattern '^version\s*=\s*"([0-9]+)\.([0-9]+)\.([0-9]+)"' | Select-Object -First 1
    if (-not $line) { throw 'Could not read the version from Cargo.toml; pass -Version.' }
    $m = $line.Matches[0].Groups
    $Version = "$($m[1].Value).$($m[2].Value).$($m[3].Value).0"
}
if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') { throw "-Version must have four parts, like 0.1.0.0 (got '$Version')." }
$makeappx = Find-SdkTool 'makeappx.exe'
$mt = Find-SdkTool 'mt.exe'

# A registered loose package uses out\layout and out\ext in place: do not change files under it.
$registered = @(Get-AppxPackage -Name 'AxiHub.PhoneLine' -ErrorAction SilentlyContinue | Where-Object {
    $_.InstallLocation -and $_.InstallLocation.TrimEnd('\') -ieq $layout
})
if ($registered.Count -gt 0) {
    throw "AxiHub.PhoneLine is registered from $layout. Remove it first (.\unregister.ps1), then build again."
}

# 1. The programs.
if (-not $SkipCargo) {
    Push-Location $crate
    try { Invoke-Native 'cargo build' { cargo build --release --bin axihub-phoneline-host --bin axihub-phoneline } } finally { Pop-Location }
}
$hostExe = Join-Path $crate 'target\release\axihub-phoneline-host.exe'
$cliExe = Join-Path $crate 'target\release\axihub-phoneline.exe'
foreach ($e in $hostExe, $cliExe) { if (-not (Test-Path $e)) { throw "Missing $e" } }

# 2. Fresh output.
foreach ($d in $layout, $ext) {
    if (Test-Path $d) { Remove-Item $d -Recurse -Force }
    New-Item -ItemType Directory -Force $d | Out-Null
}
if (Test-Path $msix) { Remove-Item $msix -Force }
$utf8 = New-Object System.Text.UTF8Encoding $false
$pubXml = Escape-Xml $Publisher

# 3. The package layout: manifest + logos. The logos also go next to the programs, because
#    Microsoft documents identity-package image paths as relative to the external location.
$text = [System.IO.File]::ReadAllText((Join-Path $pkgDir 'AppxManifest.xml'))
$text = $text.Replace('__PUBLISHER__', $pubXml).Replace('__VERSION__', $Version)
if ($text -match '__[A-Z]+__') { throw "Unfilled placeholder in AppxManifest.xml: $($Matches[0])" }
[System.IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'), $text, $utf8)
foreach ($d in $layout, $ext) {
    Copy-Item (Join-Path $pkgDir 'phoneline-assets') (Join-Path $d 'phoneline-assets') -Recurse
}

# 4. The programs, each with the identity manifest embedded. If an exe already carries a
#    manifest (resource #1), merge ours into it instead of replacing it.
$template = [System.IO.File]::ReadAllText((Join-Path $pkgDir 'exe.manifest.template'))
$work = Join-Path $out 'manifests'
New-Item -ItemType Directory -Force $work | Out-Null
foreach ($p in @(
        @{ Exe = $hostExe; AppId = 'PhoneLineHost'; Assembly = 'AxiHub.PhoneLine.Host' },
        @{ Exe = $cliExe; AppId = 'PhoneLineCli'; Assembly = 'AxiHub.PhoneLine.Cli' })) {
    $name = Split-Path $p.Exe -Leaf
    $target = Join-Path $ext $name
    Copy-Item $p.Exe $target
    $manifest = Join-Path $work "$name.manifest"
    $m = $template.Replace('__PUBLISHER__', $pubXml).Replace('__VERSION__', $Version).Replace('__APPID__', $p.AppId).Replace('__ASSEMBLY__', $p.Assembly)
    [System.IO.File]::WriteAllText($manifest, $m, $utf8)
    $existing = Join-Path $work "$name.existing.manifest"
    & $mt -nologo "-inputresource:$target;#1" "-out:$existing" 2>$null | Out-Null
    if ($LASTEXITCODE -eq 0 -and (Test-Path $existing)) {
        Invoke-Native "mt.exe (merge into $name)" { & $mt -nologo -manifest $existing $manifest "-outputresource:$target;#1" }
    } else {
        Invoke-Native "mt.exe (embed into $name)" { & $mt -nologo -manifest $manifest "-outputresource:$target;#1" }
    }
}

# 5. Pack. /nv: the programs are outside the package by design, so skip the file-exists check.
#    makeappx still validates the manifest against the SDK schema.
Invoke-Native 'makeappx' { & $makeappx pack /o /nv /d $layout /p $msix }

# 6. Sign (optional).
if ($CertificatePath) {
    $signtool = Find-SdkTool 'signtool.exe'
    $plain = if ($CertificatePassword) { [System.Net.NetworkCredential]::new('', $CertificatePassword).Password } else { '' }
    $subject = (New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($CertificatePath, $plain)).Subject
    if ($subject -ne $Publisher) { throw "The certificate's Subject is '$subject' but -Publisher is '$Publisher'; they must be identical." }
    Invoke-Native 'signtool' { & $signtool sign /fd SHA256 /f $CertificatePath /p $plain $msix }
}

Write-Host ''
Write-Host "Built AxiHub.PhoneLine $Version, publisher '$Publisher'$(if ($CertificatePath) { ', signed' } else { ', unsigned' }):" -ForegroundColor Green
Get-ChildItem $out -Recurse -File | Where-Object { $_.DirectoryName -ne $work } |
    ForEach-Object { '  ' + $_.FullName.Substring($out.Length + 1) + "  ($($_.Length) bytes)" }
Write-Host ''
Write-Host 'Nothing was registered. Next (once, see README.md "One-time setup"):'
Write-Host '  Developer Mode on:  .\register-dev.ps1'
Write-Host "  signed package:     .\register.ps1 -Msix `"$msix`" -ExternalLocation `"$ext`""
