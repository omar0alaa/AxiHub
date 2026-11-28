package dev.axihub.ui

import kotlinx.coroutines.flow.MutableStateFlow

/**
 * Debug builds only: a pairing token handed in by adb fills the pairing page's code field, so
 * tests need no typing (the HarmonyOS keyboard alters typed tokens):
 *
 *     adb shell am start -n dev.axihub/.ui.MainActivity --es token axihub0:...
 */
object DebugInbox {
    val token = MutableStateFlow<String?>(null)

    /**
     * Debug builds: a theme for this app only, for screenshots of both themes without changing
     * the system setting: `--es theme dark`, `light` or `system`.
     */
    val darkTheme = MutableStateFlow<Boolean?>(null)

    /** The theme chosen in Settings > Appearance ("system", "light", "dark"), applied at once. */
    val themeChanged = MutableStateFlow<String?>(null)
}
