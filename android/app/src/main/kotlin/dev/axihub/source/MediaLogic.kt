package dev.axihub.source

import dev.axihub.core.MediaAction
import dev.axihub.core.MediaPlayback
import dev.axihub.core.PostedMediaSession

/*
 * The media source's logic, free of Android classes (JVM tests): a player's session as the
 * contract's, and the pacing of updates.
 */

/** What a `MediaController` says about one session, as plain values. */
data class PlayerFacts(
    val token: String,
    val packageName: String,
    val appName: String,
    val title: String?,
    val artist: String?,
    val album: String?,
    val durationMs: Long?,
    /** `PlaybackState.STATE_*`. */
    val playbackState: Int,
    val positionMs: Long?,
    /** When the position was read, in `elapsedRealtime` milliseconds (as PlaybackState keeps it). */
    val positionUpdatedElapsed: Long?,
    val speed: Float,
    /** `PlaybackState.ACTION_*` bits. */
    val actions: Long,
    /** The shell's own identity of the picture, or null when the session has none. */
    val artKey: String?,
)

object MediaMapping {
    // PlaybackState constants (android.media.session.PlaybackState), repeated for JVM tests.
    const val STATE_STOPPED = 1
    const val STATE_PAUSED = 2
    const val STATE_PLAYING = 3
    const val STATE_FAST_FORWARDING = 4
    const val STATE_REWINDING = 5
    const val STATE_BUFFERING = 6
    const val STATE_CONNECTING = 8
    const val ACTION_STOP = 1L
    const val ACTION_PAUSE = 2L
    const val ACTION_PLAY = 4L
    const val ACTION_SKIP_TO_PREVIOUS = 16L
    const val ACTION_SKIP_TO_NEXT = 32L
    const val ACTION_SEEK_TO = 256L
    const val ACTION_PLAY_PAUSE = 512L

    fun state(s: Int): MediaPlayback = when (s) {
        STATE_PLAYING, STATE_FAST_FORWARDING, STATE_REWINDING -> MediaPlayback.PLAYING
        STATE_PAUSED -> MediaPlayback.PAUSED
        STATE_BUFFERING, STATE_CONNECTING -> MediaPlayback.BUFFERING
        else -> MediaPlayback.STOPPED
    }

    fun actions(bits: Long): List<MediaAction> = buildList {
        val play = bits and ACTION_PLAY != 0L
        val pause = bits and ACTION_PAUSE != 0L
        if (play) add(MediaAction.PLAY)
        if (pause) add(MediaAction.PAUSE)
        if (bits and ACTION_PLAY_PAUSE != 0L || (play && pause)) add(MediaAction.TOGGLE)
        if (bits and ACTION_SKIP_TO_NEXT != 0L) add(MediaAction.NEXT)
        if (bits and ACTION_SKIP_TO_PREVIOUS != 0L) add(MediaAction.PREVIOUS)
        if (bits and ACTION_SEEK_TO != 0L) add(MediaAction.SEEK)
        if (bits and ACTION_STOP != 0L) add(MediaAction.STOP)
    }

    /**
     * The contract's session. The position is read at [nowElapsed] (`elapsedRealtime`) and
     * dated on the wall clock [nowWall], so another device can advance it by the rate.
     */
    fun posted(f: PlayerFacts, nowWall: Long, nowElapsed: Long): PostedMediaSession {
        val at = f.positionUpdatedElapsed?.takeIf { it > 0 }
        val positionAt = if (at != null) nowWall - (nowElapsed - at).coerceAtLeast(0) else nowWall
        return PostedMediaSession(
            id = f.token,
            appId = f.packageName,
            appName = f.appName,
            title = f.title?.trim().orEmpty(),
            artist = f.artist?.trim().orEmpty(),
            album = f.album?.trim().orEmpty(),
            durationMs = f.durationMs?.takeIf { it > 0 }?.toULong(),
            positionMs = f.positionMs?.takeIf { it >= 0 }?.toULong(),
            positionAt = positionAt.coerceAtLeast(0).toULong(),
            rate = if (f.speed > 0f) f.speed.toDouble() else 1.0,
            state = state(f.playbackState),
            actions = actions(f.actions),
            artKey = f.artKey,
        )
    }

    /**
     * The sessions to report, the current one first: playing ones before the rest (Android lists
     * the most recently active first already). AxiHub's own sessions are left out, as are sessions
     * with nothing to show (no title and stopped).
     */
    fun order(sessions: List<PlayerFacts>, ownPackage: String): List<PlayerFacts> =
        sessions.filter { it.packageName != ownPackage }
            .filter { !(it.title.isNullOrBlank() && state(it.playbackState) == MediaPlayback.STOPPED) }
            .sortedBy { if (state(it.playbackState) == MediaPlayback.PLAYING) 0 else 1 }
            .take(16)

    /** A cheap identity for a picture: the session's track and the bitmap's size and generation. */
    fun artKey(packageName: String, title: String?, artist: String?, album: String?, width: Int, height: Int, generation: Int): String =
        "${packageName.hashCode().toUInt().toString(16)}-${listOf(title, artist, album).joinToString("|").hashCode().toUInt().toString(16)}-${width}x$height-$generation"
}

/**
 * At most one update every [intervalMs] (four a second, docs/10): a change inside the window is
 * held and the newest goes out when it ends. Pure, driven by the caller's clock.
 */
class Pacer(private val intervalMs: Long = 250) {
    private var lastSent = Long.MIN_VALUE / 2
    private var pending = false

    /** A change happened at [now]: returns 0 to send now, or how long to wait before sending. */
    @Synchronized
    fun offer(now: Long): Long {
        val wait = lastSent + intervalMs - now
        if (wait <= 0) {
            lastSent = now
            pending = false
            return 0
        }
        if (pending) return -1
        pending = true
        return wait
    }

    /** The held change was sent at [now]. */
    @Synchronized
    fun sent(now: Long) {
        lastSent = now
        pending = false
    }
}
