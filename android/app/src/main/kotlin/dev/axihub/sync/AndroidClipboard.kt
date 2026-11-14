package dev.axihub.sync

import dev.axihub.core.ClipboardContent
import dev.axihub.core.ClipboardKind
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.os.PersistableBundle
import androidx.core.content.FileProvider
import java.io.File

/** Local clipboard content as read here, with the source app's sensitive flag. */
data class LocalClip(val content: ClipboardContent, val sensitive: Boolean)

/**
 * The Android clipboard. Writing works from the foreground service at any time (Android checks
 * only the app-op, not focus). Reading works only while this app has focus (Android 10 and
 * later), which is why automatic reading needs the shell worker; the tile and the app read here.
 */
class AndroidClipboard(context: Context) {
    private val app = context.applicationContext
    private val manager get() = app.getSystemService(ClipboardManager::class.java)

    /** Puts received content on the clipboard, marked as applied by AxiHub so the worker skips it. */
    fun write(content: ClipboardContent): Boolean = runCatching {
        val clip = when (content.kind) {
            ClipboardKind.TEXT -> ClipData.newPlainText(LABEL, content.text.orEmpty())
            ClipboardKind.IMAGE -> {
                val src = File(content.dataPath ?: return false)
                val dir = File(app.cacheDir, "clip").apply { mkdirs() }
                // Keep only the latest image: the clipboard holds one item.
                dir.listFiles()?.forEach { it.delete() }
                val ext = content.mime.substringAfter('/', "png").take(8)
                val copy = File(dir, "clip-${System.currentTimeMillis()}.$ext")
                src.copyTo(copy, overwrite = true)
                val uri = FileProvider.getUriForFile(app, "${app.packageName}.files", copy)
                ClipData(ClipDescription(LABEL, arrayOf(content.mime)), ClipData.Item(uri))
            }
        }
        clip.description.extras = PersistableBundle().apply { putBoolean(EXTRA_APPLIED, true) }
        manager?.setPrimaryClip(clip)
        true
    }.getOrDefault(false)

    /**
     * The current clipboard, or null when it is empty or unreadable. Call only while an activity
     * of this app has focus. Images are copied into the cache, up to [maxImageBytes].
     */
    fun read(maxImageBytes: Long): LocalClip? {
        val clip = runCatching { manager?.primaryClip }.getOrNull() ?: return null
        if (clip.itemCount == 0) return null
        val desc = clip.description
        val sensitive = runCatching { desc.extras?.getBoolean(EXTRA_IS_SENSITIVE, false) }.getOrNull() == true
        val item = clip.getItemAt(0)
        val now = System.currentTimeMillis().toULong()
        val uri = item.uri
        val mime = uri?.let { runCatching { app.contentResolver.getType(it) }.getOrNull() }
        if (uri != null && mime != null && mime.startsWith("image/")) {
            val dir = File(app.cacheDir, "clip-out").apply { mkdirs() }
            dir.listFiles()?.forEach { it.delete() }
            val out = File(dir, "clip.${mime.substringAfter('/').take(8)}")
            val size = runCatching {
                app.contentResolver.openInputStream(uri)?.use { input ->
                    out.outputStream().use { o -> copyLimited(input, o, maxImageBytes) }
                }
            }.getOrNull() ?: return null
            if (size < 0) return null
            return LocalClip(ClipboardContent(ClipboardKind.IMAGE, mime, null, out.absolutePath, size.toULong(), "", now), sensitive)
        }
        val text = runCatching { item.coerceToText(app)?.toString() }.getOrNull()
        if (text.isNullOrEmpty()) return null
        return LocalClip(ClipboardContent(ClipboardKind.TEXT, "text/plain", text, null, text.toByteArray().size.toULong(), "", now), sensitive)
    }

    /** Copies at most [max] bytes; -1 when the source is larger. */
    private fun copyLimited(input: java.io.InputStream, out: java.io.OutputStream, max: Long): Long {
        val buf = ByteArray(64 * 1024)
        var total = 0L
        while (true) {
            val n = input.read(buf)
            if (n < 0) return total
            total += n
            if (total > max) return -1
            out.write(buf, 0, n)
        }
    }

    companion object {
        const val LABEL = "AxiHub"
        /** ClipDescription.EXTRA_IS_SENSITIVE (public since API 33; the key works on any version). */
        const val EXTRA_IS_SENSITIVE = "android.content.extra.IS_SENSITIVE"
        /** Marks content AxiHub itself put on the clipboard; the worker reports it, the app skips it. */
        const val EXTRA_APPLIED = "dev.axihub.extra.APPLIED"
    }
}
