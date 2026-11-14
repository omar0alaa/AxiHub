package dev.axihub.worker

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The parts of the shell worker that need no device: who may connect, the /proc/net/tcp parser,
 * and the reflection argument filler (ported from spike S4's tests, whose signatures come from
 * AOSP android-10.0.0_r1 to 16.0.0_r1 and the OEM variants scrcpy 3.2 handled).
 */
class WorkerTest {
    // ---- Who may connect ----

    private val app = 10578
    private val token = "Abc123_-Abc123_-Abc123_-Abc123_-"

    @Test
    fun `the app is accepted with its uid and its token`() {
        val d = WorkerAuth.decide(peerUid = app, appUid = app, presented = token, expected = token)
        assertTrue(d.accepted)
        assertEquals("uid and token", d.how)
    }

    @Test
    fun `another app is refused, even with the right token`() {
        val d = WorkerAuth.decide(peerUid = 10999, appUid = app, presented = token, expected = token)
        assertFalse(d.accepted)
        assertTrue(d.how.contains("10999"))
    }

    @Test
    fun `the right uid with a wrong token is refused`() {
        assertFalse(WorkerAuth.decide(app, app, "guess", token).accepted)
        assertFalse(WorkerAuth.decide(app, app, null, token).accepted)
    }

    @Test
    fun `with one proof unavailable the other decides`() {
        // /proc/net/tcp unreadable: the token alone.
        assertTrue(WorkerAuth.decide(-1, app, token, token).accepted)
        assertFalse(WorkerAuth.decide(-1, app, "guess", token).accepted)
        // Handshake file unreadable (some Huawei builds): the uid alone.
        assertTrue(WorkerAuth.decide(app, app, null, null).accepted)
        assertFalse(WorkerAuth.decide(10999, app, null, null).accepted)
        // The app's uid unknown: the token alone.
        assertTrue(WorkerAuth.decide(10999, -1, token, token).accepted)
    }

    @Test
    fun `with no proof at all nobody gets in`() {
        assertFalse(WorkerAuth.decide(-1, app, "anything", null).accepted)
        assertFalse(WorkerAuth.decide(-1, -1, null, null).accepted)
    }

    // /proc/net/tcp: the worker listens on 47321 (0xB8D9); the app's client end uses 54321 (0xD431).
    private val tcp = listOf(
        "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode",
        "   0: 0100007F:B8D9 00000000:0000 0A 00000000:00000000 00:00000000 00000000  2000        0 11111 1 0000000000000000 100 0 0 10 0",
        "   1: 0100007F:D431 0100007F:B8D9 01 00000000:00000000 00:00000000 00000000 10578        0 22222 1 0000000000000000 20 4 30 10 -1",
        "   2: 0100007F:B8D9 0100007F:D431 01 00000000:00000000 00:00000000 00000000  2000        0 33333 1 0000000000000000 20 4 30 10 -1",
    )

    @Test
    fun `the caller's uid is the owner of the client end`() {
        assertEquals(10578, WorkerAuth.parseTcpUid(tcp, 54321, 47321))
        assertEquals(-1, WorkerAuth.parseTcpUid(tcp, 40000, 47321))
        assertEquals(-1, WorkerAuth.parseTcpUid(listOf("header", "junk", ""), 1, 2))
    }

    @Test
    fun `the app's uid and the token are read from their sources`() {
        assertEquals(10578, WorkerAuth.parsePmUid("package:dev.axihub uid:10578\n", "dev.axihub"))
        assertEquals(-1, WorkerAuth.parsePmUid("package:dev.axihub.s2 uid:10400\n", "dev.axihub"))
        assertEquals(token, WorkerAuth.parseHandshakeToken("{\"uid\": 10578, \"token\": \"$token\"}\n"))
        assertNull(WorkerAuth.parseHandshakeToken("{\"uid\": 10578}"))
        assertNull("too short to be ours", WorkerAuth.parseHandshakeToken("{\"token\": \"abc\"}"))
    }

    @Test
    fun `the start command is the documented one`() {
        assertEquals(
            "CLASSPATH=\$(pm path dev.axihub | head -n1 | cut -d: -f2) nohup app_process / --nice-name=axihub-worker dev.axihub.worker.WorkerMain >/dev/null 2>&1 &",
            WorkerProtocol.START_COMMAND,
        )
        assertEquals(47321, WorkerProtocol.PORT)
        assertEquals(WorkerMain::class.java.name, WorkerProtocol.MAIN_CLASS)
        assertEquals(WorkerWakeReceiver::class.java.name, WorkerProtocol.WAKE_RECEIVER)
    }

    // ---- Reflection argument filler ----

    private class FakeClip
    private class FakeListener

    private val s = String::class.java
    private val i = Int::class.javaPrimitiveType!!
    private val b = Boolean::class.javaPrimitiveType!!
    private val pkg = "com.android.shell"

    private fun fill(vararg types: Class<*>, leads: Array<Any> = arrayOf(FakeClip(), FakeListener())) =
        ClipboardApi.fillArgs(arrayOf(*types), pkg, 0, leads)

    @Test
    fun `getPrimaryClip on Android 10 to 13 and on 14 and later`() {
        assertArrayEquals(arrayOf<Any?>(pkg, 0), fill(s, i))
        assertArrayEquals(arrayOf<Any?>(pkg, null, 0, 0), fill(s, s, i, i))
    }

    @Test
    fun `addPrimaryClipChangedListener gets the listener first`() {
        val out = fill(FakeListener::class.java, s, s, i, i)!!
        assertTrue(out[0] is FakeListener)
        assertArrayEquals(arrayOf<Any?>(pkg, null, 0, 0), out.copyOfRange(1, 5))
    }

    @Test
    fun `OEM variants and missing leads`() {
        assertArrayEquals(arrayOf<Any?>(pkg, 0, null), fill(s, i, s))
        assertArrayEquals(arrayOf<Any?>(pkg, null, 0, 0, true), fill(s, s, i, i, b))
        assertNull(fill(FakeClip::class.java, s, i, leads = arrayOf()))
        assertArrayEquals(arrayOf<Any?>(pkg, null, 10, 0), ClipboardApi.fillArgs(arrayOf(s, s, i, i), pkg, 10, arrayOf()))
    }
}
