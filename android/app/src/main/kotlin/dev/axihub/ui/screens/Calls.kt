package dev.axihub.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.axihub.core.CallKind
import dev.axihub.core.CallRecord
import dev.axihub.core.PairedDevice
import dev.axihub.hub.HubState
import dev.axihub.sync.CallWords
import dev.axihub.sync.History
import dev.axihub.sync.PhoneBusy
import dev.axihub.sync.PhoneState
import dev.axihub.sync.SyncState
import dev.axihub.sync.Texts
import dev.axihub.ui.LocalEnv
import dev.axihub.ui.LocalForm
import dev.axihub.ui.online
import dev.axihub.ui.rememberNow
import dev.axihub.ui.components.Avatar
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.ButtonSize
import dev.axihub.ui.components.PaperList
import dev.axihub.ui.components.pressScale
import dev.axihub.ui.components.SectionHeading
import dev.axihub.ui.components.Segmented
import dev.axihub.ui.components.TtButton
import dev.axihub.ui.components.TtIconButton
import dev.axihub.ui.format.Format
import dev.axihub.ui.theme.Tt
import dev.axihub.ui.theme.TtIcons

/**
 * The overview's Calls card (spec/phase3.md 1.3), only with missed calls not yet seen: "1 missed",
 * "All calls", and each one with Text and Call back.
 */
@Composable
fun MissedCallsCard(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, onAll: () -> Unit) {
    val env = LocalEnv.current
    val missed = ps.missedUnseen(d.id)
    if (missed.isEmpty()) return
    val online = d.online(hub, ss)
    Column(Modifier.padding(top = 28.dp)) {
        SectionHeading("Calls", meta = "${missed.size} missed", trailing = { TtButton("All calls", onAll, kind = ButtonKind.QUIET, size = ButtonSize.SMALL) })
        PaperList(
            rows = missed.take(3).map { r ->
                {
                    Row(Modifier.fillMaxWidth().heightIn(min = 72.dp).padding(horizontal = 16.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        Avatar(Texts.initials(r.contactName), 40.dp)
                        Spacer(Modifier.width(14.dp))
                        Column(Modifier.weight(1f)) {
                            Text(CallWords.who(r.number, r.contactName), style = Tt.type.bodyStrong.copy(fontWeight = FontWeight(620)), color = Tt.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            KindLine(r)
                        }
                        if (Texts.isDialable(r.number)) {
                            TtButton(
                                "Call back", { env.phone.dial(d.id, r.number!!, r.sim) }, size = ButtonSize.SMALL, icon = TtIcons.Phone, onPaper = true,
                                enabled = online, disabledReason = "${d.name} is asleep. Calling needs it awake.",
                            )
                        }
                    }
                }
            },
        )
    }
}

/** "Missed · 20:12" in danger with its glyph, "Incoming · 2:31 · 16:40" and the rest in ink-2. */
@Composable
private fun KindLine(r: CallRecord) {
    val c = Tt.colors
    val missed = r.kind == CallKind.MISSED
    val color = if (missed) c.danger else c.ink2
    Row(Modifier.padding(top = 2.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(
            when (r.kind) {
                CallKind.MISSED -> TtIcons.Missed
                CallKind.DECLINED -> TtIcons.HangUp
                CallKind.INCOMING -> TtIcons.ArrowIn
                CallKind.OUTGOING -> TtIcons.ArrowOut
            },
            null, tint = color, modifier = Modifier.size(14.dp),
        )
        Spacer(Modifier.width(6.dp))
        Text("${CallWords.kindLine(r)} · ${Format.hm(r.time.toLong())}", style = Tt.type.meta.copy(fontFeatureSettings = "tnum"), color = color, maxLines = 1)
    }
}

/**
 * The Calls paper (spec/phase3.md 3.4): the phone's recent calls by day, each with Text and Call,
 * and the dial pad (64 dp keys) with "Call from Pixel phone". This device never carries a call's
 * sound, and the line under the button says so. On the phone the dial pad comes first.
 */
@Composable
fun CallsPaper(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState, onText: (String?) -> Unit) {
    val env = LocalEnv.current
    val form = LocalForm.current
    val version = ps.callsVersion[d.id] ?: 0
    var records by remember(d.id) { mutableStateOf(ps.callLog[d.id].orEmpty()) }
    LaunchedEffect(d.id, version) { records = env.phone.loadCallLog(d.id, null, limit = 200) }
    val textTo: (String) -> Unit = { number ->
        onText(ps.threadsOf(d.id).firstOrNull { t -> t.addresses.any { Texts.digits(it).takeLast(7) == Texts.digits(number).takeLast(7) } }?.thread)
    }
    if (form.tablet) {
        Row(Modifier.fillMaxSize()) {
            Column(Modifier.weight(1f).fillMaxSize().verticalScroll(rememberScrollState())) {
                RecentCalls(d, hub, ss, records, textTo)
                BottomSpace()
            }
            Spacer(Modifier.width(16.dp))
            Column(Modifier.width(360.dp)) { DialPad(d, hub, ss, ps) }
        }
    } else {
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).gutter()) {
            DialPad(d, hub, ss, ps)
            Spacer(Modifier.height(12.dp))
            RecentCalls(d, hub, ss, records, textTo)
            BottomSpace()
        }
    }
}

@Composable
private fun RecentCalls(d: PairedDevice, hub: HubState, ss: SyncState, records: List<CallRecord>, onText: (String) -> Unit) {
    val env = LocalEnv.current
    val now = rememberNow()
    val online = d.online(hub, ss)
    SectionHeading("Recent calls", meta = "From ${d.name}'s call log")
    if (records.isEmpty()) {
        dev.axihub.ui.components.Paper { Text("No calls yet. ${d.name}'s calls appear here once it shares them.", style = Tt.type.body, color = Tt.colors.ink2) }
        return
    }
    val days = records.groupBy { History.dayKey(it.time.toLong(), java.util.TimeZone.getDefault()) }
    for ((_, list) in days) {
        Text(
            History.dayLabel(list.first().time.toLong(), now), style = Tt.type.meta.copy(fontSize = 13.5.sp, fontWeight = FontWeight(650)), color = Tt.colors.ink2,
            modifier = Modifier.padding(top = 12.dp, bottom = 8.dp).semantics { heading() },
        )
        PaperList(
            rows = list.map { r ->
                {
                    Row(Modifier.fillMaxWidth().heightIn(min = 72.dp).padding(start = 16.dp, end = 8.dp, top = 10.dp, bottom = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Avatar(Texts.initials(r.contactName), 40.dp)
                        Spacer(Modifier.width(14.dp))
                        Column(Modifier.weight(1f)) {
                            Text(CallWords.who(r.number, r.contactName), style = Tt.type.bodyStrong.copy(fontWeight = FontWeight(620)), color = Tt.colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            KindLine(r)
                        }
                        if (Texts.isDialable(r.number)) {
                            val who = CallWords.who(r.number, r.contactName)
                            TtIconButton(TtIcons.Message, "Text $who", { onText(r.number!!) }, iconSize = 20.dp)
                            TtIconButton(TtIcons.Phone, "Call $who", { env.phone.dial(d.id, r.number!!, r.sim) }, iconSize = 20.dp, enabled = online)
                        }
                    }
                }
            },
        )
    }
}

/** A dial pad key: 64 dp tall, a wide pill on paper-2, the digit at 22 sp and its letters under it. */
@Composable
private fun DialKey(k: Char, modifier: Modifier, onClick: () -> Unit) {
    val c = Tt.colors
    val interaction = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    Column(
        modifier
            .padding(horizontal = 5.dp)
            .height(64.dp)
            .pressScale(interaction, 0.94f)
            .clip(Tt.pill)
            .background(c.paper2)
            .clickable(interaction, indication = null, role = Role.Button, onClickLabel = k.toString(), onClick = onClick),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(k.toString(), style = Tt.type.title.copy(fontSize = 22.sp, fontWeight = FontWeight(560), fontFeatureSettings = "tnum"), color = c.ink)
        LETTERS[k]?.let { Text(it, style = Tt.type.meta.copy(fontSize = 10.5.sp, fontWeight = FontWeight(600)), color = c.ink2) }
    }
}

private val LETTERS = mapOf('2' to "ABC", '3' to "DEF", '4' to "GHI", '5' to "JKL", '6' to "MNO", '7' to "PQRS", '8' to "TUV", '9' to "WXYZ", '0' to "+")

@Composable
private fun DialPad(d: PairedDevice, hub: HubState, ss: SyncState, ps: PhoneState) {
    val env = LocalEnv.current
    val c = Tt.colors
    var number by rememberSaveable(d.id) { mutableStateOf("") }
    val sims = ps.sims[d.id].orEmpty()
    var sim by remember(sims) { mutableStateOf(sims.firstOrNull()?.slot) }
    val online = d.online(hub, ss)
    val suggestions = if (Texts.digits(number).length >= 2) Texts.people(ps.threadsOf(d.id), ps.callLog[d.id].orEmpty(), number, limit = 2) else emptyList()
    Column(Modifier.fillMaxWidth().clip(Tt.r18).background(c.paper).padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(Modifier.fillMaxWidth().heightIn(min = 56.dp), verticalAlignment = Alignment.CenterVertically) {
            Spacer(Modifier.size(40.dp))
            Text(
                number.ifEmpty { "Name or number" },
                style = if (number.isEmpty()) Tt.type.bodyLarge.copy(fontSize = 18.sp) else Tt.type.display.copy(fontSize = 28.sp, fontWeight = FontWeight(560), fontFeatureSettings = "tnum"),
                color = if (number.isEmpty()) c.ink2 else c.ink, textAlign = TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            if (number.isNotEmpty()) TtIconButton(TtIcons.Backspace, "Delete a digit", { number = number.dropLast(1) }, size = 40.dp, iconSize = 20.dp, tint = c.ink2)
            else Spacer(Modifier.size(40.dp))
        }
        for (p in suggestions) {
            Row(
                Modifier.fillMaxWidth().clip(Tt.r12).clickable(role = Role.Button) { number = p.address }.padding(horizontal = 8.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Avatar(Texts.initials(p.name.takeIf { it != p.address }), 28.dp)
                Spacer(Modifier.width(10.dp))
                Text(p.name, style = Tt.type.bodyStrong, color = c.ink, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(p.address, style = Tt.type.meta, color = c.ink2)
            }
        }
        Spacer(Modifier.height(12.dp))
        val keys = listOf("123", "456", "789", "*0#")
        for (row in keys) {
            Row(Modifier.fillMaxWidth().padding(vertical = 5.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
                for (k in row) DialKey(k, Modifier.weight(1f)) { if (number.length < 32) number += k }
            }
        }
        if (sims.size >= 2) {
            Row(Modifier.fillMaxWidth().padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Call from", style = Tt.type.meta.copy(fontWeight = FontWeight(600)), color = c.ink2, modifier = Modifier.padding(end = 12.dp))
                Segmented(sims.map { it.slot }, sim ?: sims.first().slot, label = { s -> sims.firstOrNull { it.slot == s }?.label ?: "SIM" }, onSelect = { sim = it }, modifier = Modifier.weight(1f), fill = true)
            }
        }
        TtButton(
            "Call from ${d.name}", { env.phone.dial(d.id, number, if (sims.size >= 2) sim else null) },
            Modifier.fillMaxWidth().padding(top = 14.dp), kind = ButtonKind.PRIMARY, size = ButtonSize.BIG, icon = TtIcons.Phone,
            enabled = online && Texts.digits(number).length >= 3, busy = ps.isBusy(PhoneBusy.dial(d.id)),
            disabledReason = if (!online) "${d.name} is asleep. Calling needs it awake." else null,
        )
        Text(
            if (online) "You talk on the phone. This ${env.selfKind} can't carry a call's sound." else "${d.name} is asleep. Calling needs it awake.",
            style = Tt.type.meta, color = c.ink2, textAlign = TextAlign.Center, modifier = Modifier.padding(top = 10.dp),
        )
    }
}

