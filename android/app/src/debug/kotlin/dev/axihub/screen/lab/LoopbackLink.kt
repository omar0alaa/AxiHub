package dev.axihub.screen.lab

import dev.axihub.screen.LoopbackPolicy
import dev.axihub.screen.PxSize
import dev.axihub.screen.ScreenControl
import dev.axihub.screen.ScreenInput
import dev.axihub.screen.ScreenPlayer
import dev.axihub.screen.ScreenSourceCommands
import dev.axihub.screen.ScreenSourceHandler
import kotlinx.coroutines.flow.MutableStateFlow
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlin.random.Random

/**
 * The core, in memory, for one device: the source engine's commands go straight to a local
 * [ScreenPlayer], and the viewer's input and key-frame requests go back to the source's handler.
 * Everything crosses one thread after [delayMs], in order; [policy] drops video like the core
 * does when it falls behind (to the next key frame, asking for one).
 */
class LoopbackLink(
    private val player: ScreenPlayer,
    private val delayMs: () -> Int,
    private val policy: LoopbackPolicy,
) : ScreenSourceCommands {
    private val exec = Executors.newSingleThreadScheduledExecutor { r -> Thread(r, "axihub-screen-loopback") }
    @Volatile private var handler: ScreenSourceHandler? = null
    @Volatile private var sessionId: String? = null

    /** What the "core" saw last, for the lab's status line. */
    val status = MutableStateFlow("waiting for the capture prompt")

    override fun accept(sessionId: String, width: Int, height: Int, rotation: Int, audio: Boolean, control: ScreenControl, handler: ScreenSourceHandler) {
        this.sessionId = sessionId
        this.handler = handler
        player.expect(PxSize(width, height))
        status.value = "accepted: ${width}x$height at $rotation°, sound ${if (audio) "on" else "off"}, control ${control.name.lowercase()}"
    }

    override fun decline(sessionId: String, reason: String) {
        status.value = "declined: $reason"
    }

    override fun pushVideo(sessionId: String, config: Boolean, key: Boolean, ptsUs: Long, data: ByteArray) {
        val admit = policy.video(config, key)
        if (admit.requestKeyframe) later { handler?.keyframeRequested(sessionId) }
        if (!admit.pass) return
        later { player.video(sessionId, config, key, ptsUs, data) }
    }

    override fun pushAudio(sessionId: String, ptsUs: Long, data: ByteArray) {
        later { player.audio(sessionId, ptsUs, data) }
    }

    override fun sourceChanged(sessionId: String, width: Int, height: Int, rotation: Int, control: ScreenControl) {
        later {
            player.expect(PxSize(width, height))
            status.value = "changed: ${width}x$height at $rotation°, control ${control.name.lowercase()}"
        }
    }

    override fun end(sessionId: String, reason: String) {
        later {
            player.ended(sessionId)
            status.value = "ended on the device: $reason"
        }
    }

    /** The viewer's side. */
    fun input(events: List<ScreenInput>) {
        val id = sessionId ?: return
        later { handler?.input(id, events) }
    }

    fun requestKeyframe() {
        val id = sessionId ?: return
        later { handler?.keyframeRequested(id) }
    }

    fun close() {
        exec.shutdownNow()
    }

    private fun later(block: () -> Unit) {
        if (exec.isShutdown) return
        val d = delayMs().coerceAtLeast(0)
        runCatching {
            if (d == 0) exec.execute(block) else exec.schedule(block, d.toLong(), TimeUnit.MILLISECONDS)
        }
    }

    companion object {
        fun policy(dropPercent: () -> Int) = LoopbackPolicy(dropPercent) { Random.nextDouble() }
    }
}
