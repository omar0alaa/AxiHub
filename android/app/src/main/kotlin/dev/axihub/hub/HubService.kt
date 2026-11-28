package dev.axihub.hub

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import dev.axihub.AxiHubApp
import dev.axihub.BuildConfig
import dev.axihub.R
import dev.axihub.core.AxiHub
import dev.axihub.core.ConnectionState
import dev.axihub.core.DeviceType
import dev.axihub.core.HubConfig
import dev.axihub.core.LogLevel
import dev.axihub.core.coreVersion
import dev.axihub.source.SourceAccess
import dev.axihub.source.StartFlags
import dev.axihub.sync.AxiHubSync
import dev.axihub.ui.MainActivity
import dev.axihub.worker.WorkerClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Owns the core for as long as the hub runs: a foreground service of type "connected device"
 * with a persistent notification. Around the core it holds the Wi-Fi multicast lock (mDNS),
 * reports default-network changes (`network_changed`) and battery changes (`status_changed`),
 * bridges NsdManager into `add_nearby_hint`, and runs the freeze heartbeat.
 *
 * Phase 2: it starts the core as a notification source with the MediaStore writer for received
 * files, attaches it to the [dev.axihub.sync.SyncController] too, and runs the clipboard
 * worker's client, which connects whenever a shell worker is running.
 *
 * The UI never talks to this service: it reads [HubController], to which the service attaches
 * the running core.
 */
class HubService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val app get() = application as AxiHubApp
    private val controller get() = app.controller

    private var hub: AxiHub? = null
    private var startJob: Job? = null
    private var multicastLock: WifiManager.MulticastLock? = null
    private var network: NetworkWatcher? = null
    private var battery: BatteryWatcher? = null
    private var nsd: NsdBridge? = null
    private var heartbeat: Heartbeat? = null
    @Volatile private var flags: StartFlags? = null

    private fun onOff(b: Boolean) = if (b) "on" else "off"

    /**
     * The model other devices show ("OnePlus Ace 3"): the marketing name when the drawing table
     * knows this build model, else maker and model as Android reports them.
     */
    private fun deviceModel(): String {
        val known = dev.axihub.ui.device.Models.select(deviceType(this), dev.axihub.core.Platform.ANDROID, null, Build.MODEL, null)
        if (!known.generic) return known.name
        val maker = Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
        return if (Build.MODEL.startsWith(maker, ignoreCase = true)) Build.MODEL else "$maker ${Build.MODEL}"
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createChannel(this)
        // Must happen within seconds of startForegroundService().
        ServiceCompat.startForeground(
            this, NOTIFICATION_ID, notification("Starting the hub", null),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
        )
        controller.setPhase(HubPhase.Starting)
        controller.log("hub service started (Android ${Build.VERSION.RELEASE}, API ${Build.VERSION.SDK_INT}, ${Build.MANUFACTURER} ${Build.MODEL})")

        multicastLock = getSystemService(WifiManager::class.java)?.createMulticastLock("axihub-mdns")?.apply {
            setReferenceCounted(false)
            acquire()
        }
        startWorkerClient()
        startCore()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent == null) controller.log("hub service restarted by the system")
        return START_STICKY
    }

    private fun startCore() {
        if (hub != null || startJob?.isActive == true) return
        startJob = scope.launch {
            val started = withContext(Dispatchers.IO) {
                runCatching {
                    app.loadNativeLibrary()
                    val dataDir = File(filesDir, "axihub").apply { mkdirs() }
                    // Phase 3: what this device offers as a source follows the user's switches and
                    // the permissions they granted; it shows everything as a sink.
                    flags = StartFlags.of(SourceAccess.read(this@HubService), app.prefs)
                    val f = flags!!
                    val config = HubConfig(
                        dataDir = dataDir.absolutePath,
                        deviceType = deviceType(this@HubService),
                        defaultDeviceName = defaultDeviceName(this@HubService),
                        appVersion = BuildConfig.VERSION_NAME,
                        port = 0u,
                        logLevel = LogLevel.INFO,
                        irohLogFilter = "warn",
                        // This device forwards its notifications (the notification listener hands them over).
                        notificationSource = true,
                        // Received files go through the MediaStore writer below; this is only the built-in writer's folder.
                        defaultReceiveDir = File(dataDir, "received").absolutePath,
                        smsSource = f.smsSource,
                        callsSource = f.callsSource,
                        mediaSource = f.mediaSource,
                        screenSource = f.screenSource,
                        screenSink = f.screenSink,
                        model = deviceModel(),
                    )
                    controller.log("starting ${coreVersion()}; texts ${onOff(f.smsSource)}, calls ${onOff(f.callsSource)}, media ${onOff(f.mediaSource)}, screen ${onOff(f.screenSource)}")
                    // No transfer survives a restart: partial files left by the last run can never resume.
                    app.transferIo.discardStale()
                    // The history is encrypted with a key derived from the secret the Keystore store protects.
                    AxiHub.start(config, controller, KeystoreSecretStore(dataDir), AndroidStatusProvider(this@HubService)).also {
                        it.setTransferWriter(app.transferIo)
                    }
                }
            }
            started.onSuccess { h ->
                hub = h
                runCatching {
                    controller.log("this device offers: " + h.getSelf().capabilities.joinToString(", ") { c -> c.id + c.roles.joinToString("/", "[", "]") { r -> r.name.lowercase() } })
                }
                val gateway = AxiHubGateway(h, AxiHubSync(h, app.transferIo))
                controller.attach(gateway)
                app.sync.attach(gateway)
                app.phone.attach(gateway)
                flags?.let { app.sources.start(gateway, it) }
                startPlatformBridges(gateway)
                observeForNotification()
            }.onFailure { e ->
                controller.log("the hub could not start: ${e.message}", LogLevel.ERROR)
                controller.setPhase(HubPhase.Failed(e.message ?: e.javaClass.simpleName))
                updateNotification("The hub could not start", "Open AxiHub for details")
            }
        }
    }

    /** Copies on this device reach the hub through the shell worker when one runs. */
    private fun startWorkerClient() {
        val sync = app.sync
        app.worker = WorkerClient(
            token = { app.prefs.workerToken },
            onStatus = sync::setWorkerStatus,
            onClip = { content, sensitive -> sync.clipboardLocalChanged(content, sensitive, via = "worker") },
            log = { controller.log(it) },
        ).also { it.start() }
        app.refreshListenerStatus()
    }

    private fun startPlatformBridges(core: CoreGateway) {
        val log: (String) -> Unit = { controller.log(it) }
        nsd = NsdBridge(this, log) { instance, userData, addrs ->
            core.addNearbyHint(instance, userData, addrs)
        }.also { it.start() }
        controller.onDiscoveryRestart = { nsd?.restart() }

        network = NetworkWatcher(this, scope) { reason ->
            controller.log("network: $reason")
            scope.launch(Dispatchers.IO) {
                runCatching { core.networkChanged(); core.statusChanged() }
                nsd?.restart()
                WirelessDebugging.ensureOn(this@HubService) { controller.log(it) }
            }
        }.also { it.start() }
        scope.launch(Dispatchers.IO) {
            if (WirelessDebugging.granted(this@HubService)) controller.log("may keep wireless debugging on (WRITE_SECURE_SETTINGS granted)")
            WirelessDebugging.ensureOn(this@HubService) { controller.log(it) }
        }

        battery = BatteryWatcher(this) {
            scope.launch(Dispatchers.IO) { runCatching { core.statusChanged() } }
        }.also { it.start() }

        heartbeat = Heartbeat(
            scope,
            onFreeze = { report -> controller.reportFreeze(report) },
            onSleep = { ms -> if (ms > 60_000) controller.log("the device slept for ${ms / 1000} s") },
        ).also { it.start() }
    }

    private fun observeForNotification() {
        scope.launch {
            controller.state
                .map { s ->
                    val online = s.paired.count { it.state == ConnectionState.ONLINE }
                    val title = when {
                        s.paired.isEmpty() -> "Hub running"
                        online == 0 -> "No devices connected"
                        online == 1 -> "${s.paired.first { it.state == ConnectionState.ONLINE }.name} connected"
                        else -> "$online devices connected"
                    }
                    val text = when {
                        s.pairingOpen -> "Pairing is open"
                        s.paired.isEmpty() -> "Open AxiHub to add a device"
                        else -> "${s.paired.size} paired · tap to open"
                    }
                    title to text
                }
                .distinctUntilChanged()
                .collect { (title, text) -> updateNotification(title, text) }
        }
    }

    private fun updateNotification(title: String, text: String?) {
        runCatching { getSystemService(NotificationManager::class.java).notify(NOTIFICATION_ID, notification(title, text)) }
    }

    private fun notification(title: String, text: String?): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_hub)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setSilent(true)
            .setShowWhen(false)
            .setContentIntent(open)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .build()
    }

    override fun onDestroy() {
        controller.log("hub service stopping")
        app.worker?.stop()
        app.worker = null
        app.sources.stop()
        app.phone.detach()
        app.sync.detach()
        heartbeat?.stop()
        controller.onDiscoveryRestart = null
        nsd?.stop()
        network?.stop()
        battery?.stop()
        multicastLock?.let { if (it.isHeld) it.release() }
        startJob?.cancel()
        val h = hub
        hub = null
        scope.cancel()
        if (h != null) {
            controller.detach(HubPhase.Stopping)
            // stop() closes every session gracefully and can take a few seconds.
            Thread({
                runCatching { h.stop() }
                h.destroy()
                controller.finishStopping()
            }, "axihub-stop").start()
        } else {
            controller.detach(HubPhase.Off)
        }
        super.onDestroy()
    }

    companion object {
        const val CHANNEL = "hub"
        const val NOTIFICATION_ID = 1

        fun start(context: Context) {
            ContextCompat.startForegroundService(context, Intent(context, HubService::class.java))
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, HubService::class.java))
        }

        fun createChannel(context: Context) {
            val channel = NotificationChannel(CHANNEL, "Hub running", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Keeps AxiHub connected to your devices. Android requires this notification while the hub runs."
                setShowBadge(false)
            }
            context.getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
        }

        /** A tablet by screen size: HarmonyOS reports no form factor of its own. */
        fun deviceType(context: Context): DeviceType =
            if (context.resources.configuration.smallestScreenWidthDp >= 600) DeviceType.TABLET else DeviceType.PHONE

        /** The name the user gave the device in system settings, else make and model. */
        fun defaultDeviceName(context: Context): String {
            val named = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
            if (!named.isNullOrBlank()) return named.trim()
            val maker = Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
            return if (Build.MODEL.startsWith(maker, ignoreCase = true)) Build.MODEL else "$maker ${Build.MODEL}"
        }
    }
}
