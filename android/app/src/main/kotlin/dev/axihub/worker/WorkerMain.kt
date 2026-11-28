package dev.axihub.worker

import android.os.Looper
import android.os.Process
import org.json.JSONObject
import java.io.BufferedReader
import java.io.BufferedWriter
import java.io.File
import java.io.FileWriter
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread
import kotlin.system.exitProcess

/** What the worker and the app agree on. Stable: a desktop tool starts the worker with [START_COMMAND]. */
object WorkerProtocol {
    const val PACKAGE = "dev.axihub"
    const val MAIN_CLASS = "dev.axihub.worker.WorkerMain"
    const val NICE_NAME = "axihub-worker"
    const val PORT = 47321
    /** Bumped when the messages change. */
    const val VERSION = 1
    const val HANDSHAKE_FILE = "worker-handshake.json"
    const val LOG_FILE = "/data/local/tmp/axihub-worker.log"
    const val WAKE_ACTION = "dev.axihub.action.WORKER_WAKE"
    const val WAKE_RECEIVER = "dev.axihub.worker.WorkerWakeReceiver"

    /** What a computer runs, as one adb argument: `adb shell '<this>'`. */
    const val START_COMMAND =
        "CLASSPATH=\$(pm path $PACKAGE | head -n1 | cut -d: -f2) nohup app_process / --nice-name=$NICE_NAME $MAIN_CLASS >/dev/null 2>&1 &"
}

/**
 * The shell worker: a small process that runs as the shell user, which Android lets read the
 * clipboard in the background, and tells the AxiHub app about every copy. Started from a
 * computer (the desktop app, or by hand) with:
 *
 *     adb shell 'CLASSPATH=$(pm path dev.axihub | head -n1 | cut -d: -f2) nohup app_process / --nice-name=axihub-worker dev.axihub.worker.WorkerMain >/dev/null 2>&1 &'
 *
 * It lives until the device restarts, it is killed, or the app asks it to exit. A second copy
 * exits at once because the port is taken, so starting it again is harmless.
 *
 * Transport: loopback TCP on 127.0.0.1:47321 (UNIX sockets between the app and shell are denied
 * by SELinux). The worker is the server and accepts only this app ([WorkerAuth]). Messages are
 * newline-delimited JSON:
 * - app to worker, first line: `{"auth": "<token>", "version": <app versionCode>}`; later `{"cmd": "ping"}` or `{"cmd": "exit"}`;
 * - worker to app: `hello`, then `clip` per change (`kind`, `len`, `sensitive`, `applied`,
 *   `source`, `clipTs`, and `text` only for text that is neither sensitive nor applied by AxiHub),
 *   `pong`, and `dying` with a reason when it exits by itself.
 *
 * While no app is connected it keeps only the newest change (the contract: only the newest
 * matters) and wakes the app with a broadcast its manifest lets the shell user send. Spike S4's
 * worker tried to start the app's service instead, which was not exported to the shell user.
 *
 * Its own log is /data/local/tmp/axihub-worker.log: types, lengths and timings, never contents.
 */
object WorkerMain {
    private val clients = CopyOnWriteArrayList<Client>()
    @Volatile private var pendingClip: String? = null
    private lateinit var watcher: ClipWatcher
    @Volatile private var appUid = -1
    @Volatile private var token: String? = null
    private var wake = true
    private var lastWake = 0L
    private val startedAt = System.currentTimeMillis()
    /** When the last app connection ended (or the worker started): the wake loop counts from it. */
    @Volatile private var aloneSince = System.currentTimeMillis()
    private val tsFormat = SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS", Locale.ROOT)

    @JvmStatic
    fun main(args: Array<String>) {
        var forcePoll = false
        var audit = 2000L
        var port = WorkerProtocol.PORT
        var i = 0
        while (i < args.size) {
            when (args[i]) {
                "--poll" -> forcePoll = true
                "--no-audit" -> audit = 0
                "--no-wake" -> wake = false
                "--port" -> port = args[++i].toInt()
                "--token" -> token = args[++i]
                else -> log("ignoring unknown argument ${args[i]}")
            }
            i++
        }
        trimLog()
        Thread.setDefaultUncaughtExceptionHandler { t, e ->
            log("fatal: uncaught exception in ${t.name}: ${e.stackTraceToString()}")
            broadcast(JSONObject().put("type", "dying").put("reason", "crashed: $e"))
            exitProcess(1)
        }
        log("starting: ${ClipboardApi.dropRootToShell()} pid=${Process.myPid()} sdk=${android.os.Build.VERSION.SDK_INT} app=${dev.axihub.BuildConfig.VERSION_NAME}")
        if (token == null) readHandshake()
        appUid = lookupAppUid()
        log("app uid=$appUid, token ${if (token != null) "read" else "not readable"}")

        @Suppress("DEPRECATION") // app_process starts without a main looper; the clipboard service needs one here
        if (Looper.myLooper() == null) Looper.prepareMainLooper()
        watcher = try {
            ClipWatcher(::deliver) { msg -> log(msg) }
        } catch (t: Throwable) {
            log("fatal: cannot reach the clipboard service: $t")
            exitProcess(2)
        }
        val server = try {
            ServerSocket(port, 4, InetAddress.getByName("127.0.0.1"))
        } catch (t: Throwable) {
            // Most likely a worker is already running: this copy is not needed.
            log("cannot listen on 127.0.0.1:$port (is a worker already running?): $t")
            exitProcess(3)
        }
        watcher.start(forcePoll, auditMs = audit)
        log("watching the clipboard (mode ${watcher.mode}, ${watcher.api.signatures}); listening on 127.0.0.1:$port")
        wakeApp("started")
        startWakeLoop()
        acceptLoop(server, port)
    }

    // ---- Connections ----

    private fun acceptLoop(server: ServerSocket, port: Int) {
        while (true) {
            val s: Socket = server.accept()
            thread(name = "auth", isDaemon = true) {
                try {
                    s.soTimeout = 3000
                    val reader = BufferedReader(InputStreamReader(s.getInputStream(), Charsets.UTF_8))
                    val first = JSONObject(reader.readLine() ?: "{}")
                    val presented = first.optString("auth").takeIf { it.isNotEmpty() }
                    if (appUid < 0) appUid = lookupAppUid()
                    // The app may have written its handshake after this worker started.
                    if (token == null || presented != token) readHandshake()
                    val decision = WorkerAuth.decide(peerUid(s.port, port), appUid, presented, token)
                    if (!decision.accepted) {
                        log("refused a connection: ${decision.how}")
                        s.close()
                        return@thread
                    }
                    s.soTimeout = 0
                    serve(Client(s, reader), decision.how, first.optInt("version", -1))
                } catch (t: Throwable) {
                    log("a connection failed during the handshake: $t")
                    runCatching { s.close() }
                }
            }
        }
    }

    private class Client(private val socket: Socket, val reader: BufferedReader) {
        private val writer = BufferedWriter(OutputStreamWriter(socket.getOutputStream(), Charsets.UTF_8))

        @Synchronized
        fun send(json: String): Boolean = try {
            writer.write(json); writer.write("\n"); writer.flush(); true
        } catch (_: Throwable) {
            false
        }

        fun close() = runCatching { socket.close() }
    }

    private fun serve(c: Client, how: String, appVersion: Int) {
        log("app connected (accepted by $how; app versionCode $appVersion, this worker ${dev.axihub.BuildConfig.VERSION_CODE})")
        c.send(
            JSONObject().put("type", "hello").put("protocol", WorkerProtocol.VERSION).put("pid", Process.myPid())
                .put("uid", Process.myUid()).put("mode", watcher.mode).put("startedAt", startedAt)
                .put("versionCode", dev.axihub.BuildConfig.VERSION_CODE).put("sdk", android.os.Build.VERSION.SDK_INT).toString(),
        )
        pendingClip?.let { if (c.send(it)) pendingClip = null }
        clients.add(c)
        thread(name = "client", isDaemon = true) {
            try {
                while (true) {
                    val line = c.reader.readLine() ?: break
                    val cmd = runCatching { JSONObject(line) }.getOrNull() ?: continue
                    when (cmd.optString("cmd")) {
                        "ping" -> c.send(JSONObject().put("type", "pong").put("events", watcher.events).toString())
                        "exit" -> {
                            log("the app asked the worker to exit")
                            exitProcess(0)
                        }
                    }
                }
            } catch (_: Throwable) {
            }
            clients.remove(c)
            c.close()
            if (clients.isEmpty()) aloneSince = System.currentTimeMillis()
            log("app disconnected")
        }
    }

    // ---- Delivery ----

    private fun deliver(ev: JSONObject) {
        log("change: kind=${ev.optString("kind")} len=${ev.optInt("len")} sensitive=${ev.optBoolean("sensitive")} applied=${ev.optBoolean("applied")} via=${ev.optString("via")} source=${ev.optString("source")}")
        val json = ev.toString()
        var delivered = false
        for (c in clients) if (c.send(json)) delivered = true
        if (delivered) return
        pendingClip = JSONObject(json).put("buffered", true).toString()
        wakeApp("a change while the app is not connected")
    }

    private fun broadcast(ev: JSONObject) {
        val json = ev.toString()
        for (c in clients) c.send(json)
    }

    /**
     * Brings the app back when it goes away: an update (`install -r`) or the system stopping it
     * ends the app's connection while this worker, a shell process, keeps running. While no app is
     * connected it sends the wake call after 10 s, 40 s and 2 min, then every 10 min. The app's
     * receiver starts the hub if it should run. On ColorOS this is the path that worked after an
     * update when the update broadcast did not arrive (android/README.md).
     */
    private fun startWakeLoop() {
        if (!wake) return
        thread(name = "wake-loop", isDaemon = true) {
            val schedule = longArrayOf(10_000, 40_000, 120_000)
            var sent = 0
            var lastAlone = aloneSince
            while (true) {
                Thread.sleep(5_000)
                if (clients.isNotEmpty()) { sent = 0; continue }
                if (aloneSince != lastAlone) { lastAlone = aloneSince; sent = 0 }
                val alone = System.currentTimeMillis() - aloneSince
                val due = if (sent < schedule.size) schedule[sent] else schedule.last() + (sent - schedule.size + 1) * 600_000L
                if (alone >= due) {
                    sent++
                    wakeApp("no app connected for ${alone / 1000} s", force = true)
                }
            }
        }
    }

    /** Asks the app to connect: a broadcast to a receiver only the shell user (and system) may reach. */
    private fun wakeApp(why: String, force: Boolean = false) {
        if (!wake) return
        val now = System.currentTimeMillis()
        if (!force && now - lastWake < 30_000) return
        lastWake = now
        thread(name = "wake", isDaemon = true) {
            val out = exec(
                "am", "broadcast", "-a", WorkerProtocol.WAKE_ACTION,
                "-n", "${WorkerProtocol.PACKAGE}/${WorkerProtocol.WAKE_RECEIVER}",
            )
            log("woke the app ($why): $out")
        }
    }

    // ---- Helpers ----

    private fun readHandshake() {
        for (dir in listOf("/storage/emulated/0", "/sdcard")) {
            val path = "$dir/Android/data/${WorkerProtocol.PACKAGE}/files/${WorkerProtocol.HANDSHAKE_FILE}"
            val found = runCatching { WorkerAuth.parseHandshakeToken(File(path).readText()) }.getOrNull()
            if (found != null) {
                if (found != token) log("read the handshake token from $path")
                token = found
                return
            }
        }
    }

    private fun peerUid(clientPort: Int, serverPort: Int): Int {
        for (table in listOf("/proc/net/tcp", "/proc/net/tcp6")) {
            val uid = runCatching { WorkerAuth.parseTcpUid(File(table).readLines(), clientPort, serverPort) }.getOrDefault(-1)
            if (uid >= 0) return uid
        }
        return -1
    }

    private fun lookupAppUid(): Int = WorkerAuth.parsePmUid(exec("pm", "list", "packages", "-U", WorkerProtocol.PACKAGE), WorkerProtocol.PACKAGE)

    private fun exec(vararg cmd: String): String = try {
        val p = ProcessBuilder(*cmd).redirectErrorStream(true).start()
        val text = p.inputStream.bufferedReader().readText()
        "exit=${p.waitFor()} ${text.trim().take(300)}"
    } catch (t: Throwable) {
        "failed: $t"
    }

    /** Keeps the log under 512 KB across runs. */
    private fun trimLog() {
        runCatching {
            val f = File(WorkerProtocol.LOG_FILE)
            if (f.length() > 512 * 1024) f.writeText(f.readLines().takeLast(500).joinToString("\n", postfix = "\n"))
        }
    }

    @Synchronized
    fun log(msg: String) {
        val line = "${tsFormat.format(Date())} [${Process.myPid()}] $msg"
        println(line)
        runCatching { FileWriter(WorkerProtocol.LOG_FILE, true).use { it.write(line + "\n") } }
    }
}
