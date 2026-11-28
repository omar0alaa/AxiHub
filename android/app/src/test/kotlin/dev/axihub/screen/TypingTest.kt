package dev.axihub.screen

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The viewer's keyboard diffing ([TypingBuffer]) and the source's password shadow ([SecretShadow]). */
class TypingTest {
    private val s = TypingBuffer.SENTINEL
    private val b = TypingBuffer()

    @Test
    fun `typed characters go out one by one as committed`() {
        assertEquals(TypingBuffer.Update(listOf("h"), false), b.update(s + "h"))
        assertEquals(TypingBuffer.Update(listOf("i"), false), b.update(s + "hi"))
        assertEquals(s + "hi", b.committed)
        // A selection-only change sends nothing.
        assertEquals(TypingBuffer.Update(emptyList(), false), b.update(s + "hi"))
    }

    @Test
    fun `the word being composed is not sent until it is committed`() {
        // Swipe typing: "hello" composed, then committed with a space.
        assertTrue(b.update(s + "hel", 1, 4).events.isEmpty())
        assertTrue(b.update(s + "hello", 1, 6).events.isEmpty())
        assertEquals(listOf("hello "), b.update(s + "hello ").events)
        // Composition ranges past the text are clamped, not fatal.
        assertTrue(b.update(s + "hello w", 7, 99).events.isEmpty())
    }

    @Test
    fun `autocorrect replacing a committed word sends backspaces and the new word`() {
        b.update(s + "teh ")
        val fixed = b.update(s + "the ")
        assertEquals(listOf("\b\b\bhe "), fixed.events)
        assertFalse(fixed.reset)
    }

    @Test
    fun `backspace with nothing typed deletes the sentinel, is sent, and resets the field`() {
        val u = b.update("")
        assertEquals(listOf("\b"), u.events)
        assertTrue(u.reset)
        assertEquals(s, b.committed)
        b.update(s + "ab")
        // Deleting past what was typed: two for "ab", one more for the text already on the other device.
        assertEquals(TypingBuffer.Update(listOf("\b\b\b"), true), b.update(""))
    }

    @Test
    fun `a line break travels alone and resets the field`() {
        val u = b.update(s + "ok\nnext")
        assertEquals(listOf("ok", "\n", "next"), u.events)
        assertTrue(u.reset)
        assertEquals(s, b.committed)
        assertEquals(listOf("\n"), b.update(s + "\r").events)
        assertEquals(listOf("x", "\n"), TypingBuffer.encode(0, "x\n"))
        assertEquals(listOf("\b\b", "\n"), TypingBuffer.encode(2, "\n"))
    }

    @Test
    fun `a long buffer resets at a word boundary, not inside a word`() {
        val word = "a".repeat(TypingBuffer.MAX_LENGTH)
        assertFalse(b.update(s + word).reset)
        assertTrue(b.update(s + word + " ").reset)
        assertEquals(s, b.committed)
    }

    @Test
    fun `an emoji is never split`() {
        b.update(s + "😀")
        assertEquals("one backspace per emoji", listOf("\b😁"), b.update(s + "😁").events)
        assertEquals(1, TypingBuffer.commonPrefix("a😀", "a😁"))
    }

    @Test
    fun `a password typed a character at a time is kept whole`() {
        val shadow = SecretShadow()
        var field = ""
        for (c in "s3cr3t") {
            // The field reports masked text of the length it holds.
            field = shadow.next("w1:pw", field.length, c.toString()).also { shadow.commit("w1:pw", it) }
        }
        assertEquals("s3cr3t", field)
        field = shadow.next("w1:pw", 6, "\b\b").also { shadow.commit("w1:pw", it) }
        assertEquals("s3cr", field)
        assertEquals(4, shadow.length)
        // No content in its string form, ever.
        assertEquals("SecretShadow(4 chars)", shadow.toString())
    }

    @Test
    fun `the shadow starts again for another field, a length it does not know, or the end of the session`() {
        val shadow = SecretShadow()
        shadow.commit("w1:pw", "ignored") // not the field being typed into yet
        shadow.commit("w1:pw", shadow.next("w1:pw", 0, "ab"))
        assertEquals("x", shadow.next("w1:other", 0, "x"))
        shadow.commit("w1:other", "x")
        // The field holds 5 characters typed on the device: unknown, so what is typed replaces them.
        assertEquals("y", shadow.next("w1:other", 5, "y"))
        // A field that reports nothing: no length check.
        shadow.commit("w1:other", "y")
        assertEquals("yz", shadow.next("w1:other", null, "z"))
        // Typing into a plain field elsewhere ends the password.
        shadow.focusSeen("w2:name")
        assertEquals(0, shadow.length)
        shadow.commit("w1:other", "kept?")
        assertEquals(0, shadow.length)
        shadow.commit("w3:pw", shadow.next("w3:pw", 0, "abc"))
        shadow.reset()
        assertEquals("d", shadow.next("w3:pw", null, "d"))
    }
}
