package dev.axihub.screen

import java.io.ByteArrayOutputStream

/**
 * H.264 Annex B byte streams: NAL units separated by start codes (00 00 01 or 00 00 00 01).
 * Android's AVC encoders write Annex B; [toAnnexB] also accepts length-prefixed (AVCC) data, in
 * case a vendor encoder does not. Pure, so the source and the viewer share it and it is tested.
 */
object AnnexB {
    const val NAL_SLICE = 1
    const val NAL_IDR = 5
    const val NAL_SEI = 6
    const val NAL_SPS = 7
    const val NAL_PPS = 8
    const val NAL_AUD = 9

    private val START_CODE = byteArrayOf(0, 0, 0, 1)

    /** One NAL unit: [start] is where its start code begins, [payload] its header byte, [end] exclusive. */
    data class Nal(val type: Int, val start: Int, val payload: Int, val end: Int) {
        val payloadSize get() = end - payload
    }

    /** The NAL units of [data], in order. Bytes before the first start code are ignored. */
    fun units(data: ByteArray): List<Nal> {
        val out = ArrayList<Nal>(4)
        var i = 0
        var current = -1 // payload offset of the unit being read
        var currentStart = -1
        val n = data.size
        while (i + 2 < n) {
            if (data[i].toInt() == 0 && data[i + 1].toInt() == 0 && data[i + 2].toInt() == 1) {
                // A four-byte start code begins one zero earlier (never inside the previous header).
                val codeStart = if (i > 0 && data[i - 1].toInt() == 0 && i - 1 > current) i - 1 else i
                if (current >= 0) out += Nal(type(data, current), currentStart, current, codeStart)
                currentStart = codeStart
                current = i + 3
                i += 3
            } else {
                i++
            }
        }
        if (current in 0 until n) out += Nal(type(data, current), currentStart, current, n)
        return out
    }

    private fun type(data: ByteArray, payload: Int) = if (payload < data.size) data[payload].toInt() and 0x1F else -1

    fun startsWithStartCode(data: ByteArray): Boolean =
        (data.size >= 3 && data[0].toInt() == 0 && data[1].toInt() == 0 && data[2].toInt() == 1) ||
            (data.size >= 4 && data[0].toInt() == 0 && data[1].toInt() == 0 && data[2].toInt() == 0 && data[3].toInt() == 1)

    /** True when every unit is a parameter set or carries no picture (SPS, PPS, SEI, AUD) and SPS and PPS are both there. */
    fun isConfig(units: List<Nal>): Boolean =
        units.any { it.type == NAL_SPS } && units.any { it.type == NAL_PPS } &&
            units.all { it.type == NAL_SPS || it.type == NAL_PPS || it.type == NAL_SEI || it.type == NAL_AUD }

    fun hasIdr(units: List<Nal>) = units.any { it.type == NAL_IDR }

    /** The SPS and PPS units of [data] with four-byte start codes, or null when either is missing. */
    fun parameterSets(data: ByteArray, units: List<Nal> = units(data)): ByteArray? {
        val sets = units.filter { it.type == NAL_SPS || it.type == NAL_PPS }
        if (sets.none { it.type == NAL_SPS } || sets.none { it.type == NAL_PPS }) return null
        return join(data, sets)
    }

    /** [data] without its SPS, PPS and AUD units; the same array when it has none. */
    fun withoutParameterSets(data: ByteArray, units: List<Nal> = units(data)): ByteArray {
        val keep = units.filter { it.type != NAL_SPS && it.type != NAL_PPS && it.type != NAL_AUD }
        return if (keep.size == units.size) data else join(data, keep)
    }

    /** The first SPS and first PPS of a config packet, each with its start code (csd-0 and csd-1 of a decoder). */
    fun spsPps(config: ByteArray): Pair<ByteArray, ByteArray>? {
        val units = units(config)
        val sps = units.firstOrNull { it.type == NAL_SPS } ?: return null
        val pps = units.firstOrNull { it.type == NAL_PPS } ?: return null
        return join(config, listOf(sps)) to join(config, listOf(pps))
    }

    private fun join(data: ByteArray, units: List<Nal>): ByteArray {
        val out = ByteArrayOutputStream(units.sumOf { it.payloadSize + 4 })
        for (u in units) {
            out.write(START_CODE)
            out.write(data, u.payload, u.payloadSize)
        }
        return out.toByteArray()
    }

    /**
     * [data] as Annex B: unchanged when it already starts with a start code; converted when it is a
     * consistent run of 4-byte big-endian length prefixes (AVCC); null when it is neither.
     */
    fun toAnnexB(data: ByteArray): ByteArray? {
        if (startsWithStartCode(data)) return data
        val out = ByteArrayOutputStream(data.size + 16)
        var i = 0
        while (i < data.size) {
            if (i + 4 > data.size) return null
            val len = ((data[i].toInt() and 0xFF) shl 24) or ((data[i + 1].toInt() and 0xFF) shl 16) or
                ((data[i + 2].toInt() and 0xFF) shl 8) or (data[i + 3].toInt() and 0xFF)
            if (len <= 0 || i + 4 + len > data.size) return null
            out.write(START_CODE)
            out.write(data, i + 4, len)
            i += 4 + len
        }
        return if (out.size() == 0) null else out.toByteArray()
    }
}

/** One packet in the contract's form (`video(session_id, config, key, pts_us, data)`). */
class VideoPacket(val config: Boolean, val key: Boolean, val ptsUs: Long, val data: ByteArray) {
    override fun toString() = "VideoPacket(config=$config, key=$key, pts=$ptsUs, ${data.size} bytes)"
}

/**
 * Turns an encoder's output buffers into the contract's packets:
 *
 * - SPS and PPS travel alone in a `config` packet, whether the encoder hands them over as a
 *   codec-config buffer, in its output format (csd-0, csd-1), or inline before an IDR frame;
 *   inline parameter sets are cut out of the frame.
 * - The config packet is sent again right before every key frame (a few dozen bytes), so a viewer
 *   that joins, or that dropped frames and asked for a key frame, can always start decoding.
 * - `key` is set for IDR frames, from the encoder's flag or from the NAL types.
 *
 * Not thread-safe: one encoder thread feeds it.
 */
class VideoPacketizer {
    /** The parameter sets in effect, with start codes. */
    var config: ByteArray? = null
        private set

    private var lastWasConfig = false

    /** A codec-config buffer, or csd-0 and csd-1 from the output format joined. */
    fun configBuffer(data: ByteArray, ptsUs: Long): List<VideoPacket> {
        val annexB = AnnexB.toAnnexB(data) ?: return emptyList()
        val sets = AnnexB.parameterSets(annexB) ?: return emptyList()
        if (config?.contentEquals(sets) == true) return emptyList()
        config = sets
        lastWasConfig = true
        return listOf(VideoPacket(config = true, key = false, ptsUs = ptsUs, data = sets))
    }

    /** A frame buffer. [keyFlag] is the encoder's key-frame flag. */
    fun frame(data: ByteArray, keyFlag: Boolean, ptsUs: Long): List<VideoPacket> {
        val annexB = AnnexB.toAnnexB(data) ?: return emptyList()
        val units = AnnexB.units(annexB)
        if (units.isEmpty()) return emptyList()
        val out = ArrayList<VideoPacket>(2)
        // Some encoders put SPS and PPS before each IDR frame instead of a config buffer.
        AnnexB.parameterSets(annexB, units)?.let { sets ->
            if (config?.contentEquals(sets) != true) {
                config = sets
                out += VideoPacket(config = true, key = false, ptsUs = ptsUs, data = sets)
                lastWasConfig = true
            }
        }
        val picture = AnnexB.withoutParameterSets(annexB, units)
        val pictureUnits = if (picture === annexB) units else AnnexB.units(picture)
        if (pictureUnits.isEmpty() || AnnexB.isConfig(pictureUnits)) return out
        val key = keyFlag || AnnexB.hasIdr(pictureUnits)
        if (key && !lastWasConfig) config?.let { out += VideoPacket(config = true, key = false, ptsUs = ptsUs, data = it) }
        out += VideoPacket(config = false, key = key, ptsUs = ptsUs, data = picture)
        lastWasConfig = false
        return out
    }

    /** A new encoder starts: its parameter sets will be sent again even when they are equal. */
    fun reset() {
        config = null
        lastWasConfig = false
    }
}
