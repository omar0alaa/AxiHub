package dev.axihub.ui

import android.os.Build
import android.os.Bundle
import android.view.KeyEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.axihub.AxiHubApp
import dev.axihub.hub.HubService
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Physical
import dev.axihub.ui.theme.TabletopTheme
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import dev.axihub.ui.components.pressScale
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.runtime.remember
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role

/**
 * Being rung (spec/android.md 4.7): over the lock screen, a dark screen with the bell swinging
 * and two rings expanding (the only continuous decorative motion, and it is real: this device is
 * ringing), who is looking for it, and a 64 dp Stop. The volume keys stop it too. It closes by
 * itself when the ringing stops anywhere.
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
            TabletopTheme(darkTheme = true) {
                val from by app.platform.ringer.ringing.collectAsState()
                LaunchedEffect(from) { if (from == null) finish() }
                SystemBarIcons(lightIcons = true)
                RingScreen(from ?: "Another device", HubService.deviceType(this) == dev.axihub.core.DeviceType.TABLET, onStop = { stop() })
            }
        }
    }

    private fun stop() {
        (application as AxiHubApp).sync.stopLocalRing()
        finish()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (keyCode == KeyEvent.KEYCODE_VOLUME_DOWN || keyCode == KeyEvent.KEYCODE_VOLUME_UP) {
            stop()
            return true
        }
        return super.onKeyDown(keyCode, event)
    }
}

@Composable
fun RingScreen(from: String, tablet: Boolean, onStop: () -> Unit) {
    val reduced = LocalReducedMotion.current
    val ink = Color(0xFFF4F3EF)
    // The bell swings and two rings expand while it rings; under reduced motion they hold still.
    var swing = 0f
    var ring1 = 0.3f
    if (!reduced) {
        val t = rememberInfiniteTransition(label = "ring")
        val sw by t.animateFloat(
            0f, 0f,
            infiniteRepeatable(keyframes {
                durationMillis = 1200
                0f at 0
                14f at 180
                -12f at 360
                8f at 540
                -4f at 720
                0f at 900
            }),
            label = "swing",
        )
        val r1 by t.animateFloat(0f, 1f, infiniteRepeatable(tween(2000, easing = LinearEasing), RepeatMode.Restart), label = "ring1")
        swing = sw
        ring1 = r1
    }
    Column(
        Modifier.fillMaxSize().background(Physical.ringGround).windowInsetsPadding(WindowInsets.safeDrawing).padding(24.dp)
            .semantics { liveRegion = LiveRegionMode.Assertive },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box(Modifier.size(120.dp), contentAlignment = Alignment.Center) {
            Canvas(Modifier.size(120.dp)) {
                val r = size.minDimension / 2f
                for (phase in listOf(ring1, (ring1 + 0.5f) % 1f)) {
                    val p = if (reduced) 0.3f else phase
                    val scale = 0.7f + p
                    drawCircle(Color.White.copy(alpha = 0.4f * (if (reduced) 1f else 1f - p)), r * scale, style = Stroke(2.dp.toPx()))
                }
            }
            Icon(
                TtIcons.Bell, null, tint = ink,
                modifier = Modifier.size(64.dp).graphicsLayer {
                    rotationZ = if (reduced) 0f else swing
                    transformOrigin = TransformOrigin(0.5f, 0.12f)
                },
            )
        }
        Spacer(Modifier.height(36.dp))
        Text(
            "$from is looking for this ${if (tablet) "tablet" else "phone"}",
            style = Tt.type.display, color = ink, textAlign = TextAlign.Center, modifier = Modifier.widthIn(max = 420.dp).semantics { heading() },
        )
        Text(
            "Ringing at full volume, even on silent.",
            style = Tt.type.bodyLarge, color = ink.copy(alpha = 0.7f), textAlign = TextAlign.Center, modifier = Modifier.padding(top = 10.dp),
        )
        Spacer(Modifier.height(56.dp))
        StopPill(onStop)
    }
}

@Composable
private fun StopPill(onStop: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    Row(
        Modifier
            .heightIn(min = 64.dp)
            .widthIn(min = 220.dp)
            .pressScale(interaction)
            .clip(Tt.pill)
            .background(Color(0xFFF4F3EF))
            .clickable(interaction, indication = null, role = Role.Button, onClick = onStop)
            .padding(horizontal = 32.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        Text("Stop", style = Tt.type.buttonLarge.copy(fontSize = 18.sp), color = Color(0xFF111111))
    }
}
