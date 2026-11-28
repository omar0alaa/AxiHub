package dev.axihub.screen

import android.content.Context
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.projection.MediaProjection
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.view.Display

/**
 * The capture of one session: the MediaProjection's single virtual display, mirroring the whole
 * display into a [VideoEncoder]'s surface, optionally [AudioCapture], and the reaction to the
 * display turning or changing size. Everything runs on one handler thread.
 *
 * Android 14 lets a MediaProjection create one virtual display only (a second
 * `createVirtualDisplay` throws), so a rotation never makes a new display: the old encoder is
 * released, a new one made at the new size, and the display resized and pointed at its surface
 * (`VirtualDisplay.resize`, `setSurface`, available on every version). The new encoder starts
 * with its parameter sets and a key frame, after `changed` was reported (the contract's order).
 */
class CapturePipeline(
    context: Context,
    private val projection: MediaProjection,
    private val request: ScreenRequest,
    private val wantAudio: Boolean,
    private val listener: Listener,
) {
    interface Listener {
        /** The capture runs; called before the first packet. */
        fun started(size: PxSize, rotation: Int, audio: Boolean, wholeDisplay: Boolean)
        fun video(packet: VideoPacket)
        fun audio(ptsUs: Long, data: ByteArray)
        /** A new size or rotation; called before the new config packet and key frame. */
        fun changed(size: PxSize, rotation: Int, wholeDisplay: Boolean)
        fun failed(reason: String)
        /** The system ended the projection (the user stopped it from the system, the screen locked, another capture began). */
        fun projectionStopped()
        fun log(message: String)
    }

    /** The application, not the service: [ScreenSource] keeps the pipeline in a static field. */
    private val context: Context = context.applicationContext
    private val thread = HandlerThread("axihub-screen-capture").apply { start() }
    private val handler = Handler(thread.looper)
    private var display: DisplayState? = null
    private var virtualDisplay: VirtualDisplay? = null
    private var encoder: VideoEncoder? = null
    private var audio: AudioCapture? = null
    private var bitrate = request.bitrate
    @Volatile private var stopping = false
    /** The captured content's size from Android 14's callback; null before it reports. */
    private var captured: PxSize? = null

    /** The video size in effect, for mapping the viewer's touches. */
    @Volatile var videoSize: PxSize = PxSize(0, 0)
        private set

    /** False when the system captures something other than the whole display (one app's window): touches cannot be placed then. */
    @Volatile var wholeDisplay = true
        private set

    private val callback = object : MediaProjection.Callback() {
        override fun onStop() {
            if (!stopping) listener.projectionStopped()
        }

        override fun onCapturedContentResize(width: Int, height: Int) {
            // Android 14+: the size of what is captured (the display after a turn, or one app's window).
            handler.post {
                captured = PxSize(width, height)
                updateWhole()
                reconfigure()
            }
        }

        override fun onCapturedContentVisibilityChanged(isVisible: Boolean) {
            listener.log("captured content ${if (isVisible) "visible" else "hidden"}")
        }
    }

    private val displayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) = Unit
        override fun onDisplayRemoved(displayId: Int) = Unit
        override fun onDisplayChanged(displayId: Int) {
            if (displayId == Display.DEFAULT_DISPLAY) reconfigure()
        }
    }

    fun start() {
        handler.post {
            try {
                // Mandatory from Android 14: createVirtualDisplay throws without a registered callback.
                projection.registerCallback(callback, handler)
                val d = ScreenDisplay.read(context) ?: error("cannot read the display")
                display = d
                val enc = openEncoder(d.size)
                encoder = enc
                videoSize = enc.size
                virtualDisplay = projection.createVirtualDisplay(
                    "AxiHub screen", enc.size.width, enc.size.height, d.densityDpi,
                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, enc.surface, null, handler,
                ) ?: error("the system gave no virtual display")
                val withAudio = wantAudio && startAudio()
                listener.log("capturing ${d.size} at ${d.rotation}° as ${enc.size} (${enc.describe()}), ${request.maxFps} fps, ${bitrate / 1000} kbit/s, sound ${if (withAudio) "on" else "off"}")
                listener.started(enc.size, d.rotation, withAudio, wholeDisplay)
                enc.start()
                context.getSystemService(DisplayManager::class.java).registerDisplayListener(displayListener, handler)
            } catch (e: Exception) {
                if (!stopping) listener.failed(e.message ?: e.javaClass.simpleName)
            }
        }
    }

    private fun startAudio(): Boolean {
        val reason = AudioCapture.unavailableReason(context)
        if (reason != null) {
            listener.log("no sound: $reason")
            return false
        }
        return try {
            audio = AudioCapture(
                projection,
                onPacket = { pts, data -> listener.audio(pts, data) },
                onError = { e -> listener.log("sound stopped: ${e.message}") },
            ).also { it.start() }
            true
        } catch (e: Exception) {
            listener.log("no sound: ${e.message}")
            audio = null
            false
        }
    }

    /** The first encoder that accepts a size, from the requested one down (some refuse sizes they advertise). */
    private fun openEncoder(displaySize: PxSize): VideoEncoder {
        val first = VideoGeometry.videoSize(displaySize, request.maxSize)
        var lastError: Exception? = null
        for (size in listOf(first) + VideoGeometry.fallbackSizes(displaySize, first)) {
            val enc = VideoEncoder(size, bitrate, request.maxFps, onPacket = ::emit, onError = ::encoderFailed)
            try {
                enc.prepare()
                return enc
            } catch (e: Exception) {
                lastError = e
                listener.log("the encoder refused $size: ${e.message}")
                enc.release()
            }
        }
        throw IllegalStateException("no H.264 encoder accepted the screen size", lastError)
    }

    private fun emit(packet: VideoPacket) {
        if (!stopping) listener.video(packet)
    }

    private fun encoderFailed(e: Throwable) {
        if (!stopping) handler.post { listener.failed("the encoder stopped: ${e.message ?: e.javaClass.simpleName}") }
    }

    private fun updateWhole() {
        val c = captured ?: return
        val d = display ?: return
        val whole = VideoGeometry.isWholeDisplay(c, d.size)
        if (whole != wholeDisplay) listener.log(if (whole) "capturing the whole display again" else "the system captures only part of the screen ($c): touches are off")
        wholeDisplay = whole
    }

    /** On the handler thread: follows a turn or a size change of the display. */
    private fun reconfigure() {
        if (stopping) return
        val vd = virtualDisplay ?: return
        val old = encoder ?: return
        val d = ScreenDisplay.read(context) ?: return
        val prev = display
        val wholeBefore = wholeDisplay
        display = d
        updateWhole()
        // What is captured: the display, or (Android 14+, partial sharing) the window the system reports.
        val content = captured?.takeIf { !wholeDisplay } ?: d.size
        val target = VideoGeometry.videoSize(content, request.maxSize)
        if (prev != null && prev.size == d.size && prev.rotation == d.rotation && target == old.size) {
            // Same picture, but touches may have been switched off or on (partial capture).
            if (wholeBefore != wholeDisplay) listener.changed(old.size, d.rotation, wholeDisplay)
            return
        }
        try {
            if (target == old.size) {
                // Turned by 180°: same size, new rotation. Report it and send a fresh key frame.
                listener.changed(target, d.rotation, wholeDisplay)
                old.requestKeyframe()
                return
            }
            vd.surface = null
            old.release()
            val enc = openEncoder(content)
            encoder = enc
            vd.resize(enc.size.width, enc.size.height, d.densityDpi)
            vd.surface = enc.surface
            videoSize = enc.size
            listener.log("display now ${d.size} at ${d.rotation}°: video ${enc.size}")
            listener.changed(enc.size, d.rotation, wholeDisplay)
            enc.start()
        } catch (e: Exception) {
            listener.failed("could not follow the screen's new size: ${e.message ?: e.javaClass.simpleName}")
        }
    }

    fun requestKeyframe() {
        handler.post { encoder?.requestKeyframe() }
    }

    /**
     * Runs [block] on the capture thread with the current video size and rotation, so a change
     * reported from elsewhere (the control service binding) is ordered with the size changes.
     */
    fun onCaptureThread(block: (size: PxSize, rotation: Int, wholeDisplay: Boolean) -> Unit) {
        handler.post {
            if (stopping || encoder == null) return@post
            block(videoSize, display?.rotation ?: 0, wholeDisplay)
        }
    }

    fun setBitrate(bps: Int) {
        handler.post {
            bitrate = bps
            encoder?.setBitrate(bps)
        }
    }

    /** Releases everything and ends the projection. Safe to call more than once and from any thread. */
    fun stop() {
        if (stopping) return
        stopping = true
        handler.post {
            runCatching { context.getSystemService(DisplayManager::class.java).unregisterDisplayListener(displayListener) }
            audio?.stop()
            audio = null
            runCatching { virtualDisplay?.surface = null }
            encoder?.release()
            encoder = null
            runCatching { virtualDisplay?.release() }
            virtualDisplay = null
            runCatching { projection.unregisterCallback(callback) }
            runCatching { projection.stop() }
            thread.quitSafely()
        }
    }

    companion object {
        /** Android 14 and later: the consent prompt can force the whole screen, and the content-resize callback exists. */
        val hasProjectionConfig get() = Build.VERSION.SDK_INT >= 34
    }
}
