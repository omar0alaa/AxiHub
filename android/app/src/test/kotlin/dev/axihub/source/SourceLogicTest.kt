package dev.axihub.source

import dev.axihub.core.CallDirection
import dev.axihub.core.CallKind
import dev.axihub.core.CallState
import dev.axihub.core.MediaAction
import dev.axihub.core.MediaPlayback
import dev.axihub.core.SmsDirection
import dev.axihub.core.SmsKind
import dev.axihub.core.SmsStatus
import dev.axihub.core.StorageEntry
import dev.axihub.core.StorageSort
import dev.axihub.hub.MemoryPrefs
import dev.axihub.setup.Brand
import dev.axihub.setup.SystemAccess
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class SourceLogicTest {
    private val slots = mapOf(11 to 0, 12 to 1)
    private fun slot(sub: Int?) = SmsMapping.slot(sub, slots)

    // ---- SMS ----

    @Test
    fun `sms rows become the contract's messages, drafts are left out`() {
        val inbox = SmsMapping.fromSms(SmsRow(5, 3, "+1 555 0142", "Hi", 1000, read = false, type = 1, subId = 12), "Maya Okafor", ::slot)!!
        assertEquals("s5", inbox.id)
        assertEquals("3", inbox.thread)
        assertEquals(SmsDirection.INCOMING, inbox.direction)
        assertEquals(SmsStatus.RECEIVED, inbox.status)
        assertFalse(inbox.read)
        assertEquals(1u, inbox.sim)
        assertEquals("Maya Okafor", inbox.contactName)
        val sent = SmsMapping.fromSms(SmsRow(6, 3, "+1 555 0142", "Ok", 2000, read = false, type = 2, subId = 11), null, ::slot)!!
        assertEquals(SmsStatus.SENT, sent.status)
        assertTrue("your own messages are read", sent.read)
        assertEquals(SmsStatus.SENDING, SmsMapping.fromSms(SmsRow(7, 3, "x", "", 1, true, 4, null), null, ::slot)!!.status)
        assertEquals(SmsStatus.SENDING, SmsMapping.fromSms(SmsRow(7, 3, "x", "", 1, true, 6, null), null, ::slot)!!.status)
        assertEquals(SmsStatus.FAILED, SmsMapping.fromSms(SmsRow(7, 3, "x", "", 1, true, 5, null), null, ::slot)!!.status)
        assertNull("drafts are not messages", SmsMapping.fromSms(SmsRow(8, 3, "x", "draft", 1, true, 3, null), null, ::slot))
        assertNull("a row without a conversation", SmsMapping.fromSms(SmsRow(9, 0, "x", "?", 1, true, 1, null), null, ::slot))
    }

    @Test
    fun `an mms carries its text and the count of what is not carried`() {
        val m = SmsMapping.fromMms(MmsRow(4, 3, "+1 555 0131", "Look", 5000, true, 1, null, attachments = 2), null, ::slot)!!
        assertEquals("m4", m.id)
        assertEquals(SmsKind.MMS, m.kind)
        assertEquals(2u, m.attachments)
        assertEquals("Look", m.body)
        assertNull(SmsMapping.fromMms(MmsRow(4, 3, "x", null, 5000, true, 3, null, 0), null, ::slot))
    }

    @Test
    fun `the sim slot only when the phone has two`() {
        assertEquals(0u, SmsMapping.slot(11, slots))
        assertNull(SmsMapping.slot(11, mapOf(11 to 0)))
        assertNull(SmsMapping.slot(null, slots))
        assertNull(SmsMapping.slot(99, slots))
    }

    @Test
    fun `deletions are the ids gone since the last look`() {
        assertEquals(listOf("s2", "s4"), SmsMapping.removed(setOf("s1", "s2", "s3", "s4"), setOf("s1", "s3", "s5")))
        assertEquals(emptyList<String>(), SmsMapping.removed(emptySet(), setOf("s1")))
    }

    @Test
    fun `batches of at most 500`() {
        val b = SmsMapping.batches((1..1203).toList())
        assertEquals(listOf(500, 500, 203), b.map { it.size })
        assertEquals(1, SmsMapping.batches((1..10).toList(), 9999).size)
    }

    @Test
    fun `the first import pages newest first and resumes from where it stopped`() {
        var c = ImportCursor()
        assertEquals(null to null, c.selection("date", "_id"))
        // A full page: the next one starts below its oldest row.
        c = c.after((0 until 500).map { (10_000L - it) to (900L - it) }, handed = 498, pageSize = 500)
        assertEquals(ImportCursor.SMS, c.stage)
        assertEquals(498, c.count)
        assertEquals("(date < ? OR (date = ? AND _id < ?))" to listOf("9501", "9501", "401"), c.selection("date", "_id").let { it.first to it.second!!.toList() })
        // Stored and read back after a restart.
        val back = ImportCursor.decode(c.encode())
        assertEquals(c, back)
        // A short page ends the SMS stage; MMS starts from the newest.
        c = back.after(listOf(100L to 2L), handed = 1, pageSize = 500)
        assertEquals(ImportCursor.MMS, c.stage)
        assertNull(c.beforeDate)
        assertEquals(499, c.count)
        assertEquals(100L, c.oldest)
        // The MMS store keeps seconds.
        c = c.after((0 until 500).map { (50_000L - it) to it.toLong() }, 500, 500)
        assertEquals(listOf("49", "49", "499"), c.selection("date", "_id", dateScale = 1000).second!!.toList())
        c = c.after(emptyList(), 0, 500)
        assertTrue(c.done)
        assertTrue(ImportCursor.decode(c.encode()).done)
        assertEquals(ImportCursor(), ImportCursor.decode("garbage"))
    }

    @Test
    fun `a text in parts is done when every part answered, failed when one did`() {
        val ok = SendParts("r1", 2)
        assertFalse(ok.answer(0, null))
        assertTrue(ok.answer(1, null))
        assertNull(ok.error())
        val bad = SendParts("r2", 3)
        bad.answer(0, null)
        bad.answer(2, SendParts.reason(4))
        assertTrue(bad.answer(1, null))
        assertEquals("no service", bad.error())
        assertEquals("radio off", SendParts.reason(2))
    }

    // ---- Calls ----

    @Test
    fun `an incoming call rings, is answered, and ends`() {
        var t = 1000L
        val m = CallMachine { t }
        val ring = m.onState(LineState.RINGING, null, null, 0u)!!
        assertEquals(CallState.RINGING, ring.single().state)
        assertEquals(CallDirection.INCOMING, ring.single().direction)
        assertNull(ring.single().number)
        // Android sends the state again with the number when READ_CALL_LOG is granted.
        val named = m.onState(LineState.RINGING, "+1 555 0142", "Maya Okafor", 0u)!!
        assertEquals("+1 555 0142", named.single().number)
        assertEquals(ring.single().id, named.single().id)
        assertNull("the same again changes nothing", m.onState(LineState.RINGING, "+1 555 0142", "Maya Okafor", 0u))
        t = 5000
        val active = m.onState(LineState.OFFHOOK, null, null, 0u)!!
        assertEquals(CallState.ACTIVE, active.single().state)
        assertEquals(5000L, active.single().connectedAt)
        assertEquals(emptyList<CallMachine.Call>(), m.onState(LineState.IDLE, null, null, null))
    }

    @Test
    fun `an outgoing call takes the number this phone was asked to dial`() {
        var t = 0L
        val m = CallMachine { t }
        m.dialing("+1 555 0187")
        t = 3000
        val out = m.onState(LineState.OFFHOOK, null, null, null)!!.single()
        assertEquals(CallDirection.OUTGOING, out.direction)
        assertEquals(CallState.ACTIVE, out.state)
        assertEquals("+1 555 0187", out.number)
        m.onState(LineState.IDLE, null, null, null)
        // An old request does not name a later call.
        m.dialing("+1 555 0123")
        t = 3000 + CallMachine.DIAL_MATCH_MS + 1
        assertNull(m.onState(LineState.OFFHOOK, null, null, null)!!.single().number)
    }

    @Test
    fun `a waiting call answered puts the first one on hold`() {
        val m = CallMachine { 1 }
        m.onState(LineState.RINGING, "1", null, null)
        m.onState(LineState.OFFHOOK, null, null, null)
        val two = m.onState(LineState.RINGING, "2", null, null)!!
        assertEquals(listOf(CallState.ACTIVE, CallState.RINGING), two.map { it.state })
        val swapped = m.onState(LineState.OFFHOOK, null, null, null)!!
        assertEquals(listOf(CallState.HELD, CallState.ACTIVE), swapped.map { it.state })
    }

    @Test
    fun `muting is reported only for a connected call`() {
        val m = CallMachine { 1 }
        val ringing = m.onState(LineState.RINGING, "1", null, null)!!.single()
        assertNull(CallMachine.posted(ringing, true).muted)
        val active = m.onState(LineState.OFFHOOK, null, null, null)!!.single()
        assertEquals(true, CallMachine.posted(active, true).muted)
    }

    @Test
    fun `call log rows become records`() {
        fun row(type: Int, presentation: Int = 1) = CallLogRow(7, "+1 555 0199", null, type, 1000, 151, null, presentation)
        assertEquals(CallKind.INCOMING, CallLogMapping.record(row(1), null) { null }!!.kind)
        assertEquals(151u, CallLogMapping.record(row(1), null) { null }!!.durationS)
        assertEquals(CallKind.OUTGOING, CallLogMapping.record(row(2), null) { null }!!.kind)
        assertEquals(CallKind.MISSED, CallLogMapping.record(row(3), null) { null }!!.kind)
        assertEquals(0u, CallLogMapping.record(row(3), null) { null }!!.durationS)
        assertEquals(CallKind.DECLINED, CallLogMapping.record(row(5), null) { null }!!.kind)
        assertEquals(CallKind.DECLINED, CallLogMapping.record(row(6), null) { null }!!.kind)
        assertNull("voicemail is not a call", CallLogMapping.record(row(4), null) { null })
        assertNull("a hidden number stays hidden", CallLogMapping.record(row(1, presentation = 2), null) { null }!!.number)
        assertEquals("l7", CallLogMapping.record(row(1), "Sam") { null }!!.id)
    }

    // ---- Media ----

    @Test
    fun `a player's state and actions as the contract's`() {
        assertEquals(MediaPlayback.PLAYING, MediaMapping.state(MediaMapping.STATE_PLAYING))
        assertEquals(MediaPlayback.BUFFERING, MediaMapping.state(MediaMapping.STATE_CONNECTING))
        assertEquals(MediaPlayback.STOPPED, MediaMapping.state(0))
        val a = MediaMapping.actions(MediaMapping.ACTION_PLAY or MediaMapping.ACTION_PAUSE or MediaMapping.ACTION_SKIP_TO_NEXT or MediaMapping.ACTION_SEEK_TO)
        assertEquals(listOf(MediaAction.PLAY, MediaAction.PAUSE, MediaAction.TOGGLE, MediaAction.NEXT, MediaAction.SEEK), a)
    }

    @Test
    fun `the position is dated on the wall clock`() {
        val f = PlayerFacts("t", "com.example", "Example", "Song", "Band", "", 200_000, MediaMapping.STATE_PLAYING, 30_000, positionUpdatedElapsed = 9_000, speed = 1f, actions = 0, artKey = null)
        val p = MediaMapping.posted(f, nowWall = 1_000_000, nowElapsed = 10_000)
        assertEquals(30_000uL, p.positionMs)
        assertEquals(999_000uL, p.positionAt)
        assertEquals(200_000uL, p.durationMs)
    }

    @Test
    fun `own and empty sessions are left out, playing first`() {
        fun f(pkg: String, state: Int, title: String?) = PlayerFacts(pkg, pkg, pkg, title, null, null, null, state, null, null, 1f, 0, null)
        val out = MediaMapping.order(listOf(f("a", MediaMapping.STATE_PAUSED, "A"), f("dev.axihub", MediaMapping.STATE_PLAYING, "Ring"), f("b", MediaMapping.STATE_PLAYING, "B"), f("c", MediaMapping.STATE_STOPPED, null)), "dev.axihub")
        assertEquals(listOf("b", "a"), out.map { it.packageName })
    }

    @Test
    fun `updates are paced to four a second, the newest going out`() {
        val p = Pacer(250)
        assertEquals(0L, p.offer(1000))
        assertEquals(150L, p.offer(1100))
        assertEquals("already held", -1L, p.offer(1200))
        p.sent(1250)
        assertEquals(0L, p.offer(1600))
    }

    // ---- Storage ----

    @Test
    fun `paths from another device are plain relative syntax`() {
        for (ok in listOf("", "DCIM", "DCIM/Camera", "a b/c.d.jpg")) assertTrue(ok, StoragePaths.syntaxOk(ok))
        for (bad in listOf("/abs", "a/../b", "..", "./a", "a//b", "a/", "C:/x", "a\\b", "a:b", "x/con", "nul.txt", "name.", "name ", "a\u0001b")) {
            assertFalse(bad, StoragePaths.syntaxOk(bad))
        }
    }

    @Test
    fun `other apps' private storage is never served`() {
        assertTrue(StoragePaths.excluded("Android/data"))
        assertTrue(StoragePaths.excluded("android/OBB/x"))
        assertFalse(StoragePaths.excluded("Android/media"))
        assertFalse(StoragePaths.excluded("Androidx/data"))
    }

    @Test
    fun `a resolved path stays inside its root, links included`() {
        val root = Files.createTempDirectory("root").toFile()
        val outside = Files.createTempDirectory("outside").toFile()
        File(root, "DCIM/Camera").mkdirs()
        File(root, "Android/data/other").mkdirs()
        val realRoot = root.toPath().toRealPath().toFile()
        assertEquals(File(realRoot, "DCIM/Camera"), StoragePaths.resolve(root, "DCIM/Camera"))
        assertEquals(realRoot, StoragePaths.resolve(root, ""))
        assertEquals("a file not made yet resolves to its place", File(realRoot, "DCIM/new.jpg"), StoragePaths.resolve(root, "DCIM/new.jpg"))
        assertNull(StoragePaths.resolve(root, "Android/data/other"))
        assertNull(StoragePaths.resolve(root, "../" + outside.name))
        // A link out of the root (where the system lets the test make one).
        val link = File(root, "escape")
        val made = runCatching { Files.createSymbolicLink(link.toPath(), outside.toPath()) }.isSuccess
        if (made) assertNull("a link out of the root is not followed", StoragePaths.resolve(root, "escape"))
        root.deleteRecursively(); outside.deleteRecursively()
    }

    @Test
    fun `uploads never replace a file`() {
        val taken = setOf("Plan.pdf", "Plan (1).pdf", "notes")
        assertEquals("Plan (2).pdf", StoragePaths.uniqueName("Plan.pdf") { it in taken })
        assertEquals("notes (1)", StoragePaths.uniqueName("notes") { it in taken })
        assertEquals("new.txt", StoragePaths.uniqueName("new.txt") { it in taken })
        assertEquals("evil.sh", StoragePaths.safeName("../../evil.sh"))
        assertNull(StoragePaths.safeName(".."))
    }

    @Test
    fun `a folder pages with folders first`() {
        fun e(name: String, dir: Boolean, size: Long, modified: Long) = StorageEntry(name, name, dir, size.toULong(), modified.toULong(), null, false, null)
        val entries = listOf(e("b.jpg", false, 5, 30), e("Zed", true, 0, 1), e("a.jpg", false, 9, 10), e("Alpha", true, 0, 2), e("c.jpg", false, 1, 20))
        val (first, next) = StoragePaths.page(entries, null, 3, StorageSort.NAME, false)
        assertEquals(listOf("Alpha", "Zed", "a.jpg"), first.map { it.name })
        assertEquals("3", next)
        val (rest, end) = StoragePaths.page(entries, next, 3, StorageSort.NAME, false)
        assertEquals(listOf("b.jpg", "c.jpg"), rest.map { it.name })
        assertNull(end)
        assertEquals(listOf("Alpha", "Zed", "b.jpg", "c.jpg", "a.jpg"), StoragePaths.page(entries, null, 10, StorageSort.MODIFIED, true).first.map { it.name })
        assertEquals(listOf("Alpha", "Zed", "a.jpg", "b.jpg", "c.jpg"), StoragePaths.page(entries, null, 10, StorageSort.SIZE, true).first.map { it.name })
    }

    // ---- Start flags ----

    private fun grants(telephony: Boolean = true, sms: Boolean = true, phone: Boolean = true, listener: Boolean = true) = SourceGrants(
        35, Brand.COLOR_OS, telephony, readSms = sms, sendSms = sms, contacts = false, phoneState = phone, callLog = phone, answerCalls = phone, callPhone = phone,
        notificationPolicy = false, notificationAccess = listener, allFiles = false, media = false, restricted = SystemAccess.RestrictedSettings.MAYBE_BLOCKED,
    )

    @Test
    fun `the hub starts as a source only for what is switched on and allowed`() {
        val prefs = MemoryPrefs()
        assertEquals(StartFlags(false, false, true, false, true), StartFlags.of(grants(), prefs))
        prefs.smsSource = true; prefs.callsSource = true; prefs.screenSource = true
        assertEquals(StartFlags(true, true, true, true, true), StartFlags.of(grants(), prefs))
        // The tablet: no phone line, so no texts or calls whatever the switches say.
        assertEquals(StartFlags(false, false, false, true, true), StartFlags.of(grants(telephony = false, listener = false), prefs))
        // A permission taken back in system settings.
        assertFalse(StartFlags.of(grants(sms = false), prefs).smsSource)
        assertFalse(StartFlags.of(grants(phone = false), prefs).callsSource)
    }

    @Test
    fun `restricted settings guidance where Android applies it`() {
        assertTrue(dev.axihub.ui.screens.SourceSteps.restricted("texts", grants(sms = false)))
        assertFalse("allowed already", dev.axihub.ui.screens.SourceSteps.restricted("texts", grants(sms = false).copy(restricted = SystemAccess.RestrictedSettings.ALLOWED)))
        assertFalse("before Android 15 SMS is not restricted", dev.axihub.ui.screens.SourceSteps.restricted("texts", grants(sms = false).copy(sdkInt = 34)))
        assertTrue(dev.axihub.ui.screens.SourceSteps.restricted("screen", grants().copy(sdkInt = 33)))
        assertFalse("call log and phone are not restricted", dev.axihub.ui.screens.SourceSteps.restricted("calls", grants(phone = false)))
        assertFalse(dev.axihub.ui.screens.SourceSteps.restricted("screen", grants().copy(sdkInt = 31)))
        assertNotNull(dev.axihub.ui.screens.SourceSteps.restrictedHow(Brand.COLOR_OS))
    }
}
