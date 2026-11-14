package dev.axihub.ui

import androidx.compose.ui.graphics.Color
import dev.axihub.core.NetworkKind
import dev.axihub.hub.AndroidStatusProvider
import dev.axihub.hub.NsdBridge
import dev.axihub.ui.theme.DarkColors
import dev.axihub.ui.theme.LightColors
import dev.axihub.ui.theme.oklch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.InetAddress
import kotlin.math.roundToInt

class ThemeTest {
    private fun hex(c: Color) = "#%02X%02X%02X".format((c.red * 255).roundToInt(), (c.green * 255).roundToInt(), (c.blue * 255).roundToInt())

    @Test
    fun `oklch tokens convert to the same sRGB as the desktop app`() {
        // Reference values computed independently from the CSS oklch() definitions.
        assertEquals("#F3F8F7", hex(LightColors.ground))
        assertEquals("#0B3733", hex(LightColors.rail))
        assertEquals("#01514A", hex(LightColors.accent))
        assertEquals("#121B1B", hex(DarkColors.ground))
        assertEquals("#5CDD6D", hex(LightColors.liveOnRail))
        assertEquals("#FFFFFF", hex(oklch(100.0, 0.0, 0.0)))
        assertEquals("#000000", hex(oklch(0.0, 0.0, 0.0)))
    }

    @Test
    fun `status provider helpers`() {
        assertEquals(64, AndroidStatusProvider.batteryPercent(64, 100))
        assertEquals(50, AndroidStatusProvider.batteryPercent(128, 256))
        assertNull(AndroidStatusProvider.batteryPercent(-1, 100))
        assertEquals(NetworkKind.WIFI, AndroidStatusProvider.networkKind(wifi = true, ethernet = false, cellular = true))
        assertEquals(NetworkKind.CELLULAR, AndroidStatusProvider.networkKind(wifi = false, ethernet = false, cellular = true))
        assertNull(AndroidStatusProvider.networkKind(wifi = false, ethernet = false, cellular = false))
    }

    @Test
    fun `NsdManager addresses are passed to the core as ip-port`() {
        assertEquals("10.0.0.2:47800", NsdBridge.formatAddress(InetAddress.getByName("10.0.0.2"), 47800))
        val v6 = NsdBridge.formatAddress(InetAddress.getByName("2001:db8::1"), 5000)!!
        // Android prints the short form, the desktop JVM the long one; the core parses both.
        assertTrue(v6, v6.startsWith("[2001:db8:") && v6.endsWith("]:5000"))
        assertNull("link-local IPv6 needs a scope the core cannot use", NsdBridge.formatAddress(InetAddress.getByName("fe80::1"), 5000))
    }
}
