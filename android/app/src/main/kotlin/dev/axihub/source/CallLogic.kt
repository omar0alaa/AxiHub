package dev.axihub.source

import dev.axihub.core.CallDirection
import dev.axihub.core.CallKind
import dev.axihub.core.CallState
import dev.axihub.core.PostedCall
import dev.axihub.core.PostedCallRecord

/*
 * The calls source's logic, free of Android classes (JVM tests): the phone's coarse call state
 * turned into the contract's list of calls, and call log rows into records.
 */

/** `TelephonyManager.CALL_STATE_*`: all a normal app is told about calls. */
enum class LineState { IDLE, RINGING, OFFHOOK }

/**
 * The calls in progress, from what Android tells an app that is not the dialler: idle, ringing,
 * or off the hook, with the number when READ_CALL_LOG is granted. That is coarse, and this
 * machine says only what it can know:
 * - idle to ringing: an incoming call, ringing;
 * - ringing to off-hook: that call answered (active, connected now); a call already active is
 *   then held (call waiting answered);
 * - idle to off-hook: an outgoing call. Android does not say when the other side answers, so it
 *   is reported active from the moment it was placed (its duration includes the ringing);
 * - off-hook to ringing: a second call waiting;
 * - to idle: every call ended.
 * Dialling vs active, and which call is held after a swap, need the precise call state, which
 * only the dialler and the system get.
 */
class CallMachine(private val clock: () -> Long = System::currentTimeMillis) {
    data class Call(
        val id: String,
        val state: CallState,
        val direction: CallDirection,
        val number: String?,
        val contactName: String?,
        val startedAt: Long,
        val connectedAt: Long?,
        val sim: UInt?,
    )

    private var calls = listOf<Call>()
    private var counter = 0
    private var line = LineState.IDLE

    /** A number this phone was just asked to dial: the next outgoing call is that one. */
    private var pendingDial: Pair<String, Long>? = null

    val current: List<Call> get() = calls

    fun dialing(number: String) {
        pendingDial = number to clock()
    }

    /**
     * The line changed (or the same state came again with the number, as Android sends it twice).
     * Returns the new list when it changed, else null.
     */
    fun onState(state: LineState, number: String?, contactName: String?, sim: UInt?): List<Call>? {
        val now = clock()
        val before = calls
        val num = number?.trim()?.takeIf { it.isNotEmpty() }
        when (state) {
            LineState.IDLE -> calls = emptyList()
            LineState.RINGING -> {
                val ringing = calls.firstOrNull { it.state == CallState.RINGING }
                calls = if (ringing == null) {
                    calls + Call(newId(now), CallState.RINGING, CallDirection.INCOMING, num, contactName, now, null, sim)
                } else {
                    calls.map { if (it.id == ringing.id && it.number == null && num != null) it.copy(number = num, contactName = contactName ?: it.contactName) else it }
                }
            }
            LineState.OFFHOOK -> {
                val ringing = calls.firstOrNull { it.state == CallState.RINGING }
                calls = when {
                    ringing != null -> calls.map {
                        when {
                            it.id == ringing.id -> it.copy(state = CallState.ACTIVE, connectedAt = now)
                            it.state == CallState.ACTIVE -> it.copy(state = CallState.HELD)
                            else -> it
                        }
                    }
                    calls.isEmpty() -> {
                        val dial = pendingDial?.takeIf { now - it.second < DIAL_MATCH_MS }?.first
                        pendingDial = null
                        listOf(Call(newId(now), CallState.ACTIVE, CallDirection.OUTGOING, num ?: dial, contactName, now, now, sim))
                    }
                    // Off-hook again with the number: fill it in where it was missing.
                    num != null -> calls.map { if (it.number == null && it.direction == CallDirection.OUTGOING) it.copy(number = num, contactName = contactName ?: it.contactName) else it }
                    else -> calls
                }
            }
        }
        line = state
        return if (calls != before) calls else null
    }

    fun findRinging(): Call? = calls.firstOrNull { it.state == CallState.RINGING }
    fun findActive(): Call? = calls.firstOrNull { it.state == CallState.ACTIVE }

    private fun newId(now: Long) = "c${now}-${++counter}"

    companion object {
        /** A call that goes off-hook within this time of a dial request is that request's call. */
        const val DIAL_MATCH_MS = 20_000L

        fun posted(c: Call, muted: Boolean?): PostedCall = PostedCall(
            id = c.id, state = c.state, direction = c.direction, number = c.number, contactName = c.contactName,
            startedAt = c.startedAt.toULong(), connectedAt = c.connectedAt?.toULong(), sim = c.sim,
            // Muting is reported only while a call is connected.
            muted = if (c.state == CallState.ACTIVE) muted else null,
        )
    }
}

/** One row of the phone's call log (`CallLog.Calls`), as read. */
data class CallLogRow(
    val id: Long,
    val number: String?,
    val cachedName: String?,
    /** `CallLog.Calls.TYPE`: 1 incoming, 2 outgoing, 3 missed, 4 voicemail, 5 rejected, 6 blocked, 7 answered elsewhere. */
    val type: Int,
    val date: Long,
    val durationS: Long,
    val subId: Int?,
    /** `PRESENTATION_ALLOWED` (1), else the number is hidden. */
    val presentation: Int = 1,
)

object CallLogMapping {
    fun id(rowId: Long) = "l$rowId"

    /** The contract's record, or null for what is not a call to show (voicemail entries). */
    fun record(row: CallLogRow, contactName: String?, slot: (Int?) -> UInt?): PostedCallRecord? {
        val kind = when (row.type) {
            1, 7 -> CallKind.INCOMING
            2 -> CallKind.OUTGOING
            3 -> CallKind.MISSED
            5, 6 -> CallKind.DECLINED
            else -> return null
        }
        val number = row.number?.trim()?.takeIf { it.isNotEmpty() && row.presentation == 1 && !it.startsWith("-") }
        return PostedCallRecord(
            id = id(row.id),
            number = number,
            contactName = contactName ?: row.cachedName?.takeIf { it.isNotBlank() },
            kind = kind,
            time = row.date.coerceAtLeast(0).toULong(),
            durationS = if (kind == CallKind.MISSED || kind == CallKind.DECLINED) 0u else row.durationS.coerceIn(0, UInt.MAX_VALUE.toLong()).toUInt(),
            sim = slot(row.subId),
        )
    }
}
