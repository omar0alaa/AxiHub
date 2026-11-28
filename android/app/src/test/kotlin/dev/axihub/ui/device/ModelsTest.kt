package dev.axihub.ui.device

import dev.axihub.core.DeviceType
import dev.axihub.core.Platform
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.sqrt

class ModelsTest {
    @Test
    fun `this device is recognised from its Android build model`() {
        assertEquals("oneplus-ace-3", Models.select(DeviceType.PHONE, Platform.ANDROID, buildModel = "PJE110").id)
        assertEquals("oneplus-ace-3", Models.select(DeviceType.PHONE, Platform.ANDROID, buildModel = "CPH2609").id)
        assertEquals("matepad-11-5-s", Models.select(DeviceType.TABLET, Platform.ANDROID, buildModel = "SLG_W09").id)
        assertEquals("an unknown phone gets the generic phone", "generic-phone", Models.select(DeviceType.PHONE, Platform.ANDROID, buildModel = "SM-S921B").id)
    }

    @Test
    fun `other devices are recognised from words in their name, within their kind`() {
        assertEquals("thinkpad-x1", Models.select(DeviceType.LAPTOP, Platform.LINUX, name = "Work ThinkPad").id)
        assertEquals("thinkpad-x1", Models.select(DeviceType.LAPTOP, Platform.WINDOWS, name = "X1 Carbon").id)
        assertEquals("matepad-11-5-s", Models.select(DeviceType.TABLET, Platform.ANDROID, name = "MatePad tablet").id)
        assertEquals("oneplus-ace-3", Models.select(DeviceType.PHONE, Platform.ANDROID, name = "OnePlus 12R").id)
        // A name that names another kind does not change the drawing.
        assertEquals("generic-desktop", Models.select(DeviceType.DESKTOP, Platform.WINDOWS, name = "ThinkPad dock PC").id)
        assertEquals("generic-laptop", Models.select(DeviceType.LAPTOP, Platform.LINUX, name = "Linux laptop").id)
    }

    @Test
    fun `the user's choice wins when it fits the kind, and is ignored when it does not`() {
        assertEquals("desktop-tower", Models.select(DeviceType.DESKTOP, Platform.WINDOWS, name = "Study PC", override = "desktop-tower").id)
        assertEquals("generic-desktop", Models.select(DeviceType.DESKTOP, Platform.WINDOWS, name = "Study PC", override = "oneplus-ace-3").id)
        assertEquals("generic-tablet", Models.select(DeviceType.TABLET, Platform.ANDROID, name = "MatePad", override = "generic-tablet").id)
        assertEquals("generic-phone", Models.select(DeviceType.PHONE, override = "no-such-model").id)
    }

    @Test
    fun `every kind has a deliberate generic drawing, and the choices cover each kind`() {
        for (kind in Kind.entries) {
            assertTrue(Models.generic(kind).generic)
            assertEquals(kind, Models.generic(kind).kind)
            assertTrue(Models.choices(kind).size >= 2)
        }
        // The generic laptop is aluminium, so it is visibly not the ThinkPad.
        assertEquals(Body.ALU, Models.GENERIC_LAPTOP.body)
        assertEquals(Body.CARBON, Models.THINKPAD_X1.body)
    }

    @Test
    fun `size grows with the square root of real size`() {
        val k = 14f
        val phone = Models.measure(Models.ONEPLUS_ACE_3, k)
        val pc = Models.measure(Models.DESKTOP_TOWER, k)
        // pxPerMm = k / sqrt(diagonal of the bounding box)
        val box = Models.box(Models.ONEPLUS_ACE_3)
        assertEquals(k / sqrt(hypot(box.w, box.h)), phone.s, 1e-4f)
        // DESIGN.md 3.1: a 6.7-inch phone at k = 14 is about 170 px tall, the desktop beside it
        // taller but nowhere near its real size (devices.js gives 209 px).
        assertTrue("phone ${phone.h}", abs(phone.h - 170f) < 12f)
        assertTrue("desktop ${pc.h}", pc.h in 200f..250f)
    }

    @Test
    fun `the glass sits inside the frame, minus the bezels`() {
        val g = Models.atScale(Models.ONEPLUS_ACE_3, 1f)
        assertEquals(1f + 1.9f, g.screen.x, 1e-4f)
        assertEquals(2.1f, g.screen.y, 1e-4f)
        assertEquals(75.3f - 3.8f, g.screen.w, 1e-3f)
        assertEquals(163.3f - 4.6f, g.screen.h, 1e-3f)
        // A laptop's lid sits under its camera bar.
        val lap = Models.atScale(Models.THINKPAD_X1, 1f)
        assertEquals(3.6f + 9.5f, lap.screen.y, 1e-4f)
        // Fitting keeps the proportions and fills one side.
        val fit = Models.fit(Models.MATEPAD_11_5_S, 360f, 230f)
        assertTrue(fit.w <= 360.01f && fit.h <= 230.01f)
        assertTrue(abs(fit.w - 360f) < 0.01f || abs(fit.h - 230f) < 0.01f)
    }
}
