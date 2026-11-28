package dev.axihub.ui

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import dev.axihub.AxiHubApp
import dev.axihub.BuildConfig
import dev.axihub.hub.HubService
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.TabletopTheme
import kotlinx.coroutines.flow.MutableStateFlow

class MainActivity : ComponentActivity() {
    /** A page another part of the app asked to open (a notification, a shortcut). */
    private val openRequests = MutableStateFlow<Destination?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val app = application as AxiHubApp
        if (savedInstanceState == null) handleIntent(intent)
        setContent {
            val debugDark by DebugInbox.darkTheme.collectAsState()
            val choice by DebugInbox.themeChanged.collectAsState()
            val mode = choice ?: app.prefs.theme
            val dark = debugDark ?: when (mode) {
                "light" -> false
                "dark" -> true
                else -> isSystemInDarkTheme()
            }
            TabletopTheme(darkTheme = dark) {
                AppRoot(
                    controller = app.controller,
                    sync = app.sync,
                    phone = app.phone,
                    prefs = app.prefs,
                    openRequests = openRequests,
                    onRequestHandled = { openRequests.value = null },
                )
            }
        }
    }

    override fun onStart() {
        super.onStart()
        // Starts the hub if it is switched on and not running (first launch, or after the
        // system stopped it). Harmless when it already runs.
        val app = application as AxiHubApp
        if (app.prefs.hubEnabled) HubService.start(this)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(intent: Intent?) {
        when (intent?.action) {
            ACTION_OPEN_PAIRING -> openRequests.value = Destination.AddDevice
            // From a notification ("notifications", "files", "messages") or a Direct Share shortcut: the
            // device's page, at the paper (and conversation) the notification is about.
            ACTION_OPEN_DEVICE -> intent.getStringExtra(EXTRA_DEVICE)?.let { id ->
                val paper = dev.axihub.sync.Paper.of(intent.getStringExtra(EXTRA_TAB))
                openRequests.value = Destination.Device(id, paper.code, intent.getStringExtra(EXTRA_THREAD))
            }
            // The incoming-call notification (full screen when the screen is off): the call's surface over the
            // phone's page, shown over the lock screen until the call is answered or over.
            ACTION_OPEN_CALL -> intent.getStringExtra(EXTRA_DEVICE)?.let { id ->
                setShowWhenLocked(true)
                setTurnScreenOn(true)
                openRequests.value = Destination.Device(id)
            }
        }
        if (BuildConfig.DEBUG) {
            val app = application as AxiHubApp
            val token = intent?.getStringExtra("token")?.trim()
            if (token != null && token.startsWith("axihub0:")) {
                DebugInbox.token.value = token
                openRequests.value = Destination.AddDevice
            }
            // adb shell am start -n dev.axihub/.ui.MainActivity --ez demo true
            if (intent?.hasExtra("demo") == true) {
                val selfType = app.controller.state.value.self?.deviceType ?: HubService.deviceType(this)
                Demo.set(intent.getBooleanExtra("demo", false), app.sync, app.phone, app.controller.state.value.self?.id, selfType, cacheDir)
            }
            when (intent?.getStringExtra("theme")) {
                "dark" -> DebugInbox.darkTheme.value = true
                "light" -> DebugInbox.darkTheme.value = false
                "system" -> DebugInbox.darkTheme.value = null
            }
            // adb shell am start -n dev.axihub/.ui.MainActivity --es open device:<id>
            intent?.getStringExtra("open")?.let { Destination.decode(it) }?.let { openRequests.value = it }
        }
    }

    companion object {
        const val ACTION_OPEN_PAIRING = "dev.axihub.action.OPEN_PAIRING"
        const val ACTION_OPEN_DEVICE = "dev.axihub.action.OPEN_DEVICE"
        const val EXTRA_DEVICE = "device"
        const val EXTRA_TAB = "tab"
        const val EXTRA_THREAD = "thread"
        const val ACTION_OPEN_CALL = "dev.axihub.action.OPEN_CALL"
    }
}
