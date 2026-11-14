package dev.axihub.worker

import android.content.ClipData
import android.content.IOnPrimaryClipChangedListener
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/**
 * Watches the clipboard from the shell worker. The system calls the registered listener on
 * every change (about 30 ms after a copy on the tablet, a few ms on the phone, in spike S4); if
 * the listener cannot be registered, the watcher polls the clip's timestamp instead. While
 * listening it also checks every [auditMs] for a change the listener did not report, so a system
 * that filters listener callbacks still gets its copies through (and the log says so).
 */
class ClipWatcher(
    private val sink: (JSONObject) -> Unit,
    private val diag: (String) -> Unit,
) {
    val api: ClipboardApi = ClipboardApi.create()

    @Volatile var mode = "stopped"
        private set
    @Volatile var events = 0
        private set

    private val reader = Executors.newSingleThreadExecutor { r -> Thread(r, "clip-reader") }
    private val timer = Executors.newSingleThreadScheduledExecutor { r -> Thread(r, "clip-poll") }
    private var seq = 0
    @Volatile private var lastTs = Long.MIN_VALUE
    @Volatile private var lastFingerprint = ""
    private var errors = 0

    private val listener = object : IOnPrimaryClipChangedListener.Stub() {
        override fun dispatchPrimaryClipChanged() = onChange("listener")
    }

    fun start(forcePoll: Boolean, pollMs: Long = 250, auditMs: Long = 2000) {
        // The clip present at start is not a change.
        runCatching {
            val ts = api.getPrimaryClipDescription()?.timestamp
            lastTs = ts ?: Long.MIN_VALUE
            if (ts != null && ts <= 0L) lastFingerprint = fingerprint(api.getPrimaryClip())
        }.onFailure { diag("reading the clip description at start failed: $it") }
        if (!forcePoll) {
            runCatching { api.addListener(listener); mode = "listener" }
                .onFailure { diag("registering the clipboard listener failed, polling instead: $it") }
        }
        if (mode != "listener") {
            mode = "poll"
            timer.scheduleWithFixedDelay({ poll("poll") }, pollMs, pollMs, TimeUnit.MILLISECONDS)
        } else if (auditMs > 0) {
            timer.scheduleWithFixedDelay({ poll("missed") }, auditMs, auditMs, TimeUnit.MILLISECONDS)
        }
    }

    fun stop() {
        api.removeListener(listener)
        timer.shutdownNow()
        reader.shutdownNow()
        mode = "stopped"
    }

    private fun poll(via: String) {
        try {
            // The description alone does not count as a read (no "pasted" toast).
            val ts = api.getPrimaryClipDescription()?.timestamp ?: return
            if (ts <= 0L) {
                if (fingerprint(api.getPrimaryClip()) != lastFingerprint) onChange(via)
                return
            }
            if (ts == lastTs) return
            // The audit only reports a change the listener had 1.5 s to report and did not.
            if (via == "missed" && System.currentTimeMillis() - ts < 1500) return
            onChange(via)
        } catch (t: Throwable) {
            if (++errors <= 5) diag("polling the clipboard failed: $t")
        }
    }

    private fun fingerprint(clip: ClipData?): String {
        if (clip == null || clip.itemCount == 0) return "empty"
        val item = clip.getItemAt(0)
        return "${clip.description.timestamp}|${clip.itemCount}|${item.text?.hashCode()}|${item.uri}"
    }

    private fun onChange(via: String) {
        val detectTs = System.currentTimeMillis()
        reader.execute {
            val ev = JSONObject().put("type", "clip").put("via", via).put("detectTs", detectTs)
            try {
                val clip = api.getPrimaryClip()
                ClipDescriber.describe(clip, ev)
                val ts = ev.optLong("clipTs", 0L)
                val fp = fingerprint(clip)
                // The listener and the audit can both see one change: report it once.
                if (ts > 0L && ts == lastTs) return@execute
                if (ts <= 0L && via != "listener" && fp == lastFingerprint) return@execute
                lastTs = ts
                lastFingerprint = fp
                api.getPrimaryClipSource()?.let { ev.put("source", it) }
            } catch (t: Throwable) {
                ev.put("type", "error").put("error", t.toString())
            }
            ev.put("seq", ++seq)
            events++
            sink(ev)
        }
    }
}
