package dev.axihub.screen

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Opus at 48 kHz stereo, as the contract carries it: bare Opus packets, no container. Android's
 * Opus encoder (MediaCodec "audio/opus", Codec2 software, Android 10 and later) hands out a
 * codec-config buffer first (OpusHead and its delays), which is not a packet and is not sent;
 * the decoder on the other side needs that information as csd-0..2, which [decoderCsd] rebuilds
 * for the fixed format. Pure.
 */
object Opus {
    const val SAMPLE_RATE = 48_000
    const val CHANNELS = 2
    /** 20 ms frames: the encoder's default. */
    const val FRAME_SAMPLES = 960
    /** libopus's usual encoder delay at 48 kHz. */
    const val PRE_SKIP_SAMPLES = 312
    /** RFC 7845's recommended seek pre-roll. */
    const val SEEK_PREROLL_NS = 80_000_000L
    const val BITRATE = 128_000

    /** The 19-byte OpusHead (RFC 7845, 5.1) for mapping family 0. */
    fun head(channels: Int = CHANNELS, preSkip: Int = PRE_SKIP_SAMPLES, inputRate: Int = SAMPLE_RATE): ByteArray =
        ByteBuffer.allocate(19).order(ByteOrder.LITTLE_ENDIAN).apply {
            put("OpusHead".toByteArray(Charsets.US_ASCII))
            put(1) // version
            put(channels.toByte())
            putShort(preSkip.toShort())
            putInt(inputRate)
            putShort(0) // output gain
            put(0) // channel mapping family 0: mono or stereo
        }.array()

    /**
     * csd-0 (OpusHead), csd-1 (pre-skip in nanoseconds) and csd-2 (seek pre-roll in nanoseconds),
     * as MediaCodec's Opus decoder wants them: the two delays as 64-bit values in native order.
     */
    fun decoderCsd(order: ByteOrder = ByteOrder.nativeOrder()): List<ByteArray> {
        val preSkipNs = PRE_SKIP_SAMPLES * 1_000_000_000L / SAMPLE_RATE
        fun long(v: Long) = ByteBuffer.allocate(8).order(order).putLong(v).array()
        return listOf(head(), long(preSkipNs), long(SEEK_PREROLL_NS))
    }

    /** Microseconds of [samples] per channel at 48 kHz. */
    fun samplesToUs(samples: Long) = samples * 1_000_000L / SAMPLE_RATE

    /** Bytes of 16-bit PCM for [samples] per channel. */
    fun pcmBytes(samples: Int) = samples * CHANNELS * 2
}
