package dev.axihub.ui.screens

import android.Manifest
import android.content.ClipboardManager
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.axihub.core.ConnectionState
import dev.axihub.core.PairingMethod
import dev.axihub.core.PairingStage
import dev.axihub.hub.Busy
import dev.axihub.hub.HubController
import dev.axihub.hub.HubState
import dev.axihub.hub.SessionEntry
import dev.axihub.hub.isFinal
import dev.axihub.ui.DebugInbox
import dev.axihub.ui.PageColumn
import dev.axihub.ui.components.AxiButton
import dev.axihub.ui.components.AxiIconButton
import dev.axihub.ui.components.ButtonKind
import dev.axihub.ui.components.DeviceIcon
import dev.axihub.ui.components.Featured
import dev.axihub.ui.components.Hairline
import dev.axihub.ui.components.Lamp
import dev.axihub.ui.components.LocalWidePage
import dev.axihub.ui.components.Note
import dev.axihub.ui.components.PageTitle
import dev.axihub.ui.components.PairingCodeText
import dev.axihub.ui.components.QrCode
import dev.axihub.ui.components.QrScanner
import dev.axihub.ui.components.Section
import dev.axihub.ui.components.Well
import dev.axihub.ui.format.Format
import dev.axihub.ui.nav.Destination
import dev.axihub.ui.rememberNow
import dev.axihub.ui.theme.Axi
import dev.axihub.ui.theme.AxiIcons
import dev.axihub.ui.theme.tabular

/**
 * Add a device. While this page shows, pairing is open (the controller tells the core), and
 * this device's offer is shown as a QR code. Three ways in: a device nearby (confirmation
 * code), another device's code scanned or pasted, or this device's own code shown to another.
 */
@Composable
fun AddDevicePage(state: HubState, controller: HubController, open: (Destination) -> Unit) {
    val wide = LocalWidePage.current
    val now = rememberNow(1_000)
    val outgoing = state.currentOutgoing

    PageColumn(maxWidth = if (wide) 980.dp else 760.dp) {
        PageTitle("Add a device", Modifier.padding(top = 8.dp))
        Row(Modifier.padding(top = 10.dp), verticalAlignment = Alignment.Top) {
            Box(Modifier.padding(top = 2.dp)) { Lamp(if (state.pairingOpen) ConnectionState.ONLINE else ConnectionState.OFFLINE, size = 12.dp) }
            Spacer(Modifier.width(6.dp))
            Text(
                when {
                    !state.running -> "The hub is not running, so pairing is closed."
                    state.pairingOpen -> "Pairing is open while this page is showing. Other devices can ask to pair, and you confirm each one."
                    else -> "Opening pairing…"
                },
                style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.widthIn(max = 560.dp),
            )
        }

        if (outgoing != null) {
            Spacer(Modifier.height(28.dp))
            PairingProgress(outgoing, now, state, controller, open)
        }

        if (wide) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(40.dp)) {
                Column(Modifier.weight(1.1f)) {
                    NearbySection(state, controller)
                    TokenSection(state, controller)
                }
                Column(Modifier.weight(0.9f)) { OfferSection(state, controller, now) }
            }
        } else {
            NearbySection(state, controller)
            TokenSection(state, controller)
            OfferSection(state, controller, now)
        }
    }
}

@Composable
private fun NearbySection(state: HubState, controller: HubController) {
    Section(
        "On this network",
        description = "Devices running AxiHub nearby. You will both see a six-digit code to compare.",
        trailing = {
            if (state.running) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(12.dp), strokeWidth = 1.5.dp, color = Axi.colors.inkFaint)
                    Spacer(Modifier.width(6.dp))
                    Text("Looking", style = Axi.type.label, color = Axi.colors.inkFaint)
                }
            }
        },
    ) {
        val list = state.nearbyUnpaired
        if (list.isEmpty()) {
            Note(
                if (state.running) "Looking for devices on this network… Open Add device on the other device too. If nothing appears, both must be on the same Wi-Fi, or use a code below."
                else "Start the hub to look for devices.",
            )
            Hairline()
        }
        for (d in list) {
            Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                DeviceIcon(d.deviceType, size = 22.dp)
                Spacer(Modifier.width(14.dp))
                Column(Modifier.weight(1f)) {
                    Text(d.name, style = Axi.type.bodyMedium, color = Axi.colors.ink)
                    Text(Format.kindLine(d.deviceType, d.platform), style = Axi.type.label, color = Axi.colors.inkMuted)
                }
                AxiButton(
                    "Pair", onClick = { controller.pairWithNearby(d.id) }, kind = ButtonKind.PRIMARY,
                    busy = state.isBusy(Busy.pair(d.id)),
                    // One outgoing pairing at a time.
                    enabled = state.running && state.currentOutgoing?.session?.stage?.isFinal != false,
                )
            }
            Hairline()
        }
    }
}

@Composable
private fun TokenSection(state: HubState, controller: HubController) {
    val context = LocalContext.current
    var token by rememberSaveable { mutableStateOf("") }
    var scanning by rememberSaveable { mutableStateOf(false) }
    var scanError by rememberSaveable { mutableStateOf<String?>(null) }
    val inbox by DebugInbox.token.collectAsStateWithLifecycle()
    LaunchedEffect(inbox) {
        inbox?.let { token = it; DebugInbox.token.value = null }
    }
    val cameraPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) scanning = true else scanError = "AxiHub needs the camera to scan. You can paste the code instead."
    }
    val looksValid = token.filterNot { it.isWhitespace() }.startsWith("axihub0:")

    Section("Use a code from another device", description = "On the other device, open Add device and show its pairing code. Scan it, or copy it and paste it here.") {
        Spacer(Modifier.height(16.dp))
        AxiButton(
            "Scan a QR code", icon = AxiIcons.Scan, kind = ButtonKind.DEFAULT, enabled = state.running,
            onClick = {
                scanError = null
                if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                    scanning = true
                } else {
                    cameraPermission.launch(Manifest.permission.CAMERA)
                }
            },
        )
        if (scanError != null) Text(scanError!!, style = Axi.type.bodySmall, color = Axi.colors.danger, modifier = Modifier.padding(top = 8.dp))
        Spacer(Modifier.height(16.dp))
        OutlinedTextField(
            value = token,
            onValueChange = { token = it },
            label = { Text("Pairing code", style = Axi.type.bodySmall) },
            placeholder = { Text("axihub0:…", style = Axi.type.mono, color = Axi.colors.inkFaint) },
            textStyle = Axi.type.mono.copy(color = Axi.colors.ink),
            minLines = 3,
            // The HarmonyOS keyboard "corrected" a typed token into words (spike S2).
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, capitalization = KeyboardCapitalization.None),
            trailingIcon = {
                AxiIconButton(AxiIcons.Paste, "Paste from the clipboard", onClick = {
                    val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
                    val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
                    if (!text.isNullOrBlank()) token = text.trim()
                })
            },
            shape = Axi.md,
            colors = OutlinedTextFieldDefaults.colors(
                focusedBorderColor = Axi.colors.brass, unfocusedBorderColor = Axi.colors.lineStrong,
                focusedContainerColor = Axi.colors.surface, unfocusedContainerColor = Axi.colors.surface,
                focusedLabelColor = Axi.colors.inkMuted, cursorColor = Axi.colors.ink,
            ),
            isError = token.isNotBlank() && !looksValid,
            supportingText = if (token.isNotBlank() && !looksValid) {
                { Text("A pairing code starts with axihub0:", color = Axi.colors.danger) }
            } else null,
            modifier = Modifier.fillMaxWidth(),
        )
        Spacer(Modifier.height(12.dp))
        AxiButton(
            "Pair with this code", icon = AxiIcons.Check, kind = ButtonKind.PRIMARY,
            enabled = state.running && looksValid, busy = state.isBusy(Busy.TOKEN),
            onClick = {
                controller.acceptToken(token)
                token = ""
            },
        )
        Spacer(Modifier.height(8.dp))
    }

    if (scanning) {
        ScannerDialog(
            onResult = { text ->
                scanning = false
                if (text.trim().startsWith("axihub0:")) {
                    controller.acceptToken(text)
                } else {
                    scanError = "That QR code is not an AxiHub pairing code."
                }
            },
            onDismiss = { scanning = false },
        )
    }
}

@Composable
private fun ScannerDialog(onResult: (String) -> Unit, onDismiss: () -> Unit) {
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Color.Black)) {
            QrScanner(onResult = onResult, modifier = Modifier.fillMaxSize())
            // A square guide in the middle.
            Box(
                Modifier.align(Alignment.Center).size(240.dp).drawBehind {
                    drawRoundRect(
                        androidx.compose.ui.graphics.Color.White.copy(alpha = 0.9f),
                        cornerRadius = CornerRadius(16.dp.toPx()),
                        style = androidx.compose.ui.graphics.drawscope.Stroke(2.dp.toPx()),
                    )
                },
            )
            Column(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing).padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    "Point the camera at the QR code on the other device.",
                    style = Axi.type.body, color = androidx.compose.ui.graphics.Color.White,
                )
                Spacer(Modifier.height(16.dp))
                AxiButton("Cancel", onClick = onDismiss)
            }
        }
    }
}

@Composable
private fun OfferSection(state: HubState, controller: HubController, now: Long) {
    Section("Show this device's code", description = "Scan it with AxiHub on another phone or tablet, or copy the text to a computer. Works across networks.") {
        Spacer(Modifier.height(16.dp))
        val offer = state.offer
        val remaining = offer?.let { it.expiresAt.toLong() - now } ?: 0L
        val expired = offer != null && remaining <= 0
        when {
            !state.running -> Note("Start the hub to show a code.")
            offer == null && state.offerError != null -> {
                Text(state.offerError, style = Axi.type.bodySmall, color = Axi.colors.danger)
                Spacer(Modifier.height(8.dp))
                AxiButton("Try again", onClick = { controller.createOffer() }, icon = AxiIcons.Refresh)
            }
            offer == null -> Box(Modifier.fillMaxWidth().heightIn(min = 120.dp), contentAlignment = Alignment.Center) {
                CircularProgressIndicator(Modifier.size(24.dp), color = Axi.colors.inkFaint, strokeWidth = 2.dp)
            }
            else -> {
                Box(Modifier.widthIn(max = 280.dp).fillMaxWidth()) {
                    QrCode(offer.token, "QR code with this device's pairing code", Modifier.fillMaxWidth(), dimmed = expired)
                    if (expired) {
                        Column(Modifier.align(Alignment.Center), horizontalAlignment = Alignment.CenterHorizontally) {
                            Text("Expired", style = Axi.type.title, color = Axi.colors.ink)
                            Spacer(Modifier.height(8.dp))
                            AxiButton("New code", onClick = { controller.createOffer() }, kind = ButtonKind.PRIMARY, icon = AxiIcons.Refresh, busy = state.isBusy(Busy.OFFER))
                        }
                    }
                }
                Spacer(Modifier.height(12.dp))
                Text(
                    if (expired) "This code expired. Make a new one." else "Expires in ${Format.countdown(remaining)} · single use",
                    style = Axi.type.bodySmall.tabular(),
                    color = if (!expired && remaining < 20_000) Axi.colors.warn else Axi.colors.inkMuted,
                )
                Spacer(Modifier.height(6.dp))
                ExpiryBar(if (expired) 0f else (remaining / 120_000f).coerceIn(0f, 1f), Modifier.widthIn(max = 280.dp))
                Spacer(Modifier.height(16.dp))
                Well(offer.token, copyLabel = "pairing code")
                if (!expired) {
                    Spacer(Modifier.height(8.dp))
                    AxiButton("New code", onClick = { controller.createOffer() }, kind = ButtonKind.GHOST, icon = AxiIcons.Refresh, busy = state.isBusy(Busy.OFFER))
                }
            }
        }
    }
}

@Composable
private fun ExpiryBar(fraction: Float, modifier: Modifier = Modifier) {
    val c = Axi.colors
    Box(
        modifier.fillMaxWidth().height(3.dp).background(c.groundSunk, Axi.sm).drawBehind {
            drawRoundRect(c.accent, size = size.copy(width = size.width * fraction), cornerRadius = CornerRadius(size.height / 2))
        },
    )
}

/** An outgoing session from "connecting" to its outcome, under a 2dp accent rule. */
@Composable
private fun PairingProgress(entry: SessionEntry, now: Long, state: HubState, controller: HubController, open: (Destination) -> Unit) {
    val s = entry.session
    val peer = s.peer.name
    val outcome = Format.pairingOutcome(s)
    val answering = state.isBusy(Busy.answer(s.sessionId))
    Featured {
        Row(verticalAlignment = Alignment.CenterVertically) {
            DeviceIcon(s.peer.deviceType, size = 32.dp)
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    when {
                        s.stage == PairingStage.PAIRED -> "Paired with $peer"
                        outcome != null -> "Not paired with $peer"
                        else -> "Pairing with $peer"
                    },
                    style = Axi.type.heading, color = Axi.colors.ink, modifier = Modifier.semantics { heading() },
                )
                Text(if (s.method == PairingMethod.CODE) "By confirmation code" else "With a pairing code", style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
            }
        }
        val steps = Format.pairingSteps(s)
        if (steps.isNotEmpty() && s.stage != PairingStage.PAIRED) {
            Spacer(Modifier.height(16.dp))
            StepRow(steps)
        }
        Column(Modifier.padding(top = 16.dp).semantics { liveRegion = LiveRegionMode.Polite }) {
            when (s.stage) {
                PairingStage.CONNECTING -> Row(verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = Axi.colors.inkMuted)
                    Spacer(Modifier.width(10.dp))
                    Text("Connecting to $peer…", style = Axi.type.body, color = Axi.colors.inkMuted)
                }
                PairingStage.AWAITING_CONFIRMATION -> {
                    Text("Does $peer show the same code?", style = Axi.type.title, color = Axi.colors.ink)
                    Spacer(Modifier.height(12.dp))
                    s.code?.let { PairingCodeText(it) }
                    Spacer(Modifier.height(12.dp))
                    Text("Only pair if the six digits match exactly. If they don't, someone else may be trying to pair.", style = Axi.type.bodySmall, color = Axi.colors.inkMuted)
                    Spacer(Modifier.height(16.dp))
                    AnswerButtons(
                        accept = "Codes match, pair", decline = "They don't match", busy = answering,
                        onAccept = { controller.answer(s.sessionId, true) }, onDecline = { controller.answer(s.sessionId, false) },
                    )
                }
                PairingStage.WAITING_FOR_PEER -> {
                    s.code?.let { PairingCodeText(it, small = true); Spacer(Modifier.height(8.dp)) }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(AxiIcons.Clock, null, tint = Axi.colors.inkMuted, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.width(8.dp))
                        Text("Now confirm on $peer", style = Axi.type.title, color = Axi.colors.ink)
                    }
                    Text(
                        if (s.method == PairingMethod.CODE) "Accept on $peer when it shows the same code." else "$peer asks its owner to accept this device.",
                        style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 4.dp),
                    )
                }
                else -> if (outcome != null) {
                    val ok = s.stage == PairingStage.PAIRED
                    Text(outcome.first, style = Axi.type.title, color = if (ok) Axi.colors.accentInk else Axi.colors.danger)
                    Text(outcome.second, style = Axi.type.bodySmall, color = Axi.colors.inkMuted, modifier = Modifier.padding(top = 4.dp))
                    Spacer(Modifier.height(16.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (ok) {
                            AxiButton("Open $peer", kind = ButtonKind.PRIMARY, onClick = {
                                controller.dismissSession(s.sessionId)
                                open(Destination.Device(s.peer.id))
                            })
                            AxiButton("Pair another", onClick = { controller.dismissSession(s.sessionId) })
                        } else {
                            AxiButton("Try again", kind = ButtonKind.PRIMARY, onClick = { controller.dismissSession(s.sessionId) })
                        }
                    }
                }
            }
        }
        if (!s.stage.let { it == PairingStage.PAIRED || outcome != null }) {
            Spacer(Modifier.height(16.dp))
            Hairline()
            Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Expires in ${Format.countdown(s.expiresAt.toLong() - now)}", style = Axi.type.label.tabular(), color = Axi.colors.inkMuted, modifier = Modifier.weight(1f))
                AxiButton("Cancel", kind = ButtonKind.GHOST, onClick = { controller.dismissSession(s.sessionId) })
            }
        }
    }
}

@Composable
private fun StepRow(steps: List<Format.Step>) {
    val c = Axi.colors
    androidx.compose.foundation.layout.FlowRow(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (step in steps) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier.size(8.dp).drawBehind {
                        when (step.state) {
                            Format.StepState.DONE -> drawCircle(c.accent)
                            Format.StepState.CURRENT -> {
                                drawCircle(c.accentSoft, radius = size.minDimension / 2 + 3.dp.toPx())
                                drawCircle(c.accent)
                            }
                            Format.StepState.TODO -> drawCircle(c.lineStrong, style = androidx.compose.ui.graphics.drawscope.Stroke(1.5.dp.toPx()))
                        }
                    },
                )
                Spacer(Modifier.width(8.dp))
                Text(
                    step.label,
                    style = if (step.state == Format.StepState.CURRENT) Axi.type.label.copy(fontWeight = androidx.compose.ui.text.font.FontWeight(620)) else Axi.type.label,
                    color = if (step.state == Format.StepState.TODO) c.inkMuted else c.ink,
                )
            }
        }
    }
}

@Composable
fun AnswerButtons(accept: String, decline: String, busy: Boolean, onAccept: () -> Unit, onDecline: () -> Unit) {
    val wide = LocalWidePage.current
    if (wide) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            AxiButton(accept, onClick = onAccept, kind = ButtonKind.PRIMARY, large = true, busy = busy)
            AxiButton(decline, onClick = onDecline, large = true, enabled = !busy)
        }
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            AxiButton(accept, onClick = onAccept, kind = ButtonKind.PRIMARY, large = true, busy = busy, modifier = Modifier.fillMaxWidth())
            AxiButton(decline, onClick = onDecline, large = true, enabled = !busy, modifier = Modifier.fillMaxWidth())
        }
    }
}
