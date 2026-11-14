package dev.axihub.hub

import android.os.SystemClock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * Notices when the system stopped this process from running.
 *
 * On 2026-11-13 ColorOS froze the test app (cgroup freezer) in the background, with its
 * foreground service running and the screen on; a frozen hub neither announces itself nor
 * answers. The heartbeat ticks every few seconds and compares two clocks:
 * - `uptimeMillis` stops while the CPU sleeps, but runs while the process is frozen;
 * - `elapsedRealtime` runs in both cases.
 * A late tick with a large uptime gap means the device was awake and this app was not running:
 * the system froze it. A large gap in real time only means the device slept, which is normal.
 */
class Heartbeat(
    private val scope: CoroutineScope,
    private val onFreeze: (FreezeReport) -> Unit,
    private val onSleep: (Long) -> Unit,
) {
    private var job: Job? = null

    fun start() {
        if (job?.isActive == true) return
        job = scope.launch {
            var lastUp = SystemClock.uptimeMillis()
            var lastReal = SystemClock.elapsedRealtime()
            while (isActive) {
                delay(INTERVAL_MS)
                val up = SystemClock.uptimeMillis()
                val real = SystemClock.elapsedRealtime()
                when (val gap = classify(INTERVAL_MS, up - lastUp, real - lastReal)) {
                    is Gap.Frozen -> onFreeze(FreezeReport(System.currentTimeMillis(), gap.ms))
                    is Gap.Asleep -> onSleep(gap.ms)
                    Gap.None -> Unit
                }
                lastUp = up
                lastReal = real
            }
        }
    }

    fun stop() {
        job?.cancel()
        job = null
    }

    sealed interface Gap {
        data object None : Gap
        data class Frozen(val ms: Long) : Gap
        data class Asleep(val ms: Long) : Gap
    }

    companion object {
        const val INTERVAL_MS = 5_000L
        /** A late tick shorter than this is ordinary scheduling noise. */
        const val TOLERANCE_MS = 10_000L

        fun classify(intervalMs: Long, uptimeGapMs: Long, realtimeGapMs: Long): Gap = when {
            uptimeGapMs > intervalMs + TOLERANCE_MS -> Gap.Frozen(uptimeGapMs - intervalMs)
            realtimeGapMs > intervalMs + TOLERANCE_MS -> Gap.Asleep(realtimeGapMs - intervalMs)
            else -> Gap.None
        }
    }
}
