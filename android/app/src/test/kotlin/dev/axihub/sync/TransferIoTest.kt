package dev.axihub.sync

import android.app.Application
import android.net.Uri
import org.robolectric.RuntimeEnvironment
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/**
 * The descriptor life of shared files in [AndroidTransferIo]: opened when chosen, closed when the
 * core says the item is finished, opened again from its URI if asked for again, gone for good when
 * the transfer ends.
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class TransferIoTest {
    private lateinit var io: AndroidTransferIo
    private lateinit var file: File
    private val bytes = ByteArray(5000) { (it % 251).toByte() }

    @Before
    fun setUp() {
        io = AndroidTransferIo(RuntimeEnvironment.getApplication())
        file = File.createTempFile("axihub-share", ".bin").apply { writeBytes(bytes) }
    }

    @After
    fun tearDown() {
        file.delete()
    }


    @Test
    fun `an item is open from the moment it is chosen and readable from any offset`() {
        val item = io.register(Uri.fromFile(file))!!
        assertTrue(io.isOpen(item.id))
        assertEquals(bytes.size.toULong(), item.size)
        assertArrayEquals(bytes.copyOfRange(100, 200), io.read(item.id, 100uL, 100u))
        assertArrayEquals(bytes.copyOfRange(0, 10), io.read(item.id, 0uL, 10u))
        io.close(item.id)
    }

    @Test
    fun `when the core is done with an item its descriptor is closed`() {
        val item = io.register(Uri.fromFile(file))!!
        io.read(item.id, 0uL, 10u)
        io.itemFinished(item.id, true)
        assertFalse(io.isOpen(item.id))
        io.close(item.id)
    }

    @Test
    fun `an item asked for again after it finished is opened again, at the offset asked for`() {
        val item = io.register(Uri.fromFile(file))!!
        io.itemFinished(item.id, false)
        assertFalse(io.isOpen(item.id))
        // A resumed transfer: the receiver already has 1000 bytes.
        assertArrayEquals(bytes.copyOfRange(1000, 1100), io.read(item.id, 1000uL, 100u))
        assertTrue(io.isOpen(item.id))
        io.itemFinished(item.id, true)
        assertFalse(io.isOpen(item.id))
        io.close(item.id)
    }

    @Test
    fun `the end of the transfer closes what is open and forgets the items for good`() {
        val a = io.register(Uri.fromFile(file))!!
        val b = io.register(Uri.fromFile(file))!!
        io.bind("t1", listOf(a.id, b.id))
        io.itemFinished(a.id, true)
        io.release("t1")
        assertFalse(io.isOpen(a.id))
        assertFalse(io.isOpen(b.id))
        for (id in listOf(a.id, b.id)) {
            try {
                io.read(id, 0uL, 10u)
                fail("expected the item to be gone")
            } catch (e: IllegalStateException) {
                assertTrue(e.message, e.message!!.contains("no longer open"))
            }
        }
    }

    @Test
    fun `an item whose file is gone fails with a reason instead of crashing when asked for again`() {
        val item = io.register(Uri.fromFile(file))!!
        io.itemFinished(item.id, false)
        file.delete()
        try {
            io.read(item.id, 0uL, 10u)
            fail("expected a failure")
        } catch (e: IllegalStateException) {
            assertTrue(e.message, e.message!!.contains("cannot be opened again"))
        }
    }

    @Test
    fun `items that were never asked for are closed by the lease`() {
        val item = io.register(Uri.fromFile(file))!!
        io.close(item.id)
        assertFalse(io.isOpen(item.id))
    }
}
