package dev.axihub.sync

import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferOrigin
import dev.axihub.core.TransferState
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class UploadCacheTest {
    private val root = Files.createTempDirectory("upload").toFile()
    private val cache = UploadCache(root, clock = { 1_000 })

    @After fun clean() { root.deleteRecursively() }

    private fun t(id: String, state: TransferState) =
        Transfer(id, "peer", TransferDirection.OUTGOING, emptyList(), 1u, 0u, state, null, emptyList(), 1u, TransferOrigin.STORAGE)

    private fun batchWithFile(): File = cache.newBatch().also { File(it, "a.jpg").writeText("x") }

    @Test
    fun `a batch goes when its transfer ends, not before`() {
        for (end in UploadCache.END) {
            val b = batchWithFile()
            cache.track("t-$end", b)
            cache.transfersChanged(listOf(t("t-$end", TransferState.OFFERED), t("t-$end", TransferState.TRANSFERRING)))
            assertTrue(b.exists())
            cache.transfersChanged(listOf(t("t-$end", end)))
            assertFalse("$end deletes the copies", b.exists())
        }
        assertEquals(0, cache.pending)
    }

    @Test
    fun `an end that arrives before the reply still deletes the batch`() {
        val b = batchWithFile()
        cache.transfersChanged(listOf(t("fast", TransferState.FAILED)))
        cache.track("fast", b)
        assertFalse(b.exists())
        assertEquals(0, cache.pending)
    }

    @Test
    fun `a send that never started is discarded at once`() {
        val b = batchWithFile()
        cache.discard(b)
        assertFalse(b.exists())
    }

    @Test
    fun `other transfers do not touch the batches`() {
        val b = batchWithFile()
        cache.track("mine", b)
        cache.transfersChanged(listOf(t("other", TransferState.DONE)))
        assertTrue(b.exists())
        assertEquals(1, cache.pending)
    }

    @Test
    fun `the sweep at start removes what an earlier process left, and keeps this one's`() {
        val old = File(root, "500-0").apply { mkdirs() }
        File(old, "left.pdf").writeText("x")
        File(root, "stray.tmp").writeText("x")
        val current = batchWithFile()
        assertEquals(2, cache.sweep())
        assertFalse(old.exists())
        assertTrue(current.exists())
        assertEquals(1, root.listFiles()!!.size)
    }

    @Test
    fun `nothing outside the cache's folder is ever deleted`() {
        val outside = Files.createTempDirectory("keep").toFile()
        try {
            cache.discard(outside)
            cache.track("x", outside)
            cache.transfersChanged(listOf(t("x", TransferState.DONE)))
            assertTrue(outside.exists())
        } finally {
            outside.deleteRecursively()
        }
    }
}
