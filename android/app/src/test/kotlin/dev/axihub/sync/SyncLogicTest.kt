package dev.axihub.sync

import dev.axihub.core.DeviceRef
import dev.axihub.core.HubEvent
import dev.axihub.core.NotificationAction
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationState
import dev.axihub.core.RingState
import dev.axihub.core.Transfer
import dev.axihub.core.TransferDirection
import dev.axihub.core.TransferItem
import dev.axihub.core.TransferState
import dev.axihub.core.TransfersCleared
import dev.axihub.TestData
import dev.axihub.core.Capability
import dev.axihub.core.CapabilityRole
import dev.axihub.core.DeviceType
import dev.axihub.core.Platform
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Calendar
import java.util.TimeZone

/** The reducer, the history view logic, availability, and the small pure helpers of phase 2. */
class SyncLogicTest {
    private val utc = TimeZone.getTimeZone("UTC")
    private val src = TestData.TABLET

    private fun item(key: String, seq: Int, time: Long = 1_000L * seq, state: NotificationState = NotificationState.ACTIVE, app: String = "com.whatsapp", appName: String = "WhatsApp", title: String = "t$key", text: String = "") =
        NotificationItem(src, key, seq.toULong(), app, appName, title, text, time.toULong(), null, emptyList(), state, null)

    // ---- Reducer ----

    @Test
    fun `active list follows changes, newest first, and a late older change does not undo a newer one`() {
        var s = SyncState()
        s = SyncReducer.notificationChanged(s, item("a", 1))
        s = SyncReducer.notificationChanged(s, item("b", 2))
        assertEquals(listOf("b", "a"), s.activeFor(src).map { it.key })
        s = SyncReducer.notificationChanged(s, item("a", 3, state = NotificationState.DISMISSED))
        assertEquals(listOf("b"), s.activeFor(src).map { it.key })
        s = SyncReducer.notificationChanged(s, item("b", 5, title = "new"))
        s = SyncReducer.notificationChanged(s, item("b", 4, title = "old"))
        assertEquals("new", s.activeFor(src).single().title)
        assertEquals("every change bumps the history version", 5, s.historyVersion[src])
    }

    @Test
    fun `transfers are kept by id and old finished ones are pruned`() {
        var s = SyncState()
        repeat(SyncReducer.MAX_FINISHED_TRANSFERS + 5) { i ->
            s = SyncReducer.upsertTransfer(s, transfer("t$i", TransferState.DONE, startedAt = i.toLong()))
        }
        s = SyncReducer.upsertTransfer(s, transfer("live", TransferState.TRANSFERRING, startedAt = 0))
        assertEquals(SyncReducer.MAX_FINISHED_TRANSFERS + 1, s.transfers.size)
        assertTrue("running ones always stay", "live" in s.transfers)
        assertFalse("the oldest finished went", "t0" in s.transfers)
        s = SyncReducer.upsertTransfer(s, transfer("live", TransferState.DONE, startedAt = 0))
        assertEquals(TransferState.DONE, s.transfers["live"]?.state)
    }

    @Test
    fun `ring requests and stops are tracked per sender`() {
        var s = SyncReducer.apply(SyncState(), listOf(HubEvent.RingRequested(DeviceRef("pc"))), now = 7)
        assertEquals(RingIn("pc", 7), s.ringIn)
        s = SyncReducer.apply(s, listOf(HubEvent.RingStopped(DeviceRef("someone else"))), now = 8)
        assertEquals("pc", s.ringIn?.from)
        s = SyncReducer.apply(s, listOf(HubEvent.RingStopped(DeviceRef("pc"))), now = 9)
        assertNull(s.ringIn)
    }

    @Test
    fun `ring_state_changed shows and ends a ring this device asked for`() {
        var s = SyncReducer.apply(SyncState(), listOf(HubEvent.RingStateChanged(RingState("pc", true))), now = 5)
        assertEquals(5L, s.ringingOut["pc"])
        s = SyncReducer.apply(s, listOf(HubEvent.RingStateChanged(RingState("other", false))), now = 6)
        assertEquals(setOf("pc"), s.ringingOut.keys)
        s = SyncReducer.apply(s, listOf(HubEvent.RingStateChanged(RingState("pc", false))), now = 7)
        assertTrue(s.ringingOut.isEmpty())
    }

    @Test
    fun `clearing finished transfers keeps the ones still running or waiting`() {
        var s = SyncState()
        s = SyncReducer.upsertTransfer(s, transfer("done", TransferState.DONE))
        s = SyncReducer.upsertTransfer(s, transfer("failed", TransferState.FAILED))
        s = SyncReducer.upsertTransfer(s, transfer("run", TransferState.TRANSFERRING))
        s = SyncReducer.upsertTransfer(s, transfer("ask", TransferState.OFFERED))
        assertEquals(setOf("run", "ask"), SyncReducer.clearFinished(s).transfers.keys)
    }

    @Test
    fun `transfers_cleared drops exactly the transfers the core removed`() {
        var s = SyncState()
        s = SyncReducer.upsertTransfer(s, transfer("a", TransferState.DONE))
        s = SyncReducer.upsertTransfer(s, transfer("b", TransferState.FAILED))
        s = SyncReducer.upsertTransfer(s, transfer("c", TransferState.TRANSFERRING))
        val after = SyncReducer.apply(s, listOf(HubEvent.TransfersCleared(TransfersCleared(listOf("a", "b", "unknown")))), now = 1)
        assertEquals(setOf("c"), after.transfers.keys)
        // Nothing of ours in it: the very same state comes back.
        assertSame(after, SyncReducer.apply(after, listOf(HubEvent.TransfersCleared(TransfersCleared(listOf("a")))), now = 2))
    }

    // ---- History ----

    @Test
    fun `pages merge one item per key, newest first`() {
        val first = listOf(item("c", 9), item("b", 8))
        val older = listOf(item("b", 3), item("a", 2))
        assertEquals(listOf("c", "b", "a"), History.merge(first, older).map { it.key })
        assertEquals(8uL, History.merge(first, older).first { it.key == "b" }.seq)
        assertEquals(2uL, History.oldestSeq(History.merge(first, older)))
        assertNull(History.oldestSeq(emptyList()))
    }

    @Test
    fun `search matches title, text and app, ignoring case, and the app filter narrows`() {
        val i = item("a", 1, title = "Sara", text = "Dinner at seven", appName = "WhatsApp")
        assertTrue(History.matches(i, History.Filter("dinner")))
        assertTrue(History.matches(i, History.Filter("whatsapp")))
        assertFalse(History.matches(i, History.Filter("lunch")))
        assertTrue(History.matches(i, History.Filter("", "com.whatsapp")))
        assertFalse(History.matches(i, History.Filter("sara", "com.android.mms")))
        assertTrue(History.Filter("  ").isEmpty)
    }

    @Test
    fun `apps are listed by how often they appear`() {
        val apps = History.appsIn(listOf(item("a", 1, app = "x", appName = "Mail"), item("b", 2), item("c", 3)))
        assertEquals(listOf("com.whatsapp" to 2, "x" to 1), apps.map { it.appId to it.count })
    }

    @Test
    fun `days are labelled today, yesterday, by weekday within a week, then by date`() {
        val now = utcTime(2026, Calendar.NOVEMBER, 14, 10)
        assertEquals("Today", History.dayLabel(utcTime(2026, Calendar.NOVEMBER, 14, 0), now, utc))
        assertEquals("Yesterday", History.dayLabel(utcTime(2026, Calendar.NOVEMBER, 13, 23), now, utc))
        assertEquals("Monday", History.dayLabel(utcTime(2026, Calendar.NOVEMBER, 9, 12), now, utc))
        assertEquals("2 Nov", History.dayLabel(utcTime(2026, Calendar.NOVEMBER, 2, 12), now, utc))
        assertEquals("30 Dec 2025", History.dayLabel(utcTime(2025, Calendar.DECEMBER, 30, 12), now, utc))
        val groups = History.groupByDay(
            listOf(item("a", 3, time = utcTime(2026, Calendar.NOVEMBER, 14, 9)), item("b", 2, time = utcTime(2026, Calendar.NOVEMBER, 13, 8)), item("c", 1, time = utcTime(2026, Calendar.NOVEMBER, 14, 7))),
            now, utc,
        )
        assertEquals(listOf("Today", "Yesterday"), groups.map { it.label })
        assertEquals(listOf("a", "c"), groups[0].items.map { it.key })
    }

    @Test
    fun `reply and plain actions are told apart, and monograms stand in for icons`() {
        val i = item("a", 1).copy(actions = listOf(NotificationAction("0", "Reply", true), NotificationAction("1", "Mark as read", false)))
        assertEquals("0", History.replyAction(i)?.id)
        assertEquals(listOf("1"), History.plainActions(i).map { it.id })
        assertEquals("W", History.monogram("WhatsApp"))
        assertEquals("GM", History.monogram("Google Messages"))
        assertEquals("?", History.monogram("  "))
    }

    // ---- Availability ----

    private fun cap(id: String, vararg roles: CapabilityRole) = Capability(id, roles.toList(), 1u)

    @Test
    fun `features need the hub, the other device and the switch, in that order`() {
        val all = Caps.PHASE2.map { cap(it, CapabilityRole.SOURCE, CapabilityRole.SINK) }
        val self = all + cap("status", CapabilityRole.SOURCE)
        val phone = TestData.paired(id = src, type = DeviceType.PHONE).copy(platform = Platform.ANDROID, capabilities = all)
        val on = SyncState(available = true)
        assertEquals(Availability.Ready, Features.availability(on, self, phone, Caps.CLIPBOARD))
        assertEquals("a hub without phase 2", Availability.NoCore, Features.availability(SyncState(available = false), self, phone, Caps.CLIPBOARD))
        assertEquals("the hub lists only status", Availability.NoCore, Features.availability(on, listOf(cap("status")), phone, Caps.CLIPBOARD))
        assertEquals(Availability.NoPeer(known = false), Features.availability(on, self, phone.copy(capabilities = emptyList()), Caps.FILES))
        assertEquals(Availability.NoPeer(known = true), Features.availability(on, self, phone.copy(capabilities = listOf(cap("files"))), Caps.RING))
        assertEquals(Availability.Off, Features.availability(on, self, phone.copy(disabledCapabilities = listOf("ring")), Caps.RING))
        // Notifications: this device must be a sink, the other a source.
        val pc = phone.copy(capabilities = listOf(cap("notifications", CapabilityRole.SINK)))
        assertEquals(Availability.NoPeer(known = true), Features.availability(on, self, pc, Caps.NOTIFICATIONS))
    }

    @Test
    fun `device tabs appear only when they can hold something`() {
        val none = Caps.PHASE2.associateWith { Availability.NoCore as Availability }
        assertEquals(listOf(DeviceTab.OVERVIEW, DeviceTab.DETAILS), Features.tabs(none))
        val pc = none + (Caps.FILES to Availability.Ready) + (Caps.NOTIFICATIONS to Availability.NoPeer(true))
        assertEquals(listOf(DeviceTab.OVERVIEW, DeviceTab.FILES, DeviceTab.DETAILS), Features.tabs(pc))
        val phone = pc + (Caps.NOTIFICATIONS to Availability.Off)
        assertEquals("switched off still shows, so the switch can be found", listOf(DeviceTab.OVERVIEW, DeviceTab.NOTIFICATIONS, DeviceTab.FILES, DeviceTab.DETAILS), Features.tabs(phone))
    }

    @Test
    fun `the demo pretends both sides offer everything, notifications only from Android`() {
        val demo = SyncState(demo = true)
        val pc = TestData.paired()
        assertEquals(Availability.Ready, Features.availability(demo, null, pc, Caps.FILES))
        assertEquals(Availability.NoPeer(true), Features.availability(demo, null, pc, Caps.NOTIFICATIONS))
    }

    // ---- Links, transfers, file names ----

    @Test
    fun `links are told from text`() {
        assertEquals("https://example.com/a?b=1", Links.asUrl("  https://example.com/a?b=1 "))
        assertEquals("https://www.example.com", Links.asUrl("www.example.com"))
        assertNull(Links.asUrl("call me at 5"))
        assertNull(Links.asUrl("https://example.com and more"))
    }

    @Test
    fun `transfer lines`() {
        assertEquals("512 bytes", Transfers.size(512))
        assertEquals("240 KB", Transfers.size(245_760))
        assertEquals("3.1 MB", Transfers.size(3_250_000))
        assertEquals("1.50 GB", Transfers.size(1_610_612_736))
        val t = transfer("x", TransferState.TRANSFERRING).copy(bytesTotal = 4_194_304uL, bytesDone = 1_048_576uL)
        assertEquals("1.0 MB of 4.0 MB", Transfers.progressLine(t))
        assertEquals(0.25f, Transfers.fraction(t), 0.001f)
        assertEquals("report.pdf", Transfers.what(t))
        assertEquals("2 files", Transfers.what(t.copy(items = t.items + t.items)))
        assertEquals("Failed: gone", Transfers.stateLine(t.copy(state = TransferState.FAILED, error = "gone")))
        val order = Transfers.ordered(listOf(transfer("done", TransferState.DONE, 5), transfer("run", TransferState.TRANSFERRING, 1), transfer("ask", TransferState.OFFERED, 0)))
        assertEquals(listOf("ask", "run", "done"), order.map { it.id })
    }

    @Test
    fun `received names stay inside the folder and never overwrite`() {
        assertEquals("climbing out is dropped; what is left stays inside", listOf("etc") to "passwd", FileNames.sanitize("../../etc/passwd"))
        assertEquals(listOf("Photos", "2026") to "a_b.jpg", FileNames.sanitize("Photos/2026/a:b.jpg"))
        assertEquals(emptyList<String>() to "file", FileNames.sanitize("/../"))
        assertEquals(listOf("x") to "hidden", FileNames.sanitize("x\\.hidden"))
        val taken = setOf("report.pdf", "report (1).pdf")
        assertEquals("report (2).pdf", FileNames.unique("report.pdf") { it in taken })
        assertEquals("notes", FileNames.unique("notes") { false })
        assertEquals("Makefile (1)", FileNames.unique("Makefile") { it == "Makefile" })
        assertEquals("Download/AxiHub/Photos/", FileNames.relativePath(listOf("Photos")))
    }

    private fun transfer(id: String, state: TransferState, startedAt: Long = 0) = Transfer(
        id, TestData.PC, TransferDirection.OUTGOING, listOf(TransferItem("report.pdf", 100uL, "application/pdf")),
        100uL, 0uL, state, null, emptyList(), startedAt.toULong(), dev.axihub.core.TransferOrigin.SEND,
    )

    private fun utcTime(y: Int, m: Int, d: Int, h: Int): Long =
        Calendar.getInstance(utc).apply { clear(); set(y, m, d, h, 0, 0) }.timeInMillis
}
