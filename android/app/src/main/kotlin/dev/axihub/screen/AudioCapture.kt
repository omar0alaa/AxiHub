package dev.axihub.screen

import android.Manifest
import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.AudioTimestamp
import android.media.MediaCodec
import android.media.MediaCodecList
import android.media.MediaFormat
import android.media.projection.MediaProjection
import androidx.core.content.ContextCompat

/**
 * The device's sound for a screen session: AudioPlaybackCapture (Android 10+) into MediaCodec's
 * Opus encoder, 48 kHz stereo, 20 ms packets, out to [onPacket].
 *
 * Only what other apps allow to be captured is heard: players with usage media, game or unknown
 * and capture policy "all" (the default for apps targeting Android 10+). Calls, notifications,
 * alarms and apps that opt out are not captured; the device keeps playing its sound itself.
 * Anything missing (permission, encoder, a refused AudioRecord) makes [start] throw, and the
 * session goes on without sound.
 */
class AudioCapture(
    private val projection: MediaProjection,
    private val onPacket: (ptsUs: Long, data: ByteArray) -> Unit,
    private val onError: (Throwable) -> Unit,
) {
    private var record: AudioRecord? = null
    private var codec: MediaCodec? = null
    private var thread: Thread? = null
    @Volatile private var running = false

    @SuppressLint("MissingPermission") // checked by unavailableReason() before a session offers sound
    fun start() {
        val format = AudioFormat.Builder()
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setSampleRate(Opus.SAMPLE_RATE)
            .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
            .build()
        val capture = AudioPlaybackCaptureConfiguration.Builder(projection)
            .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
            .addMatchingUsage(AudioAttributes.USAGE_GAME)
            .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
            .build()
        val minBuffer = AudioRecord.getMinBufferSize(Opus.SAMPLE_RATE, AudioFormat.CHANNEL_IN_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        val r = AudioRecord.Builder()
            .setAudioFormat(format)
            .setBufferSizeInBytes(maxOf(minBuffer, Opus.pcmBytes(Opus.FRAME_SAMPLES) * 4))
            .setAudioPlaybackCaptureConfig(capture)
            .build()
        if (r.state != AudioRecord.STATE_INITIALIZED) {
            r.release()
            error("the system refused the sound capture")
        }
        val c = try {
            val f = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, Opus.SAMPLE_RATE, Opus.CHANNELS).apply {
                setInteger(MediaFormat.KEY_BIT_RATE, Opus.BITRATE)
            }
            MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS).also { it.configure(f, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE) }
        } catch (e: Exception) {
            r.release()
            throw IllegalStateException("no Opus encoder: ${e.message}", e)
        }
        record = r
        codec = c
        c.start()
        r.startRecording()
        running = true
        thread = Thread({ loop(r, c) }, "axihub-screen-audio").apply { start() }
    }

    private fun loop(r: AudioRecord, c: MediaCodec) {
        val chunk = ByteArray(Opus.pcmBytes(Opus.FRAME_SAMPLES))
        val info = MediaCodec.BufferInfo()
        val stamp = AudioTimestamp()
        var samples = 0L
        var basePtsUs = -1L
        try {
            while (running) {
                val read = r.read(chunk, 0, chunk.size)
                if (read <= 0) {
                    if (read < 0) error("sound capture read failed ($read)")
                    continue
                }
                if (basePtsUs < 0) {
                    // On the monotonic clock, like the video's frame times.
                    basePtsUs = if (r.getTimestamp(stamp, AudioTimestamp.TIMEBASE_MONOTONIC) == AudioRecord.SUCCESS) {
                        stamp.nanoTime / 1000 - Opus.samplesToUs(stamp.framePosition)
                    } else {
                        System.nanoTime() / 1000
                    }
                }
                val ptsUs = basePtsUs + Opus.samplesToUs(samples)
                samples += read / (Opus.CHANNELS * 2)
                val inIndex = c.dequeueInputBuffer(INPUT_TIMEOUT_US)
                if (inIndex >= 0) {
                    val buf = c.getInputBuffer(inIndex)!!
                    buf.clear()
                    val n = minOf(read, buf.remaining())
                    buf.put(chunk, 0, n)
                    c.queueInputBuffer(inIndex, 0, n, ptsUs, 0)
                }
                // Drain what is ready.
                while (true) {
                    val outIndex = c.dequeueOutputBuffer(info, 0)
                    if (outIndex < 0) break
                    val out = c.getOutputBuffer(outIndex)
                    // The codec-config buffer (OpusHead and delays) is not a packet.
                    if (out != null && info.size > 0 && info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0) {
                        out.position(info.offset)
                        out.limit(info.offset + info.size)
                        val data = ByteArray(info.size).also { out.get(it) }
                        onPacket(info.presentationTimeUs, data)
                    }
                    c.releaseOutputBuffer(outIndex, false)
                }
            }
        } catch (e: Exception) {
            if (running) onError(e)
        }
    }

    fun stop() {
        running = false
        runCatching { record?.stop() } // unblocks read()
        thread?.join(500)
        thread = null
        runCatching { codec?.stop() }
        runCatching { codec?.release() }
        codec = null
        runCatching { record?.release() }
        record = null
    }

    companion object {
        private const val INPUT_TIMEOUT_US = 10_000L

        /** Null when sound can be captured here, else why not (said in the log and the session). */
        fun unavailableReason(context: Context): String? {
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                return "the microphone permission (needed to capture other apps' sound) is not granted"
            }
            if (!hasOpusEncoder()) return "this device has no Opus encoder"
            return null
        }

        fun hasOpusEncoder(): Boolean = runCatching {
            val f = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, Opus.SAMPLE_RATE, Opus.CHANNELS)
            MediaCodecList(MediaCodecList.REGULAR_CODECS).findEncoderForFormat(f) != null
        }.getOrDefault(false)

        fun hasOpusDecoder(): Boolean = runCatching {
            val f = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, Opus.SAMPLE_RATE, Opus.CHANNELS)
            MediaCodecList(MediaCodecList.REGULAR_CODECS).findDecoderForFormat(f) != null
        }.getOrDefault(false)
    }
}
