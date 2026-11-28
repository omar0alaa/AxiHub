package dev.axihub.source

import android.Manifest
import android.annotation.SuppressLint
import android.app.NotificationManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.database.ContentObserver
import android.media.AudioManager
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.provider.CallLog
import android.telecom.TelecomManager
import android.telephony.SubscriptionManager
import android.telephony.TelephonyManager
import androidx.core.content.ContextCompat
import dev.axihub.core.CallAction
import dev.axihub.sync.PhoneGateway
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.File

/**
 * This phone's calls as a `calls` source (docs/10, "Calls, on the phone"): the calls in progress
 * from the phone-state broadcast, the actions other devices ask for, dialling, and the call log.
 *
 * AxiHub is not the dialler, and Android lets such an app do little with a call (checked against
 * AOSP's TelecomServiceImpl and the TelecomManager reference, see android/README.md "Calls"):
 * - answer: `TelecomManager.acceptRingingCall` with ANSWER_PHONE_CALLS (deprecated in API 29, works);
 * - decline and hang up: `TelecomManager.endCall` with ANSWER_PHONE_CALLS (rejects a lone ringing
 *   call, otherwise ends the active one; never an emergency call);
 * - silence: `TelecomManager.silenceRinger` is the dialler's; AxiHub mutes the ring stream instead,
 *   which Android allows only with Do Not Disturb access (it is restored when the call ends);
 * - mute: the global microphone mute (MODIFY_AUDIO_SETTINGS); whether the phone's call follows it
 *   is up to the device, so the result is read back and a refusal said plainly;
 * - hold, swap, keypad tones: not possible without being the dialler (refused);
 * - dial: `TelecomManager.placeCall` with CALL_PHONE, through the SIM asked for.
 * Each answer goes back with `call_request_result`. Numbers are never logged.
 */
@SuppressLint("MissingPermission")
class CallSource(
    private val context: Context,
    private val core: PhoneGateway,
    private val scope: CoroutineScope,
    private val log: (String) -> Unit,
) {
    @OptIn(ExperimentalCoroutinesApi::class)
    private val io = Dispatchers.IO.limitedParallelism(1)
    private val machine = CallMachine()
    private val names = ContactNames(context)
    private val audio = context.getSystemService(AudioManager::class.java)
    private val telecom = context.getSystemService(TelecomManager::class.java)
    private val idsFile = File(context.filesDir, "axihub/calllog-ids.txt")
    @Volatile private var slots: Map<Int, Int> = emptyMap()

    private var receiver: BroadcastReceiver? = null
    private var thread: HandlerThread? = null
    private var observer: ContentObserver? = null
    private var logJob: Job? = null

    /** The ring stream was muted by AxiHub for this call: restore it when the line goes idle. */
    @Volatile private var silencedRing = false

    fun start() {
        val sm = context.getSystemService(SubscriptionManager::class.java)
        slots = runCatching { sm?.activeSubscriptionInfoList.orEmpty().associate { it.subscriptionId to it.simSlotIndex } }.getOrDefault(emptyMap())
        scope.launch(io) {
            val dialer = runCatching { telecom?.defaultDialerPackage }.getOrNull()
            runCatching { core.callsSetInfo(dialer) }.onFailure { log("calls_set_info failed: ${it.message}") }
            runCatching { core.callsSet(emptyList()) }
            log("calls: sharing as a source, dialler ${dialer ?: "unknown"}")
        }
        // The phone-state broadcast carries the state and, with READ_CALL_LOG, the number, for
        // incoming and outgoing calls; it is exempt from the background broadcast limits.
        receiver = object : BroadcastReceiver() {
            override fun onReceive(c: Context, intent: Intent) = lineChanged(intent)
        }.also { ContextCompat.registerReceiver(context, it, IntentFilter(TelephonyManager.ACTION_PHONE_STATE_CHANGED), ContextCompat.RECEIVER_NOT_EXPORTED) }
        if (has(Manifest.permission.READ_CALL_LOG)) {
            val t = HandlerThread("axihub-calllog-observer").also { it.start() }
            thread = t
            observer = object : ContentObserver(Handler(t.looper)) {
                override fun onChange(selfChange: Boolean) = logChanged()
            }.also { context.contentResolver.registerContentObserver(CallLog.Calls.CONTENT_URI, true, it) }
            logChanged(full = true)
        }
    }

    fun stop() {
        receiver?.let { runCatching { context.unregisterReceiver(it) } }
        receiver = null
        observer?.let { context.contentResolver.unregisterContentObserver(it) }
        observer = null
        thread?.quitSafely()
        thread = null
        logJob?.cancel()
        restoreRing()
    }

    private fun has(p: String) = ContextCompat.checkSelfPermission(context, p) == PackageManager.PERMISSION_GRANTED

    private fun slot(subId: Int?): UInt? = SmsMapping.slot(subId, slots)

    // ---- The line ----

    private fun lineChanged(intent: Intent) {
        val state = when (intent.getStringExtra(TelephonyManager.EXTRA_STATE)) {
            TelephonyManager.EXTRA_STATE_RINGING -> LineState.RINGING
            TelephonyManager.EXTRA_STATE_OFFHOOK -> LineState.OFFHOOK
            else -> LineState.IDLE
        }
        @Suppress("DEPRECATION")
        val number = intent.getStringExtra(TelephonyManager.EXTRA_INCOMING_NUMBER)
        val subId = intent.extras?.let(::subscriptionOf)
        scope.launch(io) {
            val list = machine.onState(state, number, names.of(number), slot(subId)) ?: return@launch
            if (state == LineState.IDLE) restoreRing()
            publish(list)
        }
    }

    /** The subscription a phone-state broadcast is about (the key moved between versions). */
    private fun subscriptionOf(extras: Bundle): Int? {
        for (key in listOf(SubscriptionManager.EXTRA_SUBSCRIPTION_INDEX, "subscription", "slot")) {
            val v = extras.getInt(key, Int.MIN_VALUE)
            if (v != Int.MIN_VALUE && v >= 0) return v
        }
        return null
    }

    private fun publish(list: List<CallMachine.Call>) {
        val muted = runCatching { audio?.isMicrophoneMute }.getOrNull()
        runCatching { core.callsSet(list.take(8).map { CallMachine.posted(it, muted) }) }.onFailure { log("calls_set failed: ${it.message}") }
    }

    // ---- What other devices ask ----

    /** `call_action_requested`: performs it if Android allows, and answers with the reason if not. */
    fun action(requestId: String, callId: String, action: CallAction) {
        scope.launch(io) {
            val call = machine.current.firstOrNull { it.id == callId }
            val error: String? = if (call == null) "that call has ended" else when (action) {
                CallAction.ANSWER -> when {
                    !has(Manifest.permission.ANSWER_PHONE_CALLS) -> "AxiHub on the phone is not allowed to answer calls"
                    call.state != dev.axihub.core.CallState.RINGING -> "it is no longer ringing"
                    else -> runCatching { @Suppress("DEPRECATION") telecom!!.acceptRingingCall(); null }.getOrElse { "the phone did not answer it" }
                }
                CallAction.DECLINE, CallAction.HANG_UP -> when {
                    !has(Manifest.permission.ANSWER_PHONE_CALLS) -> "AxiHub on the phone is not allowed to end calls"
                    else -> runCatching { @Suppress("DEPRECATION") if (telecom!!.endCall()) null else "the phone would not end it" }.getOrElse { "the phone would not end it" }
                }
                CallAction.SILENCE -> silence()
                CallAction.MUTE, CallAction.UNMUTE -> mute(action == CallAction.MUTE)
            }
            runCatching { core.callRequestResult(requestId, error == null, error) }.onFailure { log("call_request_result failed: ${it.message}") }
            log("calls: ${action.name.lowercase()} asked by another device: ${if (error == null) "done" else "not done, $error"}")
            if (error == null && (action == CallAction.MUTE || action == CallAction.UNMUTE)) publish(machine.current)
        }
    }

    /** Mutes the ring stream. Android lets an app do this only with Do Not Disturb access. */
    private fun silence(): String? {
        val nm = context.getSystemService(NotificationManager::class.java)
        if (runCatching { nm.isNotificationPolicyAccessGranted }.getOrDefault(false) != true) {
            return "silencing needs Do Not Disturb access for AxiHub on the phone"
        }
        return try {
            audio!!.adjustStreamVolume(AudioManager.STREAM_RING, AudioManager.ADJUST_MUTE, 0)
            silencedRing = true
            null
        } catch (e: SecurityException) {
            "Android did not let AxiHub silence the ringer"
        }
    }

    private fun restoreRing() {
        if (!silencedRing) return
        silencedRing = false
        runCatching { audio?.adjustStreamVolume(AudioManager.STREAM_RING, AudioManager.ADJUST_UNMUTE, 0) }
    }

    /** The microphone mute; read back, because a phone's own call audio may not follow it. */
    private fun mute(on: Boolean): String? {
        val a = audio ?: return "the phone has no audio service"
        runCatching { a.isMicrophoneMute = on }
        return if (runCatching { a.isMicrophoneMute }.getOrNull() == on) null
        else "Android does not let AxiHub ${if (on) "mute" else "unmute"} this call. Use the phone"
    }

    /** `dial_requested`: places the call through the SIM asked for. */
    fun dial(requestId: String, number: String, sim: UInt?) {
        scope.launch(io) {
            val error = when {
                !has(Manifest.permission.CALL_PHONE) -> "AxiHub on the phone is not allowed to place calls"
                number.isBlank() -> "there is no number"
                else -> try {
                    val extras = Bundle()
                    account(sim)?.let { extras.putParcelable(TelecomManager.EXTRA_PHONE_ACCOUNT_HANDLE, it) }
                    machine.dialing(number.trim())
                    telecom!!.placeCall(Uri.fromParts("tel", number.trim(), null), extras)
                    null
                } catch (e: SecurityException) {
                    "Android did not let AxiHub place the call"
                } catch (e: Exception) {
                    "the phone could not place the call"
                }
            }
            runCatching { core.callRequestResult(requestId, error == null, error) }.onFailure { log("call_request_result failed: ${it.message}") }
            log("calls: a call asked by another device ${if (error == null) "was placed" else "was not placed: $error"}")
        }
    }

    /** The phone account of a SIM slot, for placing a call through it. */
    private fun account(sim: UInt?): android.telecom.PhoneAccountHandle? {
        if (sim == null || !has(Manifest.permission.READ_PHONE_STATE)) return null
        val subId = slots.entries.firstOrNull { it.value == sim.toInt() }?.key ?: return null
        val tm = context.getSystemService(TelephonyManager::class.java) ?: return null
        val accounts = runCatching { telecom?.callCapablePhoneAccounts.orEmpty() }.getOrDefault(emptyList())
        // Android 11+ says which subscription an account is; before that its id is the subscription's id.
        return accounts.firstOrNull { h ->
            if (android.os.Build.VERSION.SDK_INT >= 30) runCatching { tm.getSubscriptionId(h) == subId }.getOrDefault(false) else h.id == subId.toString()
        }
    }

    // ---- The call log ----

    private fun logChanged(full: Boolean = false) {
        logJob?.cancel()
        logJob = scope.launch(io) {
            if (!full) delay(800)
            runCatching { syncLog(full) }.onFailure { log("calls: could not read the call log: ${it.message}") }
        }
    }

    /** The log's entries to the hub (the newest after a change, all of it at start), and deletions. */
    private fun syncLog(full: Boolean) {
        val rows = mutableListOf<CallLogRow>()
        val cols = arrayOf(CallLog.Calls._ID, CallLog.Calls.NUMBER, CallLog.Calls.CACHED_NAME, CallLog.Calls.TYPE, CallLog.Calls.DATE, CallLog.Calls.DURATION, CallLog.Calls.PHONE_ACCOUNT_ID, CallLog.Calls.NUMBER_PRESENTATION)
        context.contentResolver.query(CallLog.Calls.CONTENT_URI, cols, null, null, "${CallLog.Calls.DATE} DESC" + if (full) "" else " LIMIT 100")?.use { c ->
            while (c.moveToNext()) {
                rows += CallLogRow(c.getLong(0), c.getString(1), c.getString(2), c.getInt(3), c.getLong(4), c.getLong(5), c.getString(6)?.toIntOrNull(), c.getInt(7))
            }
        }
        val records = rows.mapNotNull { CallLogMapping.record(it, names.of(it.number), ::slot) }
        for (batch in SmsMapping.batches(records)) core.callLogUpsert(batch)
        // Deletions: every id now against the ids at the last look.
        val now = HashSet<String>()
        context.contentResolver.query(CallLog.Calls.CONTENT_URI, arrayOf(CallLog.Calls._ID), null, null, null)?.use { c -> while (c.moveToNext()) now += CallLogMapping.id(c.getLong(0)) }
        val before = runCatching { if (idsFile.isFile) idsFile.readLines().filter { it.isNotBlank() }.toSet() else null }.getOrNull()
        if (before != null) {
            val gone = SmsMapping.removed(before, now)
            for (batch in SmsMapping.batches(gone)) core.callLogRemoved(batch)
        }
        runCatching { idsFile.parentFile?.mkdirs(); idsFile.writeText(now.joinToString("\n")) }
        if (full) log("calls: call log shared, ${records.size} entries")
    }
}
