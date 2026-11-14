package dev.axihub.worker

import android.content.ClipData
import android.content.ClipDescription
import android.content.IOnPrimaryClipChangedListener
import android.os.IBinder
import android.os.Process
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method

/**
 * Reflection on the hidden system clipboard service (`android.content.IClipboard`), for the
 * shell worker only. It works there because the shell package holds READ_CLIPBOARD_IN_BACKGROUND
 * and hidden-API checks do not apply to an `app_process` started outside zygote; in the app
 * process the same calls would fail.
 *
 * The parameter lists changed between Android versions (attributionTag in 12, deviceId in 14)
 * and some OEM builds add their own. Each overload is filled by parameter type:
 * first String = calling package ("com.android.shell", which must match the calling uid),
 * second String = attribution tag (null), first int = user id, second int = device id (0),
 * boolean = true (OEM extras); other types come from the "lead" values (the clip or listener).
 * The signature that worked is kept in [signatures] for the worker's log.
 *
 * Ported from spike S4 (an early throwaway experiment, not part of the repository), which proved it on Android 12 (HarmonyOS
 * 4.3) and Android 16 (ColorOS 16). The approach follows scrcpy's server (Apache-2.0); no code
 * was copied.
 */
class ClipboardApi private constructor(
    private val service: Any,
    val callingPackage: String,
    val userId: Int,
) {
    private val iface: Class<*> = Class.forName("android.content.IClipboard")
    private val chosen = HashMap<String, Method>()

    /** Method name to the signature that worked. */
    val signatures = linkedMapOf<String, String>()

    fun getPrimaryClip(): ClipData? = call("getPrimaryClip") as ClipData?

    fun getPrimaryClipDescription(): ClipDescription? = call("getPrimaryClipDescription") as ClipDescription?

    /** The package that set the current clip (Android 12 and later), or null. */
    fun getPrimaryClipSource(): String? = runCatching { call("getPrimaryClipSource") as String? }.getOrNull()

    fun addListener(listener: IOnPrimaryClipChangedListener) {
        call("addPrimaryClipChangedListener", listener)
    }

    fun removeListener(listener: IOnPrimaryClipChangedListener) {
        runCatching { call("removePrimaryClipChangedListener", listener) }
    }

    private fun call(name: String, vararg leads: Any): Any? {
        chosen[name]?.let { return invoke(it, fillArgs(it.parameterTypes, callingPackage, userId, leads)!!) }
        val candidates = iface.methods.filter { it.name == name }
        if (candidates.isEmpty()) throw NoSuchMethodException("IClipboard.$name not found")
        var last: Throwable? = null
        // Newer lists are supersets: try the longest first.
        for (m in candidates.sortedByDescending { it.parameterTypes.size }) {
            val args = fillArgs(m.parameterTypes, callingPackage, userId, leads) ?: continue
            try {
                val result = invoke(m, args)
                chosen[name] = m
                signatures[name] = describe(m)
                return result
            } catch (t: IllegalArgumentException) {
                last = t
            }
        }
        throw last ?: NoSuchMethodException("IClipboard.$name: no overload fits " + candidates.joinToString { describe(it) })
    }

    private fun invoke(m: Method, args: Array<Any?>): Any? = try {
        m.invoke(service, *args)
    } catch (e: InvocationTargetException) {
        throw e.targetException ?: e
    }

    companion object {
        const val SHELL_PACKAGE = "com.android.shell"

        /** Fills one overload's parameters by type, or null when it cannot (pure; JVM-tested). */
        fun fillArgs(types: Array<Class<*>>, callingPackage: String, userId: Int, leads: Array<out Any>): Array<Any?>? {
            var strings = 0
            var ints = 0
            val out = arrayOfNulls<Any?>(types.size)
            types.forEachIndexed { i, t ->
                out[i] = when {
                    t == String::class.java -> if (++strings == 1) callingPackage else null
                    t == Int::class.javaPrimitiveType -> if (++ints == 1) userId else 0
                    t == Boolean::class.javaPrimitiveType -> true
                    else -> leads.firstOrNull { t.isInstance(it) } ?: return null
                }
            }
            return out
        }

        fun describe(m: Method): String = m.name + m.parameterTypes.joinToString(",", "(", ")") { it.simpleName }

        /**
         * ClipboardService checks that the calling package belongs to the calling uid, and only
         * the shell package may read in the background: a root process must become uid 2000.
         */
        fun dropRootToShell(): String {
            if (Process.myUid() != 0) return "uid=${Process.myUid()}"
            return try {
                @Suppress("DEPRECATION")
                android.system.Os.setuid(2000)
                "dropped root to uid=${Process.myUid()}"
            } catch (t: Throwable) {
                "running as root, setuid(2000) failed: $t"
            }
        }

        fun create(): ClipboardApi {
            val binder = Class.forName("android.os.ServiceManager").getMethod("getService", String::class.java)
                .invoke(null, "clipboard") as IBinder? ?: throw IllegalStateException("no clipboard service")
            val service = Class.forName("android.content.IClipboard\$Stub").getMethod("asInterface", IBinder::class.java)
                .invoke(null, binder) ?: throw IllegalStateException("IClipboard.Stub.asInterface returned null")
            // PER_USER_RANGE is 100000; shell (2000) and root (0) are user 0.
            return ClipboardApi(service, SHELL_PACKAGE, Process.myUid() / 100000)
        }
    }
}

/**
 * Turns a clip into what the app needs: type, length, item count, the sensitive flag, whether
 * AxiHub itself applied it, and the text when it may be sent. Never logged with its text.
 */
object ClipDescriber {
    const val EXTRA_IS_SENSITIVE = "android.content.extra.IS_SENSITIVE"
    const val EXTRA_APPLIED = "dev.axihub.extra.APPLIED"

    /** Upper bound on text carried to the app, so one huge clip cannot stall the connection. */
    const val MAX_TEXT = 1_000_000

    fun describe(clip: ClipData?, into: org.json.JSONObject) {
        if (clip == null || clip.itemCount == 0) {
            into.put("kind", "empty").put("len", 0).put("items", 0)
            return
        }
        val desc = clip.description
        val extras = runCatching { desc.extras }.getOrNull()
        val sensitive = extras?.getBoolean(EXTRA_IS_SENSITIVE, false) == true
        val applied = extras?.getBoolean(EXTRA_APPLIED, false) == true
        into.put("clipTs", desc.timestamp)
            .put("mimes", (0 until desc.mimeTypeCount).joinToString(",") { desc.getMimeType(it) })
            .put("items", clip.itemCount)
            .put("sensitive", sensitive)
            .put("applied", applied)
        val item = clip.getItemAt(0)
        var text: CharSequence? = null
        val kind = when {
            item.htmlText != null -> { text = item.text; "html" }
            item.text != null -> { text = item.text; "text" }
            item.uri != null -> "uri"
            item.intent != null -> "intent"
            else -> "empty"
        }
        into.put("kind", kind).put("len", text?.length ?: 0)
        if (text != null && !sensitive && !applied) {
            into.put("text", if (text.length > MAX_TEXT) text.subSequence(0, MAX_TEXT).toString() else text.toString())
        }
    }
}
