package dev.axihub.source

import android.content.Context
import dev.axihub.core.HubEvent
import dev.axihub.core.PairedDevice
import dev.axihub.hub.LocalPrefs
import dev.axihub.screen.ScreenBridge
import dev.axihub.sync.PhoneGateway
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * This device as a phase 3 source: its texts and calls (a phone with a line), what plays on it,
 * its shared storage and its screen, each behind its own switch in Settings. The hub service
 * starts it with the flags the core was started with ([StartFlags]) and stops it with the core;
 * the core's requests for this device (send a text, answer, dial, a picture, a command, a screen
 * request) arrive through [onCoreEvents].
 *
 * The app works without any of them: a source that is off, or whose permission is missing, is
 * simply not started, and the core does not announce it.
 */
class Sources(
    private val context: Context,
    private val prefs: LocalPrefs,
    private val scope: CoroutineScope,
    private val log: (String) -> Unit,
    /** The paired devices, for the name in "MatePad tablet wants to see this screen". */
    private val devices: () -> List<PairedDevice>,
) {
    @Volatile var sms: SmsSource? = null
        private set
    @Volatile private var calls: CallSource? = null
    @Volatile private var media: MediaSource? = null
    @Volatile private var core: PhoneGateway? = null
    @Volatile private var flags: StartFlags? = null

    private val _running = MutableStateFlow<StartFlags?>(null)
    /** The flags of the running hub (null while it is not running): what this device offers now. */
    val running: StateFlow<StartFlags?> = _running.asStateFlow()

    private val emptyImport = MutableStateFlow(ImportCursor.decode(prefs.smsImport).let { SmsImportState(false, it.count, it.oldest, it.done) })
    /** How far the first import of this phone's messages is. */
    val smsImport: StateFlow<SmsImportState> get() = sms?.import ?: emptyImport

    fun start(core: PhoneGateway, flags: StartFlags) {
        stop()
        this.core = core
        this.flags = flags
        if (flags.smsSource) sms = SmsSource(context, core, prefs, scope, log).also { it.start() }
        if (flags.callsSource) calls = CallSource(context, core, scope, log).also { it.start() }
        if (flags.mediaSource) media = MediaSource(context, core, log).also { it.start() }
        refreshStorage()
        _running.value = flags
    }

    fun stop() {
        sms?.stop(); sms = null
        calls?.stop(); calls = null
        media?.stop(); media = null
        core = null
        flags = null
        _running.value = null
    }

    /**
     * Sets the storage provider from the switch and the permissions: shared storage when the
     * user lets devices browse this one, nothing otherwise. Again whenever either changes.
     */
    fun refreshStorage() {
        val c = core ?: return
        val provider = if (prefs.storageSource) SharedStorage(context, log) else null
        runCatching { c.setStorageProvider(provider) }.onFailure { log("set_storage_provider failed: ${it.message}") }
    }

    /** The core's requests for this device as a source. */
    fun onCoreEvents(events: List<HubEvent>) {
        val c = core ?: return
        for (e in events) {
            when (e) {
                is HubEvent.SmsSendRequested -> sms?.send(e.v1.requestId, e.v1.address, e.v1.body, e.v1.sim)
                    ?: runCatching { c.smsSendResult(e.v1.requestId, false, "texts are off on this phone", null) }
                // Not the default SMS app: Android does not let AxiHub change the read flag on the phone.
                is HubEvent.SmsMarkReadRequested -> Unit
                is HubEvent.CallActionRequested -> calls?.action(e.v1.requestId, e.v1.callId, e.v1.action)
                    ?: runCatching { c.callRequestResult(e.v1.requestId, false, "calls are off on this phone") }
                is HubEvent.DialRequested -> calls?.dial(e.v1.requestId, e.v1.number, e.v1.sim)
                    ?: runCatching { c.callRequestResult(e.v1.requestId, false, "calls are off on this phone") }
                is HubEvent.MediaArtRequested -> media?.art(e.v1.artKey)
                is HubEvent.MediaCommandRequested -> media?.command(e.v1.sessionId, e.v1.action, e.v1.positionMs)
                is HubEvent.MediaVolumeRequested -> media?.volume(e.v1.level)
                is HubEvent.ScreenStartRequested -> {
                    val name = devices().firstOrNull { it.id == e.v1.from }?.name ?: "Another device"
                    ScreenBridge.requested(context, c, e.v1.sessionId, e.v1.from, name, e.v1.request)
                }
                is HubEvent.ScreenStopped -> ScreenBridge.stopped(e.v1.sessionId, e.v1.reason)
                else -> Unit
            }
        }
    }

    companion object {
        fun isSourceEvent(e: HubEvent): Boolean = when (e) {
            is HubEvent.SmsSendRequested, is HubEvent.SmsMarkReadRequested, is HubEvent.CallActionRequested, is HubEvent.DialRequested,
            is HubEvent.MediaArtRequested, is HubEvent.MediaCommandRequested, is HubEvent.MediaVolumeRequested,
            is HubEvent.ScreenStartRequested, is HubEvent.ScreenStopped,
            -> true
            else -> false
        }
    }
}
