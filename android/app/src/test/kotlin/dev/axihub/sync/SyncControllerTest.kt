package dev.axihub.sync

import dev.axihub.TestData
import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import dev.axihub.core.DeviceRef
import dev.axihub.core.DeviceType
import dev.axihub.core.HubEvent
import dev.axihub.core.LinkReceived
import dev.axihub.core.NotificationAction
import dev.axihub.core.NotificationActionRequest
import dev.axihub.core.NotificationChanged
import dev.axihub.core.NotificationDismissRequest
import dev.axihub.core.NotificationItem
import dev.axihub.core.NotificationListState
import dev.axihub.core.PairedDevice
import dev.axihub.core.Platform
import dev.axihub.core.PostedNotification
import dev.axihub.core.RingState
import dev.axihub.core.Transfer
import dev.axihub.core.TransferState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Records what the controller asked of Android. */
class FakePlatform : SyncPlatform {
    val calls = mutableListOf<String>()
    var performResult: String? = null
    override fun writeClipboard(content: ClipboardContent): Boolean { calls += "write(${content.kind},${content.text})"; return true }
    override fun present(item: NotificationItem, deviceName: String, iconPath: String?, alert: Boolean) { calls += "present(${item.key},$deviceName,alert=$alert)" }
    override fun withdraw(source: String, key: String) { calls += "withdraw($key)" }
    override fun withdrawAll(source: String?) { calls += "withdrawAll(${source?.take(4)})" }
    override fun replyResult(source: String, key: String, text: String, error: String?) { calls += "replyResult($key,${error ?: "ok"})" }
    override fun performLocal(key: String, actionId: String, text: String?): String? { calls += "perform($key,$actionId,$text)"; return performResult }
    override fun cancelLocal(key: String): Boolean { calls += "cancel($key)"; return true }
    override fun ringStart(from: String, fromName: String) { calls += "ringStart($fromName)" }
    override fun ringStop() { calls += "ringStop" }
    override fun linkReceived(from: String, fromName: String, text: String, openNow: Boolean) { calls += "link($fromName,$text,open=$openNow)" }
    override fun transferChanged(transfer: Transfer, peerName: String) { calls += "transfer(${transfer.id},${transfer.state})" }
}

/** Records what the controller told the lease about shared items. */
class RecordingLease : ContentLease {
    val calls = mutableListOf<String>()
    override fun bind(transferId: String, contentIds: List<String>) { calls += "bind($transferId,${contentIds.joinToString("+")})" }
    override fun release(transferId: String) { calls += "release($transferId)" }
    override fun close(contentId: String) { calls += "close($contentId)" }
}

@OptIn(ExperimentalCoroutinesApi::class)
class SyncControllerTest {
    private val dispatcher = StandardTestDispatcher()
    private val scope = TestScope(dispatcher)
    private val platform = FakePlatform()
    private val lease = RecordingLease()
    private val notices = mutableListOf<String>()
    private val logs = mutableListOf<String>()
    private val phone = TestData.paired(id = TestData.TABLET, name = "Pixel phone", type = DeviceType.PHONE).copy(platform = Platform.ANDROID)
    private var devices: List<PairedDevice> = listOf(TestData.paired(), phone)
    private val controller = SyncController(scope, dispatcher, platform, { t, _ -> notices += t }, { logs += it }, { devices }, clock = { NOW }, content = lease)
    private val fake = FakeSyncGateway(clock = { NOW }, selfId = "self")

    private fun attached(): SyncController {
        controller.attach(fake)
        scope.advanceUntilIdle()
        return controller
    }

    private fun text(t: String) = ClipboardContent(ClipboardKind.TEXT, "text/plain", t, null, t.length.toULong(), "", NOW.toULong())

    @Test
    fun `without phase 2 in the hub everything reports not available and nothing crashes`() = scope.runTest {
        controller.attach(UnavailableSync)
        advanceUntilIdle()
        assertFalse(controller.state.value.available)
        controller.ring(TestData.PC)
        controller.sendLink(TestData.PC, "https://example.com")
        controller.sendClipboard(null, text("hello"), sensitive = false, via = "tile")
        controller.notificationPosted(posted("k1"))
        assertFalse(controller.clipboardLocalChanged(text("x"), sensitive = false, via = "worker"))
        assertTrue(controller.loadNotifications(phone.id, all = true, filter = History.Filter(), beforeSeq = null, limit = 50).isEmpty())
        assertTrue(controller.loadHistoryApps(phone.id).isEmpty())
        advanceUntilIdle()
        assertEquals(List(3) { "Not available yet on this device" }, notices)
        assertTrue(logs.any { it.contains("not available") })
    }

    @Test
    fun `attaching loads settings, transfers and each device's active notifications`() = scope.runTest {
        fake.receive(phone.id, "a", "com.whatsapp", "WhatsApp", "Sara", "On my way")
        attached()
        val s = controller.state.value
        assertTrue(s.available)
        assertEquals(true, s.clipboardSettings?.autoSend)
        assertEquals(30u, s.notificationSettings?.historyDays)
        assertEquals(listOf("a"), s.activeFor(phone.id).map { it.key })
    }

    @Test
    fun `a device that shows up after the attach gets its active notifications read`() = scope.runTest {
        devices = listOf(TestData.paired())
        fake.receive(phone.id, "a", "com.whatsapp", "WhatsApp", "Sara", "On my way")
        attached()
        assertTrue(controller.state.value.activeFor(phone.id).isEmpty())
        devices = listOf(TestData.paired(), phone)
        controller.pairedChanged(setOf(TestData.PC, phone.id))
        advanceUntilIdle()
        assertEquals(listOf("a"), controller.state.value.activeFor(phone.id).map { it.key })
    }

    @Test
    fun `sensitive clipboard content never reaches the gateway`() = scope.runTest {
        attached()
        assertFalse(controller.clipboardLocalChanged(text("hunter2"), sensitive = true, via = "worker"))
        controller.sendClipboard(TestData.PC, text("hunter2"), sensitive = true, via = "tile")
        advanceUntilIdle()
        assertTrue(fake.calls.none { it.startsWith("clipboardLocalChanged") || it.startsWith("sendClipboard") })
        assertEquals("Not sent: the clipboard is marked sensitive", notices.single())
        assertTrue("contents never logged", logs.none { it.contains("hunter2") })

        assertTrue(controller.clipboardLocalChanged(text("fine"), sensitive = false, via = "worker"))
        advanceUntilIdle()
        assertEquals("clipboardLocalChanged(TEXT,sensitive=false)", fake.calls.last())
    }

    @Test
    fun `the manual path hands the content in first, then sends it`() = scope.runTest {
        attached()
        controller.sendClipboard(null, text("note"), sensitive = false, via = "tile")
        advanceUntilIdle()
        assertEquals(listOf("clipboardLocalChanged(TEXT,sensitive=false)", "sendClipboard(null)"), fake.calls.takeLast(2))
        assertEquals("Clipboard sent", notices.last())
        assertFalse(controller.state.value.isBusy(SyncBusy.sendClipboard(null)))
    }

    @Test
    fun `received clipboard content is written only when the core says apply`() = scope.runTest {
        attached()
        fake.receiveClipboard(TestData.PC, "from the PC")
        advanceUntilIdle()
        assertEquals("write(TEXT,from the PC)", platform.calls.single())
        assertEquals("from the PC", controller.state.value.lastClipboard?.text)
        assertTrue(logs.none { it.contains("from the PC") })

        fake.clipSettings = fake.clipSettings.copy(autoApply = false)
        fake.receiveClipboard(TestData.PC, "second")
        advanceUntilIdle()
        assertEquals(1, platform.calls.size)
    }

    @Test
    fun `a notification is presented exactly when the core says present, and dismissals withdraw it`() = scope.runTest {
        attached()
        fake.receive(phone.id, "n1", "com.whatsapp", "WhatsApp", "Sara", "Hi")
        fake.receive(phone.id, "old", "com.whatsapp", "WhatsApp", "Sara", "From last night", backfill = true)
        advanceUntilIdle()
        assertEquals("backfill is never presented (the core says present=false)", listOf("present(n1,Pixel phone,alert=true)"), platform.calls)
        assertEquals(setOf("n1", "old"), controller.state.value.activeFor(phone.id).map { it.key }.toSet())

        // present=false: nothing shows, even for an item already on screen (a change that is not news).
        val n1 = fake.listNotifications(phone.id, NotificationListState.ACTIVE, null, 10u, null, null).first { it.key == "n1" }
        fake.emit(HubEvent.NotificationChanged(NotificationChanged(n1, isNew = false, backfill = false, stored = true, present = false)))
        advanceUntilIdle()
        assertEquals(1, platform.calls.size)

        // present=true again (the source posted it with a new text): it is shown again, with an alert.
        fake.emit(HubEvent.NotificationChanged(NotificationChanged(n1, isNew = true, backfill = false, stored = true, present = true)))
        advanceUntilIdle()
        assertEquals("present(n1,Pixel phone,alert=true)", platform.calls.last())
        assertEquals(2, platform.calls.size)

        fake.dismissOnSource(phone.id, "n1")
        advanceUntilIdle()
        assertEquals("withdraw(n1)", platform.calls.last())
        assertEquals(listOf("old"), controller.state.value.activeFor(phone.id).map { it.key })
    }

    @Test
    fun `nothing is presented while show-from-others is off`() = scope.runTest {
        attached()
        controller.updateNotificationSettings(Patches.notifications(showFromOthers = false))
        advanceUntilIdle()
        assertEquals("withdrawAll(null)", platform.calls.single())
        fake.receive(phone.id, "n1", "com.whatsapp", "WhatsApp", "Sara", "Hi")
        advanceUntilIdle()
        assertEquals(1, platform.calls.size)
        assertEquals(1, controller.state.value.activeFor(phone.id).size)
    }

    @Test
    fun `a silent device is received and listed but not presented, and its presentations are withdrawn`() = scope.runTest {
        attached()
        fake.receive(phone.id, "n1", "com.whatsapp", "WhatsApp", "Sara", "Hi")
        advanceUntilIdle()
        assertEquals(listOf("present(n1,Pixel phone,alert=true)"), platform.calls)

        controller.setDeviceSilent(phone.id, true)
        advanceUntilIdle()
        assertEquals(listOf(phone.id), controller.state.value.notificationSettings?.silentDevices)
        assertEquals("withdrawAll(bbbb)", platform.calls.last())

        fake.receive(phone.id, "n2", "com.whatsapp", "WhatsApp", "Sara", "Hi again")
        advanceUntilIdle()
        assertEquals("not presented", 2, platform.calls.size)
        assertEquals(setOf("n1", "n2"), controller.state.value.activeFor(phone.id).map { it.key }.toSet())

        controller.setDeviceSilent(phone.id, false)
        advanceUntilIdle()
        assertTrue(controller.state.value.notificationSettings?.silentDevices.orEmpty().isEmpty())
    }

    @Test
    fun `another device's requests act on this device's real notifications`() = scope.runTest {
        attached()
        fake.emit(HubEvent.NotificationActionRequested(NotificationActionRequest("k", "0", "On my way", TestData.PC)))
        fake.emit(HubEvent.NotificationDismissRequested(NotificationDismissRequest("k", TestData.PC)))
        advanceUntilIdle()
        assertEquals(listOf("perform(k,0,On my way)", "cancel(k)"), platform.calls)
        assertTrue(logs.any { it.contains("a reply") && it.contains("done") })
    }

    @Test
    fun `notifications posted before the core is ready are queued and handed over on attach`() = scope.runTest {
        controller.notificationPosted(posted("k1"))
        controller.notificationPosted(posted("k2"))
        controller.notificationRemoved("k2")
        controller.notificationRemoved("gone-before")
        attached()
        assertEquals(listOf("k1"), fake.posted.map { it.key })
        assertEquals(listOf("gone-before"), fake.removed)
    }

    @Test
    fun `a reply from a presentation reports back to it, including when the source is offline`() = scope.runTest {
        attached()
        fake.receive(phone.id, "n1", "com.whatsapp", "WhatsApp", "Sara", "Hi", actions = listOf(NotificationAction("0", "Reply", true)))
        advanceUntilIdle()
        controller.notificationAction(phone.id, "n1", "0", "Yes", fromPresentation = true)
        advanceUntilIdle()
        assertTrue("replyResult(n1,ok)" in platform.calls)
        assertTrue("a reply clears it on the source, so it is withdrawn here", "withdraw(n1)" in platform.calls)

        fake.receive(phone.id, "n2", "com.whatsapp", "WhatsApp", "Sara", "Hi again", actions = listOf(NotificationAction("0", "Reply", true)))
        fake.unreachable = { it == phone.id }
        controller.notificationAction(phone.id, "n2", "0", "Yes", fromPresentation = true)
        advanceUntilIdle()
        assertEquals("replyResult(n2,Pixel phone is offline. Try again when it is back.)", platform.calls.last())
        assertTrue(notices.isEmpty())
    }

    @Test
    fun `ring both ways, with the core reporting when a ring it asked for ends`() = scope.runTest {
        attached()
        controller.ring(TestData.PC)
        advanceUntilIdle()
        assertEquals(NOW, controller.state.value.ringingOut[TestData.PC])
        controller.stopRing(TestData.PC)
        advanceUntilIdle()
        assertNull(controller.state.value.ringingOut[TestData.PC])

        // The other device reports it was silenced there: ring_state_changed ends it here too.
        controller.ring(TestData.PC)
        advanceUntilIdle()
        assertNotNull(controller.state.value.ringingOut[TestData.PC])
        fake.emit(HubEvent.RingStateChanged(RingState(TestData.PC, false)))
        advanceUntilIdle()
        assertNull(controller.state.value.ringingOut[TestData.PC])

        fake.emit(HubEvent.RingRequested(DeviceRef(TestData.PC)))
        advanceUntilIdle()
        assertEquals("ringStart(Study PC)", platform.calls.last())
        assertNotNull(controller.state.value.ringIn)
        // The asking device stopped it: this device does not report ring_ended back.
        fake.emit(HubEvent.RingStopped(DeviceRef(TestData.PC)))
        advanceUntilIdle()
        assertEquals("ringStop", platform.calls.last())
        assertNull(controller.state.value.ringIn)
        assertTrue(fake.calls.none { it.startsWith("ringEnded") })
    }

    @Test
    fun `silencing a ring here tells the devices that asked`() = scope.runTest {
        attached()
        fake.emit(HubEvent.RingRequested(DeviceRef(TestData.PC)))
        advanceUntilIdle()
        controller.stopLocalRing()
        advanceUntilIdle()
        assertEquals("ringStop", platform.calls.last())
        assertEquals("ringEnded(null)", fake.calls.last())
        assertNull(controller.state.value.ringIn)

        // Stopping when nothing rings reports nothing.
        controller.stopLocalRing()
        advanceUntilIdle()
        assertEquals(1, fake.calls.count { it.startsWith("ringEnded") })
    }

    @Test
    fun `sending files makes a transfer the lists follow, holds the content until it ends, and releases it then`() = scope.runTest {
        attached()
        controller.sendContent(TestData.PC, listOf(ContentItem("c1", "report.pdf", 1000uL, "application/pdf"), ContentItem("c2", "b.txt", 5uL, null)))
        advanceUntilIdle()
        val t = controller.state.value.transfersWith(TestData.PC).single()
        assertEquals(TransferState.TRANSFERRING, t.state)
        assertEquals(listOf("bind(${t.id},c1+c2)"), lease.calls)
        fake.progress(t.id, 500uL)
        advanceUntilIdle()
        assertEquals("still held while it runs", listOf("bind(${t.id},c1+c2)"), lease.calls)
        fake.finish(t.id)
        advanceUntilIdle()
        assertEquals(TransferState.DONE, controller.state.value.transfers[t.id]?.state)
        assertEquals("transfer(${t.id},DONE)", platform.calls.last())
        assertEquals(listOf("bind(${t.id},c1+c2)", "release(${t.id})"), lease.calls)
    }

    @Test
    fun `a failed send gives the content back`() = scope.runTest {
        attached()
        fake.unreachable = { true }
        var released = false
        controller.sendContent(TestData.PC, listOf(ContentItem("c1", "a.txt", 1uL, null)), onFailed = { released = true })
        advanceUntilIdle()
        assertTrue(released)
        assertTrue(notices.single().contains("offline"))
        assertTrue("nothing was bound", lease.calls.isEmpty())
    }

    @Test
    fun `finished transfers can be cleared here and in the core`() = scope.runTest {
        attached()
        controller.sendContent(TestData.PC, listOf(ContentItem("c1", "a.txt", 1uL, null)))
        advanceUntilIdle()
        val t = controller.state.value.transfersWith(TestData.PC).single()
        val running = fake.incoming(TestData.PC, listOf(dev.axihub.core.TransferItem("big.iso", 10uL, null)))
        fake.finish(t.id)
        advanceUntilIdle()
        controller.clearFinishedTransfers()
        advanceUntilIdle()
        assertEquals("clearFinishedTransfers", fake.calls.last())
        assertEquals(listOf(running.id), controller.state.value.transfers.keys.toList())
        assertEquals(listOf(running.id), fake.listTransfers().map { it.id })
    }

    @Test
    fun `a transfers_cleared event from the core drops those transfers, and is a phase 2 event`() = scope.runTest {
        attached()
        val done = fake.incoming(TestData.PC, listOf(dev.axihub.core.TransferItem("a.txt", 1uL, null)))
        fake.finish(done.id)
        val running = fake.incoming(TestData.PC, listOf(dev.axihub.core.TransferItem("big.iso", 10uL, null)))
        advanceUntilIdle()
        assertEquals(setOf(done.id, running.id), controller.state.value.transfers.keys)
        val cleared = HubEvent.TransfersCleared(dev.axihub.core.TransfersCleared(listOf(done.id)))
        assertTrue(SyncController.isSyncEvent(cleared))
        controller.onSyncEvents(listOf(cleared))
        assertEquals(setOf(running.id), controller.state.value.transfers.keys)
    }

    @Test
    fun `the core's events reach phase 2 through onCoreEvents, and only phase 2's`() = scope.runTest {
        attached()
        val item = fake.receive(phone.id, "n1", "com.whatsapp", "WhatsApp", "Sara", "Hi")
        advanceUntilIdle()
        platform.calls.clear()
        controller.onCoreEvents(
            listOf(
                HubEvent.PairedChanged(emptyList()),
                HubEvent.LinkReceived(LinkReceived(TestData.PC, "https://example.com")),
                HubEvent.NotificationChanged(NotificationChanged(item, isNew = true, backfill = false, stored = true, present = true)),
            ),
        )
        advanceUntilIdle()
        assertEquals(listOf("link(Study PC,https://example.com,open=false)", "present(n1,Pixel phone,alert=true)"), platform.calls)
    }

    @Test
    fun `the demo runs on simulated data and touches nothing on the device`() = scope.runTest {
        attached()
        controller.setDemo(true, "self")
        advanceUntilIdle()
        val s = controller.state.value
        assertTrue(s.demo && s.available)
        assertTrue("the phone has sample notifications", s.activeFor(phone.id).isNotEmpty())
        assertTrue(s.transfers.isNotEmpty())
        controller.ring(phone.id)
        advanceUntilIdle()
        assertTrue("nothing went to the real core", fake.calls.none { it.startsWith("ring") })
        assertTrue(platform.calls.isEmpty())

        // The core's own events are ignored while the demo shows simulated data.
        controller.onCoreEvents(listOf(HubEvent.LinkReceived(LinkReceived(TestData.PC, "https://example.com"))))
        advanceUntilIdle()
        assertTrue(platform.calls.isEmpty())

        controller.setDemo(false)
        advanceUntilIdle()
        assertFalse(controller.state.value.demo)
        assertTrue(controller.state.value.available)
    }

    @Test
    fun `an unpaired device's presentations are withdrawn`() = scope.runTest {
        attached()
        fake.receive(phone.id, "n1", "com.whatsapp", "WhatsApp", "Sara", "Hi")
        advanceUntilIdle()
        controller.pairedChanged(setOf(TestData.PC))
        assertEquals("withdrawAll(bbbb)", platform.calls.last())
        assertTrue(controller.state.value.activeFor(phone.id).isEmpty())
    }

    @Test
    fun `received links go to the platform with the sender's name and the core's open-links setting`() = scope.runTest {
        attached()
        fake.emit(HubEvent.LinkReceived(LinkReceived(TestData.PC, "https://example.com")))
        advanceUntilIdle()
        assertEquals("link(Study PC,https://example.com,open=false)", platform.calls.single())

        controller.updateFileSettings(Patches.files(openLinks = true))
        advanceUntilIdle()
        fake.emit(HubEvent.LinkReceived(LinkReceived(TestData.PC, "https://example.org")))
        advanceUntilIdle()
        assertEquals("link(Study PC,https://example.org,open=true)", platform.calls.last())
    }

    @Test
    fun `the history's app filter comes from the core`() = scope.runTest {
        attached()
        fake.receive(phone.id, "n1", "com.whatsapp", "WhatsApp", "Sara", "Hi")
        fake.receive(phone.id, "n2", "com.whatsapp", "WhatsApp", "Sara", "Hi again")
        fake.receive(phone.id, "n3", "org.telegram.messenger", "Telegram", "Khalid", "Hello")
        val apps = controller.loadHistoryApps(phone.id)
        assertEquals(listOf("Telegram" to 1u, "WhatsApp" to 2u), apps.map { it.appName to it.count })
    }

    private fun posted(key: String) = PostedNotification(key, "com.whatsapp", "WhatsApp", "Sara", "Hi", NOW.toULong(), emptyList(), null)

    companion object {
        const val NOW = 1_763_100_000_000L
    }
}
