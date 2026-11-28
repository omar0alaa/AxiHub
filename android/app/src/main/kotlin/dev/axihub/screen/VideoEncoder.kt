package dev.axihub.screen

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Bundle
import android.view.Surface
import java.nio.ByteBuffer

/**
 * One H.264 encoder at one size, fed by a Surface (the virtual display draws into it), drained on
 * its own thread into [VideoPacketizer] and out to [onPacket]. A size change makes a new encoder.
 *
 * Settings, all for a live picture rather than a file:
 * - no B-frames, realtime priority, a key frame every [KEY_INTERVAL_S] s and otherwise on request;
 * - `repeat-previous-frame-after`: a surface encoder gets no input while the screen does not
 *   change, so it would emit nothing, and a viewer that joins or asks for a key frame would wait
 *   for the next change. The framework resubmits the last frame after [REPEAT_AFTER_US];
 * - `max-fps-to-encoder` drops surface frames above the frame-rate cap in the framework
 *   (GraphicBufferSource), before the encoder, on every device from Android 10.
 */
class VideoEncoder(
    val size: PxSize,
    private var bitrate: Int,
    private val maxFps: Int,
    private val onPacket: (VideoPacket) -> Unit,
    private val onError: (Throwable) -> Unit,
) {
    private var codec: MediaCodec? = null
    private var thread: Thread? = null
    @Volatile private var running = false
    private val packetizer = VideoPacketizer()

    /** The input surface, valid after [prepare]. */
    var surface: Surface? = null
        private set

    /** Configures the encoder; throws when it refuses this size or format. */
    fun prepare(): Surface {
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, bitrate)
            setInteger(MediaFormat.KEY_FRAME_RATE, maxFps)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, KEY_INTERVAL_S)
            setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, REPEAT_AFTER_US)
            setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, maxFps.toFloat())
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
        }
        val c = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        try {
            c.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            surface = c.createInputSurface()
        } catch (e: Exception) {
            c.release()
            throw e
        }
        codec = c
        return surface!!
    }

    /** The codec's name, for the log. */
    fun describe(): String = codec?.name ?: "not prepared"

    fun start() {
        val c = codec ?: error("prepare() first")
        packetizer.reset()
        c.start()
        running = true
        thread = Thread({ drain(c) }, "axihub-screen-encoder").apply { start() }
    }

    private fun drain(c: MediaCodec) {
        val info = MediaCodec.BufferInfo()
        try {
            while (running) {
                val index = c.dequeueOutputBuffer(info, DEQUEUE_TIMEOUT_US)
                when {
                    index >= 0 -> {
                        val buffer = c.getOutputBuffer(index)
                        if (buffer != null && info.size > 0) {
                            val bytes = copy(buffer, info)
                            val packets = if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                                packetizer.configBuffer(bytes, info.presentationTimeUs)
                            } else {
                                packetizer.frame(bytes, info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0, info.presentationTimeUs)
                            }
                            packets.forEach(onPacket)
                        }
                        c.releaseOutputBuffer(index, false)
                        if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
                    }
                    index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                        // Some encoders hand the parameter sets over only here (csd-0 SPS, csd-1 PPS).
                        val f = c.outputFormat
                        val sps = f.getByteBuffer("csd-0")
                        val pps = f.getByteBuffer("csd-1")
                        if (sps != null && pps != null) {
                            packetizer.configBuffer(toBytes(sps) + toBytes(pps), 0).forEach(onPacket)
                        }
                    }
                }
            }
        } catch (e: Exception) {
            if (running) onError(e)
        }
    }

    /** The next frame becomes a key frame (preceded by the config packet). */
    fun requestKeyframe() {
        runCatching { codec?.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }) }
    }

    /** Changes the target bitrate while running. */
    fun setBitrate(bps: Int) {
        bitrate = bps
        runCatching { codec?.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, bps) }) }
    }

    /** Stops draining, then releases the codec and its surface. Safe to call more than once. */
    fun release() {
        running = false
        thread?.let { t ->
            t.join(JOIN_TIMEOUT_MS)
        }
        thread = null
        codec?.let { c ->
            runCatching { c.stop() }
            runCatching { c.release() }
        }
        codec = null
        surface?.release()
        surface = null
    }

    private fun copy(buffer: ByteBuffer, info: MediaCodec.BufferInfo): ByteArray {
        buffer.position(info.offset)
        buffer.limit(info.offset + info.size)
        return ByteArray(info.size).also { buffer.get(it) }
    }

    private fun toBytes(b: ByteBuffer): ByteArray {
        val d = b.duplicate()
        d.rewind()
        return ByteArray(d.remaining()).also { d.get(it) }
    }

    companion object {
        const val KEY_INTERVAL_S = 10
        const val REPEAT_AFTER_US = 100_000L
        private const val DEQUEUE_TIMEOUT_US = 100_000L
        private const val JOIN_TIMEOUT_MS = 500L
    }
}
