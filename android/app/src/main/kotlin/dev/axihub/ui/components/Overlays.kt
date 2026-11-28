package dev.axihub.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import dev.axihub.ui.theme.LocalReducedMotion
import dev.axihub.ui.theme.Springs
import dev.axihub.ui.theme.Tt
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

// ---- Snackbar ----

data class SnackMessage(val text: String, val action: String? = null, val onAction: (() -> Unit)? = null, val id: Long = System.nanoTime())

/** One snackbar at a time; a new message replaces the one showing. */
@Stable
class SnackState {
    var current by mutableStateOf<SnackMessage?>(null)
        private set

    fun show(text: String, action: String? = null, onAction: (() -> Unit)? = null) {
        current = SnackMessage(text, action, onAction)
    }

    fun dismiss(id: Long) {
        if (current?.id == id) current = null
    }
}

/**
 * The snackbar: ink with inverse text, 14 dp radius, 52 dp tall, an optional text action. Rises
 * 80 dp in (smooth), leaves after 3.6 s (snappy). A polite live region.
 */
@Composable
fun BoxScope.SnackHost(state: SnackState, wide: Boolean) {
    val msg = state.current ?: return
    val c = Tt.colors
    val reduced = LocalReducedMotion.current
    val rise = remember(msg.id) { Animatable(if (reduced) 0f else 1f) }
    LaunchedEffect(msg.id) {
        if (!reduced) rise.animateTo(0f, Springs.smooth())
        delay(3_600)
        if (!reduced) rise.animateTo(1f, Springs.snappy())
        state.dismiss(msg.id)
    }
    Row(
        Modifier
            .align(Alignment.BottomCenter)
            .windowInsetsPadding(WindowInsets.navigationBars)
            .padding(16.dp)
            .then(if (wide) Modifier.width(480.dp) else Modifier.fillMaxWidth())
            .graphicsLayer { translationY = rise.value * 80.dp.toPx(); alpha = 1f - rise.value }
            .shadow(12.dp, Tt.r14, ambientColor = c.popShadow, spotColor = c.popShadow)
            .clip(Tt.r14)
            .background(c.ink)
            .heightIn(min = 52.dp)
            .padding(start = 18.dp, end = 8.dp, top = 6.dp, bottom = 6.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(msg.text, style = Tt.type.body, color = c.inkInv, modifier = Modifier.weight(1f))
        if (msg.action != null) {
            Spacer(Modifier.width(8.dp))
            Text(
                msg.action, style = Tt.type.button, color = c.inkInv,
                modifier = Modifier
                    .clip(Tt.pill)
                    .clickable(role = Role.Button) { msg.onAction?.invoke(); state.dismiss(msg.id) }
                    .heightIn(min = 40.dp)
                    .padding(horizontal = 14.dp, vertical = 10.dp),
            )
        }
    }
}

// ---- Dialog ----

/**
 * Renders dialogs and prompts in the page instead of in a window of their own. Only for the
 * screen renders (a window is not part of the page's picture); the app always uses windows.
 */
val LocalInlineDialogs = androidx.compose.runtime.staticCompositionLocalOf { false }

/** A window over the app, or the same content inline over a scrim (renders). */
@Composable
fun Overlay(onDismiss: () -> Unit, dismissible: Boolean, fullScreen: Boolean, content: @Composable () -> Unit) {
    if (LocalInlineDialogs.current) {
        Box(Modifier.fillMaxSize().then(if (fullScreen) Modifier else Modifier.background(Tt.colors.scrim)), contentAlignment = Alignment.Center) { content() }
        return
    }
    Dialog(
        onDismissRequest = { if (dismissible) onDismiss() },
        properties = DialogProperties(
            usePlatformDefaultWidth = false, dismissOnBackPress = dismissible, dismissOnClickOutside = dismissible,
            decorFitsSystemWindows = !fullScreen,
        ),
    ) {
        if (!fullScreen) (LocalView.current.parent as? DialogWindowProvider)?.window?.setDimAmount(if (Tt.colors.isDark) 0.55f else 0.32f)
        content()
    }
}

/**
 * A dialog: paper, 28 dp radius, 24 dp padding, up to 360 dp wide; opens from scale 0.94 and
 * opacity 0 (snappy). Focus is trapped in it and returned on close (a real window).
 */
@Composable
fun TtDialog(
    onDismiss: () -> Unit,
    title: String,
    dismissible: Boolean = true,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = Tt.colors
    val reduced = LocalReducedMotion.current
    Overlay(onDismiss, dismissible, fullScreen = false) {
        val enter = remember { Animatable(if (reduced) 1f else 0f) }
        LaunchedEffect(Unit) { if (!reduced) enter.animateTo(1f, Springs.snappy()) }
        Column(
            Modifier
                .padding(24.dp)
                .widthIn(max = 360.dp)
                .fillMaxWidth()
                .graphicsLayer { val s = 0.94f + 0.06f * enter.value; scaleX = s; scaleY = s; alpha = enter.value }
                .shadow(24.dp, Tt.r28, ambientColor = c.popShadow, spotColor = c.popShadow)
                .clip(Tt.r28)
                .background(c.paper)
                .padding(24.dp)
                .semantics { paneTitle = title },
            content = content,
        )
    }
}

// ---- Bottom sheet ----

/**
 * A bottom sheet over a scrim: paper, 28 dp top radius, a 32 x 4 dp handle in a 28 dp tap area.
 * Opens from the bottom (smooth). Drag down to close: past 120 dp or faster than 0.6 dp/ms,
 * otherwise it springs back. [wide]: a 640 dp sheet centred (tablet).
 */
@Composable
fun TtSheet(
    onDismiss: () -> Unit,
    title: String,
    wide: Boolean = false,
    scrim: Boolean = true,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = Tt.colors
    val reduced = LocalReducedMotion.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    var heightPx by remember { mutableStateOf(0) }
    val offset = remember { Animatable(if (reduced) 0f else 2000f) }
    var opened by remember { mutableStateOf(false) }
    LaunchedEffect(heightPx) {
        if (heightPx > 0 && !opened) {
            opened = true
            if (!reduced) {
                offset.snapTo(heightPx.toFloat())
                offset.animateTo(0f, Springs.smooth())
            } else offset.snapTo(0f)
        }
    }
    fun close() {
        scope.launch {
            if (!reduced) offset.animateTo(heightPx.toFloat().coerceAtLeast(1f), Springs.snappy())
            onDismiss()
        }
    }
    Box(Modifier.fillMaxSize()) {
        if (scrim) {
            val fade = if (heightPx > 0) (1f - offset.value / heightPx).coerceIn(0f, 1f) else 0f
            Box(
                Modifier.fillMaxSize().graphicsLayer { alpha = fade }.background(c.scrim)
                    .clickable(remember { MutableInteractionSource() }, indication = null) { close() },
            )
        }
        val drag = rememberDraggableState { d -> scope.launch { offset.snapTo((offset.value + d).coerceAtLeast(0f)) } }
        Column(
            Modifier
                .align(Alignment.BottomCenter)
                .then(if (wide) Modifier.width(640.dp) else Modifier.fillMaxWidth())
                .onSizeChanged { heightPx = it.height }
                .offset { IntOffset(0, offset.value.roundToInt()) }
                .shadow(24.dp, Tt.sheetTop, ambientColor = c.popShadow, spotColor = c.popShadow)
                .clip(Tt.sheetTop)
                .background(c.paper)
                .clickable(remember { MutableInteractionSource() }, indication = null) { }
                .draggable(
                    drag, Orientation.Vertical,
                    onDragStopped = { velocity ->
                        val dpPerMs = with(density) { velocity.toDp().value } / 1000f
                        if (offset.value > with(density) { 120.dp.toPx() } || dpPerMs > 0.6f) close()
                        else scope.launch { offset.animateTo(0f, Springs.smooth()) }
                    },
                )
                .windowInsetsPadding(WindowInsets.navigationBars)
                .padding(bottom = 16.dp)
                .semantics { paneTitle = title },
        ) {
            Box(
                Modifier
                    .fillMaxWidth()
                    .heightIn(min = 28.dp)
                    .clickable(role = Role.Button, onClickLabel = "Close") { close() }
                    .semantics { contentDescription = "Close" },
                contentAlignment = Alignment.Center,
            ) {
                Box(Modifier.size(32.dp, 4.dp).clip(Tt.pill).background(c.ink3.copy(alpha = 0.6f)))
            }
            content()
        }
    }
}
