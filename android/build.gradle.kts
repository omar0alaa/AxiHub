// AGP 9.5.1 (needs Gradle >= 9.6.0) compiles Kotlin itself; only the Compose compiler plugin is
// applied on top. Versions as in spike S2, checked on 2026-11-13.
plugins {
    id("com.android.application") version "9.5.1" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.4.21" apply false
}
