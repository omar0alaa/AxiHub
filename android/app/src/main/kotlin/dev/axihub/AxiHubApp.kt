package dev.axihub

import android.app.Application
import android.os.Process
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.ProcessLifecycleOwner
import dev.axihub.core.NativeInit
import dev.axihub.hub.AppPrefs
import dev.axihub.hub.DeviceFiles
import dev.axihub.hub.HubController
import dev.axihub.hub.HubPhase
import dev.axihub.hub.HubService
import dev.axihub.hub.LogcatSink
import dev.axihub.hub.PairingNotifier
import dev.axihub.sync.AndroidSyncPlatform
import dev.axihub.sync.AndroidTransferIo
import dev.axihub.sync.AxiNotificationListener
import dev.axihub.sync.ListenerStatus
import dev.axihub.sync.SyncController
import dev.axihub.worker.WorkerClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Process-wide objects: the [HubController] the UI and the service share, the phase 2
 * [SyncController] beside it with its Android side, and the notifier.
 */
class AxiHubApp : Application() {
    private val appScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    val prefs: AppPrefs by lazy { AppPrefs(this) }
    val notifier: PairingNotifier by lazy { PairingNotifier(this) }
    val controller: HubController by lazy {
        // Debug builds mirror the hub's log to logcat (tag AxiHub) so it can be read over adb.
        HubController(appScope, Dispatchers.IO, notifier, prefs, logSink = if (BuildConfig.DEBUG) LogcatSink::write else null)
    }

    /** True while an activity of this app is started (on screen). */
    @Volatile var onScreen = false
        private set

    val platform: AndroidSyncPlatform by lazy { AndroidSyncPlatform(this) { onScreen } }

    /** The core's source and writer for file transfers (HubService hands them to the core). */
    val transferIo: AndroidTransferIo by lazy { AndroidTransferIo(this) }

    val sync: SyncController by lazy {
        SyncController(
            scope = appScope,
            io = Dispatchers.IO,
            platform = platform,
            notice = { text, isError -> controller.notice(text, isError) },
            log = { controller.log(it) },
            devices = { controller.state.value.paired },
            content = transferIo,
        ).also { sync ->
            // A ring that ran out by itself still has to be reported to the device that asked.
            platform.ringer.onTimeout = { sync.stopLocalRing() }
        }
    }

    /** The clipboard worker's client while the hub service runs. */
    @Volatile var worker: WorkerClient? = null

    @Volatile private var nativeLoaded = false

    override fun onCreate() {
        super.onCreate()
        HubService.createChannel(this)
        PairingNotifier.createChannel(this)
        AndroidSyncPlatform.createChannels(this)
        // "On screen" for the pairing notification means any activity of this app is started.
        ProcessLifecycleOwner.get().lifecycle.addObserver(
            LifecycleEventObserver { _, event ->
                when (event) {
                    Lifecycle.Event.ON_START -> {
                        onScreen = true
                        controller.setAppVisible(true)
                        refreshListenerStatus()
                    }
                    Lifecycle.Event.ON_STOP -> {
                        onScreen = false
                        controller.setAppVisible(false)
                    }
                    else -> Unit
                }
            },
        )
        // The core's events (phase 1 and 2) arrive at the hub controller; phase 2's go on to the sync controller.
        controller.syncEvents = { events -> sync.onCoreEvents(events) }
        refreshListenerStatus()
        keepDeviceFilesCurrent()
        // Unpaired devices lose their presentations and their place in the sync state.
        appScope.launch {
            controller.state.map { s -> s.paired.map { it.id }.toSet() }.distinctUntilChanged().collect { sync.pairedChanged(it) }
        }
    }

    /** Notification access is granted in system settings; read it whenever the app comes back. */
    fun refreshListenerStatus() {
        val granted = AxiNotificationListener.isGranted(this)
        sync.setListenerStatus(ListenerStatus(granted = granted, connected = granted && AxiNotificationListener.current != null))
        AxiNotificationListener.rebindIfNeeded(this)
    }

    /**
     * Keeps `axihub-device.json` (for desktop tools over adb) equal to this device's identity,
     * and writes the clipboard worker's handshake file.
     */
    private fun keepDeviceFilesCurrent() {
        appScope.launch(Dispatchers.IO) {
            val dir = getExternalFilesDir(null) ?: return@launch
            runCatching { DeviceFiles.writeIfChanged(dir, DeviceFiles.HANDSHAKE, DeviceFiles.handshakeJson(Process.myUid(), prefs.workerToken)) }
                .onFailure { controller.log("could not write the worker handshake file: ${it.message}") }
            controller.state
                .mapNotNull { s -> s.self?.let { DeviceFiles.identityJson(it.id, it.name, BuildConfig.VERSION_NAME) } }
                .distinctUntilChanged()
                .collect { json ->
                    runCatching { if (DeviceFiles.writeIfChanged(dir, DeviceFiles.IDENTITY, json)) controller.log("wrote ${DeviceFiles.IDENTITY} for tools on a computer") }
                        .onFailure { controller.log("could not write ${DeviceFiles.IDENTITY}: ${it.message}") }
                }
        }
    }

    /**
     * Stops the hub and starts it again once the old core has finished closing its connections
     * (two cores with the same identity must not run at once). The remedy short of
     * force-stopping the app. Runs in the process scope, so leaving the screen does not cut it
     * short.
     */
    fun restartHub() {
        appScope.launch {
            controller.log("restarting the hub (asked from the settings)")
            HubService.stop(this@AxiHubApp)
            withTimeoutOrNull(RESTART_WAIT_MS) {
                controller.state.first { it.phase == HubPhase.Off || it.phase is HubPhase.Failed }
            } ?: controller.log("the old hub took more than ${RESTART_WAIT_MS / 1000} s to stop; starting anyway")
            if (prefs.hubEnabled) HubService.start(this@AxiHubApp)
        }
    }

    /**
     * Loads the core and hands it the application context (core/README.md, Android step 1).
     * Must run before `AxiHub.start`. Safe to call more than once.
     */
    @Synchronized
    fun loadNativeLibrary() {
        if (nativeLoaded) return
        System.loadLibrary("axihub_core")
        NativeInit.installContext(this)
        nativeLoaded = true
    }

    companion object {
        const val RESTART_WAIT_MS = 15_000L
    }
}
