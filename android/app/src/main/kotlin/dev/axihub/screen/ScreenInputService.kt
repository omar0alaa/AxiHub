package dev.axihub.screen

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Context
import android.graphics.Path
import android.media.AudioManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.provider.Settings
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo

/**
 * "AxiHub screen control": the accessibility service that carries out a viewer's input on this
 * device while a screen session is live. It needs only two capabilities (res/xml/
 * screen_input_service.xml): performing gestures, and reading the window content, which it uses
 * for one thing only: finding the focused text field to type into. It subscribes to no
 * accessibility events, and it does nothing at all unless [ScreenSource] hands it input for a
 * live session that accepted control.
 *
 * Touches become continued strokes through [GestureBuilder] (one segment in flight at a time),
 * keys become global actions (volume through AudioManager), text is set into the focused field.
 * Everything runs on its own thread; `dispatchGesture` reports back on it.
 */
class ScreenInputService : AccessibilityService() {
    private var thread: HandlerThread? = null
    private var handler: Handler? = null
    private var builder = GestureBuilder()
    /** The last stroke of each pointer that stays down, for `continueStroke`. */
    private val strokes = HashMap<Int, GestureDescription.StrokeDescription>()
    private var display: DisplayState? = null
    /** What this session typed into the focused password field (never logged). */
    private val secret = SecretShadow()
    private var displayReadAt = 0L

    override fun onServiceConnected() {
        super.onServiceConnected()
        val t = HandlerThread("axihub-screen-input").apply { start() }
        thread = t
        handler = Handler(t.looper)
        // A wheel notch moves the finger about as far as Android scrolls for one (64 dp), a little more.
        val density = resources.displayMetrics.density
        builder = GestureBuilder(GestureBuilder.Config(scrollStepPx = 96f * density, edgeMarginPx = 32f * density))
        current = this
        screenLog(this, "screen control service connected")
        ScreenSource.controlServiceChanged()
    }

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        disconnect()
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        disconnect()
        super.onDestroy()
    }

    private fun disconnect() {
        val wasCurrent = current === this
        if (wasCurrent) current = null
        // On the input thread, which owns it; quitSafely still runs what is queued.
        handler?.post { secret.reset() }
        if (wasCurrent) ScreenSource.controlServiceChanged()
        thread?.quitSafely()
        thread = null
        handler = null
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit

    override fun onInterrupt() = Unit

    /** Input from the viewer of the live session; [video] is the video size its coordinates refer to. */
    fun handle(events: List<ScreenInput>, video: PxSize) {
        handler?.post {
            if (ScreenSource.controlSession == null || video.width <= 0 || video.height <= 0) return@post
            val now = SystemClock.uptimeMillis()
            val d = displayState(now) ?: return@post
            builder.setBounds(d.size)
            for (e in events) {
                when (e) {
                    is ScreenInput.Touch -> {
                        val at = VideoGeometry.videoToDisplay(e.x, e.y, video, d.size, clamp = e.action != TouchAction.DOWN)
                        builder.touch(e.action, e.pointer, at, now, e.tMs)
                    }
                    is ScreenInput.Scroll -> VideoGeometry.videoToDisplay(e.x, e.y, video, d.size, clamp = true)?.let { builder.scroll(it, e.dx, e.dy) }
                    is ScreenInput.Key -> key(e.key)
                    is ScreenInput.Text -> if (!type(e.text)) screenLog(this, "typed text had no field to go to")
                }
            }
            pump()
        }
    }

    /** The session ended (or touch was switched off): lift every finger still down, forget what was typed. */
    fun sessionEnded() {
        handler?.post {
            builder.release()?.let { dispatch(it) }
            strokes.clear()
            secret.reset()
        }
    }

    /** The display in its current rotation, read again at most every 250 ms. */
    private fun displayState(now: Long): DisplayState? {
        if (display == null || now - displayReadAt > 250) {
            display = ScreenDisplay.read(this) ?: display
            displayReadAt = now
        }
        return display
    }

    private val tick = Runnable { pump() }

    private fun pump() {
        val h = handler ?: return
        val now = SystemClock.uptimeMillis()
        builder.tick(now)
        builder.next(now)?.let { dispatch(it) }
        h.removeCallbacks(tick)
        if (builder.busy) h.postDelayed(tick, TICK_MS)
    }

    private fun dispatch(segment: GestureSegment) {
        val h = handler ?: return
        val gesture = GestureDescription.Builder()
        for (s in segment.strokes) {
            val path = Path().apply {
                moveTo(s.path.first().x, s.path.first().y)
                for (p in s.path.drop(1)) lineTo(p.x, p.y)
            }
            val previous = if (s.continues) strokes[s.pointer] else null
            val stroke = try {
                previous?.continueStroke(path, 0, segment.durationMs, s.willContinue)
                    ?: GestureDescription.StrokeDescription(path, 0, segment.durationMs, s.willContinue)
            } catch (e: Exception) {
                GestureDescription.StrokeDescription(path, 0, segment.durationMs, s.willContinue)
            }
            if (s.willContinue) strokes[s.pointer] = stroke else strokes.remove(s.pointer)
            gesture.addStroke(stroke)
        }
        val sent = try {
            dispatchGesture(
                gesture.build(),
                object : GestureResultCallback() {
                    override fun onCompleted(gestureDescription: GestureDescription?) {
                        builder.completed(segment.id)
                        pump()
                    }

                    override fun onCancelled(gestureDescription: GestureDescription?) {
                        builder.cancelled(segment.id)
                        segment.strokes.forEach { strokes.remove(it.pointer) }
                        pump()
                    }
                },
                h,
            )
        } catch (e: Exception) {
            screenLog(this, "a gesture was refused: ${e.message}")
            false
        }
        if (!sent) {
            builder.cancelled(segment.id)
            segment.strokes.forEach { strokes.remove(it.pointer) }
        }
    }

    private fun key(key: ScreenKey) {
        val ok = when (key) {
            ScreenKey.BACK -> performGlobalAction(GLOBAL_ACTION_BACK)
            ScreenKey.HOME -> performGlobalAction(GLOBAL_ACTION_HOME)
            ScreenKey.RECENTS -> performGlobalAction(GLOBAL_ACTION_RECENTS)
            ScreenKey.NOTIFICATIONS -> performGlobalAction(GLOBAL_ACTION_NOTIFICATIONS)
            // Locking ends the session (the screen turns off).
            ScreenKey.LOCK -> performGlobalAction(GLOBAL_ACTION_LOCK_SCREEN)
            ScreenKey.VOLUME_UP -> volume(AudioManager.ADJUST_RAISE)
            ScreenKey.VOLUME_DOWN -> volume(AudioManager.ADJUST_LOWER)
        }
        if (!ok) screenLog(this, "the ${key.name.lowercase()} key did nothing")
    }

    /** No global action exists for volume: adjust the stream Android would pick for the keys, with its panel. */
    private fun volume(direction: Int): Boolean = runCatching {
        getSystemService(AudioManager::class.java).adjustSuggestedStreamVolume(direction, AudioManager.USE_DEFAULT_STREAM_TYPE, AudioManager.FLAG_SHOW_UI)
        true
    }.getOrDefault(false)

    /**
     * Types into the focused field at its cursor; false when there is no editable field. Nothing
     * typed is ever logged.
     */
    private fun type(text: String): Boolean {
        if (text.isEmpty()) return true
        val node = findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: rootInActiveWindow?.findFocus(AccessibilityNodeInfo.FOCUS_INPUT) ?: return false
        // This app's own viewer keyboard field (both ends on one device): typing there would loop.
        if (node.packageName == packageName && node.contentDescription?.toString() == KEYBOARD_FIELD_DESCRIPTION) return false
        if (text == TextEdit.ENTER) {
            if (Build.VERSION.SDK_INT >= 30 && node.performAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id)) return true
            // Without an Enter action, only a multi-line field takes a line break.
            if (node.isPassword || !node.isMultiLine) return false
        }
        if (!node.isEditable) return false
        val key = fieldKey(node)
        if (node.isPassword) {
            // Masked text cannot be edited in place: apply the input to what this session typed here.
            val reported = if (node.isShowingHintText) 0 else node.text?.length
            val next = secret.next(key, reported, text)
            val set = setText(node, next, next.length)
            if (set) secret.commit(key, next)
            return set
        }
        secret.focusSeen(key)
        val result = TextEdit.apply(node.text, node.textSelectionStart, node.textSelectionEnd, text, showingHint = node.isShowingHintText)
        return setText(node, result.text, result.cursor)
    }

    private fun setText(node: AccessibilityNodeInfo, text: String, cursor: Int): Boolean {
        val set = node.performAction(
            AccessibilityNodeInfo.ACTION_SET_TEXT,
            Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) },
        )
        if (set) {
            node.performAction(
                AccessibilityNodeInfo.ACTION_SET_SELECTION,
                Bundle().apply {
                    putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, cursor)
                    putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, cursor)
                },
            )
        }
        return set
    }

    /**
     * Which field this is: its window, its resource name when the app gave one, and the node's
     * identity (AccessibilityNodeInfo's equality and hash are its window and source node).
     */
    private fun fieldKey(node: AccessibilityNodeInfo): String = "${node.windowId}:${node.viewIdResourceName.orEmpty()}:${node.hashCode()}"

    companion object {
        private const val TICK_MS = 100L

        /** The connected service, or null when the user has not switched it on (or Android unbound it). */
        @Volatile var current: ScreenInputService? = null
            private set

        /** Whether the user switched the service on in Accessibility settings (it may not be bound yet). */
        fun isEnabled(context: Context): Boolean {
            val enabled = Settings.Secure.getString(context.contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES) ?: return false
            val me = android.content.ComponentName(context, ScreenInputService::class.java)
            return enabled.split(':').any { android.content.ComponentName.unflattenFromString(it) == me }
        }
    }
}
