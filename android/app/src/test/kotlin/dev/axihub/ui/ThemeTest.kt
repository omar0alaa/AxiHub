package dev.axihub.ui

import androidx.compose.ui.graphics.Color
import dev.axihub.core.NetworkKind
import dev.axihub.hub.AndroidStatusProvider
import dev.axihub.hub.NsdBridge
import dev.axihub.ui.theme.DarkColors
import dev.axihub.ui.theme.LightColors
import dev.axihub.ui.theme.Springs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.InetAddress
import kotlin.math.roundToInt

class ThemeTest {
    private fun hex(c: Color) = "#%02X%02X%02X".format((c.red * 255).roundToInt(), (c.green * 255).roundToInt(), (c.blue * 255).roundToInt())

    @Test
    fun `the colour tokens are the design's, in both themes`() {
        // design/tabletop/css/tokens.css
        assertEquals("#EDECE8", hex(LightColors.wall))
        assertEquals("#E0DED8", hex(LightColors.desk))
        assertEquals("#2F5BFF", hex(LightColors.accent))
        assertEquals("#161615", hex(LightColors.ink))
        assertEquals("#111112", hex(DarkColors.wall))
        assertEquals("#7D97FF", hex(DarkColors.accent))
        assertEquals("#18915A", hex(LightColors.live))
        assertEquals("#0C0D0F", hex(LightColors.glass))
        assertEquals("#050506", hex(DarkColors.glass))
        // Paper lying on the desk takes one more step of lightness, in dark only.
        assertEquals(LightColors, LightColors.onDesk())
        assertEquals("#29292C", hex(DarkColors.onDesk().paper))
        // The rim light around objects exists only in dark.
        assertEquals(0f, LightColors.rim.alpha)
        assertTrue(DarkColors.rim.alpha > 0f)
    }

    @Test
    fun `the springs are the design's presets`() {
        // dampingRatio = damping / (2 sqrt(stiffness * mass)), spec/android.md section 6.
        assertEquals(40.0 / (2 * Math.sqrt(520.0)), Springs.SNAPPY_RATIO.toDouble(), 0.01)
        assertEquals(30.0 / (2 * Math.sqrt(260.0)), Springs.SMOOTH_RATIO.toDouble(), 0.01)
        assertEquals(22.0 / (2 * Math.sqrt(380.0)), Springs.BOUNCY_RATIO.toDouble(), 0.01)
        assertEquals(22.0 / (2 * Math.sqrt(140.0)), Springs.GENTLE_RATIO.toDouble(), 0.01)
        assertEquals(520f, Springs.SNAPPY_STIFFNESS)
        assertEquals(140f, Springs.GENTLE_STIFFNESS)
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
