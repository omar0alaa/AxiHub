package dev.axihub.sync

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.provider.OpenableColumns
import dev.axihub.core.FileAccessException
import dev.axihub.core.TransferWriter
import java.io.FileInputStream
import java.io.OutputStream
import java.util.concurrent.ConcurrentHashMap

/** Names of received files, as pure functions (tested). */
object FileNames {
    /** Characters no file system here should get from another device. */
    private val BAD = Regex("[\\u0000-\\u001f\\u007f\\\\:*?\"<>|]")

    /**
     * A relative path that stays inside the receive folder: no "..", no absolute or empty parts,
     * no control or reserved characters, no leading dots; at most [maxParts] folder levels.
     * Returns the folder parts and the file name; the name is never empty.
     */
    fun sanitize(path: String, maxParts: Int = 8): Pair<List<String>, String> {
        val parts = path.replace('\\', '/').split('/')
            .map { it.replace(BAD, "_").trim().trimStart('.').trim() }
            .filter { it.isNotEmpty() && it != "." && it != ".." }
            .map { it.take(120) }
        if (parts.isEmpty()) return emptyList<String>() to "file"
        return parts.dropLast(1).takeLast(maxParts) to parts.last()
    }

    /** "report.pdf", then "report (1).pdf", "report (2).pdf": the first not in [taken]. */
    fun unique(name: String, taken: (String) -> Boolean): String {
        if (!taken(name)) return name
        val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
        val base = name.substring(0, dot)
        val ext = name.substring(dot)
        var i = 1
        while (true) {
            val candidate = "$base ($i)$ext"
            if (!taken(candidate)) return candidate
            i++
        }
    }

    /** "Download/AxiHub/" plus the folders, as MediaStore's RELATIVE_PATH wants it. */
    fun relativePath(folders: List<String>): String =
        (listOf("Download", "AxiHub") + folders).joinToString("/", postfix = "/")
}


/**
 * The Android side of file transfers, given to the core as its source and writer:
 * - [ContentReader] (wrapped as the core's `TransferSource` by [ContentSource]): shared items are
 *   opened as file descriptors the moment they are chosen ([register]), so the read grant of a
 *   share or picker cannot lapse before the core starts reading. The core says when it is done with
 *   an item ([itemFinished], through [ContentItemObserver]) and the descriptor is closed then;
 *   if the item is asked for again (a resumed transfer) it is opened again from its URI.
 *   [ContentLease] closes what is still open, and forgets the URIs, when the transfer ends.
 * - [TransferWriter]: received files go to Downloads/AxiHub through MediaStore (scoped storage),
 *   pending until complete, never overwriting, resumable after an interruption. The core addresses
 *   an item by transfer id and its position in the transfer; calls for one item never overlap.
 */
class AndroidTransferIo(context: Context) : ContentReader, ContentLease, TransferWriter {
    private val app = context.applicationContext
    private val resolver get() = app.contentResolver

    // ---- Reading what this device sends ----

    private class Source(val pfd: ParcelFileDescriptor, val input: FileInputStream)

    private fun open(pfd: ParcelFileDescriptor) = Source(pfd, FileInputStream(pfd.fileDescriptor))

    /** Open descriptors by content id. An item the core has finished with is closed but stays in [uris]. */
    private val sources = ConcurrentHashMap<String, Source>()

    /** Where each item of a running transfer came from, to open it again when it is asked for again. */
    private val uris = ConcurrentHashMap<String, Uri>()
    private val held = ConcurrentHashMap<String, List<String>>()
    private var nextId = 0

    /** Opens [uri] now and returns what `send_streams` needs, or null when it cannot be read. */
    fun register(uri: Uri): ContentItem? {
        val pfd = runCatching { resolver.openFileDescriptor(uri, "r") }.getOrNull() ?: return null
        var name: String? = null
        var size = -1L
        runCatching {
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst()) {
                    name = c.getString(0)
                    if (!c.isNull(1)) size = c.getLong(1)
                }
            }
        }
        if (size < 0) size = pfd.statSize
        val id = synchronized(this) { "c${++nextId}-${System.nanoTime()}" }
        sources[id] = open(pfd)
        uris[id] = uri
        val mime = runCatching { resolver.getType(uri) }.getOrNull()
        return ContentItem(id, name ?: uri.lastPathSegment ?: "file", size.coerceAtLeast(0).toULong(), mime)
    }

    /** The open descriptor of an item, opening it again from its URI if the core finished with it earlier. */
    private fun sourceFor(contentId: String): Source {
        sources[contentId]?.let { return it }
        val uri = uris[contentId] ?: throw IllegalStateException("the file is no longer open")
        return synchronized(this) {
            sources[contentId] ?: run {
                val pfd = runCatching { resolver.openFileDescriptor(uri, "r") }.getOrNull()
                    ?: throw IllegalStateException("the file cannot be opened again")
                open(pfd).also { sources[contentId] = it }
            }
        }
    }

    override fun read(contentId: String, offset: ULong, maxLen: UInt): ByteArray {
        val s = sourceFor(contentId)
        synchronized(s) {
            val channel = s.input.channel
            if (channel.position() != offset.toLong()) channel.position(offset.toLong())
            val buf = ByteArray(maxLen.toInt().coerceIn(1, 1 shl 20))
            val n = s.input.read(buf)
            return if (n <= 0) ByteArray(0) else buf.copyOf(n)
        }
    }

    override fun bind(transferId: String, contentIds: List<String>) {
        held[transferId] = contentIds
    }

    override fun release(transferId: String) {
        held.remove(transferId)?.forEach { close(it) }
    }

    /** The core is done with the item: let go of its descriptor, keep the URI in case it is asked for again. */
    override fun itemFinished(contentId: String, ok: Boolean) {
        closeDescriptor(contentId)
    }

    /** Closes the descriptor and forgets the item for good. */
    override fun close(contentId: String) {
        uris.remove(contentId)
        closeDescriptor(contentId)
    }

    private fun closeDescriptor(contentId: String) {
        val s = sources.remove(contentId) ?: return
        // A read in progress finishes first.
        synchronized(s) {
            runCatching { s.input.close() }
            runCatching { s.pfd.close() }
        }
    }

    /** Whether the item's descriptor is open now (for tests). */
    fun isOpen(contentId: String): Boolean = sources.containsKey(contentId)

    // ---- Storing what this device receives ----

    private class Sink(val uri: Uri, val out: OutputStream, val resumeKey: String)

    private val sinks = ConcurrentHashMap<String, Sink>()
    private val prefs get() = app.getSharedPreferences("axihub-transfers", Context.MODE_PRIVATE)

    private fun key(transferId: String, item: UInt) = "$transferId#$item"

    /**
     * Partial files of transfers that were running when the process ended: the core keeps no
     * transfers across a restart, so nobody can resume them. Call once, before the core starts.
     */
    fun discardStale() {
        val all = prefs.all
        for ((_, value) in all) {
            val uri = (value as? String)?.let { runCatching { Uri.parse(it) }.getOrNull() } ?: continue
            runCatching { resolver.delete(uri, null, null) }
        }
        if (all.isNotEmpty()) prefs.edit().clear().apply()
    }

    override fun begin(transferId: String, item: UInt, name: String, mime: String?, size: ULong): ULong = failing("storing '$name'") {
        val (folders, file) = FileNames.sanitize(name)
        val relative = FileNames.relativePath(folders)
        val resumeKey = key(transferId, item)
        // An earlier attempt still holding its stream open (it was interrupted): let go of it first.
        sinks.remove(resumeKey)?.let { runCatching { it.out.close() } }
        // Resume: the same transfer and item, still pending from an earlier attempt.
        prefs.getString(resumeKey, null)?.let { Uri.parse(it) }?.let { uri ->
            val have = runCatching { resolver.openFileDescriptor(uri, "r")?.use { it.statSize } }.getOrNull()
            if (have != null && have >= 0 && have <= size.toLong()) {
                val out = resolver.openOutputStream(uri, "wa") ?: throw IllegalStateException("cannot append to $uri")
                sinks[resumeKey] = Sink(uri, out, resumeKey)
                return@failing have.toULong()
            }
            // Gone, or longer than the file: start over.
            runCatching { resolver.delete(uri, null, null) }
            prefs.edit().remove(resumeKey).apply()
        }
        val unique = FileNames.unique(file) { candidate -> exists(relative, candidate) }
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, unique)
            put(MediaStore.MediaColumns.RELATIVE_PATH, relative)
            if (mime != null) put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
            ?: throw IllegalStateException("MediaStore refused $relative$unique")
        val out = resolver.openOutputStream(uri, "w") ?: throw IllegalStateException("cannot write $uri")
        prefs.edit().putString(resumeKey, uri.toString()).apply()
        sinks[resumeKey] = Sink(uri, out, resumeKey)
        0uL
    }

    private fun exists(relative: String, name: String): Boolean = runCatching {
        resolver.query(
            MediaStore.Downloads.EXTERNAL_CONTENT_URI, arrayOf(MediaStore.MediaColumns._ID),
            "${MediaStore.MediaColumns.RELATIVE_PATH}=? AND ${MediaStore.MediaColumns.DISPLAY_NAME}=?", arrayOf(relative, name), null,
        )?.use { it.count > 0 } ?: false
    }.getOrDefault(false)

    override fun write(transferId: String, item: UInt, data: ByteArray) = failing("writing") {
        val s = sinks[key(transferId, item)] ?: throw IllegalStateException("the file was not started")
        s.out.write(data)
    }

    override fun finish(transferId: String, item: UInt): String = failing("saving") {
        val s = sinks.remove(key(transferId, item)) ?: throw IllegalStateException("the file was not started")
        s.out.close()
        resolver.update(s.uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        prefs.edit().remove(s.resumeKey).apply()
        s.uri.toString()
    }

    override fun abort(transferId: String, item: UInt, discard: Boolean) {
        val k = key(transferId, item)
        val s = sinks.remove(k)
        if (s != null) runCatching { s.out.close() }
        if (discard) {
            val uri = s?.uri ?: prefs.getString(k, null)?.let { Uri.parse(it) }
            if (uri != null) runCatching { resolver.delete(uri, null, null) }
            prefs.edit().remove(k).apply()
        }
    }

    /** The core wants `FileAccessException`; anything else the platform throws becomes one with its reason. */
    private inline fun <T> failing(what: String, block: () -> T): T = try {
        block()
    } catch (e: FileAccessException) {
        throw e
    } catch (e: Exception) {
        throw FileAccessException.Failed("$what: ${e.message ?: e.javaClass.simpleName}")
    }
}
