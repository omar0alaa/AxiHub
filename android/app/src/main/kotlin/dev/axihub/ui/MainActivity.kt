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
import dev.axihub.sync.DeviceTab
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.AxiHubTheme
import kotlinx.coroutines.flow.MutableStateFlow

class MainActivity : ComponentActivity() {
    /** A page another part of the app asked to open (a notification). */
    private val openRequests = MutableStateFlow<Destination?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val app = application as AxiHubApp
        if (savedInstanceState == null) handleIntent(intent)
        setContent {
            val dark by DebugInbox.darkTheme.collectAsState()
            AxiHubTheme(darkTheme = dark ?: isSystemInDarkTheme()) {
                AppRoot(
                    controller = app.controller,
                    sync = app.sync,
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
            ACTION_OPEN_DEVICE -> intent.getStringExtra(EXTRA_DEVICE)?.let { id ->
                val tab = DeviceTab.entries.firstOrNull { it.name.equals(intent.getStringExtra(EXTRA_TAB), ignoreCase = true) } ?: DeviceTab.OVERVIEW
                openRequests.value = Destination.Device(id, tab)
            }
        }
        if (BuildConfig.DEBUG) {
            val token = intent?.getStringExtra("token")?.trim()
            if (token != null && token.startsWith("axihub0:")) {
                DebugInbox.token.value = token
                openRequests.value = Destination.AddDevice
            }
            // adb shell am start -n dev.axihub/.ui.MainActivity --ez demo true
            if (intent?.hasExtra("demo") == true) {
                val app = application as AxiHubApp
                app.sync.setDemo(intent.getBooleanExtra("demo", false), app.controller.state.value.self?.id ?: "self")
            }
            when (intent?.getStringExtra("theme")) {
                "dark" -> DebugInbox.darkTheme.value = true
                "light" -> DebugInbox.darkTheme.value = false
                "system" -> DebugInbox.darkTheme.value = null
            }
            // adb shell am start -n dev.axihub/.ui.MainActivity --es open device:<id>:notifications
            intent?.getStringExtra("open")?.let { Destination.decode(it) }?.let { openRequests.value = it }
        }
    }

    companion object {
        const val ACTION_OPEN_PAIRING = "dev.axihub.action.OPEN_PAIRING"
        const val ACTION_OPEN_DEVICE = "dev.axihub.action.OPEN_DEVICE"
        const val EXTRA_DEVICE = "device"
        const val EXTRA_TAB = "tab"
    }
}
