import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// Release signing. The key is never in the repository. The properties file (storeFile, keyAlias,
// storePassword, keyPassword) is found through the environment variable AXIHUB_SIGNING_PROPERTIES
// (its path), or else the git-ignored file android/signing.local.properties. With neither, the
// release variant is signed with the debug key, so anyone can still build from source (such an APK
// cannot update one signed with the real key). See android/README.md, "Release signing".
val signingProps: Properties? = run {
    val fromEnv = System.getenv("AXIHUB_SIGNING_PROPERTIES")?.takeIf { it.isNotBlank() }?.let { file(it) }
    val file = fromEnv ?: rootProject.file("signing.local.properties")
    if (!file.isFile) return@run null
    Properties().apply { file.inputStream().use { load(it) } }
        .takeIf { p -> listOf("storeFile", "keyAlias", "storePassword", "keyPassword").all { !p.getProperty(it).isNullOrBlank() } && file(p.getProperty("storeFile")).isFile }
}

logger.lifecycle(
    if (signingProps != null) "Release signing: the key from the signing properties file"
    else "Release signing: no signing properties found; the release variant uses the debug key",
)

android {
    namespace = "dev.axihub"
    // Newest platform installed on the build machine. Pinned so AGP never downloads SDK packages.
    compileSdk = 36
    buildToolsVersion = "36.1.0"
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "dev.axihub"
        // HarmonyOS 4.3 on the MatePad reports Android 12 (API 31); 29 leaves margin.
        minSdk = 29
        targetSdk = 36
        versionCode = 7
        versionName = "0.6.0"
        // The core is built for arm64 only: both devices are arm64.
        ndk { abiFilters += "arm64-v8a" }
    }

    signingConfigs {
        if (signingProps != null) {
            create("release") {
                storeFile = file(signingProps.getProperty("storeFile"))
                keyAlias = signingProps.getProperty("keyAlias")
                storePassword = signingProps.getProperty("storePassword")
                keyPassword = signingProps.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isDebuggable = false
            // Code shrinking (R8) stays off: UniFFI's generated Kotlin and JNA find the native library's
            // functions and callback interfaces by name and by reflection, which shrinking and renaming
            // would break, and the APK is dominated by the 27 MB native library anyway. A keep-rule set
            // would have to be tested on a device first.
            isMinifyEnabled = false
            isShrinkResources = false
            signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
        // Only for the compile-time copy of android.content.IOnPrimaryClipChangedListener that the
        // shell worker subclasses (src/main/aidl).
        aidl = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
        // For the opt-in screen renders (ScreenRenders.kt, Robolectric): the app's resources and fonts.
        unitTests.isIncludeAndroidResources = true
        unitTests.all { test ->
            // gradlew testDebugUnitTest -Paxihub.renders=<folder> renders the screens to PNG files.
            project.findProperty("axihub.renders")?.let {
                test.systemProperty("axihub.renders", it.toString())
                // Optional: only some screens (name prefixes, comma-separated), and 2x files.
                project.findProperty("axihub.renders.only")?.let { o -> test.systemProperty("axihub.renders.only", o.toString()) }
                project.findProperty("axihub.renders.scale")?.let { o -> test.systemProperty("axihub.renders.scale", o.toString()) }
                // Robolectric keeps some process-wide state between tests; each render test gets its own JVM.
                test.forkEvery = 1
            }
            test.maxHeapSize = "2g"
        }
    }

    packaging {
        // Native libraries stay uncompressed and 16 KB aligned in the APK (16 KB-page devices).
        jniLibs {
            useLegacyPackaging = false
            // JNA ships libjnidispatch.so already stripped; say so instead of a build warning.
            keepDebugSymbols += "**/libjnidispatch.so"
        }
    }
}

// Newest versions that still compile against API 36 (Compose 1.12, androidx.core 1.19 and
// lifecycle 2.11 need compileSdk 37, which is not installed). No Google Play Services or
// Firebase artifact anywhere: the tablet has none. ZXing core is a plain Java library.
dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.06.01"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.core:core-ktx:1.18.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.10.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    // UniFFI's Kotlin bindings call the Rust library through JNA. The @aar carries libjnidispatch.so.
    implementation("net.java.dev.jna:jna:5.19.1@aar")
    // QR codes: ZXing core encodes and decodes; CameraX feeds it camera frames.
    implementation("com.google.zxing:core:3.5.3")
    implementation("androidx.camera:camera-camera2:1.5.1")
    implementation("androidx.camera:camera-lifecycle:1.5.1")
    implementation("androidx.camera:camera-view:1.5.1")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.11.0")
    // Only for the opt-in screen renders; nothing of it goes into the APK.
    testImplementation("org.robolectric:robolectric:4.16")
}
