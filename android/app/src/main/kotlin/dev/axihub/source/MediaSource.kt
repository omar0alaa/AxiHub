package dev.axihub.source

import android.content.ComponentName
import android.content.Context
import android.database.ContentObserver
import android.graphics.Bitmap
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.provider.Settings
import dev.axihub.core.MediaAction
import dev.axihub.core.MediaVolume
import dev.axihub.sync.AxiNotificationListener
import dev.axihub.sync.PhoneGateway
import java.io.ByteArrayOutputStream

/**
 * What plays on this device, as a `media` source (docs/10, "Media"): the active media sessions,
 * which Android shows an app only through its notification listener, sent with `media_set` on
 * every real change (at most four a second, [Pacer]); pictures on `media_art_requested`;
 * transport commands and the media volume from other devices.
 *
 * Runs on its own handler thread: session callbacks arrive there, and so do the commands.
 */
class MediaSource(
    private val context: Context,
    private val core: PhoneGateway,
    private val log: (String) -> Unit,
) {
    private val manager = context.getSystemService(MediaSessionManager::class.java)
    private val audio = context.getSystemService(AudioManager::class.java)
    private val pacer = Pacer()
    private var thread: HandlerThread? = null
    private var handler: Handler? = null
    private var controllers: List<MediaController> = emptyList()
    private val callbacks = HashMap<MediaController, MediaController.Callback>()

    /** The pictures of the sessions now, by art key, for `media_art_requested`. */
    @Volatile private var pictures: Map<String, Bitmap> = emptyMap()
    @Volatile private var lastSent: Pair<List<dev.axihub.core.PostedMediaSession>, MediaVolume?>? = null

    private val sessionsChanged = MediaSessionManager.OnActiveSessionsChangedListener { list -> watch(list.orEmpty()) }
    private var volumeObserver: ContentObserver? = null

    fun start() {
        val t = HandlerThread("axihub-media").also { it.start() }
        thread = t
        val h = Handler(t.looper)
        handler = h
        h.post {
            try {
                val component = ComponentName(context, AxiNotificationListener::class.java)
                manager.addOnActiveSessionsChangedListener(sessionsChanged, component, h)
                watch(manager.getActiveSessions(component))
            } catch (e: SecurityException) {
                // Notification access was withdrawn: nothing plays as far as AxiHub can see.
                log("media: notification access is off, so players cannot be seen")
                send()
            }
            // The media volume, changed by keys or by another app.
            volumeObserver = object : ContentObserver(h) {
                override fun onChange(selfChange: Boolean) = changed()
            }.also { context.contentResolver.registerContentObserver(Settings.System.CONTENT_URI, true, it) }
        }
    }

    fun stop() {
        val h = handler ?: return
        h.post {
            runCatching { manager.removeOnActiveSessionsChangedListener(sessionsChanged) }
            callbacks.forEach { (c, cb) -> c.unregisterCallback(cb) }
            callbacks.clear()
            controllers = emptyList()
            volumeObserver?.let { context.contentResolver.unregisterContentObserver(it) }
            volumeObserver = null
            thread?.quitSafely()
        }
        handler = null
        thread = null
    }

    private fun watch(list: List<MediaController>) {
        callbacks.forEach { (c, cb) -> c.unregisterCallback(cb) }
        callbacks.clear()
        controllers = list
        for (c in list) {
            val cb = object : MediaController.Callback() {
                override fun onPlaybackStateChanged(state: PlaybackState?) = changed()
                override fun onMetadataChanged(metadata: MediaMetadata?) = changed()
                override fun onSessionDestroyed() = changed()
            }
            c.registerCallback(cb, handler)
            callbacks[c] = cb
        }
        changed()
    }

    /** A change: send now, or once the pacing window ends (the newest state then). */
    private fun changed() {
        val h = handler ?: return
        when (val wait = pacer.offer(SystemClock.elapsedRealtime())) {
            0L -> send()
            -1L -> Unit
            else -> h.postDelayed({ pacer.sent(SystemClock.elapsedRealtime()); send() }, wait)
        }
    }

    private fun send() {
        val facts = controllers.mapNotNull { runCatching { facts(it) }.getOrNull() }
        val ordered = MediaMapping.order(facts, context.packageName)
        val wall = System.currentTimeMillis()
        val elapsed = SystemClock.elapsedRealtime()
        val sessions = ordered.map { MediaMapping.posted(it, wall, elapsed) }
        val volume = volume()
        // Not on every tick of the position: only when something but the timing changed.
        val prev = lastSent
        if (prev != null && prev.second == volume && prev.first.map { it.copy(positionAt = 0u, positionMs = null) } == sessions.map { it.copy(positionAt = 0u, positionMs = null) } &&
            prev.first.zip(sessions).all { (a, b) -> a.state == b.state && kotlin.math.abs(expected(a, wall) - (b.positionMs?.toLong() ?: 0)) < 1500 }
        ) return
        lastSent = sessions to volume
        runCatching { core.mediaSet(sessions, volume) }.onFailure { log("media_set failed: ${it.message}") }
    }

    /** Where a session sent before should be now, to tell a seek from time passing. */
    private fun expected(s: dev.axihub.core.PostedMediaSession, now: Long): Long {
        val p = s.positionMs?.toLong() ?: return 0
        return if (s.state == dev.axihub.core.MediaPlayback.PLAYING) p + ((now - s.positionAt.toLong()) * s.rate).toLong() else p
    }

    private fun facts(c: MediaController): PlayerFacts {
        val md = c.metadata
        val st = c.playbackState
        val bitmap = md?.getBitmap(MediaMetadata.METADATA_KEY_ART) ?: md?.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART)
        val title = md?.getString(MediaMetadata.METADATA_KEY_TITLE) ?: md?.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE)
        val artist = md?.getString(MediaMetadata.METADATA_KEY_ARTIST) ?: md?.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST)
        val album = md?.getString(MediaMetadata.METADATA_KEY_ALBUM)
        val key = bitmap?.let { MediaMapping.artKey(c.packageName, title, artist, album, it.width, it.height, it.generationId) }
        if (key != null && bitmap != null) pictures = (pictures + (key to bitmap)).entries.toList().takeLast(8).associate { it.key to it.value }
        return PlayerFacts(
            token = "${c.packageName}#${c.sessionToken.hashCode().toUInt().toString(16)}",
            packageName = c.packageName,
            appName = appName(c.packageName),
            title = title, artist = artist, album = album,
            durationMs = md?.getLong(MediaMetadata.METADATA_KEY_DURATION),
            playbackState = st?.state ?: 0,
            positionMs = st?.position,
            positionUpdatedElapsed = st?.lastPositionUpdateTime,
            speed = st?.playbackSpeed ?: 1f,
            actions = st?.actions ?: 0L,
            artKey = key,
        )
    }

    private val labels = HashMap<String, String>()

    private fun appName(pkg: String): String = labels.getOrPut(pkg) {
        runCatching { context.packageManager.let { pm -> pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString() } }.getOrDefault(pkg)
    }

    private fun volume(): MediaVolume? {
        val a = audio ?: return null
        return runCatching {
            MediaVolume(a.getStreamVolume(AudioManager.STREAM_MUSIC).toUInt(), a.getStreamMaxVolume(AudioManager.STREAM_MUSIC).toUInt(), a.isStreamMute(AudioManager.STREAM_MUSIC))
        }.getOrNull()
    }

    // ---- What other devices ask ----

    /** `media_art_requested`: the picture as a JPEG of at most 512 px and 512 KiB. */
    fun art(artKey: String) {
        handler?.post {
            val bmp = pictures[artKey] ?: return@post
            val bytes = runCatching { jpeg(bmp) }.getOrNull() ?: return@post
            runCatching { core.mediaArt(artKey, bytes) }.onFailure { log("media_art failed: ${it.message}") }
        }
    }

    private fun jpeg(src: Bitmap): ByteArray {
        val scale = minOf(1f, 512f / maxOf(src.width, src.height).coerceAtLeast(1))
        val bmp = if (scale < 1f) Bitmap.createScaledBitmap(src, (src.width * scale).toInt().coerceAtLeast(1), (src.height * scale).toInt().coerceAtLeast(1), true) else src
        var quality = 88
        while (true) {
            val out = ByteArrayOutputStream()
            bmp.compress(Bitmap.CompressFormat.JPEG, quality, out)
            if (out.size() <= 512 * 1024 || quality <= 40) return out.toByteArray()
            quality -= 16
        }
    }

    /** `media_command_requested`, on the session another device saw. */
    fun command(sessionId: String, action: MediaAction, positionMs: ULong?) {
        handler?.post {
            val c = controllers.firstOrNull { "${it.packageName}#${it.sessionToken.hashCode().toUInt().toString(16)}" == sessionId } ?: return@post
            val t = c.transportControls
            when (action) {
                MediaAction.PLAY -> t.play()
                MediaAction.PAUSE -> t.pause()
                MediaAction.TOGGLE -> if (c.playbackState?.state == PlaybackState.STATE_PLAYING) t.pause() else t.play()
                MediaAction.NEXT -> t.skipToNext()
                MediaAction.PREVIOUS -> t.skipToPrevious()
                MediaAction.SEEK -> positionMs?.let { t.seekTo(it.toLong()) }
                MediaAction.STOP -> t.stop()
            }
        }
    }

    /** `media_volume_requested`: the device's media volume, without its panel. */
    fun volume(level: UInt) {
        handler?.post {
            val a = audio ?: return@post
            runCatching { a.setStreamVolume(AudioManager.STREAM_MUSIC, level.toInt().coerceIn(0, a.getStreamMaxVolume(AudioManager.STREAM_MUSIC)), 0) }
            changed()
        }
    }
}
