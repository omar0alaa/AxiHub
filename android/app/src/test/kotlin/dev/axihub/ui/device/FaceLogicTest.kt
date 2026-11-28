package dev.axihub.ui.device

import dev.axihub.TestData
import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceStatus
import dev.axihub.core.NetworkKind
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationState
import dev.axihub.core.PathKind
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferItem
import dev.axihub.core.TransferState
import dev.axihub.sync.SyncState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FaceLogicTest {
    private val now = 1_800_000_000_000L

    @Test
    fun `density steps on the glass's width in portrait and its height in landscape`() {
        assertEquals(FaceDensity(Density.XS, true), FaceLogic.density(48f, 105f))
        assertEquals(FaceDensity(Density.S, true), FaceLogic.density(100f, 220f))
        assertEquals(FaceDensity(Density.M, true), FaceLogic.density(160f, 350f))
        assertEquals(FaceDensity(Density.L, true), FaceLogic.density(310f, 680f))
        assertEquals(Density.XS, FaceLogic.density(80f, 45f).step)
        assertEquals(Density.S, FaceLogic.density(160f, 100f).step)
        assertEquals(Density.M, FaceLogic.density(300f, 200f).step)
        assertEquals(Density.L, FaceLogic.density(360f, 240f).step)
        // Small landscape glass in a band uses the one quieter size.
        assertTrue(FaceLogic.density(160f, 100f).quiet)
        assertFalse(FaceLogic.density(100f, 220f).quiet)
        assertTrue(FaceLogic.density(48f, 105f).quiet)
    }

    @Test
    fun `the state is the most urgent thing true now`() {
        val t = transfer(TransferState.TRANSFERRING, done = 3_100_000u, total = 6_800_000u)
        assertEquals(FaceMode.Ringing, FaceLogic.mode(ConnectionState.ONLINE, true, ringing = true, running = t, sentFile = "x.jpg"))
        val r = FaceLogic.mode(ConnectionState.ONLINE, true, ringing = false, running = t, sentFile = "x.jpg")
        assertTrue(r is FaceMode.Receiving)
        assertEquals(0.4559f, (r as FaceMode.Receiving).progress, 0.001f)
        assertEquals(FaceMode.Sent("x.jpg"), FaceLogic.mode(ConnectionState.ONLINE, true, false, null, "x.jpg"))
        assertEquals(FaceMode.Asleep, FaceLogic.mode(ConnectionState.OFFLINE, true, false, null, null))
        assertEquals("with the hub off nothing is reachable", FaceMode.Asleep, FaceLogic.mode(ConnectionState.ONLINE, false, false, null, null))
        assertEquals(FaceMode.Connecting, FaceLogic.mode(ConnectionState.CONNECTING, true, false, null, null))
        assertEquals(FaceMode.Idle, FaceLogic.mode(ConnectionState.ONLINE, true, false, null, null))
    }

    @Test
    fun `a face carries only what the hub knows`() {
        val phone = TestData.paired(id = TestData.TABLET, name = "Pixel phone").copy(
            status = DeviceStatus(64u, true, NetworkKind.WIFI, 0u), lastSeen = (now - 3_600_000).toULong(),
        )
        val note = NotificationItem(TestData.TABLET, "k1", 1u, "com.whatsapp", "WhatsApp", "Sara", "On my way", now.toULong(), null, emptyList(), NotificationState.ACTIVE, null)
        val clip = ClipboardContent(ClipboardKind.TEXT, "text/plain", "https://example.com/a/long/path", null, 30u, TestData.TABLET, now.toULong())
        val ss = SyncState(active = mapOf(TestData.TABLET to listOf(note)), lastClipboard = clip)
        val f = FaceLogic.forPaired(phone, ss, now)
        assertEquals(FaceRole.DEVICE, f.role)
        assertEquals(64, f.battery)
        assertTrue(f.charging)
        assertEquals(FaceLink.Network("Wi-Fi", NetworkKind.WIFI), f.link)
        assertEquals(1, f.unreadCount)
        assertEquals(ClipKind.LINK, f.clip!!.kind)
        assertEquals("example.com/a/long/path", f.clip!!.short)
        // Another device's clipboard is not this one's.
        assertNull(FaceLogic.forPaired(phone, ss.copy(lastClipboard = clip.copy(origin = "someone else")), now).clip)
        // Status switched off: no battery, so it reads as a computer would.
        val off = FaceLogic.forPaired(phone.copy(disabledCapabilities = listOf("status")), ss, now)
        assertNull(off.battery)
        assertEquals(FaceRole.COMPUTER, off.role)
        // A relayed connection says so.
        assertEquals(FaceLink.Relay(183), FaceLogic.forPaired(phone.copy(path = PathKind.RELAY, rttMs = 183.4), ss, now).link)
        assertTrue(FaceLogic.forPaired(phone.copy(status = DeviceStatus(12u, false, null, 0u)), ss, now).low)
    }

    @Test
    fun `a computer without a battery has the awake glance`() {
        val pc = TestData.paired().copy(status = DeviceStatus(null, null, NetworkKind.ETHERNET, 0u))
        assertEquals(FaceRole.COMPUTER, FaceLogic.forPaired(pc, SyncState(), now).role)
    }

    @Test
    fun `this device's face shows the mark, its word and the last thing copied here`() {
        val mine = ClipboardContent(ClipboardKind.IMAGE, "image/png", null, null, 2_400_000u, "", now.toULong())
        val f = FaceLogic.forSelf("This phone", SyncState(lastClipboard = mine), "me")
        assertEquals(FaceRole.SELF, f.role)
        assertEquals("This phone", f.selfWord)
        assertEquals(ClipKind.IMAGE, f.clip!!.kind)
        assertNull(FaceLogic.forSelf("This phone", SyncState(lastClipboard = mine.copy(origin = "pc")), "me").clip)
    }

    @Test
    fun `names and times stay short`() {
        assertEquals("IMG_2026…_175502.jpg", FaceLogic.shortFile("IMG_20261114_175502.jpg", 20))
        assertEquals("report.pdf", FaceLogic.shortFile("report.pdf"))
        assertEquals("one line", FaceLogic.short("one line\nsecond"))
        assertEquals(48, FaceLogic.short("x".repeat(100)).length)
        val evening = java.util.Calendar.getInstance().apply {
            timeInMillis = now
            set(java.util.Calendar.HOUR_OF_DAY, 19)
            set(java.util.Calendar.MINUTE, 12)
        }.timeInMillis
        assertEquals("19:12", FaceLogic.since(evening, evening + 60_000))
    }

    @Test
    fun `TalkBack hears the face in words`() {
        val f = FaceData(
            FaceRole.DEVICE, battery = 64, charging = false, link = FaceLink.Network("Wi-Fi", NetworkKind.WIFI),
            unread = List(3) { FaceNote("a", "App", "t", "x", null) }, clip = FaceClip(ClipKind.LINK, "x"),
        )
        assertEquals("Battery 64 percent, on Wi-Fi, 3 new notifications, last copied a link", FaceLogic.describe(f, FaceMode.Idle))
        assertEquals(
            "Asleep since 19:12, battery 31 percent when last seen",
            FaceLogic.describe(FaceData(FaceRole.DEVICE, battery = 31, asleepSince = "19:12"), FaceMode.Asleep),
        )
    }

    private fun transfer(state: TransferState, done: ULong, total: ULong) = Transfer(
        "t1", TestData.PC, TransferDirection.OUTGOING, listOf(TransferItem("x.jpg", total, "image/jpeg")), total, done, state, null, emptyList(), now.toULong(), dev.axihub.core.TransferOrigin.SEND,
    )
}
