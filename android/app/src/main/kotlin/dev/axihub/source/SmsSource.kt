package dev.axihub.source

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.database.ContentObserver
import android.database.Cursor
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.provider.ContactsContract
import android.provider.Telephony
import android.telephony.SmsManager
import android.telephony.SubscriptionManager
import android.util.LruCache
import dev.axihub.AxiHubApp
import dev.axihub.core.PostedSms
import dev.axihub.core.SimInfo
import dev.axihub.hub.LocalPrefs
import dev.axihub.sync.PhoneGateway
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.io.File

/** How far the first import is, for Settings ("Messages copied · 3,812 texts, since March 2023"). */
data class SmsImportState(val running: Boolean = false, val count: Int = 0, val oldest: Long? = null, val done: Boolean = false)

/**
 * This phone's texts as an `sms` source (docs/10, "SMS, on the phone"): the first import of the
 * stored messages (newest first, 500 at a time, resumable, in the background), a content observer
 * for new, changed and deleted messages, sending on request with the sent results, and the
 * messaging app and SIMs at every start.
 *
 * AxiHub is not the default SMS app: it reads with READ_SMS and sends with SEND_SMS, and Android
 * writes what it sends to the store by itself (non-default apps since Android 4.4). It cannot mark
 * messages read on the phone, so `sms_mark_read_requested` is answered by doing nothing.
 *
 * Every provider read runs on one thread ([io]), in order. Nothing of a message's text or address
 * is ever logged.
 */
class SmsSource(
    private val context: Context,
    private val core: PhoneGateway,
    private val prefs: LocalPrefs,
    private val scope: CoroutineScope,
    private val log: (String) -> Unit,
) {
    @OptIn(ExperimentalCoroutinesApi::class)
    private val io = Dispatchers.IO.limitedParallelism(1)
    private val resolver = context.contentResolver
    private val names = ContactNames(context)
    private val idsFile = File(context.filesDir, "axihub/sms-ids.txt")

    private val _import = MutableStateFlow(ImportCursor.decode(prefs.smsImport).let { SmsImportState(false, it.count, it.oldest, it.done) })
    val import: StateFlow<SmsImportState> = _import.asStateFlow()

    private var thread: HandlerThread? = null
    private var observer: ContentObserver? = null
    private var importJob: Job? = null
    private var rescanJob: Job? = null
    @Volatile private var slots: Map<Int, Int> = emptyMap()
    private val sending = java.util.concurrent.ConcurrentHashMap<String, Pair<SendParts, Pair<String, String>>>()

    fun start() {
        val t = HandlerThread("axihub-sms-observer").also { it.start() }
        thread = t
        observer = object : ContentObserver(Handler(t.looper)) {
            override fun onChange(selfChange: Boolean) = changed()
            override fun onChange(selfChange: Boolean, uri: Uri?) = changed()
        }.also {
            // mms-sms covers both stores; a change anywhere (new, read, deleted) lands here.
            resolver.registerContentObserver(Uri.parse("content://mms-sms/"), true, it)
            resolver.registerContentObserver(Telephony.Sms.CONTENT_URI, true, it)
        }
        scope.launch(io) {
            setInfo()
            rescan()
        }
        importJob = scope.launch(io) { runImport() }
    }

    fun stop() {
        observer?.let { resolver.unregisterContentObserver(it) }
        observer = null
        thread?.quitSafely()
        thread = null
        importJob?.cancel()
        rescanJob?.cancel()
        _import.value = _import.value.copy(running = false)
    }

    private fun changed() {
        rescanJob?.cancel()
        rescanJob = scope.launch(io) {
            delay(CHANGE_DELAY_MS)
            rescan()
        }
    }

    // ---- Info ----

    /** The messaging app (for the duplicate rule) and the SIMs, at every start. */
    private fun setInfo() {
        val sims = readSims()
        val app = runCatching { Telephony.Sms.getDefaultSmsPackage(context) }.getOrNull()
        runCatching { core.smsSetInfo(app, sims) }.onFailure { log("sms_set_info failed: ${it.message}") }
        log("texts: sharing as a source, ${sims.size} SIM${if (sims.size == 1) "" else "s"}, messaging app ${app ?: "unknown"}")
    }

    @Suppress("MissingPermission")
    private fun readSims(): List<SimInfo> {
        val sm = context.getSystemService(SubscriptionManager::class.java) ?: return emptyList()
        val subs = runCatching { sm.activeSubscriptionInfoList }.getOrNull().orEmpty()
        slots = subs.associate { it.subscriptionId to it.simSlotIndex }
        if (subs.size < 2) return emptyList()
        return subs.sortedBy { it.simSlotIndex }.take(8).map { SimInfo(it.simSlotIndex.toUInt(), it.displayName?.toString()?.trim().orEmpty().ifEmpty { "SIM ${it.simSlotIndex + 1}" }) }
    }

    private fun slot(subId: Int?): UInt? = SmsMapping.slot(subId, slots)

    // ---- The first import ----

    private suspend fun runImport() {
        var cursor = ImportCursor.decode(prefs.smsImport)
        if (cursor.done) return
        _import.value = SmsImportState(true, cursor.count, cursor.oldest, false)
        log("texts: first import ${if (cursor.count == 0) "starting" else "resuming after ${cursor.count}"}")
        while (scope.isActive && !cursor.done) {
            val page = if (cursor.stage == ImportCursor.SMS) readSmsPage(cursor) else readMmsPage(cursor)
            val posted = page.mapNotNull { it.second }
            for (batch in SmsMapping.batches(posted)) {
                runCatching { core.smsUpsert(batch) }.onFailure {
                    log("texts: import paused, sms_upsert failed: ${it.message}")
                    _import.value = _import.value.copy(running = false)
                    return
                }
            }
            cursor = cursor.after(page.map { it.first }, posted.size, PAGE)
            prefs.smsImport = cursor.encode()
            _import.value = SmsImportState(!cursor.done, cursor.count, cursor.oldest, cursor.done)
            // Leave the hub room for everything else.
            delay(PAGE_PAUSE_MS)
        }
        log("texts: first import done, ${cursor.count} messages")
        // The import's ids are now known: later deletions are reported against them.
        rescan()
    }

    private fun readSmsPage(cursor: ImportCursor): List<Pair<Pair<Long, Long>, PostedSms?>> {
        val (sel, args) = cursor.selection(Telephony.Sms.DATE, Telephony.Sms._ID)
        return querySms(sel, args, "${Telephony.Sms.DATE} DESC, ${Telephony.Sms._ID} DESC LIMIT $PAGE").map { row ->
            (row.date to row.id) to SmsMapping.fromSms(row, names.of(row.address), ::slot)
        }
    }

    private fun readMmsPage(cursor: ImportCursor): List<Pair<Pair<Long, Long>, PostedSms?>> {
        // The MMS store keeps seconds.
        val (sel, args) = cursor.selection(Telephony.Mms.DATE, Telephony.Mms._ID, dateScale = 1000)
        return queryMms(sel, args, "${Telephony.Mms.DATE} DESC, ${Telephony.Mms._ID} DESC LIMIT $PAGE").map { row ->
            (row.date to row.id) to SmsMapping.fromMms(row, names.of(row.address), ::slot)
        }
    }

    // ---- Changes ----

    /**
     * After any change: the newest messages again (new ones, a read flag, a sent status; the hub
     * stores only what changed), and the ids that disappeared since the last look (deleted).
     */
    private fun rescan() {
        runCatching {
            val recent = querySms(null, null, "${Telephony.Sms.DATE} DESC LIMIT $RECENT").mapNotNull { SmsMapping.fromSms(it, names.of(it.address), ::slot) } +
                queryMms(null, null, "${Telephony.Mms.DATE} DESC LIMIT $RECENT_MMS").mapNotNull { SmsMapping.fromMms(it, names.of(it.address), ::slot) }
            for (batch in SmsMapping.batches(recent)) core.smsUpsert(batch)
            val current = allIds()
            val previous = loadIds()
            if (previous != null) {
                val gone = SmsMapping.removed(previous, current)
                for (batch in SmsMapping.batches(gone)) core.smsRemoved(batch)
                if (gone.isNotEmpty()) log("texts: ${gone.size} deleted on this phone")
            }
            saveIds(current)
        }.onFailure { log("texts: could not read the changes: ${it.message}") }
    }

    private fun allIds(): Set<String> {
        val out = HashSet<String>()
        query(Telephony.Sms.CONTENT_URI, arrayOf(Telephony.Sms._ID), "${Telephony.Sms.TYPE} != 3", null, null) { c -> out += SmsMapping.smsId(c.getLong(0)) }
        query(Telephony.Mms.CONTENT_URI, arrayOf(Telephony.Mms._ID), "${Telephony.Mms.MESSAGE_BOX} != 3", null, null) { c -> out += SmsMapping.mmsId(c.getLong(0)) }
        return out
    }

    private fun loadIds(): Set<String>? = runCatching { if (idsFile.isFile) idsFile.readLines().filter { it.isNotBlank() }.toSet() else null }.getOrNull()

    private fun saveIds(ids: Set<String>) {
        runCatching {
            idsFile.parentFile?.mkdirs()
            val tmp = File(idsFile.path + ".tmp")
            tmp.writeText(ids.joinToString("\n"))
            tmp.renameTo(idsFile)
        }
    }

    // ---- Reading the store ----

    private fun querySms(selection: String?, args: Array<String>?, order: String): List<SmsRow> {
        val out = mutableListOf<SmsRow>()
        val cols = arrayOf(Telephony.Sms._ID, Telephony.Sms.THREAD_ID, Telephony.Sms.ADDRESS, Telephony.Sms.BODY, Telephony.Sms.DATE, Telephony.Sms.READ, Telephony.Sms.TYPE, Telephony.Sms.SUBSCRIPTION_ID)
        query(Telephony.Sms.CONTENT_URI, cols, selection, args, order) { c ->
            out += SmsRow(
                id = c.getLong(0), threadId = c.getLong(1), address = c.getString(2), body = c.getString(3), date = c.getLong(4),
                read = c.getInt(5) != 0, type = c.getInt(6), subId = if (c.isNull(7)) null else c.getInt(7),
            )
        }
        return out
    }

    private fun queryMms(selection: String?, args: Array<String>?, order: String): List<MmsRow> {
        val rows = mutableListOf<MmsRow>()
        val cols = arrayOf(Telephony.Mms._ID, Telephony.Mms.THREAD_ID, Telephony.Mms.DATE, Telephony.Mms.READ, Telephony.Mms.MESSAGE_BOX, Telephony.Mms.SUBSCRIPTION_ID)
        query(Telephony.Mms.CONTENT_URI, cols, selection, args, order) { c ->
            val id = c.getLong(0)
            val box = c.getInt(4)
            val (text, attachments) = mmsParts(id)
            rows += MmsRow(
                id = id, threadId = c.getLong(1), address = mmsAddress(id, incoming = box == 1), text = text,
                date = c.getLong(2) * 1000, read = c.getInt(3) != 0, box = box, subId = if (c.isNull(5)) null else c.getInt(5), attachments = attachments,
            )
        }
        return rows
    }

    /** The text part of an MMS and how many other parts it has (pictures, audio; the layout part does not count). */
    private fun mmsParts(id: Long): Pair<String?, Int> {
        val text = StringBuilder()
        var others = 0
        query(Uri.parse("content://mms/part"), arrayOf("ct", "text"), "mid = ?", arrayOf(id.toString()), null) { c ->
            when (val ct = c.getString(0).orEmpty()) {
                "text/plain" -> c.getString(1)?.let { if (text.isNotEmpty()) text.append('\n'); text.append(it) }
                "application/smil" -> Unit
                else -> if (ct.isNotEmpty()) others++
            }
        }
        return (text.toString().ifEmpty { null }) to others
    }

    /** The other party of an MMS: its sender (137) for a received one, else the first recipient (151). */
    private fun mmsAddress(id: Long, incoming: Boolean): String? {
        var from: String? = null
        var to: String? = null
        query(Uri.parse("content://mms/$id/addr"), arrayOf("address", "type"), null, null, null) { c ->
            val a = c.getString(0)?.takeIf { it.isNotBlank() && it != "insert-address-token" }
            when (c.getInt(1)) {
                137 -> if (from == null) from = a
                151 -> if (to == null) to = a
            }
        }
        return if (incoming) from ?: to else to ?: from
    }

    private fun query(uri: Uri, cols: Array<String>, selection: String?, args: Array<String>?, order: String?, row: (Cursor) -> Unit) {
        resolver.query(uri, cols, selection, args, order)?.use { c -> while (c.moveToNext()) row(c) }
    }

    // ---- Sending ----

    /**
     * `sms_send_requested`: sends through the SIM asked for (or the phone's default), part by
     * part; [onSent] reports each part, and the result goes back with `sms_send_result`.
     */
    @Suppress("MissingPermission")
    fun send(requestId: String, address: String, body: String, sim: UInt?) {
        scope.launch(io) {
            try {
                val subId = sim?.let { s -> slots.entries.firstOrNull { it.value == s.toInt() }?.key }
                val manager = smsManager(subId)
                val parts = manager.divideMessage(body)
                val tracker = SendParts(requestId, parts.size)
                sending[requestId] = tracker to (address to body)
                val intents = ArrayList((0 until parts.size).map { sentIntent(requestId, it) })
                manager.sendMultipartTextMessage(address, null, parts, intents, null)
                log("texts: sending a message for another device (${parts.size} part${if (parts.size == 1) "" else "s"})")
                // No answer from the radio within the limit: say so rather than leave it hanging.
                scope.launch(io) {
                    delay(SEND_TIMEOUT_MS)
                    if (sending.remove(requestId) != null) result(requestId, false, "timed out: the network gave no answer", null)
                }
            } catch (e: Exception) {
                sending.remove(requestId)
                result(requestId, false, if (e is SecurityException) "not allowed to send texts" else "generic failure", null)
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun smsManager(subId: Int?): SmsManager {
        if (Build.VERSION.SDK_INT >= 31) {
            val base = context.getSystemService(SmsManager::class.java)
            return if (subId != null) base.createForSubscriptionId(subId) else base
        }
        return if (subId != null) SmsManager.getSmsManagerForSubscriptionId(subId) else SmsManager.getDefault()
    }

    private fun sentIntent(requestId: String, part: Int): PendingIntent = PendingIntent.getBroadcast(
        context, "$requestId|$part".hashCode(),
        Intent(context, SmsSentReceiver::class.java).setAction(SmsSentReceiver.ACTION_SENT)
            .putExtra(SmsSentReceiver.EXTRA_REQUEST, requestId).putExtra(SmsSentReceiver.EXTRA_PART, part),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_ONE_SHOT,
    )

    /** One part's result from the radio ([resultCode] `Activity.RESULT_OK` or an error code). */
    fun onSent(requestId: String, part: Int, resultCode: Int) {
        val (tracker, msg) = sending[requestId] ?: return
        val all = tracker.answer(part, if (resultCode == -1) null else SendParts.reason(resultCode))
        if (!all) return
        sending.remove(requestId)
        scope.launch(io) {
            val error = tracker.error()
            // Android wrote the sent message to the store: find it, so the other device can match its bubble.
            val id = if (error == null) findSent(msg.first, msg.second) else null
            result(requestId, error == null, error, id)
            rescan()
        }
    }

    private fun findSent(address: String, body: String): String? {
        var found: String? = null
        query(
            Telephony.Sms.CONTENT_URI, arrayOf(Telephony.Sms._ID, Telephony.Sms.ADDRESS, Telephony.Sms.BODY),
            "${Telephony.Sms.TYPE} = 2 AND ${Telephony.Sms.DATE} > ?", arrayOf((System.currentTimeMillis() - 10 * 60_000).toString()),
            "${Telephony.Sms.DATE} DESC LIMIT 20",
        ) { c ->
            if (found == null && c.getString(2) == body && dev.axihub.sync.Texts.digits(c.getString(1).orEmpty()).endsWith(dev.axihub.sync.Texts.digits(address).takeLast(7))) {
                found = SmsMapping.smsId(c.getLong(0))
            }
        }
        return found
    }

    private fun result(requestId: String, ok: Boolean, error: String?, messageId: String?) {
        runCatching { core.smsSendResult(requestId, ok, error, messageId) }.onFailure { log("sms_send_result failed: ${it.message}") }
        log("texts: a message for another device ${if (ok) "was sent" else "was not sent: $error"}")
    }

    companion object {
        const val PAGE = 500
        const val RECENT = 200
        const val RECENT_MMS = 30
        const val CHANGE_DELAY_MS = 800L
        const val PAGE_PAUSE_MS = 150L
        const val SEND_TIMEOUT_MS = 4 * 60_000L
    }
}

/** The radio's answer for one part of a text AxiHub sent (not exported: only this app's intents reach it). */
class SmsSentReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ACTION_SENT) return
        val request = intent.getStringExtra(EXTRA_REQUEST) ?: return
        val part = intent.getIntExtra(EXTRA_PART, 0)
        (context.applicationContext as AxiHubApp).sources.sms?.onSent(request, part, resultCode)
    }

    companion object {
        const val ACTION_SENT = "dev.axihub.action.SMS_SENT"
        const val EXTRA_REQUEST = "request"
        const val EXTRA_PART = "part"
    }
}

/**
 * Names for numbers from the phone's contacts, cached. Needs READ_CONTACTS, which is optional:
 * without it every lookup gives null and the other devices show numbers.
 */
class ContactNames(private val context: Context) {
    private val cache = LruCache<String, String>(512)
    private val none = "\u0000"

    fun of(address: String?): String? {
        val a = address?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        cache.get(a)?.let { return it.takeIf { n -> n != none } }
        val name = runCatching {
            val uri = Uri.withAppendedPath(ContactsContract.PhoneLookup.CONTENT_FILTER_URI, Uri.encode(a))
            context.contentResolver.query(uri, arrayOf(ContactsContract.PhoneLookup.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            }
        }.getOrNull()?.takeIf { it.isNotBlank() }
        cache.put(a, name ?: none)
        return name
    }
}
