package dev.axihub.screen

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Build
import android.os.SystemClock
import android.view.Surface
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * The viewer's H.264 decoder: Annex B packets in (from any thread, never blocking), pictures out
 * onto a Surface, on its own thread. [DecodeGate] decides what is decoded; new parameter sets
 * reconfigure the decoder; an error releases it and asks the source for a key frame, as does a
 * backlog of more than [DecodeGate.MAX_BACKLOG] packets (the picture jumps ahead instead of
 * lagging further). Frames are rendered as soon as they are decoded (no pacing: lowest latency).
 */
class VideoDecoder(
    private val requestKeyframe: () -> Unit,
    private val onVideoSize: (PxSize) -> Unit,
    /** A frame went to the screen: its capture time and the time it was rendered, both in monotonic µs. */
    private val onRendered: (ptsUs: Long, renderedUs: Long) -> Unit,
    private val log: (String) -> Unit,
) {
    private class Item(val packet: VideoPacket?, val surface: Surface?, val surfaceChange: Boolean, val done: CountDownLatch?)

    private val queue = LinkedBlockingQueue<Item>()
    private val gate = DecodeGate(clock = SystemClock::elapsedRealtime)
    @Volatile private var running = false
    private var thread: Thread? = null

    // Decoder thread only.
    private var codec: MediaCodec? = null
    private var surface: Surface? = null
    private var expected = PxSize(1280, 720)
    private var lastSize: PxSize? = null

    /** Expected picture size, from the session, so the decoder starts with sensible buffers. */
    @Volatile var hint: PxSize? = null

    fun start() {
        if (running) return
        running = true
        if (gate.onStart()) requestKeyframe()
        thread = Thread(::loop, "axihub-screen-decoder").apply { start() }
    }

    /** A packet from the sink. */
    fun offer(packet: VideoPacket) {
        if (!running) return
        queue.offer(Item(packet, null, false, null))
    }

    /**
     * The surface to draw on, or null when it goes away. With null this waits until the decoder
     * has let go of the old surface (SurfaceHolder's `surfaceDestroyed` requires that).
     */
    fun setSurface(s: Surface?) {
        if (!running) return
        val done = CountDownLatch(1)
        queue.offer(Item(null, s, true, done))
        if (s == null) done.await(500, TimeUnit.MILLISECONDS)
    }

    fun stop() {
        running = false
        thread?.interrupt()
        thread?.join(500)
        thread = null
        queue.clear()
    }

    private fun loop() {
        try {
            while (running) {
                val item = queue.poll(5, TimeUnit.MILLISECONDS)
                if (item != null) {
                    if (item.surfaceChange) {
                        changeSurface(item.surface)
                        item.done?.countDown()
                    } else if (item.packet != null) {
                        handle(item.packet)
                    }
                }
                drain()
                if (queue.size > DecodeGate.MAX_BACKLOG) dropBacklog()
            }
        } catch (_: InterruptedException) {
        } finally {
            releaseCodec()
            queue.forEach { it.done?.countDown() }
        }
    }

    private fun changeSurface(s: Surface?) {
        if (s === surface) return
        releaseCodec()
        surface = s
        gate.onReleased()
        // The parameter sets are needed again with the new surface: the source sends them before its next key frame.
        if (s != null && gate.onRestart()) requestKeyframe()
    }

    private fun handle(p: VideoPacket) {
        val d = gate.onPacket(p.config, p.key, p.data)
        if (d.requestKeyframe) requestKeyframe()
        when (d.action) {
            DecodeGate.Action.CONFIGURE -> configure(p.data)
            DecodeGate.Action.DECODE -> feed(p)
            DecodeGate.Action.SKIP -> Unit
        }
    }

    private fun configure(config: ByteArray) {
        releaseCodec()
        val s = surface ?: return // configured when a surface arrives (the gate asks again then)
        val (sps, pps) = AnnexB.spsPps(config) ?: return
        val size = hint ?: expected
        try {
            val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height).apply {
                setByteBuffer("csd-0", ByteBuffer.wrap(sps))
                setByteBuffer("csd-1", ByteBuffer.wrap(pps))
                setInteger(MediaFormat.KEY_PRIORITY, 0)
            }
            val c = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
            codec = c // released by fail() if configuring throws
            if (Build.VERSION.SDK_INT >= 30) {
                val caps = runCatching { c.codecInfo.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC) }.getOrNull()
                if (caps?.isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency) == true) format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            }
            c.configure(format, s, null, 0)
            c.start()
        } catch (e: Exception) {
            log("the decoder could not start: ${e.message}")
            fail()
        }
    }

    private fun feed(p: VideoPacket) {
        val c = codec ?: return
        try {
            var index = -1
            // Make room by rendering what is ready, a few times, before dropping the frame.
            for (attempt in 0 until 4) {
                index = c.dequeueInputBuffer(INPUT_TIMEOUT_US)
                if (index >= 0) break
                drain()
            }
            if (index < 0) {
                // A lost frame breaks the references: start again from a key frame.
                if (gate.onRestart()) requestKeyframe()
                return
            }
            val buf = c.getInputBuffer(index) ?: return
            buf.clear()
            if (p.data.size > buf.capacity()) {
                c.queueInputBuffer(index, 0, 0, p.ptsUs, 0)
                if (gate.onRestart()) requestKeyframe()
                return
            }
            buf.put(p.data)
            c.queueInputBuffer(index, 0, p.data.size, p.ptsUs, if (p.key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
        } catch (e: Exception) {
            log("decoder error: ${e.message}")
            fail()
        }
    }

    private val info = MediaCodec.BufferInfo()

    private fun drain() {
        val c = codec ?: return
        try {
            while (true) {
                val index = c.dequeueOutputBuffer(info, 0)
                when {
                    index >= 0 -> {
                        val render = info.size > 0
                        c.releaseOutputBuffer(index, render)
                        if (render) onRendered(info.presentationTimeUs, System.nanoTime() / 1000)
                    }
                    index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> reportSize(c.outputFormat)
                    else -> return
                }
            }
        } catch (e: Exception) {
            log("decoder error: ${e.message}")
            fail()
        }
    }

    private fun reportSize(f: MediaFormat) {
        var w = f.getInteger(MediaFormat.KEY_WIDTH)
        var h = f.getInteger(MediaFormat.KEY_HEIGHT)
        // The visible part when the decoder pads (crop keys, inclusive).
        if (f.containsKey(KEY_CROP_RIGHT) && f.containsKey(KEY_CROP_LEFT)) w = f.getInteger(KEY_CROP_RIGHT) - f.getInteger(KEY_CROP_LEFT) + 1
        if (f.containsKey(KEY_CROP_BOTTOM) && f.containsKey(KEY_CROP_TOP)) h = f.getInteger(KEY_CROP_BOTTOM) - f.getInteger(KEY_CROP_TOP) + 1
        val size = PxSize(w, h)
        expected = size
        if (size != lastSize) {
            lastSize = size
            onVideoSize(size)
        }
    }

    private fun dropBacklog() {
        var dropped = 0
        val keep = ArrayList<Item>()
        while (true) {
            val item = queue.poll() ?: break
            // Surface changes and parameter sets are never dropped.
            if (item.surfaceChange || item.packet?.config == true) keep += item else dropped++
        }
        keep.forEach { queue.offer(it) }
        log("viewer fell behind: dropped $dropped packets, waiting for a key frame")
        if (gate.onRestart()) requestKeyframe()
    }

    private fun fail() {
        releaseCodec()
        if (gate.onDecoderError()) requestKeyframe()
    }

    private fun releaseCodec() {
        codec?.let { c ->
            runCatching { c.stop() }
            runCatching { c.release() }
        }
        codec = null
    }

    companion object {
        private const val INPUT_TIMEOUT_US = 10_000L
        private const val KEY_CROP_LEFT = "crop-left"
        private const val KEY_CROP_RIGHT = "crop-right"
        private const val KEY_CROP_TOP = "crop-top"
        private const val KEY_CROP_BOTTOM = "crop-bottom"
    }
}
