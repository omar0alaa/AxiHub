package dev.axihub.sync

import dev.axihub.core.ActivityEntry
import dev.axihub.core.CallAction
import dev.axihub.core.CallDirection
import dev.axihub.core.CallInfo
import dev.axihub.core.CallKind
import dev.axihub.core.CallRecord
import dev.axihub.core.CallState
import dev.axihub.core.CallsChanged
import dev.axihub.core.HubEvent
import dev.axihub.core.MediaPlayback
import dev.axihub.core.MediaSession
import dev.axihub.core.SimInfo
import dev.axihub.core.SmsChanged
import dev.axihub.core.SmsDirection
import dev.axihub.core.SmsKind
import dev.axihub.core.SmsMessage
import dev.axihub.core.SmsSendRequest
import dev.axihub.core.SmsSendState
import dev.axihub.core.SmsStatus
import dev.axihub.core.SmsThread
import dev.axihub.core.SourceRef
import dev.axihub.TestData
import dev.axihub.screen.ScreenBridge
import dev.axihub.screen.ScreenInput
import dev.axihub.screen.ScreenKey
import dev.axihub.screen.TouchAction
import dev.axihub.source.SmsImportState
import dev.axihub.ui.format.ActivityWords
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.screens.ViewStep
import dev.axihub.ui.screens.ViewerWords
import dev.axihub.ui.screens.importLine
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.TimeZone

class PhoneLogicTest {
    private val phone = TestData.TABLET
    private val utc = TimeZone.getTimeZone("UTC")

    private fun msg(id: String, dir: SmsDirection, time: Long, body: String = "hi", thread: String = "1") =
        SmsMessage(phone, id, 0u, thread, "+1 555 0142", "Maya Okafor", dir, body, 0u, SmsKind.SMS, time.toULong(), true, SmsStatus.RECEIVED, null)

    private fun call(id: String, state: CallState) = CallInfo(phone, id, state, CallDirection.INCOMING, "+1 555 0142", "Maya Okafor", 0u, null, 0u, null)

    // ---- Reducer ----

    @Test
    fun `a ringing call is shown until it stops ringing`() {
        var s = PhoneReducer.callsChanged(PhoneState(), phone, listOf(call("c1", CallState.RINGING)), ring = true, now = 5)
        assertEquals(Ringing(phone, "c1", 5), s.ringing)
        s = s.copy(silenced = setOf("$phone|c1"))
        s = PhoneReducer.callsChanged(s, phone, listOf(call("c1", CallState.ACTIVE)), ring = false, now = 6)
        assertNull("answered: no longer ringing", s.ringing)
        assertEquals(setOf("$phone|c1"), s.silenced)
        s = PhoneReducer.callsChanged(s, phone, emptyList(), ring = false, now = 7)
        assertTrue(s.calls.isEmpty())
        assertTrue("the silenced call is forgotten when it ends", s.silenced.isEmpty())
        // A list without `ring` (already shown elsewhere, or capability off) does not ring here.
        assertNull(PhoneReducer.callsChanged(PhoneState(), phone, listOf(call("c2", CallState.RINGING)), ring = false, now = 8).ringing)
    }

    @Test
    fun `bulk changes mark a possible import, sends are kept by request`() {
        val req = SmsSendRequest("r1", phone, "+1", "x", null, SmsSendState.SENDING, null, null, 1u)
        val s = PhoneReducer.apply(PhoneState(), listOf(HubEvent.SmsHistoryChanged(SourceRef(phone)), HubEvent.SmsSendChanged(req)), now = 100)
        assertEquals(1, s.smsVersion[phone])
        assertTrue(s.importing(phone, 100 + PhoneState.IMPORT_WINDOW_MS - 1))
        assertFalse(s.importing(phone, 100 + PhoneState.IMPORT_WINDOW_MS + 1))
        assertEquals(req, s.sends["r1"])
    }

    @Test
    fun `missed calls count until the calls were looked at`() {
        val log = listOf(
            CallRecord(phone, "a", 1u, "1", null, CallKind.MISSED, 100u, 0u, null),
            CallRecord(phone, "b", 2u, "2", null, CallKind.MISSED, 300u, 0u, null),
            CallRecord(phone, "c", 3u, "3", null, CallKind.INCOMING, 400u, 10u, null),
        )
        val s = PhoneState(callLog = mapOf(phone to log), callsSeenAt = mapOf(phone to 200L))
        assertEquals(listOf("b"), s.missedUnseen(phone).map { it.id })
    }

    // ---- Words ----

    @Test
    fun `initials fit a person, numbers get a glyph`() {
        assertEquals("MO", Texts.initials("Maya Okafor"))
        assertEquals("M", Texts.initials("Mum"))
        assertEquals("BS", Texts.initials("Bright Smile Dental"))
        assertNull(Texts.initials(null))
        assertNull(Texts.initials("+1 555 0199"))
    }

    @Test
    fun `short codes and sender names cannot be called back`() {
        assertTrue(Texts.isDialable("+1 555 0142"))
        assertFalse(Texts.isDialable("72000"))
        assertFalse(Texts.isDialable("BANK"))
        assertFalse(Texts.isDialable(null))
    }

    @Test
    fun `the list's times`() {
        val now = 1_700_000_000_000L
        assertEquals(5, Texts.listTime(now - 60_000, now).length)
        assertEquals("Yesterday", Texts.listTime(now - 86_400_000, now))
        assertEquals(3, Texts.listTime(now - 3 * 86_400_000L, now).length)
    }

    @Test
    fun `a conversation is laid out in days and runs`() {
        val day = 86_400_000L
        val t0 = 1_700_000_000_000L
        val lines = Texts.lines(
            listOf(
                msg("1", SmsDirection.OUTGOING, t0 - day), msg("2", SmsDirection.INCOMING, t0), msg("3", SmsDirection.INCOMING, t0 + 60_000), msg("4", SmsDirection.OUTGOING, t0 + 120_000),
            ),
            now = t0 + 200_000, zone = utc,
        )
        assertEquals(listOf("Day", "Bubble", "Day", "Bubble", "Bubble", "Bubble"), lines.map { it::class.simpleName })
        val b2 = lines[3] as Texts.Line.Bubble
        val b3 = lines[4] as Texts.Line.Bubble
        assertTrue(b2.firstOfRun && !b2.lastOfRun)
        assertTrue(!b3.firstOfRun && b3.lastOfRun)
        assertTrue((lines[5] as Texts.Line.Bubble).let { it.firstOfRun && it.lastOfRun })
    }

    @Test
    fun `why a text was not sent, in plain words`() {
        assertEquals("No signal on Pixel phone", Texts.failure("no service", "Pixel phone"))
        assertEquals("Pixel phone didn't answer", Texts.failure("the phone did not answer within 60 s", "Pixel phone"))
        assertEquals("Pixel phone couldn't send it", Texts.failure("generic failure", "Pixel phone"))
        assertEquals("Waiting for Pixel phone", Texts.sendLine(SmsSendState.QUEUED, "Pixel phone"))
        assertNull(Texts.sendLine(SmsSendState.SENT, "Pixel phone"))
    }

    @Test
    fun `people come from conversations and the call log, filtered as typed`() {
        val t = SmsThread(phone, "1", listOf("+1 555 0142"), "Maya Okafor", msg("1", SmsDirection.INCOMING, 1), 0u, 1u, null)
        val code = SmsThread(phone, "2", listOf("72000"), null, msg("2", SmsDirection.INCOMING, 1, thread = "2"), 0u, 1u, null)
        val c = CallRecord(phone, "a", 1u, "+1 555 0187", "Daniel Reyes", CallKind.MISSED, 1u, 0u, null)
        val all = Texts.people(listOf(t, code), listOf(c), "")
        assertEquals(listOf("Maya Okafor", "Daniel Reyes"), all.map { it.name })
        assertEquals(listOf("Daniel Reyes"), Texts.people(listOf(t), listOf(c), "dan").map { it.name })
        assertEquals(listOf("Daniel Reyes"), Texts.people(listOf(t), listOf(c), "0187").map { it.name })
        assertTrue(Texts.looksLikeNumber("+1 555 01"))
        assertFalse(Texts.looksLikeNumber("Maya"))
    }

    @Test
    fun `call words`() {
        assertEquals("2:31", CallWords.duration(151))
        assertEquals("1:02:05", CallWords.duration(3725))
        assertEquals("Incoming · 2:31", CallWords.kindLine(CallRecord(phone, "a", 1u, null, null, CallKind.INCOMING, 1u, 151u, null)))
        assertEquals("No caller ID", CallWords.who(null, null))
        assertEquals("Not in your contacts", CallWords.numberLine("+1 555 0199", null))
        val sims = listOf(SimInfo(0u, "Personal"), SimInfo(1u, "Work"))
        assertEquals("Work SIM", CallWords.simName(sims, 1u))
        assertNull("one SIM: not said", CallWords.simName(sims.take(1), 0u))
    }

    @Test
    fun `the position advances by the rate while playing`() {
        val s = MediaSession("m", "a", "A", "T", "", "", 100_000u, 10_000u, 1_000u, 1.0, MediaPlayback.PLAYING, null, emptyList())
        assertEquals(15_000L, MediaWords.position(s, 6_000))
        assertEquals(100_000L, MediaWords.position(s, 1_000_000))
        assertEquals(10_000L, MediaWords.position(s.copy(state = MediaPlayback.PAUSED), 6_000))
        assertEquals("1:43", MediaWords.clock(103_000))
    }

    @Test
    fun `activity in sentences, never content`() {
        fun e(kind: String, detail: Map<String, String> = emptyMap()) = ActivityEntry(1u, 1u, "d", kind, detail)
        assertEquals("Missed a call from *Daniel Reyes*", ActivityWords.sentence(e("call_missed", mapOf("name" to "Daniel Reyes")), "Pixel phone", "tablet").lead)
        assertTrue(ActivityWords.sentence(e("sms_failed", mapOf("name" to "Maya")), "Pixel phone", "tablet").problem)
        assertEquals("For 6 minutes", ActivityWords.sentence(e("screen_viewed", mapOf("seconds" to "360")), "Pixel phone", "tablet").detail)
        assertEquals("Received *3 files* from Study PC", ActivityWords.sentence(e("files_received", mapOf("count" to "3", "first_name" to "a.jpg")), "Study PC", "phone").lead)
        assertEquals("2 min 31 s", ActivityWords.length(151))
    }

    @Test
    fun `the import's line in settings`() {
        assertNull(importLine(SmsImportState()))
        assertEquals("Copying messages · 1,240 so far", importLine(SmsImportState(running = true, count = 1240)))
        assertTrue(importLine(SmsImportState(count = 3812, oldest = 1_680_000_000_000, done = true))!!.startsWith("3,812 texts, since "))
    }

    @Test
    fun `a viewer's session as the page's step`() {
        fun s(state: dev.axihub.core.ScreenState, error: String? = null) = dev.axihub.core.ScreenSession("v", phone, dev.axihub.core.ScreenRole.VIEWER, state, 0, 0, 0, "h264", false, dev.axihub.core.ScreenControl.NONE, error, 0u)
        assertEquals(ViewStep.WAITING, ViewerWords.step(null))
        assertEquals(ViewStep.WAITING, ViewerWords.step(s(dev.axihub.core.ScreenState.AWAITING_CONSENT)))
        assertEquals(ViewStep.LIVE, ViewerWords.step(s(dev.axihub.core.ScreenState.LIVE)))
        assertEquals(ViewStep.DECLINED, ViewerWords.step(s(dev.axihub.core.ScreenState.ENDED, "declined")))
        assertEquals(ViewStep.NO_ANSWER, ViewerWords.step(s(dev.axihub.core.ScreenState.ENDED, "no answer")))
        assertEquals(ViewStep.BUSY, ViewerWords.step(s(dev.axihub.core.ScreenState.ENDED, "busy: another device is viewing this screen")))
        assertEquals(ViewStep.STOPPED, ViewerWords.step(s(dev.axihub.core.ScreenState.ENDED, "stopped on the device")))
        assertEquals("Pixel phone said no", ViewerWords.ended(ViewStep.DECLINED, "Pixel phone", null).first)
    }

    // ---- Notifications Messages and Calls already cover ----

    private fun note(key: String, app: String) =
        dev.axihub.core.NotificationItem(phone, key, 1u, app, app, "t", "", 1u, null, emptyList(), dev.axihub.core.NotificationState.ACTIVE, null)

    @Test
    fun `the messaging app's and the dialler's notifications are left to Messages and Calls`() {
        val items = listOf(note("1", "com.whatsapp"), note("2", "com.android.mms"), note("3", "com.android.dialer"), note("4", "com.google.android.gm"))
        fun keys(apps: dev.axihub.core.PhoneApps?) = Covered.visible(items, apps).map { it.key }
        assertEquals("unknown: nothing hidden", listOf("1", "2", "3", "4"), keys(null))
        assertEquals("both off: nothing hidden", listOf("1", "2", "3", "4"), keys(dev.axihub.core.PhoneApps()))
        assertEquals("texts shared", listOf("1", "3", "4"), keys(dev.axihub.core.PhoneApps(messagingAppId = "com.android.mms")))
        assertEquals("calls shared", listOf("1", "2", "4"), keys(dev.axihub.core.PhoneApps(dialerAppId = "com.android.dialer")))
        assertEquals("both", listOf("1", "4"), keys(dev.axihub.core.PhoneApps("com.android.mms", "com.android.dialer")))
        // Per phone: another phone's apps hide nothing here.
        val s = PhoneState(apps = mapOf("other" to dev.axihub.core.PhoneApps("com.android.mms", "com.android.dialer")))
        assertEquals(4, s.shownNotifications(phone, items).size)
        assertEquals(2, s.copy(apps = mapOf(phone to dev.axihub.core.PhoneApps("com.android.mms", "com.android.dialer"))).shownNotifications(phone, items).size)
    }

    @Test
    fun `a face counts what Messages and Calls do not already show`() {
        val data = dev.axihub.ui.device.FaceData(dev.axihub.ui.device.FaceRole.DEVICE, unread = listOf(
            dev.axihub.ui.device.FaceNote("com.android.mms", "Messages", "Bank", "", null),
            dev.axihub.ui.device.FaceNote("com.whatsapp", "WhatsApp", "Sara", "", null),
        ))
        val ps = PhoneState(apps = mapOf(phone to dev.axihub.core.PhoneApps(messagingAppId = "com.android.mms")))
        assertEquals(listOf("com.whatsapp"), dev.axihub.ui.device.FaceLogic.withPhone(data, ps, phone).unread.map { it.appId })
        assertEquals(2, dev.axihub.ui.device.FaceLogic.withPhone(data, PhoneState(), phone).unread.size)
    }

    // ---- The adapter ----

    @Test
    fun `the screen engine's types and the core's convert both ways`() {
        val inputs = listOf(
            ScreenInput.Touch(TouchAction.DOWN, 3, 0.25f, 0.5f, 1234L), ScreenInput.Touch(TouchAction.CANCEL, 0, 0f, 1f, null),
            ScreenInput.Scroll(0.5f, 0.5f, 0f, -1.5f), ScreenInput.Key(ScreenKey.VOLUME_UP), ScreenInput.Text("\b"),
        )
        assertEquals(inputs, inputs.map { ScreenBridge.toEngine(ScreenBridge.toCore(it)) })
        val req = dev.axihub.screen.ScreenRequest(1280, 30, 6_000_000, audio = true, control = true)
        assertEquals(req, ScreenBridge.toEngine(ScreenBridge.toCore(req)))
        val session = dev.axihub.core.ScreenSession("v", phone, dev.axihub.core.ScreenRole.SOURCE, dev.axihub.core.ScreenState.LIVE, 1080, 2400, 90, "h264", true, dev.axihub.core.ScreenControl.TOUCH, null, 1_700_000_000_000uL)
        val engine = ScreenBridge.toEngine(session)
        assertEquals(1_700_000_000_000L, engine.startedAt)
        assertEquals(dev.axihub.screen.ScreenControl.TOUCH, engine.control)
        assertEquals(dev.axihub.screen.ScreenRole.SOURCE, engine.role)
        assertEquals(90, engine.rotation)
    }

    @Test
    fun `a device page's paper and conversation survive being saved`() {
        val d = Destination.Device("abc", "messages", "12")
        assertEquals(d, Destination.decode(d.encode()))
        assertEquals(Destination.Device("abc"), Destination.decode(Destination.Device("abc").encode()))
        assertEquals("device:abc", Destination.Device("abc").encode())
        assertEquals(Destination.Screen("abc"), Destination.decode("screen:abc"))
        assertEquals(Destination.Device("abc", "calls"), Destination.decode("device:abc:calls"))
    }

    // ---- The controller ----

    private class Recorded : PhonePlatform {
        val texts = mutableListOf<String>()
        val withdrawn = mutableListOf<String>()
        val calls = mutableListOf<Pair<List<CallInfo>, Ringing?>>()
        override fun presentText(message: SmsMessage, deviceName: String) { texts += message.id }
        override fun replyChanged(source: String, thread: String, request: SmsSendRequest, deviceName: String) { texts += "reply:${request.state}" }
        override fun withdrawText(source: String?, thread: String?) { withdrawn += "$source|$thread" }
        override fun callsChanged(source: String, deviceName: String, calls: List<CallInfo>, ringing: Ringing?, silenced: Set<String>) { this.calls += calls to ringing }
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    private fun controller(scope: TestScope, platform: PhonePlatform, notices: MutableList<String>, fake: FakePhoneGateway): PhoneController {
        val io = StandardTestDispatcher(scope.testScheduler)
        return PhoneController(scope, io, platform, notice = { t, _ -> notices += t }, log = {}, devices = { listOf(TestData.paired(id = phone, name = "Pixel phone")) }, clock = { 1_000 }).also { it.attach(fake) }
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `texts are announced only when the core says so, and not while they are off`() = runTest {
        val platform = Recorded()
        val fake = FakePhoneGateway()
        val c = controller(this, platform, mutableListOf(), fake)
        advanceUntilIdle()
        c.onCoreEvents(listOf(HubEvent.SmsChanged(SmsChanged(msg("a", SmsDirection.INCOMING, 1), isNew = true, backfill = false, present = true))))
        c.onCoreEvents(listOf(HubEvent.SmsChanged(SmsChanged(msg("b", SmsDirection.INCOMING, 1), isNew = true, backfill = true, present = false))))
        advanceUntilIdle()
        assertEquals(listOf("a"), platform.texts)
        c.updateSmsSettings(dev.axihub.core.SmsSettingsPatch(showFromOthers = false))
        advanceUntilIdle()
        c.onCoreEvents(listOf(HubEvent.SmsChanged(SmsChanged(msg("c", SmsDirection.INCOMING, 1), isNew = true, backfill = false, present = true))))
        advanceUntilIdle()
        assertEquals(listOf("a"), platform.texts)
        assertTrue("turning texts off withdraws them", "null|null" in platform.withdrawn)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `a reply from the notification follows its request`() = runTest {
        val platform = Recorded()
        val fake = FakePhoneGateway()
        val c = controller(this, platform, mutableListOf(), fake)
        c.sendTextFromNotification(phone, "1", "+1 555 0142", "On my way", null)
        advanceUntilIdle()
        assertTrue(fake.calls.any { it.startsWith("sendSms($phone") })
        c.onCoreEvents(listOf(HubEvent.SmsSendChanged(SmsSendRequest("r1", phone, "+1 555 0142", "On my way", null, SmsSendState.FAILED, "no service", null, 1u))))
        advanceUntilIdle()
        assertEquals(listOf("reply:FAILED"), platform.texts)
        // An away phone: the notification says so at once.
        fake.unreachable = { true }
        c.sendTextFromNotification(phone, "1", "+1 555 0142", "Again", null)
        advanceUntilIdle()
        assertEquals("reply:FAILED", platform.texts.last())
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `calls ring the platform, a refusal is said in the phone's words`() = runTest {
        val platform = Recorded()
        val notices = mutableListOf<String>()
        val fake = FakePhoneGateway()
        val c = controller(this, platform, notices, fake)
        c.onCoreEvents(listOf(HubEvent.CallsChanged(CallsChanged(phone, listOf(call("c1", CallState.RINGING)), ring = true))))
        advanceUntilIdle()
        assertEquals(Ringing(phone, "c1", 1_000), platform.calls.last().second)
        assertEquals(phone to "c1", PhoneController.ringingCall(c.state.value)?.let { it.first to it.second.id })
        fake.callRefusal = "silencing needs Do Not Disturb access for AxiHub on the phone"
        c.callAction(phone, "c1", CallAction.SILENCE)
        advanceUntilIdle()
        assertTrue(fake.calls.contains("callAction($phone,c1,SILENCE)"))
        assertEquals("Silencing needs Do Not Disturb access for AxiHub on the phone", notices.last())
        assertFalse("a refused silence is not shown as silenced", "$phone|c1" in c.state.value.silenced)
        fake.callRefusal = null
        c.callAction(phone, "c1", CallAction.ANSWER)
        advanceUntilIdle()
        assertTrue(fake.calls.contains("callAction($phone,c1,ANSWER)"))
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `the phone's apps are read with it and again when the core says they changed`() = runTest {
        val fake = FakePhoneGateway()
        fake.phoneApps[phone] = dev.axihub.core.PhoneApps(messagingAppId = "com.android.mms")
        val io = StandardTestDispatcher(testScheduler)
        val device = TestData.paired(id = phone, name = "Pixel phone").copy(capabilities = listOf(dev.axihub.core.Capability(Caps.SMS, listOf(dev.axihub.core.CapabilityRole.SOURCE), 1u)))
        val c = PhoneController(this, io, Recorded(), notice = { _, _ -> }, log = {}, devices = { listOf(device) }, clock = { 1_000 }).also { it.attach(fake) }
        advanceUntilIdle()
        assertEquals("com.android.mms", c.state.value.apps[phone]?.messagingAppId)
        fake.phoneApps[phone] = dev.axihub.core.PhoneApps()
        c.onCoreEvents(listOf(HubEvent.PhoneAppsChanged(SourceRef(phone))))
        advanceUntilIdle()
        assertNull("texts switched off: the id is gone", c.state.value.apps[phone]?.messagingAppId)
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `the demo runs on its own data and gives the core back when it ends`() = runTest {
        val real = FakePhoneGateway()
        val c = controller(this, Recorded(), mutableListOf(), real)
        advanceUntilIdle()
        val now = 1_700_000_000_000L
        c.setDemo(dev.axihub.ui.PhoneSeed.demoGateway(now, null), dev.axihub.ui.PhoneSeed.devices(dev.axihub.core.DeviceType.TABLET, now))
        advanceUntilIdle()
        val demo = c.state.value
        assertTrue(demo.threadsOf(dev.axihub.ui.Demo.PHONE).isNotEmpty())
        assertTrue(demo.callLog[dev.axihub.ui.Demo.PHONE].orEmpty().isNotEmpty())
        assertTrue(demo.sessionsOf(dev.axihub.ui.Demo.PHONE).isNotEmpty())
        assertEquals(dev.axihub.ui.PhoneSeed.MESSAGING_APP, demo.apps[dev.axihub.ui.Demo.PHONE]?.messagingAppId)
        // The paired list and the real core's events do not disturb it.
        c.pairedChanged(emptyList())
        c.onCoreEvents(listOf(HubEvent.SmsHistoryChanged(SourceRef(dev.axihub.ui.Demo.PHONE))))
        assertEquals(demo.threads, c.state.value.threads)
        // The hub restarting meanwhile is kept for later.
        val restarted = FakePhoneGateway()
        c.attach(restarted)
        c.setDemo(null)
        advanceUntilIdle()
        assertTrue(c.state.value.threads.isEmpty())
        c.markRead(phone, "1")
        advanceUntilIdle()
        assertTrue("back on the core", restarted.calls.contains("smsMarkRead($phone,1)"))
    }

    @OptIn(ExperimentalCoroutinesApi::class)
    @Test
    fun `opening a conversation marks it read and withdraws its notification`() = runTest {
        val platform = Recorded()
        val fake = FakePhoneGateway()
        val c = controller(this, platform, mutableListOf(), fake)
        c.markRead(phone, "7")
        advanceUntilIdle()
        assertTrue(fake.calls.contains("smsMarkRead($phone,7)"))
        assertEquals("$phone|7", platform.withdrawn.last())
    }
}
