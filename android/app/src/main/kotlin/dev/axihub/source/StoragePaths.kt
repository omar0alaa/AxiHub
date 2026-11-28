package dev.axihub.source

import dev.axihub.core.StorageEntry
import dev.axihub.core.StorageSort
import java.io.File

/**
 * Paths from another device, treated as hostile (docs/10, Storage rules): the core already
 * refuses anything that is not plain relative syntax; this provider checks again, resolves the
 * path under its root, and accepts it only if the canonical file is still inside that root (a
 * link pointing out of it is neither listed nor followed) and not under `Android/data` or
 * `Android/obb`. Pure (java.io only), tested on temporary folders.
 */
object StoragePaths {
    private val DEVICE_NAMES = setOf("con", "prn", "aux", "nul") + (1..9).flatMap { listOf("com$it", "lpt$it") }

    /** Plain relative syntax: "" for the root, else "/"-separated names, none of them "." or "..". */
    fun syntaxOk(path: String): Boolean {
        if (path.isEmpty()) return true
        if (path.length > 4096 || path.startsWith('/') || path.endsWith('/')) return false
        if (path.any { it == '\\' || it == ':' || it < ' ' || it == '\u007f' }) return false
        return path.split('/').all { nameOk(it) }
    }

    /** One name: not empty, not "." or "..", no trailing dot or space, not a reserved device name. */
    fun nameOk(name: String): Boolean {
        if (name.isEmpty() || name == "." || name == ".." || name.length > 255) return false
        if (name.endsWith('.') || name.endsWith(' ')) return false
        if (name.any { it == '/' || it == '\\' || it == ':' || it < ' ' }) return false
        return name.substringBefore('.').lowercase() !in DEVICE_NAMES
    }

    /** Folders other devices never see: other apps' private storage. */
    fun excluded(relative: String): Boolean {
        val p = relative.trim('/').lowercase()
        return p == "android/data" || p.startsWith("android/data/") || p == "android/obb" || p.startsWith("android/obb/")
    }

    /**
     * The file [path] names under [root], or null when it is malformed, excluded, or resolves
     * (through a link) outside the root. The file need not exist.
     */
    fun resolve(root: File, path: String): File? {
        if (!syntaxOk(path) || excluded(path)) return null
        val base = real(root) ?: return null
        val target = if (path.isEmpty()) base else File(base, path)
        val canonical = real(target) ?: return null
        if (!inside(base, canonical)) return null
        // A link inside the root that points to the excluded folders is excluded too.
        val rel = relative(base, canonical) ?: return null
        return if (excluded(rel)) null else canonical
    }

    /**
     * The real path with every link followed (`toRealPath`, which follows links on every platform,
     * unlike `canonicalFile`). A file that does not exist yet (an upload's target) is its real
     * parent plus its name.
     */
    private fun real(f: File): File? = try {
        f.toPath().toRealPath().toFile()
    } catch (_: java.nio.file.NoSuchFileException) {
        f.absoluteFile.parentFile?.let { real(it) }?.let { File(it, f.name) }
    } catch (_: Exception) {
        null
    }

    fun inside(base: File, f: File): Boolean = f.path == base.path || f.path.startsWith(base.path.trimEnd(File.separatorChar) + File.separatorChar)

    /** [f]'s path relative to [base] with "/" separators, or null when it is not inside. */
    fun relative(base: File, f: File): String? {
        if (f.path == base.path) return ""
        val prefix = base.path.trimEnd(File.separatorChar) + File.separatorChar
        if (!f.path.startsWith(prefix)) return null
        return f.path.substring(prefix.length).replace(File.separatorChar, '/')
    }

    /** Joins a folder path and a name: "" + "a" is "a", "x/y" + "a" is "x/y/a". */
    fun join(dir: String, name: String) = if (dir.isEmpty()) name else "$dir/$name"

    /** A safe name for an upload: the last part of what was sent, without separators or control characters. */
    fun safeName(name: String): String? {
        val n = name.substringAfterLast('/').substringAfterLast('\\').filter { it >= ' ' && it != ':' }.trim().trimEnd('.', ' ')
        return n.takeIf { nameOk(it) }
    }

    /** "name.ext", or the first of "name (1).ext", "name (2).ext"... that is free. Never replaces a file. */
    fun uniqueName(name: String, taken: (String) -> Boolean): String {
        if (!taken(name)) return name
        val dot = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
        val stem = name.substring(0, dot)
        val ext = name.substring(dot)
        var i = 1
        while (true) {
            val candidate = "$stem ($i)$ext"
            if (!taken(candidate)) return candidate
            i++
        }
    }

    /**
     * One page of a folder: folders first, then by [sort] (names ignoring case; ties by name),
     * from [cursor] (an offset, as text) for [limit] entries. Returns the page and the next cursor.
     */
    fun page(entries: List<StorageEntry>, cursor: String?, limit: Int, sort: StorageSort, descending: Boolean): Pair<List<StorageEntry>, String?> {
        val byName = compareBy<StorageEntry> { it.name.lowercase() }.thenBy { it.name }
        fun order(c: Comparator<StorageEntry>) = if (descending) c.reversed() else c
        // Descending turns the chosen key around; ties (folders all have size 0) stay A to Z.
        val key: Comparator<StorageEntry> = when (sort) {
            StorageSort.NAME -> order(byName)
            StorageSort.MODIFIED -> order(compareBy { it.modified }).then(byName)
            StorageSort.SIZE -> order(compareBy { it.size }).then(byName)
        }
        val ordered = entries.sortedWith(compareBy<StorageEntry> { if (it.dir) 0 else 1 }.then(key))
        val from = cursor?.toIntOrNull()?.coerceIn(0, ordered.size) ?: 0
        val n = limit.coerceIn(1, MAX_PAGE)
        val page = ordered.drop(from).take(n)
        val next = (from + page.size).takeIf { it < ordered.size }?.toString()
        return page to next
    }

    /** The contract's limits: 500 entries a page (0 means 200). */
    const val MAX_PAGE = 500
    const val DEFAULT_PAGE = 200

    /** The MIME type from a name's extension, for listings. */
    fun mimeOf(name: String): String? = when (name.substringAfterLast('.', "").lowercase()) {
        "jpg", "jpeg" -> "image/jpeg"
        "png" -> "image/png"
        "gif" -> "image/gif"
        "webp" -> "image/webp"
        "heic" -> "image/heic"
        "heif" -> "image/heif"
        "mp4" -> "video/mp4"
        "mkv" -> "video/x-matroska"
        "webm" -> "video/webm"
        "3gp" -> "video/3gpp"
        "mov" -> "video/quicktime"
        "mp3" -> "audio/mpeg"
        "m4a" -> "audio/mp4"
        "aac" -> "audio/aac"
        "ogg", "opus" -> "audio/ogg"
        "flac" -> "audio/flac"
        "wav" -> "audio/wav"
        "pdf" -> "application/pdf"
        "txt" -> "text/plain"
        "zip" -> "application/zip"
        "apk" -> "application/vnd.android.package-archive"
        "doc" -> "application/msword"
        "docx" -> "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        "xlsx" -> "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        "pptx" -> "application/vnd.openxmlformats-officedocument.presentationml.presentation"
        else -> null
    }

    /** Pictures and videos (and sound with embedded art) can have a thumbnail. */
    fun thumbnailable(mime: String?): Boolean = mime != null && (mime.startsWith("image/") || mime.startsWith("video/"))
}
