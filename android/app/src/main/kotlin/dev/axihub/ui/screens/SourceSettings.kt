package dev.axihub.ui.screens

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.axihub.AxiHubApp
import dev.axihub.core.SmsSettingsPatch
import dev.axihub.hub.HubState
import dev.axihub.screen.ScreenAccess
import dev.axihub.screen.ScreenSetup
import dev.axihub.source.SmsImportState
import dev.axihub.source.SourceAccess
import dev.axihub.sync.Caps
import dev.axihub.sync.PhoneBusy
import dev.axihub.sync.PhoneState
import dev.axihub.sync.SyncState
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.IconWell
import dev.axihub.ui.components.ListRow
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.RowText
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.components.SwitchRow
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons
import java.text.NumberFormat
import java.util.Calendar
import java.util.Locale

/** "3,812 texts, since March 2023", or the import's progress (spec/phase3.md 7.7). Pure, tested. */
fun importLine(s: SmsImportState): String? {
    if (s.count == 0 && !s.running) return null
    val n = NumberFormat.getIntegerInstance(Locale.US).format(s.count)
    if (s.running) return "Copying messages · $n so far"
    val since = s.oldest?.let {
        val c = Calendar.getInstance().apply { timeInMillis = it }
        " since ${listOf("January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December")[c.get(Calendar.MONTH)]} ${c.get(Calendar.YEAR)}"
    }.orEmpty()
    return "$n ${if (s.count == 1) "text" else "texts"},$since".trimEnd(',')
}

/**
 * The three sections phase 3 adds to Settings before Files (spec/phase3.md 7.7): Messages and
 * calls (a device with a phone line), This phone's screen, Files on this phone; and, on a
 * device that shows another phone's texts, how they are kept here (designed here after the
 * desktop's "Messages and calls" card, 7.6).
 */
@Composable
fun SourceSettings(hub: HubState, ss: SyncState, ps: PhoneState) {
    val env = LocalEnv.current
    val context = LocalContext.current
    val app = context.applicationContext as AxiHubApp
    var tick by remember { mutableIntStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { tick++ }
    val g = remember(tick) { SourceAccess.read(context) }
    val screen = remember(tick) { ScreenAccess.read(context) }
    var sms by remember { mutableStateOf(env.prefs.smsSource) }
    var calls by remember { mutableStateOf(env.prefs.callsSource) }
    var screenOn by remember { mutableStateOf(env.prefs.screenSource) }
    var files by remember { mutableStateOf(env.prefs.storageSource) }
    val running by app.sources.running.collectAsStateWithLifecycle()
    val importState by remember(running) { app.sources.smsImport }.collectAsStateWithLifecycle()
    val kind = env.selfKind

    fun restart(what: String) {
        if (env.demo) return
        app.restartHub()
        env.snack.show("AxiHub restarts to $what")
    }

    if (g.telephony) {
        Section("Messages and calls") {
            val rows = mutableListOf<@Composable () -> Unit>()
            rows += {
                SwitchRow(
                    "Show texts on your devices", "Your computer and tablet keep a copy, so you can read and answer them there. Sending always goes through this $kind.",
                    checked = sms && g.smsReady,
                    onChange = { on ->
                        if (on && !g.smsReady) env.open(Destination.Setup("texts", flow = false))
                        else { sms = on; env.prefs.smsSource = on; restart(if (on) "share your texts" else "stop sharing your texts") }
                    },
                )
            }
            rows += {
                SwitchRow(
                    "Let your devices take calls", "They ring when this $kind rings, and can answer, decline or silence it.",
                    checked = calls && g.callsReady,
                    onChange = { on ->
                        if (on && !g.callsReady) env.open(Destination.Setup("calls", flow = false))
                        else { calls = on; env.prefs.callsSource = on; restart(if (on) "share your calls" else "stop sharing your calls") }
                    },
                )
            }
            val line = importLine(importState)
            if (sms && g.smsReady && line != null) rows += {
                ListRow(if (importState.running) "Copying messages" else "Messages copied", line.removePrefix("Copying messages · "), leading = { IconWell(if (importState.running) TtIcons.Clock else TtIcons.Check, tint = if (importState.running) Tt.colors.ink2 else Tt.colors.live) })
            }
            if (calls && g.callsReady && !(g.callLog && g.answerCalls && g.callPhone && g.notificationPolicy)) rows += {
                ListRow(
                    "Answer, decline and silence", "Some of what your devices may do with calls is not allowed yet. Tap to see what.",
                    onClick = { env.open(Destination.Setup("calls", flow = false)) }, wrap = true, icon = TtIcons.Alert, iconTint = Tt.colors.warn,
                )
            }
            PaperList(rows = rows)
        }
    }

    Section("This $kind's screen") {
        PaperList(
            rows = listOf(
                {
                    SwitchRow(
                        "Let your devices ask to see it", "They ask each time, and Android shows its own prompt here. Nothing is shared until you allow it.",
                        checked = screenOn,
                        onChange = { on -> screenOn = on; env.prefs.screenSource = on; restart(if (on) "let your devices ask" else "stop the requests") },
                    )
                },
                {
                    val ready = ScreenSetup.controlReady(screen)
                    ListRow(
                        "Tap and type from your devices · Optional",
                        if (ready) "On. They can tap and type while you share." else if (screen.serviceEnabled) "On, but not running. Turn it off and on again." else "Off. Without it, they can only look.",
                        onClick = { env.open(Destination.Setup("screen", flow = false)) }, wrap = true,
                    )
                },
            ),
        )
    }

    Section("Files on this $kind") {
        PaperList(
            rows = listOf(
                {
                    SwitchRow(
                        "Let your devices browse this $kind", "They can look in its folders and copy from them. They can't delete or move anything.",
                        checked = files,
                        onChange = { on ->
                            if (on && !g.allFiles && !g.media) env.open(Destination.Setup("files", flow = false))
                            else { files = on; env.prefs.storageSource = on; app.sources.refreshStorage() }
                        },
                    )
                },
                {
                    if (g.sdkInt < 30) {
                        ListRow("Photos, videos and music", "Android 10 shares these with other apps, not every folder.", leading = { IconWell(TtIcons.Lock) }, wrap = true)
                    } else if (g.allFiles) {
                        ListRow("All files access: allowed", "Without it, only photos, videos and music are shown.", leading = { IconWell(TtIcons.Check, tint = Tt.colors.live) }, wrap = true)
                    } else {
                        ListRow(
                            "Only photos, videos and music", "Allow all files to let your devices see every folder.", wrap = true,
                            leading = { IconWell(TtIcons.Lock) },
                        ) {
                            TtButton("Allow all files", {
                                runCatching { context.startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:${context.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                            }, size = ButtonSize.SMALL, onPaper = true)
                        }
                    }
                },
            ),
        )
    }

    // On a device that shows another phone's texts: how they are kept here.
    val phones = hub.paired.filter { d -> d.capabilities.any { it.id == Caps.SMS && dev.axihub.core.CapabilityRole.SOURCE in it.roles } }
    if (phones.isNotEmpty() && ps.available) {
        val s = ps.smsSettings
        val phone = phones.first()
        Section("Texts from ${if (phones.size == 1) phone.name else "your phones"}") {
            PaperList(
                rows = listOf(
                    {
                        SwitchRow(
                            "Show texts here", "New texts appear as notifications with Reply. The conversations are always on the phone's page.",
                            checked = s?.showFromOthers ?: true, enabled = s != null && !ps.isBusy(PhoneBusy.SMS_SETTINGS),
                            onChange = { env.phone.updateSmsSettings(SmsSettingsPatch(showFromOthers = it)) },
                        )
                    },
                    {
                        Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp)) {
                            RowText("Keep messages on this $kind", "Older ones are deleted here; the phone keeps its own.", wrap = true)
                            val days = s?.keepDays?.toInt() ?: 0
                            Segmented(
                                listOf(0, 365, 90), if (days in listOf(0, 365, 90)) days else 0, label = { when (it) { 0 -> "All of them"; 365 -> "1 year"; else -> "90 days" } },
                                onSelect = { env.phone.updateSmsSettings(SmsSettingsPatch(keepDays = it.toUInt())) },
                                enabled = s != null && !ps.isBusy(PhoneBusy.SMS_SETTINGS), modifier = Modifier.padding(top = 10.dp), fill = true,
                            )
                        }
                    },
                    {
                        ListRow("Clear messages", "This $kind's copy only. They come back the next time ${phone.name} connects.", wrap = true, chevron = false) {
                            TtButton("Clear", { for (p in phones) env.phone.clearSmsHistory(p.id) }, kind = ButtonKind.DANGER, size = ButtonSize.SMALL)
                        }
                    },
                ),
            )
        }
    }
}
