package dev.axihub.ui

import dev.axihub.TestData
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.DeviceType
import dev.axihub.core.NetworkKind
import dev.axihub.core.PathKind
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferItem
import dev.axihub.core.TransferState
import dev.axihub.ui.format.Words
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WordsTest {
    private val now = 1_800_000_000_000L

    private fun phone(state: ConnectionState = ConnectionState.ONLINE) =
        TestData.paired(id = TestData.TABLET, name = "Pixel phone", state = state, type = DeviceType.PHONE)
            .copy(status = DeviceStatus(64u, false, NetworkKind.WIFI, 0u))

    @Test
    fun `state lines`() {
        assertEquals("64% · connected directly", Words.stateLine(phone(), now))
        assertEquals("64% · via relay", Words.cardState(phone().copy(path = PathKind.RELAY), now))
        assertEquals("88%, charging", Words.cardState(phone().copy(status = DeviceStatus(88u, true, null, 0u)), now))
        assertEquals("Connecting", Words.stateLine(phone(ConnectionState.CONNECTING), now))
        val asleep = phone(ConnectionState.OFFLINE).copy(lastSeen = (now - 60_000).toULong())
        assertTrue(Words.stateLine(asleep, now).startsWith("Asleep since "))
        assertEquals("Awake", Words.placard(TestData.paired().copy(status = DeviceStatus(null, null, NetworkKind.ETHERNET, 0u))))
        assertEquals("This tablet", Words.selfWord(DeviceType.TABLET))
    }

    @Test
    fun `the finding line says what matters now`() {
        val pc = TestData.paired()
        assertEquals("Everything is connected", Words.finding(listOf(pc), null, true))
        val laptop = TestData.paired(id = "l", name = "Linux laptop", state = ConnectionState.OFFLINE, type = DeviceType.LAPTOP)
        assertEquals("Study PC is awake · Linux laptop is asleep", Words.finding(listOf(pc, laptop), null, true))
        assertEquals("Sending photo.jpg to Study PC", Words.finding(listOf(pc), "photo.jpg" to "Study PC", true))
        assertEquals("Add your computer to begin", Words.finding(emptyList(), null, true))
        assertEquals("AxiHub is not running on this phone", Words.finding(listOf(pc), null, false))
    }

    @Test
    fun `transfer lines, including why one stopped`() {
        val t = Transfer(
            "t", TestData.PC, TransferDirection.OUTGOING, listOf(TransferItem("Q4 budget.xlsx", 1_000u, null)), 1_000u, 420u,
            TransferState.FAILED, "Linux laptop went to sleep", emptyList(), now.toULong(), dev.axihub.core.TransferOrigin.SEND,
        )
        assertEquals("Stopped at 42%: Linux laptop went to sleep", Words.transferLine(t, "Linux laptop"))
        assertTrue(Words.transferLine(t.copy(state = TransferState.DONE, bytesDone = 1_000u), "x").startsWith("Sent "))
        assertEquals("Waiting for you", Words.transferLine(t.copy(direction = TransferDirection.INCOMING, state = TransferState.OFFERED), "x"))
    }

    @Test
    fun `one-time codes are found after the word that names them`() {
        assertEquals("482913", Words.oneTimeCode("Bank", "Purchase of SAR 240.00 on card ending 2291. Your one-time code is 482 913."))
        assertEquals("7731", Words.oneTimeCode("Your verification code", "7731"))
        assertNull(Words.oneTimeCode("Sara", "See you at 7:30, table 12"))
    }
}
