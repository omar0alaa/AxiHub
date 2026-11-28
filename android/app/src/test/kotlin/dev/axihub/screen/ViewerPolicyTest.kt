package dev.axihub.screen

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ViewerPolicyTest {
    private var now = 10_000L
    private val gate = DecodeGate(clock = { now })
    private val config = byteArrayOf(0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 2)
    private val config2 = byteArrayOf(0, 0, 0, 1, 0x67, 9, 0, 0, 0, 1, 0x68, 2)
    private val frame = byteArrayOf(0, 0, 0, 1, 0x41, 3)

    private fun d(action: DecodeGate.Action, ask: Boolean) = DecodeGate.Decision(action, ask)

    @Test
    fun `nothing is decoded before parameter sets and a key frame, and a key frame is asked for`() {
        assertTrue(gate.onStart())
        assertFalse("asked once at start", gate.onStart())
        // A delta before anything: skipped; the request is not repeated within the retry time.
        assertEquals(d(DecodeGate.Action.SKIP, false), gate.onPacket(false, false, frame))
        now += DecodeGate.KEYFRAME_RETRY_MS
        assertEquals(d(DecodeGate.Action.SKIP, true), gate.onPacket(false, true, frame))
        assertEquals(d(DecodeGate.Action.CONFIGURE, false), gate.onPacket(true, false, config))
        now += DecodeGate.KEYFRAME_RETRY_MS
        assertEquals("after a config, deltas wait for the key frame", d(DecodeGate.Action.SKIP, true), gate.onPacket(false, false, frame))
        assertEquals(d(DecodeGate.Action.DECODE, false), gate.onPacket(false, true, frame))
        assertEquals(d(DecodeGate.Action.DECODE, false), gate.onPacket(false, false, frame))
    }

    @Test
    fun `the same parameter sets before each key frame do not reconfigure, new ones do`() {
        gate.onPacket(true, false, config)
        gate.onPacket(false, true, frame)
        assertEquals(d(DecodeGate.Action.SKIP, false), gate.onPacket(true, false, config.copyOf()))
        assertEquals(d(DecodeGate.Action.DECODE, false), gate.onPacket(false, false, frame))
        assertEquals(d(DecodeGate.Action.CONFIGURE, false), gate.onPacket(true, false, config2))
        assertTrue(gate.waitingForKey)
    }

    @Test
    fun `after a decoder error the parameter sets are needed again`() {
        gate.onPacket(true, false, config)
        gate.onPacket(false, true, frame)
        assertTrue(gate.onDecoderError())
        assertNull(gate.config)
        assertEquals(d(DecodeGate.Action.CONFIGURE, false), gate.onPacket(true, false, config))
        // Requests are limited to one per retry time.
        assertFalse(gate.onRestart())
        now += DecodeGate.KEYFRAME_RETRY_MS
        assertTrue(gate.onRestart())
    }

    @Test
    fun `the loopback drops to the next key frame and asks for one, like the core`() {
        var percent = 0
        var roll = 0.0
        val p = LoopbackPolicy(dropPercent = { percent }, random = { roll })
        assertEquals(LoopbackPolicy.Admit(true, false), p.video(config = false, key = false))
        percent = 100
        assertEquals(LoopbackPolicy.Admit(true, false), p.video(config = true, key = false))
        assertEquals(LoopbackPolicy.Admit(false, true), p.video(config = false, key = false))
        percent = 0
        assertEquals("the rest up to the key frame goes too", LoopbackPolicy.Admit(false, false), p.video(config = false, key = false))
        assertEquals(LoopbackPolicy.Admit(true, false), p.video(config = true, key = false))
        assertEquals(LoopbackPolicy.Admit(true, false), p.video(config = false, key = true))
        assertEquals(LoopbackPolicy.Admit(true, false), p.video(config = false, key = false))
        assertEquals(2, p.dropped)
        percent = 5
        roll = 0.99
        assertEquals(LoopbackPolicy.Admit(true, false), p.video(config = false, key = false))
        p.reset()
        assertEquals(0, p.dropped)
    }
}
