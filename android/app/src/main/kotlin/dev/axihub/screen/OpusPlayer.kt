package dev.axihub.screen

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.media.MediaCodec
import android.media.MediaFormat
import java.nio.ByteBuffer
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

/**
 * Plays a session's Opus packets (48 kHz stereo) through MediaCodec's Opus decoder and a
 * low-latency AudioTrack, on its own thread. Packets beyond [MAX_QUEUE] waiting (about 200 ms)
 * are dropped from the front, so sound never lags the picture by more than that. Anything that
 * fails turns the sound off for the session, never the picture.
 */
class OpusPlayer(private val log: (String) -> Unit) {
    private class Packet(val ptsUs: Long, val data: ByteArray)

    private val queue = LinkedBlockingQueue<Packet>()
    @Volatile private var running = false
    private var thread: Thread? = null
    @Volatile var failed = false
        private set

    fun offer(ptsUs: Long, data: ByteArray) {
        if (failed) return
        if (!running) start()
        queue.offer(Packet(ptsUs, data))
        while (queue.size > MAX_QUEUE) queue.poll()
    }

    @Synchronized
    private fun start() {
        if (running) return
        running = true
        thread = Thread(::loop, "axihub-screen-sound").apply { start() }
    }

    private fun loop() {
        var codec: MediaCodec? = null
        var track: AudioTrack? = null
        try {
            val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, Opus.SAMPLE_RATE, Opus.CHANNELS)
            Opus.decoderCsd().forEachIndexed { i, b -> format.setByteBuffer("csd-$i", ByteBuffer.wrap(b)) }
            val c = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS)
            codec = c
            c.configure(format, null, null, 0)
            c.start()
            val minBuffer = AudioTrack.getMinBufferSize(Opus.SAMPLE_RATE, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
            val t = AudioTrack.Builder()
                .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_UNKNOWN).build())
                .setAudioFormat(
                    AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(Opus.SAMPLE_RATE)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build(),
                )
                .setBufferSizeInBytes(maxOf(minBuffer, Opus.pcmBytes(Opus.FRAME_SAMPLES) * 3))
                .setTransferMode(AudioTrack.MODE_STREAM)
                .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                .build()
            track = t
            t.play()
            val info = MediaCodec.BufferInfo()
            var pcm = ByteArray(Opus.pcmBytes(Opus.FRAME_SAMPLES) * 2)
            while (running) {
                val p = queue.poll(20, TimeUnit.MILLISECONDS)
                if (p != null) {
                    val inIndex = c.dequeueInputBuffer(10_000)
                    if (inIndex >= 0) {
                        val buf = c.getInputBuffer(inIndex)!!
                        buf.clear()
                        if (p.data.size <= buf.capacity()) {
                            buf.put(p.data)
                            c.queueInputBuffer(inIndex, 0, p.data.size, p.ptsUs, 0)
                        } else {
                            c.queueInputBuffer(inIndex, 0, 0, p.ptsUs, 0)
                        }
                    }
                }
                while (true) {
                    val outIndex = c.dequeueOutputBuffer(info, 0)
                    if (outIndex < 0) break
                    val out = c.getOutputBuffer(outIndex)
                    if (out != null && info.size > 0) {
                        if (pcm.size < info.size) pcm = ByteArray(info.size)
                        out.position(info.offset)
                        out.get(pcm, 0, info.size)
                        t.write(pcm, 0, info.size)
                    }
                    c.releaseOutputBuffer(outIndex, false)
                }
            }
        } catch (e: Exception) {
            if (running) {
                failed = true
                log("sound playback stopped: ${e.message}")
            }
        } finally {
            runCatching { track?.stop() }
            runCatching { track?.release() }
            runCatching { codec?.stop() }
            runCatching { codec?.release() }
        }
    }

    fun stop() {
        running = false
        thread?.join(500)
        thread = null
        queue.clear()
    }

    companion object {
        /** 10 packets of 20 ms. */
        const val MAX_QUEUE = 10
    }
}
