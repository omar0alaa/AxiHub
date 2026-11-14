package dev.axihub.worker

import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import dev.axihub.AxiHubApp
import dev.axihub.BuildConfig
import dev.axihub.hub.HubService
import dev.axihub.sync.WorkerStatus
import org.json.JSONObject
import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.InetSocketAddress
import java.net.Socket
import kotlin.concurrent.thread

/**
 * The app's side of the shell worker ([WorkerMain]): connects to 127.0.0.1:47321 whenever a
 * worker is running, proves who it is with the handshake token, and hands each copy on. While
 * no worker runs it looks again now and then (and at once when the worker's wake broadcast
 * arrives), and the manual path (tile, share sheet) is what remains.
 *
 * Runs while the hub service runs. Contents are never logged: type and length only.
 */
class WorkerClient(
    private val token: () -> String,
    private val onStatus: (WorkerStatus) -> Unit,
    private val onClip: (content: ClipboardContent, sensitive: Boolean) -> Unit,
    private val log: (String) -> Unit,
) {
    @Volatile private var running = false
    @Volatile private var socket: Socket? = null
    @Volatile private var writer: BufferedWriter? = null
    /** Wakes the connect loop early (see [poke]). */
    private val wakeups = java.util.concurrent.LinkedBlockingQueue<Unit>()
    private var lastStatus: WorkerStatus = WorkerStatus.Off

    fun start() {
        if (running) return
        running = true
        thread(name = "worker-client", isDaemon = true) { loop() }
    }

    fun stop() {
        running = false
        runCatching { socket?.close() }
        poke()
        status(WorkerStatus.Off)
    }

    /** Look for the worker now (it just woke the app, or the user asked). */
    fun poke() {
        wakeups.offer(Unit)
    }

    /** Asks the running worker to exit. */
    fun stopWorker(): Boolean = send(JSONObject().put("cmd", "exit"))

    private fun send(j: JSONObject): Boolean = runCatching {
        val w = writer ?: return false
        synchronized(w) { w.write(j.toString()); w.write("\n"); w.flush() }
        true
    }.getOrDefault(false)

    private fun loop() {
        var wait = 2_000L
        while (running) {
            val connected = runCatching { session() }.getOrElse { false }
            if (!running) break
            // Back off while no worker is there, up to a minute; a wake broadcast cuts the wait short.
            wait = if (connected) 2_000L else (wait * 2).coerceAtMost(60_000L)
            wakeups.clear()
            wakeups.poll(wait, java.util.concurrent.TimeUnit.MILLISECONDS)
        }
    }

    /** One connection, until it ends. True when a worker was found and accepted this app. */
    private fun session(): Boolean {
        val s = Socket()
        try {
            s.connect(InetSocketAddress("127.0.0.1", WorkerProtocol.PORT), 1000)
        } catch (_: Throwable) {
            runCatching { s.close() }
            status(WorkerStatus.Absent)
            return false
        }
        socket = s
        val w = BufferedWriter(OutputStreamWriter(s.getOutputStream(), Charsets.UTF_8))
        writer = w
        val reader = BufferedReader(InputStreamReader(s.getInputStream(), Charsets.UTF_8))
        var helloed = false
        var reason = "the worker stopped"
        try {
            synchronized(w) {
                w.write(JSONObject().put("auth", token()).put("version", BuildConfig.VERSION_CODE).toString()); w.write("\n"); w.flush()
            }
            s.soTimeout = 45_000
            val pinger = thread(name = "worker-ping", isDaemon = true) {
                try {
                    while (socket === s) {
                        Thread.sleep(15_000)
                        if (socket !== s || !send(JSONObject().put("cmd", "ping"))) break
                    }
                } catch (_: InterruptedException) {
                }
            }
            try {
                while (running) {
                    val line = reader.readLine() ?: break
                    val j = runCatching { JSONObject(line) }.getOrNull() ?: continue
                    when (j.optString("type")) {
                        "hello" -> {
                            helloed = true
                            val other = j.optInt("versionCode", -1) != BuildConfig.VERSION_CODE
                            log("clipboard worker connected: pid ${j.optInt("pid")}, mode ${j.optString("mode")}" + if (other) ", from another build of AxiHub (restart it to update)" else "")
                            status(WorkerStatus.Connected(System.currentTimeMillis(), j.optInt("pid"), j.optString("mode"), other))
                        }
                        "clip" -> clip(j)
                        "dying" -> reason = j.optString("reason", reason)
                        "error" -> log("clipboard worker could not read a change: ${j.optString("error")}")
                    }
                }
            } finally {
                pinger.interrupt()
            }
        } catch (t: Throwable) {
            reason = if (t is java.net.SocketTimeoutException) "no answer for 45 s" else t.toString()
        } finally {
            socket = null
            writer = null
            runCatching { s.close() }
        }
        if (!helloed) {
            status(WorkerStatus.Rejected("A program answers on port ${WorkerProtocol.PORT} but did not accept AxiHub."))
            log("clipboard worker: connected to port ${WorkerProtocol.PORT} but was not accepted")
            return false
        }
        if (running) log("clipboard worker disconnected: $reason")
        status(WorkerStatus.Absent)
        return true
    }

    private fun clip(j: JSONObject) {
        val kind = j.optString("kind")
        val len = j.optInt("len")
        val sensitive = j.optBoolean("sensitive")
        val what = "$kind, $len chars${if (j.optBoolean("buffered")) ", from while AxiHub was away" else ""}"
        when {
            j.optBoolean("applied") -> Unit // AxiHub put it there: it came from another device.
            kind != "text" && kind != "html" -> log("clipboard worker: a copy of type $kind; only text is sent automatically (share images instead)")
            sensitive -> onClip(ClipboardContent(ClipboardKind.TEXT, "text/plain", null, null, 0uL, "", now(j)), true)
            else -> {
                val text = j.optString("text")
                if (text.isEmpty()) return
                log("clipboard worker: a copy ($what)")
                onClip(ClipboardContent(ClipboardKind.TEXT, "text/plain", text, null, text.toByteArray().size.toULong(), "", now(j)), false)
            }
        }
    }

    private fun now(j: JSONObject) = (j.optLong("clipTs", 0L).takeIf { it > 0 } ?: System.currentTimeMillis()).toULong()

    private fun status(s: WorkerStatus) {
        if (s == lastStatus) return
        lastStatus = s
        onStatus(s)
    }
}

/**
 * The worker's wake call. Exported, but only senders holding DUMP may reach it: the shell user
 * and the system have it, other apps cannot get it. It starts the hub if it should run (and is
 * not) and makes the client look for the worker at once.
 */
class WorkerWakeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != WorkerProtocol.WAKE_ACTION) return
        val app = context.applicationContext as AxiHubApp
        app.controller.log("woken by the clipboard worker")
        if (app.prefs.hubEnabled && !app.controller.state.value.running) {
            runCatching { HubService.start(context) }.onFailure { app.controller.log("could not start the hub from the background: $it") }
        }
        app.worker?.poke()
    }
}
