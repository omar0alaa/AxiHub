package dev.axihub.screen

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder

class TextAndOpusTest {
    @Test
    fun `typing goes in at the cursor or replaces the selection`() {
        assertEquals(TextEdit.Result("hello world", 11), TextEdit.apply("hello", 5, 5, " world"))
        assertEquals(TextEdit.Result("hXllo", 2), TextEdit.apply("hello", 1, 2, "X"))
        // A reversed selection is the same selection.
        assertEquals(TextEdit.Result("hXllo", 2), TextEdit.apply("hello", 2, 1, "X"))
        // No cursor reported: at the end.
        assertEquals(TextEdit.Result("abc!", 4), TextEdit.apply("abc", -1, -1, "!"))
        // The hint is not text.
        assertEquals(TextEdit.Result("x", 1), TextEdit.apply("Search", 0, 0, "x", showingHint = true))
        assertEquals(TextEdit.Result("x", 1), TextEdit.apply(null, 0, 0, "x"))
        // Out-of-range positions are clamped.
        assertEquals(TextEdit.Result("ab", 2), TextEdit.apply("a", 9, 9, "b"))
    }

    @Test
    fun `backspace deletes before the cursor, or just the selection`() {
        assertEquals(TextEdit.Result("hell", 4), TextEdit.apply("hello", 5, 5, TextEdit.BACKSPACE))
        assertEquals(TextEdit.Result("ho", 1), TextEdit.apply("hello", 1, 4, TextEdit.BACKSPACE))
        assertEquals(TextEdit.Result("hep", 3), TextEdit.apply("hello", 5, 5, "\b\b\bp"))
        // Typed text replaces a selection, then backspace removes that text.
        assertEquals(TextEdit.Result("hllo", 1), TextEdit.apply("hello", 1, 2, "x\b"))
        assertEquals(TextEdit.Result("", 0), TextEdit.apply("", 0, 0, TextEdit.BACKSPACE))
        // An emoji (a surrogate pair) goes in one press.
        assertEquals(TextEdit.Result("a", 1), TextEdit.apply("a😀", 3, 3, TextEdit.BACKSPACE))
    }

    @Test
    fun `OpusHead is the 19 bytes RFC 7845 describes`() {
        val head = Opus.head()
        assertEquals(19, head.size)
        assertEquals("OpusHead", String(head, 0, 8, Charsets.US_ASCII))
        assertEquals(1, head[8].toInt())
        assertEquals(2, head[9].toInt())
        val le = ByteBuffer.wrap(head).order(ByteOrder.LITTLE_ENDIAN)
        assertEquals(312, le.getShort(10).toInt())
        assertEquals(48_000, le.getInt(12))
        assertEquals(0, le.getShort(16).toInt())
        assertEquals(0, head[18].toInt())
    }

    @Test
    fun `decoder csd carries the head and both delays in nanoseconds`() {
        val csd = Opus.decoderCsd(ByteOrder.LITTLE_ENDIAN)
        assertEquals(3, csd.size)
        assertArrayEquals(Opus.head(), csd[0])
        assertEquals(6_500_000L, ByteBuffer.wrap(csd[1]).order(ByteOrder.LITTLE_ENDIAN).long)
        assertEquals(80_000_000L, ByteBuffer.wrap(csd[2]).order(ByteOrder.LITTLE_ENDIAN).long)
        assertEquals(20_000L, Opus.samplesToUs(Opus.FRAME_SAMPLES.toLong()))
        assertEquals(3840, Opus.pcmBytes(Opus.FRAME_SAMPLES))
    }
}
