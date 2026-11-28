package dev.axihub.source

import dev.axihub.core.PostedSms
import dev.axihub.core.SmsDirection
import dev.axihub.core.SmsKind
import dev.axihub.core.SmsStatus

/*
 * The SMS source's logic, kept free of Android classes so it runs in JVM tests: rows of the
 * phone's message store to the contract's PostedSms, the first import's cursor, deletions, and
 * the result of a send split into parts.
 */

/** One row of `content://sms`, as read. */
data class SmsRow(
    val id: Long,
    val threadId: Long,
    val address: String?,
    val body: String?,
    /** Milliseconds. */
    val date: Long,
    val read: Boolean,
    /** `Telephony.Sms.TYPE`: 1 inbox, 2 sent, 3 draft, 4 outbox, 5 failed, 6 queued. */
    val type: Int,
    val subId: Int?,
)

/** One MMS (`content://mms`) with its text part and the count of the other parts. */
data class MmsRow(
    val id: Long,
    val threadId: Long,
    val address: String?,
    val text: String?,
    /** Milliseconds (the provider stores seconds; the reader converts). */
    val date: Long,
    val read: Boolean,
    /** `Telephony.Mms.MESSAGE_BOX`: 1 inbox, 2 sent, 3 drafts, 4 outbox, 5 failed. */
    val box: Int,
    val subId: Int?,
    val attachments: Int,
)

object SmsMapping {
    /** SMS and MMS ids are separate counters on Android: the contract's id keeps them apart. */
    fun smsId(id: Long) = "s$id"
    fun mmsId(id: Long) = "m$id"

    /** The thread id the phone keeps for a conversation (SMS and MMS share it). */
    fun thread(threadId: Long) = threadId.toString()

    /**
     * The contract's message for a row, or null for what is not a message to show (a draft, a
     * row without a conversation). [slot] maps the row's subscription to a SIM slot, null when
     * the phone has one SIM.
     */
    fun fromSms(row: SmsRow, contactName: String?, slot: (Int?) -> UInt?): PostedSms? {
        val (direction, status) = when (row.type) {
            1 -> SmsDirection.INCOMING to SmsStatus.RECEIVED
            2 -> SmsDirection.OUTGOING to SmsStatus.SENT
            4, 6 -> SmsDirection.OUTGOING to SmsStatus.SENDING
            5 -> SmsDirection.OUTGOING to SmsStatus.FAILED
            else -> return null
        }
        if (row.threadId <= 0) return null
        return PostedSms(
            id = smsId(row.id),
            thread = thread(row.threadId),
            address = row.address?.trim().orEmpty(),
            contactName = contactName,
            direction = direction,
            body = row.body.orEmpty(),
            attachments = 0u,
            kind = SmsKind.SMS,
            time = row.date.coerceAtLeast(0).toULong(),
            // Your own messages count as read.
            read = row.read || direction == SmsDirection.OUTGOING,
            status = status,
            sim = slot(row.subId),
        )
    }

    fun fromMms(row: MmsRow, contactName: String?, slot: (Int?) -> UInt?): PostedSms? {
        val (direction, status) = when (row.box) {
            1 -> SmsDirection.INCOMING to SmsStatus.RECEIVED
            2 -> SmsDirection.OUTGOING to SmsStatus.SENT
            4 -> SmsDirection.OUTGOING to SmsStatus.SENDING
            5 -> SmsDirection.OUTGOING to SmsStatus.FAILED
            else -> return null
        }
        if (row.threadId <= 0) return null
        return PostedSms(
            id = mmsId(row.id),
            thread = thread(row.threadId),
            address = row.address?.trim().orEmpty(),
            contactName = contactName,
            direction = direction,
            body = row.text.orEmpty(),
            attachments = row.attachments.coerceAtLeast(0).toUInt(),
            kind = SmsKind.MMS,
            time = row.date.coerceAtLeast(0).toULong(),
            read = row.read || direction == SmsDirection.OUTGOING,
            status = status,
            sim = slot(row.subId),
        )
    }

    /**
     * The SIM slot of a subscription, as the contract counts it: only when the phone has more
     * than one SIM ([slots]: subscription id to slot index), otherwise null.
     */
    fun slot(subId: Int?, slots: Map<Int, Int>): UInt? {
        if (slots.size < 2 || subId == null) return null
        return slots[subId]?.takeIf { it >= 0 }?.toUInt()
    }

    /** Ids that were there at the last look and are gone now: deleted on the phone. */
    fun removed(previous: Set<String>, current: Set<String>): List<String> = (previous - current).sorted()

    /** Splits a list into the core's batches (at most [size] per call). */
    fun <T> batches(items: List<T>, size: Int = BATCH): List<List<T>> = items.chunked(size.coerceIn(1, BATCH))

    /** At most 500 messages per `sms_upsert` (contract). */
    const val BATCH = 500
}

/**
 * Where the first import of the phone's messages got to: it runs newest first, a page at a time,
 * SMS then MMS, and resumes from here after a restart. Stored as one string in the shell's
 * preferences.
 */
data class ImportCursor(
    /** "sms", then "mms", then "done". */
    val stage: String = SMS,
    /** The oldest message imported in this stage: its time and row id (the next page is older). */
    val beforeDate: Long? = null,
    val beforeId: Long? = null,
    /** How many messages were handed to the hub so far. */
    val count: Int = 0,
    /** The time of the oldest message imported, for "since March 2023". */
    val oldest: Long? = null,
) {
    val done: Boolean get() = stage == DONE

    /** The selection for the next page of this stage (newest first), with its arguments. */
    fun selection(dateColumn: String, idColumn: String, dateScale: Long = 1): Pair<String?, Array<String>?> {
        val d = beforeDate ?: return null to null
        val i = beforeId ?: return null to null
        val scaled = d / dateScale
        return "($dateColumn < ? OR ($dateColumn = ? AND $idColumn < ?))" to arrayOf(scaled.toString(), scaled.toString(), i.toString())
    }

    /** After a page of [rows] (date, id) newest first: where the next page starts, or the next stage when it was short. */
    fun after(rows: List<Pair<Long, Long>>, handed: Int, pageSize: Int): ImportCursor {
        val last = rows.lastOrNull()
        val oldestNow = listOfNotNull(oldest, rows.minOfOrNull { it.first }).minOrNull()
        if (last == null || rows.size < pageSize) {
            val next = if (stage == SMS) MMS else DONE
            return ImportCursor(next, null, null, count + handed, oldestNow)
        }
        return copy(beforeDate = last.first, beforeId = last.second, count = count + handed, oldest = oldestNow)
    }

    fun encode(): String = listOf(stage, beforeDate?.toString().orEmpty(), beforeId?.toString().orEmpty(), count.toString(), oldest?.toString().orEmpty()).joinToString("|")

    companion object {
        const val SMS = "sms"
        const val MMS = "mms"
        const val DONE = "done"

        fun decode(s: String): ImportCursor {
            val p = s.split('|')
            if (p.size < 4 || p[0] !in listOf(SMS, MMS, DONE)) return ImportCursor()
            return ImportCursor(p[0], p[1].toLongOrNull(), p[2].toLongOrNull(), p[3].toIntOrNull() ?: 0, p.getOrNull(4)?.toLongOrNull())
        }
    }
}

/**
 * A text being sent, possibly in several parts: Android reports each part's result separately.
 * Done when every part has answered; failed when any failed (the first reason wins).
 */
class SendParts(val requestId: String, val parts: Int) {
    private val results = arrayOfNulls<String>(parts)
    private var answered = 0

    /** A part's result: null error is success. Returns true once every part has answered. */
    @Synchronized
    fun answer(part: Int, error: String?): Boolean {
        if (part !in 0 until parts) return answered == parts
        if (results[part] == null) answered++
        results[part] = error ?: OK
        return answered == parts
    }

    @Synchronized
    fun error(): String? = results.firstOrNull { it != null && it != OK }

    companion object {
        private const val OK = "\u0000ok"

        /**
         * The phone's reason for a failed part, in the words the sink rewrites (spec/phase3.md 2.2):
         * `SmsManager.RESULT_ERROR_*` codes.
         */
        fun reason(resultCode: Int): String = when (resultCode) {
            1 -> "generic failure" // RESULT_ERROR_GENERIC_FAILURE
            2 -> "radio off" // RESULT_ERROR_RADIO_OFF
            3 -> "no PDU" // RESULT_ERROR_NULL_PDU
            4 -> "no service" // RESULT_ERROR_NO_SERVICE
            5 -> "limit exceeded" // RESULT_ERROR_LIMIT_EXCEEDED
            6 -> "the SMS service is not available" // RESULT_ERROR_FDN_CHECK_FAILURE
            7 -> "short code not allowed" // RESULT_ERROR_SHORT_CODE_NOT_ALLOWED
            8 -> "short code never allowed" // RESULT_ERROR_SHORT_CODE_NEVER_ALLOWED
            else -> "failed (code $resultCode)"
        }
    }
}
