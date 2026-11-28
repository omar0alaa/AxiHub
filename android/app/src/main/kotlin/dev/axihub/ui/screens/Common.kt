package dev.axihub.ui.screens

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import dev.axihub.hub.HubState
import dev.axihub.hub.LocalPrefs
import dev.axihub.setup.AutoStartCheck
import dev.axihub.setup.Issue
import dev.axihub.setup.Restrictions
import dev.axihub.setup.SystemAccess
import dev.axihub.setup.SystemChecks
import dev.axihub.ui.LocalForm
import dev.axihub.ui.components.TtAppBar
import dev.axihub.ui.theme.Tt

/** Horizontal page padding: the form's gutter plus the display cutout's sides. */
@Composable
fun Modifier.gutter(): Modifier = this
    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
    .padding(horizontal = LocalForm.current.gutter)

/** Space under the last thing on a page: the gesture area plus 24 dp. */
@Composable
fun BottomSpace(extra: Dp = 24.dp) {
    Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars))
    Spacer(Modifier.height(extra))
}

/** Whether content has scrolled under the bar (it tints to the desk) and past the large title. */
data class Scrolled(val lifted: Boolean, val pastTitle: Boolean)

@Composable
fun ScrollState.scrolled(titleDp: Dp = 56.dp): Scrolled {
    val px = with(LocalDensity.current) { titleDp.toPx() }
    return Scrolled(value > 4, value > px)
}

/**
 * A page that is one scrolling column under an app bar, on [ground] (the wall, or the desk for
 * pages whose content lies on it), with a reading width on the tablet ([readingWidth]).
 */
@Composable
fun ScrollPage(
    title: String,
    ground: Color = Tt.colors.desk,
    readingWidth: Dp = Dp.Unspecified,
    scroll: ScrollState = rememberScrollState(),
    h1: Boolean = true,
    onBack: (() -> Unit)?,
    actions: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit = {},
    /** Full-bleed content above the guttered column (a desk band). */
    header: (@Composable ColumnScope.() -> Unit)? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(Modifier.fillMaxSize().background(ground)) {
        TtAppBar(title = title, onBack = onBack, h1 = h1, background = ground, actions = actions)
        Column(Modifier.fillMaxSize().verticalScroll(scroll), horizontalAlignment = Alignment.CenterHorizontally) {
            header?.invoke(this)
            Column(
                Modifier
                    .then(if (readingWidth != Dp.Unspecified && LocalForm.current.tablet) Modifier.widthIn(max = readingWidth) else Modifier)
                    .fillMaxWidth()
                    .gutter(),
                content = {
                    content()
                    BottomSpace()
                },
            )
        }
    }
}

/**
 * A page whose answer sits at the bottom (setup steps, the pairing code, done): the content
 * scrolls, the buttons stay pinned above the gesture area, in a reading width on the tablet.
 */
@Composable
fun ColumnScope.PinnedBottom(
    maxWidth: Dp = 680.dp,
    content: @Composable ColumnScope.() -> Unit,
    bottom: @Composable ColumnScope.() -> Unit,
) {
    Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally, content = content)
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
        Column(Modifier.widthIn(max = maxWidth).fillMaxWidth().gutter().padding(top = 16.dp)) {
            bottom()
            BottomSpace(20.dp)
        }
    }
}

/** What the app can check about staying alive, refreshed whenever it comes back on screen. */
class StayingConnected(val checks: SystemChecks, val autoStart: AutoStartCheck, val issues: List<Issue>, val stepsDone: Set<String>, val refresh: () -> Unit) {
    val restricted: Boolean get() = Restrictions.looksRestricted(issues)
}

@Composable
fun rememberStayingConnected(hub: HubState, prefs: LocalPrefs): StayingConnected {
    val context = LocalContext.current
    var tick by remember { mutableIntStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { tick++ }
    val checks = remember(tick) { SystemAccess.read(context) }
    val auto = remember(tick) { SystemAccess.autoStart(context, prefs.startEvidence) }
    val done = remember(tick) { prefs.stepsDone }
    val issues = remember(checks, done, hub.lastFreeze, auto) { Restrictions.assess(checks, done, hub.lastFreeze, System.currentTimeMillis(), auto) }
    return StayingConnected(checks, auto, issues, done) { tick++ }
}

/** The setup step that fixes an issue, for "Fix it" links. */
fun stepFor(issue: Issue): String = when (issue.id) {
    "auto_start_blocked", "brand_steps" -> "autolaunch"
    "notifications_off", "pairing_channel_off" -> "alerts"
    else -> "battery"
}

/**
 * Where a page starts, for the screen renders only (a search typed, a folder open, files
 * selected): the app never provides it, so every page starts at rest.
 */
val LocalRenderHints = androidx.compose.runtime.staticCompositionLocalOf<Map<String, String>> { emptyMap() }

/** Meta text, for one-line explanations under a section. */
@Composable
fun MetaNote(text: String, modifier: Modifier = Modifier) {
    Text(text, style = Tt.type.meta, color = Tt.colors.ink2, modifier = modifier.padding(top = 10.dp))
}
