package dev.axihub.hub

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** axihub-device.json (read by desktop tools over adb) and the worker's handshake file. */
class DeviceFilesTest {
    @get:Rule val tmp = TemporaryFolder()

    private val id = "3f9ac21e".repeat(8)

    @Test
    fun `the identity file has exactly the three fields`() {
        assertEquals(
            "{\"device_id\": \"$id\", \"name\": \"Pixel phone\", \"app_version\": \"0.3.0\"}\n",
            DeviceFiles.identityJson(id, "Pixel phone", "0.3.0"),
        )
    }

    @Test
    fun `names are escaped as JSON strings`() {
        assertEquals("\"a \\\"b\\\" \\\\ c\\nd\\u0001\"", DeviceFiles.quote("a \"b\" \\ c\nd\u0001"))
        assertEquals("\"تابلت عمر\"", DeviceFiles.quote("تابلت عمر"))
    }

    @Test
    fun `it is written once and kept current`() {
        val dir = File(tmp.root, "Android/data/dev.axihub/files")
        val first = DeviceFiles.identityJson(id, "Tablet", "0.3.0")
        assertTrue(DeviceFiles.writeIfChanged(dir, DeviceFiles.IDENTITY, first))
        assertEquals(first, File(dir, "axihub-device.json").readText())
        assertFalse("unchanged: not written again", DeviceFiles.writeIfChanged(dir, DeviceFiles.IDENTITY, first))
        val renamed = DeviceFiles.identityJson(id, "MatePad tablet", "0.3.0")
        assertTrue(DeviceFiles.writeIfChanged(dir, DeviceFiles.IDENTITY, renamed))
        assertEquals(renamed, File(dir, "axihub-device.json").readText())
        assertFalse("no temporary file left", File(dir, "axihub-device.json.tmp").exists())
    }

    @Test
    fun `the handshake file carries the uid and a token the worker can read`() {
        val token = DeviceFiles.newToken()
        assertTrue(token.matches(Regex("[A-Za-z0-9_-]{32}")))
        val json = DeviceFiles.handshakeJson(10578, token)
        assertEquals("{\"uid\": 10578, \"token\": \"$token\"}\n", json)
        assertEquals(token, dev.axihub.worker.WorkerAuth.parseHandshakeToken(json))
    }
}
