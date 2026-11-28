package dev.axihub.screen

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AnnexBTest {
    private fun b(vararg v: Int) = ByteArray(v.size) { v[it].toByte() }
    private val sc4 = b(0, 0, 0, 1)
    private val sc3 = b(0, 0, 1)
    private val sps = b(0x67, 0x42, 0x00, 0x1F, 0xAA)
    private val pps = b(0x68, 0xCE, 0x3C, 0x80)
    private val idr = b(0x65, 0x88, 0x84, 0x00, 0x10)
    private val slice = b(0x41, 0x9A, 0x02)
    private val config = sc4 + sps + sc4 + pps

    @Test
    fun `units are found after three- and four-byte start codes`() {
        val data = sc4 + sps + sc3 + pps + sc4 + idr
        val units = AnnexB.units(data)
        assertEquals(listOf(AnnexB.NAL_SPS, AnnexB.NAL_PPS, AnnexB.NAL_IDR), units.map { it.type })
        assertEquals(0, units[0].start)
        assertEquals(4, units[0].payload)
        // The SPS ends where the three-byte start code begins.
        assertEquals(9, units[0].end)
        assertEquals(9, units[1].start)
        assertEquals(12, units[1].payload)
        // A four-byte start code's leading zero is not part of the PPS.
        assertEquals(16, units[1].end)
        assertEquals(data.size, units[2].end)
        assertEquals(idr.size, units[2].payloadSize)
    }

    @Test
    fun `bytes before the first start code and an empty stream yield nothing odd`() {
        assertTrue(AnnexB.units(ByteArray(0)).isEmpty())
        assertTrue(AnnexB.units(b(1, 2, 3)).isEmpty())
        val units = AnnexB.units(b(7, 7) + sc3 + slice)
        assertEquals(listOf(AnnexB.NAL_SLICE), units.map { it.type })
        assertEquals(2, units[0].start)
    }

    @Test
    fun `config detection needs both parameter sets and nothing that is a picture`() {
        assertTrue(AnnexB.isConfig(AnnexB.units(config)))
        assertFalse(AnnexB.isConfig(AnnexB.units(sc4 + sps)))
        assertFalse(AnnexB.isConfig(AnnexB.units(config + sc4 + idr)))
        assertTrue(AnnexB.hasIdr(AnnexB.units(config + sc4 + idr)))
        assertFalse(AnnexB.hasIdr(AnnexB.units(sc4 + slice)))
    }

    @Test
    fun `parameter sets are cut out of a frame and handed out on their own`() {
        val frame = sc3 + sps + sc3 + pps + sc4 + idr
        assertArrayEquals(config, AnnexB.parameterSets(frame))
        assertArrayEquals(sc4 + idr, AnnexB.withoutParameterSets(frame))
        val plain = sc4 + slice
        assertTrue(AnnexB.withoutParameterSets(plain) === plain)
        assertNull(AnnexB.parameterSets(plain))
        val (s, p) = AnnexB.spsPps(config)!!
        assertArrayEquals(sc4 + sps, s)
        assertArrayEquals(sc4 + pps, p)
    }

    @Test
    fun `length-prefixed data is converted, Annex B is left alone, garbage is refused`() {
        val avcc = b(0, 0, 0, sps.size) + sps + b(0, 0, 0, pps.size) + pps
        assertArrayEquals(config, AnnexB.toAnnexB(avcc))
        val annexB = sc4 + slice
        assertTrue(AnnexB.toAnnexB(annexB) === annexB)
        assertNull(AnnexB.toAnnexB(b(0, 0, 0, 9, 1, 2)))
        assertNull(AnnexB.toAnnexB(b(5)))
    }

    @Test
    fun `packetizer sends the config once, then before every later key frame`() {
        val p = VideoPacketizer()
        val first = p.configBuffer(config, 0)
        assertEquals(1, first.size)
        assertTrue(first[0].config)
        // The first key frame follows the config directly: no second copy.
        val key1 = p.frame(sc4 + idr, keyFlag = true, ptsUs = 1)
        assertEquals(listOf(false to true), key1.map { it.config to it.key })
        val delta = p.frame(sc4 + slice, keyFlag = false, ptsUs = 2)
        assertEquals(listOf(false to false), delta.map { it.config to it.key })
        val key2 = p.frame(sc4 + idr, keyFlag = true, ptsUs = 3)
        assertEquals(listOf(true to false, false to true), key2.map { it.config to it.key })
        assertArrayEquals(config, key2[0].data)
        assertEquals(3L, key2[1].ptsUs)
        // An identical config buffer is not sent again.
        assertTrue(p.configBuffer(config, 4).isEmpty())
    }

    @Test
    fun `inline parameter sets become a config packet and the key flag comes from the NAL type too`() {
        val p = VideoPacketizer()
        val out = p.frame(sc4 + sps + sc4 + pps + sc4 + idr, keyFlag = false, ptsUs = 10)
        assertEquals(2, out.size)
        assertTrue(out[0].config)
        assertArrayEquals(config, out[0].data)
        assertTrue(out[1].key)
        assertArrayEquals(sc4 + idr, out[1].data)
        // New parameter sets (a new size) are sent even though a config was sent before.
        val sps2 = b(0x67, 0x42, 0x00, 0x28, 0xBB)
        val changed = p.configBuffer(sc4 + sps2 + sc4 + pps, 11)
        assertEquals(1, changed.size)
        assertArrayEquals(sc4 + sps2 + sc4 + pps, p.config)
    }

    @Test
    fun `a reset makes a new encoder's equal parameter sets go out again`() {
        val p = VideoPacketizer()
        p.configBuffer(config, 0)
        p.reset()
        assertEquals(1, p.configBuffer(config, 0).size)
        assertTrue(p.frame(ByteArray(0), true, 0).isEmpty())
        assertTrue(p.frame(b(1, 2, 3), true, 0).isEmpty())
    }
}
