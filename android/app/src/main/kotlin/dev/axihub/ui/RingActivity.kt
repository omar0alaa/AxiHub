package dev.axihub.ui

import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.axihub.AxiHubApp
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiHubTheme
import dev.axihub.ui.theme.AxiIcons

/**
 * The full-screen stop control while this device rings for another one. Shows over the lock
 * screen and turns the screen on (opened by the ring notification's full-screen intent); closes
 * by itself when the ringing stops anywhere.
 */
class RingActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (Build.VERSION.SDK_INT >= 27) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        }
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val app = application as AxiHubApp
        setContent {
            AxiHubTheme {
                val from by app.platform.ringer.ringing.collectAsState()
                LaunchedEffect(from) { if (from == null) finish() }
                RingScreen(from ?: "Another device", onStop = {
                    app.sync.stopLocalRing()
                    finish()
                })
            }
        }
    }
}

@Composable
internal fun RingScreen(from: String, onStop: () -> Unit) {
    val c = Axi.colors
    Column(
        Modifier.fillMaxSize().background(c.rail).windowInsetsPadding(WindowInsets.safeDrawing).padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(AxiIcons.BellRing, contentDescription = null, tint = c.railInk, modifier = Modifier.size(64.dp))
        Spacer(Modifier.height(24.dp))
        Text("Ringing", style = Axi.type.display, color = c.railInk)
        Spacer(Modifier.height(8.dp))
        Text(
            "$from asked this device to ring so you can find it.",
            style = Axi.type.body, color = c.railInkMuted, textAlign = TextAlign.Center, modifier = Modifier.widthIn(max = 360.dp),
        )
        Spacer(Modifier.height(48.dp))
        AxiButton("Stop", onClick = onStop, kind = ButtonKind.PRIMARY, large = true, icon = AxiIcons.BellOff, modifier = Modifier.widthIn(max = 360.dp).fillMaxWidth().height(64.dp))
    }
}
