# AxiHub Android: builds the Rust core for arm64-v8a, generates its Kotlin bindings and
# assembles the debug APK. One command, from any directory:
#
#   powershell -ExecutionPolicy Bypass -File android\build-apk.ps1            # debug APK
#   powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -Test      # also run unit tests
#   powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -SkipRust  # Kotlin changes only
#   powershell -ExecutionPolicy Bypass -File android\build-apk.ps1 -Release   # release APK
#
# -Release builds the release variant (not debuggable, not shrunk) into android\dist\axihub-release.apk.
# It is signed with the key in the properties file named by $env:AXIHUB_SIGNING_PROPERTIES, or in the
# git-ignored android\signing.local.properties; with neither it falls back to the debug key, so anyone
# can build from source. See android\README.md, "Release signing".
#
# Needs: Rust with the aarch64-linux-android target, cargo-ndk 4.x, JDK 17 (PATH or JAVA_HOME),
# and the Android SDK with platform 36, build-tools 36.1.0 and NDK 28.2.13676358.
# The Gradle wrapper downloads Gradle and the libraries into the user's Gradle cache on first use.
#
# Rust output goes to android\.rust-target, so this build never touches the root target\ folder
# that the desktop and CLI builds use.

param(
    [switch]$Test,
    [switch]$SkipRust,
    [switch]$Release
)

# Native tools write progress to stderr; failures are detected by exit code instead.
$ErrorActionPreference = "Continue"
$android = $PSScriptRoot
$repo = Split-Path $android -Parent
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
$ndkVersion = "28.2.13676358"
$ndk = Join-Path $sdk "ndk\$ndkVersion"
$minSdk = 29
$rustTarget = Join-Path $android ".rust-target"

$env:ANDROID_HOME = $sdk
$env:ANDROID_NDK_HOME = $ndk
$env:CARGO_TARGET_DIR = $rustTarget
# 16 KB page alignment for devices with 16 KB pages (Android 15+). NDK r28 links C code that way
# already; this makes the Rust-linked library explicit too.
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS = "-C link-arg=-Wl,-z,max-page-size=16384"

function Step($msg) { Write-Host "`n==> $msg" -ForegroundColor Cyan }
function Check($what) { if ($LASTEXITCODE -ne 0) { throw "$what failed (exit $LASTEXITCODE)" } }

$hostLib = if ($IsLinux) { "libaxihub_core.so" } elseif ($IsMacOS) { "libaxihub_core.dylib" } else { "axihub_core.dll" }
$bindgen = Join-Path $rustTarget ("debug\uniffi-bindgen" + $(if ($IsLinux -or $IsMacOS) { "" } else { ".exe" }))
$bindingsRoot = Join-Path $android "app\src\main\java"
$jniDir = Join-Path $android "app\src\main\jniLibs\arm64-v8a"
$so = Join-Path $rustTarget "aarch64-linux-android\android\libaxihub_core.so"

# Run from the repository root: library-mode binding generation reads core\uniffi.toml through
# `cargo metadata` of the root workspace.
Push-Location $repo
try {
    if (-not $SkipRust) {
        Step "1/5 uniffi-bindgen (android\tools\uniffi-bindgen)"
        cargo build --manifest-path (Join-Path $android "tools\uniffi-bindgen\Cargo.toml")
        Check "cargo build uniffi-bindgen"

        Step "2/5 Host build of axihub-core (the bindings are generated from it)"
        cargo build -p axihub-core --lib
        Check "host cargo build"

        Step "3/5 Kotlin bindings (package dev.axihub.core)"
        $generated = Join-Path $bindingsRoot "dev\axihub\core"
        if (Test-Path $generated) { Remove-Item -Recurse -Force $generated }
        & $bindgen generate (Join-Path $rustTarget "debug\$hostLib") --language kotlin --no-format --out-dir $bindingsRoot
        Check "uniffi-bindgen generate"

        Step "4/5 Native library for arm64-v8a (cargo-ndk, API $minSdk, profile android)"
        # rustc embeds source paths (panic messages and the like) in the library. Rewrite the build
        # machine's folders, so the APK does not carry the builder's user name or folder layout. These
        # flags replace the target-specific variable above, so the 16 KB page flag is repeated. (The
        # encoded form separates flags with 0x1f, so folders with spaces are fine; when several
        # prefixes match one path rustc uses the last, so the broad one comes first.)
        $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
        $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE ".rustup" }
        $env:CARGO_ENCODED_RUSTFLAGS = @(
            "-C", "link-arg=-Wl,-z,max-page-size=16384",
            "--remap-path-prefix=$env:USERPROFILE=~",
            "--remap-path-prefix=$cargoHome=cargo",
            "--remap-path-prefix=$rustupHome=rustup",
            "--remap-path-prefix=$repo=axihub"
        ) -join [char]0x1f
        cargo ndk -t arm64-v8a --platform $minSdk build --profile android -p axihub-core
        $ndkExit = $LASTEXITCODE
        Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
        $LASTEXITCODE = $ndkExit
        Check "cargo ndk"
        if (Test-Path $jniDir) { Remove-Item -Recurse -Force $jniDir }
        New-Item -ItemType Directory -Force $jniDir | Out-Null
        # Copy only our library: cargo-ndk's -o would also copy iroh's own cdylib artifacts.
        Copy-Item $so $jniDir -ErrorAction Stop
    } else {
        Step "Skipping the Rust steps (-SkipRust)"
        if (-not (Test-Path (Join-Path $jniDir "libaxihub_core.so"))) { throw "no native library yet: run once without -SkipRust" }
    }
} finally {
    Pop-Location
}

Step ("5/5 " + $(if ($Release) { "Release" } else { "Debug" }) + " APK (Gradle wrapper)")
"sdk.dir=" + ($sdk -replace '\\', '\\' -replace ':', '\:') | Out-File -Encoding ascii (Join-Path $android "local.properties")
Push-Location $android
try {
    $tasks = @($(if ($Release) { "assembleRelease" } else { "assembleDebug" }))
    if ($Test) { $tasks += "testDebugUnitTest" }
    # --no-daemon: a daemon keeps the console handles of a redirected PowerShell call open.
    .\gradlew.bat @tasks --console=plain --no-daemon --warning-mode all
    Check "gradle $($tasks -join ' ')"
} finally {
    Pop-Location
}

$variant = if ($Release) { "release" } else { "debug" }
$apk = Join-Path $android "app\build\outputs\apk\$variant\app-$variant.apk"
$dist = Join-Path $android "dist"
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item $apk (Join-Path $dist "axihub-$variant.apk") -Force
Write-Host "`nAPK: $(Join-Path $dist "axihub-$variant.apk") ($([math]::Round((Get-Item $apk).Length / 1MB, 2)) MB)"
if (Test-Path $so) { Write-Host "Native library before packaging: $([math]::Round((Get-Item $so).Length / 1MB, 2)) MB" }
