package dev.axihub.sync

import dev.axihub.core.FileAccessException
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/** The core's `TransferSource` over shared items: items are addressed by position, errors keep their reason. */
class ContentSourceTest {
    private class Reader : ContentReader {
        val reads = mutableListOf<String>()
        override fun read(contentId: String, offset: ULong, maxLen: UInt): ByteArray {
            reads += "$contentId@$offset+$maxLen"
            if (contentId == "gone") throw IllegalStateException("the file is no longer open")
            return byteArrayOf(1, 2, 3)
        }
    }

    private val items = listOf(
        ContentItem("c-a", "a.txt", 3uL, "text/plain"),
        ContentItem("gone", "b.txt", 3uL, null),
    )

    @Test
    fun `an item is read by its position in the list given to the core, from any offset`() {
        val reader = Reader()
        val source = ContentSource(items, reader)
        assertArrayEquals(byteArrayOf(1, 2, 3), source.read(0u, 1_048_576uL, 65_536u))
        assertEquals(listOf("c-a@1048576+65536"), reader.reads)
    }

    @Test
    fun `a file that cannot be read fails with its name and the reason`() {
        val source = ContentSource(items, Reader())
        try {
            source.read(1u, 0uL, 10u)
            fail("expected a failure")
        } catch (e: FileAccessException.Failed) {
            assertTrue(e.reason, e.reason.contains("b.txt") && e.reason.contains("no longer open"))
        }
    }

    @Test
    fun `an item the transfer does not have fails instead of crashing`() {
        try {
            ContentSource(items, Reader()).read(7u, 0uL, 10u)
            fail("expected a failure")
        } catch (e: FileAccessException.Failed) {
            assertTrue(e.reason.contains("7"))
        }
    }

    // ---- The per-item observer ----

    private class Finishing : ContentReader {
        val finished = mutableListOf<String>()
        override fun read(contentId: String, offset: ULong, maxLen: UInt) = ByteArray(0)
        override fun itemFinished(contentId: String, ok: Boolean) {
            finished += "$contentId:$ok"
        }
    }

    @Test
    fun `the observer maps an item's position to its content and passes on how it ended`() {
        val reader = Finishing()
        val observer = ContentItemObserver(items, reader)
        observer.itemFinished("t1", 0u, true)
        observer.itemFinished("t1", 1u, false)
        // After a failure the item may be asked for again, so it can be reported once more.
        observer.itemFinished("t1", 1u, true)
        assertEquals(listOf("c-a:true", "gone:false", "gone:true"), reader.finished)
    }

    @Test
    fun `the observer ignores an item the transfer does not have, and never throws into the core`() {
        val reader = Finishing()
        ContentItemObserver(items, reader).itemFinished("t1", 9u, true)
        assertTrue(reader.finished.isEmpty())
        val failing = object : ContentReader {
            override fun read(contentId: String, offset: ULong, maxLen: UInt) = ByteArray(0)
            override fun itemFinished(contentId: String, ok: Boolean) = throw IllegalStateException("boom")
        }
        ContentItemObserver(items, failing).itemFinished("t1", 0u, true)
    }

    @Test
    fun `a reader that does not care about finished items needs no code for it`() {
        // The default: existing readers keep compiling and ignore the call.
        Reader().itemFinished("c-a", true)
    }
}
