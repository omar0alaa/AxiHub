package dev.axihub.hub

import android.util.Log
import dev.axihub.core.LogEntry
import dev.axihub.core.LogLevel

/**
 * Debug builds only (see [dev.axihub.AxiHubApp]): every line of the hub's log, the core's and
 * this app's own, also goes to logcat under one tag, so it can be read over adb:
 *
 *     adb logcat -s AxiHub
 *
 * Release builds keep the log in the app (Activity log, Share) and write nothing to logcat.
 */
object LogcatSink {
    const val TAG = "AxiHub"

    /** logcat cuts a single entry at about 4 KB; longer lines are split. */
    private const val CHUNK = 3500

    fun write(entry: LogEntry) {
        val priority = when (entry.level) {
            LogLevel.DEBUG -> Log.DEBUG
            LogLevel.INFO -> Log.INFO
            LogLevel.WARN -> Log.WARN
            LogLevel.ERROR -> Log.ERROR
        }
        for (part in entry.message.chunked(CHUNK)) Log.println(priority, TAG, part)
    }
}
