package dev.axihub.source

import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.media.ThumbnailUtils
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.StatFs
import android.os.storage.StorageManager
import android.provider.MediaStore
import android.util.Size
import dev.axihub.core.FileAccessException
import dev.axihub.core.StorageEntry
import dev.axihub.core.StorageListing
import dev.axihub.core.StorageProvider
import dev.axihub.core.StorageRoot
import dev.axihub.core.StorageRootKind
import dev.axihub.core.StorageSort
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.OutputStream
import java.io.RandomAccessFile
import java.util.concurrent.ConcurrentHashMap

/**
 * This device's shared storage as the core's `StorageProvider` (docs/10, "Serving"): what other
 * devices may browse and copy from, and add files to.
 *
 * - With all files access (MANAGE_EXTERNAL_STORAGE): the whole shared storage ("Internal
 *   storage"), less `Android/data` and `Android/obb`, and each mounted SD card; files, writable.
 * - Without it: the media collections through MediaStore, which Android lets an app read with
 *   the photo, video and music permissions: "Photos and videos" and "Music and audio" (read only,
 *   in their folders), and "Downloads" (what AxiHub can see there, and where uploads go).
 *
 * Every path is checked by [StoragePaths] (syntax, then containment after resolving links). Called
 * on the core's blocking threads; errors are `FileAccessException.Failed` with a plain reason.
 */
class SharedStorage(private val context: Context, private val log: (String) -> Unit) : StorageProvider {
    private val resolver = context.contentResolver
    private val uploads = ConcurrentHashMap<String, Upload>()
    private var nextHandle = 0L

    private sealed interface Root {
        val id: String
        data class Files(override val id: String, val dir: File, val name: String, val kind: StorageRootKind, val volume: String?) : Root
        data class Media(override val id: String, val name: String, val collections: List<Uri>, val writable: Boolean) : Root
    }

    private class Upload(val target: Target, val out: OutputStream)

    private sealed interface Target {
        data class Temp(val tmp: File, val dir: File, val name: String, val base: File) : Target
        data class Pending(val uri: Uri) : Target
    }

    private fun fail(reason: String): Nothing = throw FileAccessException.Failed(reason)

    private fun allFiles() = SourceAccess.allFiles()

    private fun currentRoots(): List<Root> {
        if (allFiles()) {
            val out = mutableListOf<Root>(Root.Files(INTERNAL, Environment.getExternalStorageDirectory(), "Internal storage", StorageRootKind.INTERNAL, MediaStore.VOLUME_EXTERNAL_PRIMARY))
            if (Build.VERSION.SDK_INT >= 30) {
                val sm = context.getSystemService(StorageManager::class.java)
                for (v in sm?.storageVolumes.orEmpty()) {
                    val dir = v.directory ?: continue
                    if (!v.isRemovable || v.state != Environment.MEDIA_MOUNTED) continue
                    out += Root.Files("sd-" + (v.uuid ?: dir.name).lowercase(), dir, v.getDescription(context) ?: "SD card", StorageRootKind.REMOVABLE, v.mediaStoreVolumeName)
                }
            }
            return out
        }
        val out = mutableListOf<Root>()
        if (hasMedia()) {
            out += Root.Media(PHOTOS, "Photos and videos", listOf(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, MediaStore.Video.Media.EXTERNAL_CONTENT_URI), writable = false)
            out += Root.Media(MUSIC, "Music and audio", listOf(MediaStore.Audio.Media.EXTERNAL_CONTENT_URI), writable = false)
        }
        out += Root.Media(DOWNLOADS, "Downloads", listOf(MediaStore.Downloads.EXTERNAL_CONTENT_URI), writable = true)
        return out
    }

    private fun hasMedia() = SourceAccess.mediaPermissions().all { context.checkSelfPermission(it) == android.content.pm.PackageManager.PERMISSION_GRANTED }

    private fun root(id: String): Root = currentRoots().firstOrNull { it.id == id } ?: fail("that place is not shared")

    // ---- Browsing ----

    override fun roots(): List<StorageRoot> = currentRoots().map { r ->
        when (r) {
            is Root.Files -> {
                val fs = runCatching { StatFs(r.dir.path) }.getOrNull()
                StorageRoot(r.id, r.name, r.kind, fs?.totalBytes?.toULong(), fs?.availableBytes?.toULong(), writable = true)
            }
            is Root.Media -> StorageRoot(r.id, r.name, StorageRootKind.FOLDER, null, null, r.writable)
        }
    }

    override fun list(root: String, path: String, cursor: String?, limit: UInt, sort: StorageSort, descending: Boolean): StorageListing {
        val r = root(root)
        val entries = when (r) {
            is Root.Files -> listFiles(r, path)
            is Root.Media -> listMedia(r, path)
        }
        val (page, next) = StoragePaths.page(entries, cursor, if (limit == 0u) StoragePaths.DEFAULT_PAGE else limit.toInt(), sort, descending)
        return StorageListing(root, path, page, next)
    }

    override fun stat(root: String, path: String): StorageEntry = when (val r = root(root)) {
        is Root.Files -> {
            val f = StoragePaths.resolve(r.dir, path)?.takeIf { it.exists() } ?: fail("not found")
            entry(path, f, null)
        }
        is Root.Media -> mediaItems(r, path.substringBeforeLast('/', "")).firstOrNull { it.path == path }?.entry
            ?: listMedia(r, path.substringBeforeLast('/', "")).firstOrNull { it.path == path }
            ?: fail("not found")
    }

    override fun read(root: String, path: String, offset: ULong, maxLen: UInt): ByteArray {
        val len = maxLen.toInt().coerceIn(0, MAX_READ)
        return when (val r = root(root)) {
            is Root.Files -> {
                val f = StoragePaths.resolve(r.dir, path)?.takeIf { it.isFile } ?: fail("not found")
                RandomAccessFile(f, "r").use { raf ->
                    if (offset.toLong() >= raf.length()) return ByteArray(0)
                    raf.seek(offset.toLong())
                    val buf = ByteArray(minOf(len.toLong(), raf.length() - offset.toLong()).toInt())
                    raf.readFully(buf)
                    buf
                }
            }
            is Root.Media -> {
                val item = mediaItems(r, path.substringBeforeLast('/', "")).firstOrNull { it.path == path } ?: fail("not found")
                resolver.openFileDescriptor(item.uri, "r")?.use { pfd ->
                    FileInputStream(pfd.fileDescriptor).use { input ->
                        input.channel.position(offset.toLong())
                        val buf = ByteArray(len)
                        var n = 0
                        while (n < len) {
                            val got = input.read(buf, n, len - n)
                            if (got <= 0) break
                            n += got
                        }
                        buf.copyOf(n)
                    }
                } ?: fail("cannot open it")
            }
        }
    }

    override fun thumbnail(root: String, path: String, maxPx: UInt): ByteArray? {
        val px = maxPx.toInt().coerceIn(16, 1024)
        val size = Size(px, px)
        val bmp: Bitmap? = runCatching {
            when (val r = root(root)) {
                is Root.Files -> {
                    val f = StoragePaths.resolve(r.dir, path)?.takeIf { it.isFile } ?: return null
                    val mime = StoragePaths.mimeOf(f.name).orEmpty()
                    when {
                        mime.startsWith("image/") -> ThumbnailUtils.createImageThumbnail(f, size, null)
                        mime.startsWith("video/") -> ThumbnailUtils.createVideoThumbnail(f, size, null)
                        mime.startsWith("audio/") -> ThumbnailUtils.createAudioThumbnail(f, size, null)
                        else -> null
                    }
                }
                is Root.Media -> {
                    val item = mediaItems(r, path.substringBeforeLast('/', "")).firstOrNull { it.path == path } ?: return null
                    resolver.loadThumbnail(item.uri, size, null)
                }
            }
        }.getOrNull()
        return bmp?.let { encode(it) }
    }

    private fun encode(bmp: Bitmap): ByteArray? {
        var q = 82
        while (q >= 40) {
            val out = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.JPEG, q, out)
            if (out.size() <= MAX_THUMB) return out.toByteArray()
            q -= 14
        }
        return null
    }

    // ---- Files roots ----

    private fun listFiles(r: Root.Files, path: String): List<StorageEntry> {
        val dir = StoragePaths.resolve(r.dir, path)?.takeIf { it.isDirectory } ?: fail("that folder is not there")
        val children = dir.listFiles().orEmpty().filter { !it.name.startsWith(".") }.take(MAX_CHILDREN)
        val durations = if (r.volume != null) durations(r, path) else emptyMap()
        return children.mapNotNull { f ->
            val rel = StoragePaths.join(path, f.name)
            // Links out of the root, and the excluded folders, are not listed.
            if (StoragePaths.resolve(r.dir, rel) == null) return@mapNotNull null
            entry(rel, f, durations[f.name])
        }
    }

    private fun entry(rel: String, f: File, duration: Long?): StorageEntry {
        val mime = if (f.isDirectory) null else StoragePaths.mimeOf(f.name)
        return StorageEntry(
            name = f.name, path = rel, dir = f.isDirectory, size = if (f.isDirectory) 0u else f.length().toULong(),
            modified = f.lastModified().toULong(), mime = mime, thumbnail = !f.isDirectory && StoragePaths.thumbnailable(mime),
            durationMs = duration?.toULong(),
        )
    }

    /** Lengths of the videos and sounds in a folder, from MediaStore (one query per listing). */
    private fun durations(r: Root.Files, path: String): Map<String, Long> {
        if (r.kind != StorageRootKind.INTERNAL) return emptyMap()
        val out = HashMap<String, Long>()
        val rel = if (path.isEmpty()) "" else "$path/"
        runCatching {
            resolver.query(
                MediaStore.Files.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY),
                arrayOf(MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.DURATION),
                "${MediaStore.MediaColumns.RELATIVE_PATH} = ? AND ${MediaStore.MediaColumns.DURATION} > 0", arrayOf(rel), null,
            )?.use { c -> while (c.moveToNext()) c.getString(0)?.let { out[it] = c.getLong(1) } }
        }
        return out
    }

    // ---- Media roots: folders are the items' relative paths ----

    private data class MediaItem(val uri: Uri, val path: String, val entry: StorageEntry)

    /** Items directly in [dir] of a media root. */
    private fun mediaItems(r: Root.Media, dir: String): List<MediaItem> {
        val rel = if (dir.isEmpty()) "" else "$dir/"
        val out = mutableListOf<MediaItem>()
        for (collection in r.collections) {
            val cols = arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.SIZE, MediaStore.MediaColumns.DATE_MODIFIED, MediaStore.MediaColumns.MIME_TYPE, MediaStore.MediaColumns.DURATION)
            resolver.query(collection, cols, "${MediaStore.MediaColumns.RELATIVE_PATH} = ?", arrayOf(rel), null)?.use { c ->
                while (c.moveToNext()) {
                    val name = c.getString(1) ?: continue
                    if (!StoragePaths.nameOk(name) || name.startsWith(".")) continue
                    val mime = c.getString(4)
                    val path = StoragePaths.join(dir, name)
                    out += MediaItem(
                        ContentUris.withAppendedId(collection, c.getLong(0)), path,
                        StorageEntry(name, path, false, c.getLong(2).coerceAtLeast(0).toULong(), (c.getLong(3) * 1000).toULong(), mime, StoragePaths.thumbnailable(mime), if (c.isNull(5) || c.getLong(5) <= 0) null else c.getLong(5).toULong()),
                    )
                }
            }
        }
        return out
    }

    private fun listMedia(r: Root.Media, path: String): List<StorageEntry> {
        if (!StoragePaths.syntaxOk(path)) fail("not found")
        val prefix = if (path.isEmpty()) "" else "$path/"
        // Folders: the next part of every item's relative path below this one, with the newest change in it.
        val folders = HashMap<String, Long>()
        for (collection in r.collections) {
            resolver.query(collection, arrayOf(MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.MediaColumns.DATE_MODIFIED), "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ?", arrayOf("$prefix%"), null)?.use { c ->
                while (c.moveToNext()) {
                    val rel = c.getString(0) ?: continue
                    val rest = rel.removePrefix(prefix).trimEnd('/')
                    if (rest.isEmpty()) continue
                    val name = rest.substringBefore('/')
                    if (!StoragePaths.nameOk(name)) continue
                    folders[name] = maxOf(folders[name] ?: 0L, c.getLong(1) * 1000)
                }
            }
        }
        return folders.map { (name, modified) -> StorageEntry(name, StoragePaths.join(path, name), true, 0u, modified.toULong(), null, false, null) } +
            mediaItems(r, path).map { it.entry }
    }

    // ---- Uploads ----

    override fun create(root: String, dirPath: String, name: String, mime: String?, size: ULong): String {
        val safe = StoragePaths.safeName(name) ?: fail("that name cannot be used here")
        val handle = synchronized(this) { "u${++nextHandle}" }
        when (val r = root(root)) {
            is Root.Files -> {
                val dir = StoragePaths.resolve(r.dir, dirPath)?.takeIf { it.isDirectory } ?: fail("that folder is not there")
                val avail = runCatching { StatFs(dir.path).availableBytes }.getOrDefault(Long.MAX_VALUE)
                if (size.toLong() > avail) fail("not enough space here")
                val tmp = File(dir, ".axihub-upload-$handle")
                uploads[handle] = Upload(Target.Temp(tmp, dir, safe, r.dir), tmp.outputStream())
            }
            is Root.Media -> {
                if (!r.writable) fail("this folder can't take files")
                if (!StoragePaths.syntaxOk(dirPath)) fail("that folder is not there")
                val values = ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, safe)
                    mime?.let { put(MediaStore.MediaColumns.MIME_TYPE, it) }
                    // Downloads only: whatever folder was asked lies under Download/.
                    put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/" + (if (dirPath.isEmpty()) "" else "$dirPath/"))
                    put(MediaStore.MediaColumns.IS_PENDING, 1)
                }
                val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values) ?: fail("could not make the file")
                val out = resolver.openOutputStream(uri, "w") ?: run { resolver.delete(uri, null, null); fail("could not write the file") }
                uploads[handle] = Upload(Target.Pending(uri), out)
            }
        }
        log("files: another device is adding a file here")
        return handle
    }

    override fun write(handle: String, data: ByteArray) {
        val u = uploads[handle] ?: fail("that upload is not open")
        try {
            u.out.write(data)
        } catch (e: java.io.IOException) {
            fail("writing failed: ${e.message ?: "disk error"}")
        }
    }

    override fun finish(handle: String): String {
        val u = uploads.remove(handle) ?: fail("that upload is not open")
        runCatching { u.out.close() }
        return when (val t = u.target) {
            is Target.Temp -> synchronized(this) {
                // Never replace a file: the first free "name (n).ext" at the moment it lands.
                val name = StoragePaths.uniqueName(t.name) { File(t.dir, it).exists() }
                val final = File(t.dir, name)
                if (!t.tmp.renameTo(final)) {
                    t.tmp.delete()
                    fail("could not save the file")
                }
                StoragePaths.relative(t.base.canonicalFile, final.canonicalFile) ?: name
            }
            is Target.Pending -> {
                resolver.update(t.uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
                t.uri.toString()
            }
        }
    }

    override fun abort(handle: String) {
        val u = uploads.remove(handle) ?: return
        runCatching { u.out.close() }
        when (val t = u.target) {
            is Target.Temp -> t.tmp.delete()
            is Target.Pending -> runCatching { resolver.delete(t.uri, null, null) }
        }
    }

    companion object {
        const val INTERNAL = "internal"
        const val PHOTOS = "photos"
        const val MUSIC = "music"
        const val DOWNLOADS = "downloads"
        const val MAX_READ = 4 * 1024 * 1024
        const val MAX_THUMB = 1024 * 1024
        const val MAX_CHILDREN = 20_000
    }
}
