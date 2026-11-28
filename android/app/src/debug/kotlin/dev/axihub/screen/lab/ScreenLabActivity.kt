package dev.axihub.screen.lab

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.axihub.screen.ScreenAccess
import dev.axihub.screen.ScreenControl
import dev.axihub.screen.ScreenInput
import dev.axihub.screen.TextEdit
import dev.axihub.screen.ScreenKeyboard
import dev.axihub.screen.ScreenKeyboardButton
import dev.axihub.screen.ScreenNavButtons
import dev.axihub.screen.rememberScreenKeyboardState
import dev.axihub.screen.ScreenPlayer
import dev.axihub.screen.ScreenRequest
import dev.axihub.screen.ScreenSetup
import dev.axihub.screen.ScreenSource
import dev.axihub.screen.ScreenState
import dev.axihub.screen.ScreenStats
import dev.axihub.screen.ScreenView
import dev.axihub.screen.keyInput
import dev.axihub.screen.screenLog
import kotlinx.coroutines.flow.MutableStateFlow

/**
 * Debug builds only: the whole screen engine on one device, without the core. This device is
 * both source and viewer: [ScreenSource] captures and encodes, [LoopbackLink] carries the packets
 * (with an optional delay and loss), a [ScreenView] decodes and shows them (a picture of the
 * screen inside the screen, as expected) with fps, bitrate and capture-to-display latency. With
 * "Touch" on, touches on the small picture are injected at the matching place of the real
 * screen through AxiHub screen control.
 *
 *     adb shell am start -n dev.axihub/dev.axihub.screen.lab.ScreenLabActivity
 */
class ScreenLabActivity : ComponentActivity() {
    private var link: LoopbackLink? = null
    private val player = MutableStateFlow<ScreenPlayer?>(null)
    private var sessionCounter = 0
    private var delayMs = 0
    private var dropPercent = 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme()) {
                Lab()
            }
        }
    }

    private fun start(request: ScreenRequest) {
        stop()
        val l = arrayOfNulls<LoopbackLink>(1)
        val p = ScreenPlayer(sessionId = null, requestKeyframe = { l[0]?.requestKeyframe() }, log = { screenLog(this, it) })
        val newLink = LoopbackLink(p, delayMs = { delayMs }, policy = LoopbackLink.policy { dropPercent })
        l[0] = newLink
        link = newLink
        player.value = p
        sessionCounter++
        ScreenSource.requested(this, "lab-$sessionCounter", "loopback", "the screen engine lab", request, newLink)
    }

    private fun stop() {
        ScreenSource.session.value?.takeIf { it.state != ScreenState.ENDED }?.let { ScreenSource.stoppedByCore(it.id, "stopped in the lab") }
        link?.close()
        link = null
        player.value?.release()
        player.value = null
    }

    override fun onDestroy() {
        if (isFinishing) stop()
        super.onDestroy()
    }

    @Composable
    private fun Lab() {
        val context = LocalContext.current
        val session by ScreenSource.session.collectAsState()
        val p by player.collectAsState()
        var maxSize by remember { mutableIntStateOf(1280) }
        var fps by remember { mutableIntStateOf(30) }
        var mbps by remember { mutableIntStateOf(6) }
        var delay by remember { mutableIntStateOf(0) }
        var drop by remember { mutableIntStateOf(0) }
        var audio by remember { mutableStateOf(false) }
        var touch by remember { mutableStateOf(false) }
        var access by remember { mutableStateOf(ScreenAccess.read(context)) }
        val keyboard = rememberScreenKeyboardState()
        var privateTyping by remember { mutableStateOf(false) }
        var echoTyping by remember { mutableStateOf(true) }
        var echoText by remember { mutableStateOf("") }
        var echoEvents by remember { mutableStateOf("") }
        delayMs = delay
        dropPercent = drop

        Column(
            Modifier
                .fillMaxSize()
                .background(MaterialTheme.colorScheme.background)
                .safeDrawingPadding()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text("Screen engine lab", style = MaterialTheme.typography.titleLarge)
            Text("Debug build only. Source and viewer on this device, through an in-memory pipe.", style = MaterialTheme.typography.bodySmall)

            val current = p
            if (current != null) {
                // Touch is sent only while the source accepts it (it can change mid-session).
                val accepts = touch && session?.let { it.state == ScreenState.LIVE && it.control == ScreenControl.TOUCH } == true
                ScreenView(
                    current,
                    Modifier
                        .fillMaxWidth()
                        .height(380.dp),
                    control = accepts,
                    onInput = { link?.input(it) },
                )
                Row(Modifier.fillMaxWidth().background(Color.Black), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
                    ScreenNavButtons(onKey = { link?.input(keyInput(it)) })
                    if (accepts) ScreenKeyboardButton(keyboard)
                }
                if (accepts) {
                    ScreenKeyboard(
                        keyboard,
                        onInput = { events ->
                            if (echoTyping) {
                                // On one device the focused field is this keyboard's own: show what would be typed instead.
                                for (e in events.filterIsInstance<ScreenInput.Text>()) {
                                    echoText = TextEdit.apply(echoText, -1, -1, if (e.text == TextEdit.ENTER) "⏎" else e.text).text
                                }
                                echoEvents = events.joinToString(" ") { e -> (e as? ScreenInput.Text)?.text?.replace("\b", "\\b")?.replace("\n", "\\n")?.let { "[$it]" } ?: e.toString() }
                            } else {
                                link?.input(events)
                            }
                        },
                        privateInput = privateTyping,
                    )
                    Toggle("Typing: show here instead of sending (one device)", echoTyping) { echoTyping = it }
                    Toggle("Private typing (no suggestions)", privateTyping) { privateTyping = it }
                    if (echoTyping) Text("Would type: $echoText\nLast events: $echoEvents", fontFamily = FontFamily.Monospace, fontSize = 12.sp)
                }
                val stats by current.stats.collectAsState()
                StatsText(stats)
                link?.status?.collectAsState()?.value?.let { Text("Pipe: $it", style = MaterialTheme.typography.bodySmall) }
            }
            Text(
                "Session: " + (session?.let { s -> "${s.id} ${s.state.name.lowercase()}" + (s.error?.let { " ($it)" } ?: "") + if (s.state == ScreenState.LIVE) " · ${s.width}x${s.height} ${s.rotation}° · sound ${if (s.audio) "on" else "off"} · control ${s.control.name.lowercase()}" else "" } ?: "none"),
                style = MaterialTheme.typography.bodyMedium,
            )

            Choice("Max size", listOf(800, 1280, 1600, 1920), maxSize) { maxSize = it }
            Choice("Frame rate", listOf(15, 30, 60), fps) { fps = it }
            Choice("Mbit/s", listOf(2, 6, 12), mbps) { mbps = it }
            Choice("Delay ms", listOf(0, 50, 150, 300), delay) { delay = it }
            Choice("Drop %", listOf(0, 1, 5), drop) { drop = it }
            Toggle("Sound", audio) { audio = it }
            Toggle("Touch (needs ${ScreenSetup.SERVICE_NAME})", touch) { touch = it }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = {
                    start(ScreenRequest(maxSize = maxSize, maxFps = fps, bitrate = mbps * 1_000_000, audio = audio, control = touch))
                }) { Text("Start") }
                OutlinedButton(onClick = { stop() }) { Text("Stop") }
                OutlinedButton(onClick = { link?.requestKeyframe() }) { Text("Key frame") }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { ScreenAccess.openAccessibility(context) }) { Text("Accessibility") }
                OutlinedButton(onClick = { access = ScreenAccess.read(context) }) { Text("Check setup") }
            }
            Text(ScreenSetup.summary(access), style = MaterialTheme.typography.bodySmall)
            for (step in ScreenSetup.steps(access, wantAudio = audio)) {
                Text("• ${step.title}: ${step.how}", style = MaterialTheme.typography.bodySmall)
            }
            Spacer(Modifier.height(24.dp))
        }
    }

    @Composable
    private fun StatsText(s: ScreenStats) {
        Text(
            "%.1f fps · %d kbit/s · latency %s · %s · key frames %d (asked %d) · sound packets %d".format(
                s.fps, s.kbps, s.latencyMs?.let { "$it ms" } ?: "n/a", s.size?.toString() ?: "no picture", s.keyFrames, s.keyframeRequests, s.audioPackets,
            ),
            fontFamily = FontFamily.Monospace,
            fontSize = 12.sp,
        )
    }

    @Composable
    private fun Choice(label: String, options: List<Int>, selected: Int, onPick: (Int) -> Unit) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(label, Modifier.width(88.dp), style = MaterialTheme.typography.bodyMedium)
            for (o in options) FilterChip(selected = o == selected, onClick = { onPick(o) }, label = { Text(o.toString()) })
        }
    }

    @Composable
    private fun Toggle(label: String, checked: Boolean, onChange: (Boolean) -> Unit) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Switch(checked = checked, onCheckedChange = onChange)
        }
    }
}
