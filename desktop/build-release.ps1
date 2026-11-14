# AxiHub desktop: the Windows release build (NSIS installer), from any directory:
#
#   powershell -ExecutionPolicy Bypass -File desktop\build-release.ps1
#
# This is `pnpm tauri build --bundles nsis` with one addition: rustc is told to rewrite the build
# machine's folders in the paths it embeds in the program (panic messages and the like), so the
# published installer does not carry the builder's user name or folder layout. The installer is
# written to desktop\src-tauri\target\release\bundle\nsis\.

$ErrorActionPreference = "Continue"
$desktop = $PSScriptRoot
$repo = Split-Path $desktop -Parent
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE ".rustup" }

# CARGO_ENCODED_RUSTFLAGS separates flags with 0x1f, so folders with spaces in their names are fine.
# When several prefixes match one path, rustc uses the last, so the broad one comes first.
$flags = @(
    "--remap-path-prefix=$env:USERPROFILE=~",
    "--remap-path-prefix=$cargoHome=cargo",
    "--remap-path-prefix=$rustupHome=rustup",
    "--remap-path-prefix=$repo=axihub"
)
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f

Push-Location $desktop
try {
    pnpm tauri build --bundles nsis
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed (exit $LASTEXITCODE)" }
} finally {
    Pop-Location
}
