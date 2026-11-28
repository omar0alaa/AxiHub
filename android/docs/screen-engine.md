# Screen without debugging: the Android engine

The Android half of "Screen without debugging" ([docs/10-phase3-contract.md](../../docs/10-phase3-contract.md), section of that name): another device sees this device's screen and controls it, with no developer options. This device captures its own screen (MediaProjection, after the system's consent prompt), encodes H.264, sends the device's sound as Opus when asked, and carries out touches, keys and text through its own accessibility service. The same app is also the viewer: a decoder, Opus playback and a Compose view that turns touches back into input.

Package `dev.axihub.screen` (app module). It does not use the generated core bindings: its types mirror the contract one to one, and a thin adapter connects them to the core (see "Wiring").

**Status:** compiled and unit-tested only. Nothing here has run on a phone or tablet yet: no device was connected when it was built. The test plan at the end is what has to happen first.

## Pieces

| File | What it is |
|---|---|
| `ScreenContract.kt` | `ScreenRequest`, `ScreenSession`, `ScreenInput`, `ScreenPacketSink`, `ScreenSourceHandler`, and the core's commands as `ScreenSourceCommands` (source) and `ScreenViewerCommands` (viewer) |
| `ScreenSource.kt` | The source's one entry point (process-wide): `requested`, `stoppedByCore`, `stopHere`, the `session` flow, the `handler` given to `screen_accept` |
| `SourceSession.kt` | The source's state machine (pure, tested): consent, busy, the 60 s timeout, who sends `screen_end` |
| `ScreenConsentActivity.kt` | Invisible: microphone permission when sound is wanted, then the system prompt (whole screen on Android 14+) |
| `ScreenNotices.kt` | The request notification (Allow, Decline) and the "Screen is being viewed by …" notice (Stop); `ScreenActionReceiver` |
| `ScreenCaptureService.kt` | Foreground service, type `mediaProjection` (plus `microphone` while sound is captured); ends the session when the screen turns off |
| `CapturePipeline.kt` | The single virtual display, the encoder's life, rotation and size changes, sound |
| `VideoEncoder.kt` | MediaCodec H.264 from a Surface, drained on its own thread |
| `AnnexB.kt` | NAL parsing, config detection, AVCC to Annex B, and `VideoPacketizer` (the contract's packets) (pure, tested) |
| `AudioCapture.kt` | AudioPlaybackCapture into MediaCodec's Opus encoder |
| `ScreenInputService.kt` | The accessibility service "AxiHub screen control" |
| `GestureBuilder.kt` | Touches to continued strokes, batching, timeouts, scrolls (pure, tested) |
| `TextEdit.kt` | What typed text does to a field, and `SecretShadow`, what this session typed into the focused password field (pure, tested) |
| `TypingBuffer.kt` | The viewer keyboard's diffing: committed text to `text` events, backspaces, "\n" alone (pure, tested) |
| `ScreenKeyboard.kt` | The viewer's keyboard: `ScreenKeyboard`, `ScreenKeyboardState`, `ScreenKeyboardButton` |
| `Geometry.kt` | Video size, fit and letterbox, video ↔ display and view ↔ video mapping (pure, tested) |
| `ScreenDisplay.kt` | The default display's real size, rotation and density; the engine's log helper |
| `ScreenSetup.kt` | The setup steps (restricted settings, accessibility, sound) as logic and words; `ScreenAccess` reads and opens settings |
| `VideoDecoder.kt`, `ViewerPolicy.kt` | The viewer's decoder thread; `DecodeGate` (what to decode, when to ask for a key frame) and `LoopbackPolicy` (pure, tested) |
| `OpusPlayer.kt`, `Opus.kt` | Opus playback; OpusHead and the decoder's csd (pure, tested) |
| `ScreenPlayer.kt` | The viewer's `ScreenPacketSink`: decoder, sound, statistics |
| `ScreenView.kt` | The Compose view (letterboxed picture, multi-touch to `ScreenInput`), `ScreenNavButtons` (back, home, recents) |
| `src/debug/.../lab/` | The loopback lab (debug builds only) |

Threads: the encoder drains on `axihub-screen-encoder` and calls the core's `pushVideo` from there; the capture's control work runs on `axihub-screen-capture`; sound on `axihub-screen-audio`; input on `axihub-screen-input`; the viewer decodes on `axihub-screen-decoder` and plays on `axihub-screen-sound`. Nothing blocks the main thread except `surfaceDestroyed`, which must wait (at most 500 ms) for the decoder to let go of the surface.

## The source, step by step

1. **Request.** The core's `screen_start_requested` → `ScreenSource.requested(context, sessionId, peer, peerName, request, commands)`. A session already running → `decline("busy")` at once (contract rule). Otherwise the state machine moves to `awaiting_consent`, and:
   - a high-priority notification "‹device› wants to see this screen", with Allow and Decline (swiping it away declines too); it names the device, which the system prompt does not;
   - when Android allows an activity to start now, the consent screen opens at once: AxiHub is on screen, or its accessibility service is bound (an exemption from the background activity-start limits that Android lists for accessibility services). Otherwise the user taps Allow.
   - 60 s without an answer → `decline("no answer")`.
2. **Consent.** `ScreenConsentActivity` asks for the microphone permission first if the viewer wants sound and it is not granted, then launches `createScreenCaptureIntent`. On Android 14+ it passes `MediaProjectionConfig.createConfigForDefaultDisplay()`, so the prompt offers the whole screen only (touches cannot be placed on a single app's window). Declined → `decline("declined")`.
3. **Service.** Accepted → the activity, still in the foreground, starts `ScreenCaptureService`, which calls `startForeground` with type `mediaProjection` (and `microphone` when sound will be captured and the permission is granted), then `getMediaProjection(resultCode, data)` once. The activity stays (invisible) until the session is live, so the app is in the foreground when the service starts, which Android 14 requires for these types. The notice "Screen is being viewed by ‹device›" with Stop shows for the whole session; it is the service's notification.
4. **Capture.** `CapturePipeline` registers the `MediaProjection.Callback` (mandatory on Android 14: `createVirtualDisplay` throws without it), reads the display, makes the encoder, creates the one virtual display (`AUTO_MIRROR`, the encoder's surface), optionally starts sound, then calls `started` → the machine → `screen_accept(width, height, rotation, audio, control, handler)`, and only then starts the encoder, so the core has accepted before the first packet.
5. **Live.** Packets go to `screen_push_video` / `screen_push_audio`. The handler's `keyframe_requested` and `set_bitrate` reach the encoder; `input` reaches the accessibility service. When what the source accepts changes (the control service binds or unbinds because the user switched it on or off or the system stopped it, or Android 14+ starts or stops capturing only part of the screen), `screen_source_changed(width, height, rotation, control)` goes out with the same size and the new `control`, from the capture thread so it stays in order with size changes. Touch going off lifts any finger still down on this screen and forgets the password shadow.
6. **End.** The core's `screen_stopped` → `ScreenSource.stoppedByCore`: capture stops, nothing is sent back. Stop on the notice, the app's `stopHere`, the screen turning off, the system ending the projection (status-bar chip, lock on Android 15 QPR1+, another app starting a capture), or a capture failure → capture stops and `screen_end(reason)` is sent (`screen_decline` if it had not gone live yet).

`ScreenSource.session` publishes the source session (for `screen_changed` and the UI). It stays as `ended` with its error until the next request.

### Video

- **Size:** the display's real size in its current rotation (cutout and bars included), scaled so the longest side is at most `max_size`, never enlarged, each side a multiple of 8 (`VideoGeometry.videoSize`). If the encoder refuses the size, smaller ones are tried (1920, 1600, 1280, 1024, 800, 640 longest side), as scrcpy does.
- **Encoder:** `video/avc`, surface input, bitrate as asked, `KEY_FRAME_RATE` = `max_fps`, a key frame every 10 s and otherwise on request (`PARAMETER_KEY_REQUEST_SYNC_FRAME`), no B-frames (`KEY_MAX_B_FRAMES` 0), realtime priority (`KEY_PRIORITY` 0). Bitrate changes on the fly (`PARAMETER_KEY_VIDEO_BITRATE`), clamped between 250 kbit/s and what the viewer asked for.
- **Frame-rate cap:** `KEY_MAX_FPS_TO_ENCODER` = `max_fps`: the framework (GraphicBufferSource) drops surface frames above the cap before the encoder, on Android 10 and later.
- **Static screens:** a surface encoder gets no input while nothing changes, so it would produce nothing, and a viewer that joins or asks for a key frame would wait. `KEY_REPEAT_PREVIOUS_FRAME_AFTER` = 100 ms makes the framework resubmit the last frame, so key frames come within about 100 ms even on a still screen (and the stream idles at about 10 fps of tiny frames).
- **Packets** (`VideoPacketizer`): Annex B. SPS and PPS travel alone in a `config` packet, whether the encoder hands them over as a codec-config buffer, in its output format (csd-0/csd-1) or inline before an IDR frame (cut out of the frame). The config packet is repeated right before every key frame (a few dozen bytes), so any key frame is a complete starting point. `key` comes from the encoder's flag or the NAL type. AVCC output from an odd encoder is converted.
- **pts_us:** the frame's capture time in microseconds on the source's monotonic clock (`System.nanoTime` base, as the surface timestamps are). Only differences mean anything on another device. Sound uses the same clock.
- **Rotation and size changes:** a display listener (and, on Android 14+, `onCapturedContentResize`) notices the change. The old encoder is released, a new one made at the new size, and the existing virtual display resized and pointed at it (`VirtualDisplay.resize`, `setSurface`): Android 14 allows one `createVirtualDisplay` per projection. `screen_source_changed(width, height, rotation)` goes out first, then the new encoder's config packet and key frame. A 180° turn keeps the size: it is reported and a key frame requested. The video is always upright (what the user sees); `rotation` is information.
- **Partial capture:** if Android 14+ reports a captured size that is not the whole display (a vendor overriding the whole-screen request), touches are switched off for that session and the log says so.

### Sound

Behind the request's `audio` flag. AudioPlaybackCapture (Android 10+) with usages media, game and unknown, 48 kHz stereo 16-bit, read in 20 ms chunks into MediaCodec's `audio/opus` encoder (128 kbit/s); its codec-config buffer is not a packet and is not sent. Timestamps from `AudioRecord.getTimestamp` on the monotonic clock. Any missing piece (permission, no Opus encoder, AudioRecord refused, the microphone service type refused) gives a session without sound (`audio: false` in `screen_accept`), never a failed session.

What is heard: only what other apps allow. Players need usage media, game or unknown and capture policy "all" (the default for apps targeting Android 10+; apps targeting 9 or lower are not capturable unless they opt in). Calls, notifications, alarms and apps that opt out are not captured. The device keeps playing its own sound.

This is the least certain part: it compiles and the pure parts are tested, but whether ColorOS and HarmonyOS deliver playback capture to a sideloaded app, and whether their Opus encoder is present, can only be seen on the devices. If it misbehaves there, ship with `audio` refused: the rest does not depend on it.

### Input

`ScreenInputService` ("AxiHub screen control") declares two capabilities only: `canPerformGestures` and `canRetrieveWindowContent` (used for one thing: finding the focused text field). It subscribes to no accessibility events, declares `isAccessibilityTool="false"` (it is not one), and does nothing unless `ScreenSource` hands it input for a live session that accepted control. `screen_accept` says `control: "touch"` only when the viewer asked, the service is bound and the whole display is captured.

- **Coordinates:** 0..1 of the video → display pixels through the same fit the mirror uses (`VideoGeometry.videoToDisplay`). The display size is the real size in the current rotation, so the cutout strip and system bars are reachable. While the display has turned and the video not yet been resized, the display sits letterboxed in the old video, and the fit maps through the bars correctly. A down on a black bar is dropped; a drag that leaves the picture is held at its edge.
- **Touches** (`GestureBuilder`): Android injects accessibility gestures as strokes; a stroke marked `willContinue` keeps its finger down, and the next gesture may continue it only from its exact end point. A gesture dispatched while the previous one still plays cancels it (AOSP `MotionEventInjector`), after which a continuation no longer matches. So one segment is in flight at a time, and moves that arrive meanwhile become the next segment's path when the system reports completion. Every finger that is down has a stroke in every segment (a gesture that leaves a finger out lifts it). Up to 10 fingers (Android allows 20 strokes per gesture, 60 s per gesture). A down that arrives alone is sent at once (1 ms stroke), its up when it comes (so a long press is a real long press).
- **Timing:** with the viewer's `t_ms` stamps, a segment lasts as long as the viewer took from the last event already sent to the newest one in the segment (8 to 250 ms), so a drag is replayed at the pace it was made whatever the network did. A stroke that starts and ends in one segment (a tap, or a whole swipe that arrived at once) lasts as long as it took on the viewer (20 ms to 5 s), so a swipe's fling speed survives. A jump forward (the viewer paused, or its clock jumped) is clamped to 250 ms. Without stamps, with any unstamped event in the segment, or when the stamps go backwards, the segment lasts as long as the time since the previous one was sent (8 to 50 ms), and down and up arriving together are a 50 ms tap; the next stamped event becomes the new reference. The time a finger is held between a down and an up that arrive separately is the arrival gap (the down is sent at once), so network jitter can lengthen or shorten a press.
- **Missing up:** a finger with no event for 10 s is lifted. A completion callback that never comes counts as a cancel 1 s after the segment should have ended. The session ending lifts every finger. Someone touching the device's screen cancels the injected gesture: its fingers are dropped until the viewer lifts them.
- **Cancel:** accessibility gestures cannot inject `ACTION_CANCEL`; a cancel lifts the finger where it is (a cancel before anything was sent sends nothing).
- **Scroll:** a wheel notch moves a finger about 96 dp (a little more than Android's own 64 dp wheel step), over 120 ms, then holds still 110 ms (longer than the velocity tracker's window) before lifting, so the content scrolls by that distance without a fling. Notches arriving meanwhile add up. The travel is moved, if needed, to stay 32 dp inside the screen edges so it does not start a system edge gesture. Ignored while a finger is down.
- **Keys:** back, home, recents, notifications and lock are global actions (`GLOBAL_ACTION_LOCK_SCREEN` needs Android 9; locking ends the session). Volume up and down adjust the stream Android would pick for the volume keys, with its panel (`adjustSuggestedStreamVolume`); no global action exists for them.
- **Text:** into the field with input focus, at its cursor or over its selection (`ACTION_SET_TEXT` then `ACTION_SET_SELECTION`). `"\n"` alone presses the field's Enter action (`ACTION_IME_ENTER`, Android 11+); `"\b"` deletes backwards (one character, a surrogate pair counting as one). A field showing its hint counts as empty. Without an Enter action (before Android 11), `"\n"` goes only into a multi-line field. Nothing typed is ever logged.
- **Password fields** report masked text (bullets) or nothing, so they cannot be edited in place, and setting a field replaces all of it. `SecretShadow` keeps what this session typed into the focused password field: each `text` event (characters, `"\b"`) is applied to it and the whole result is set, so a password typed a character at a time arrives whole. It starts again from empty when the focused field changes (identified by window id, resource name when the app gives one, and the node's identity), when the field's reported length differs from what was typed, when typing goes to another field, and when the session ends or touch goes off. Its characters are overwritten when dropped and never logged. What still cannot work: a password field that already holds text typed on the device (its content cannot be read), where the first character typed from the viewer replaces that text; and editing in the middle of a password (the shadow always types at the end).
- **The viewer's own keyboard field** (the hidden field of `ScreenKeyboard`) is never typed into; on one device (the lab) that would feed the typing back to itself.

### Setup for the user (logic and words; the Tabletop UI shows them)

`ScreenSetup.steps(ScreenAccess.read(context), wantAudio)` returns what is left, as `SetupStep`s like the rest of setup:

1. **Allow restricted settings** (Android 13+, sideloaded): only when Android does not report the app op `access_restricted_settings` as allowed and the service is not on yet. The user first tries to switch the service on (Android then says it is restricted, which is what makes the menu item appear), then App info › ⋮ › Allow restricted settings. ColorOS: the same, from Settings › Apps › App management › AxiHub if there is no ⋮.
2. **Switch on AxiHub screen control**: AOSP Settings › Accessibility › Downloaded apps; ColorOS Settings › Accessibility (or Additional settings › Accessibility, or Accessibility & convenience) › Downloaded apps; HarmonyOS Settings › Accessibility features › Accessibility › Installed services. `ScreenAccess.openAccessibility` opens the list and asks AOSP Settings to highlight the entry (the per-service details screen needs a permission only the system holds). If it is on but not bound (after the system stopped the app), the step says to switch it off and on.
3. **Allow sound to be shared**: the microphone permission, only when sound is wanted and an Opus encoder exists.

Screen capture itself has no setup: the prompt comes every session.

### Lock screen

The session ends when the screen turns off (`ACTION_SCREEN_OFF`, reason "the screen was locked"), on every version. Android 15 QPR1 and later stop third-party projections on lock themselves (`onStop`), so the behaviour is the same everywhere. Unlocking from another device is not possible and not intended: a new session needs someone at the device to accept the prompt.

## The viewer

- `ScreenPlayer(sessionId, requestKeyframe, log)` is the `ScreenPacketSink` to pass to `screen_start`. It starts the decoder (asking for a key frame), feeds video packets to `VideoDecoder` and audio packets to `OpusPlayer`, and publishes `videoSize`, `stats` (fps, kbit/s, latency, key frames, requests) and `ended`.
- `VideoDecoder`: packets queue to its thread (the core's thread never blocks). `DecodeGate` decides: new parameter sets reconfigure the decoder (csd-0/csd-1); delta frames wait for a key frame after a start, a new surface, an error or new parameter sets; key-frame requests are limited to one per 500 ms. More than 30 packets waiting (about a second) → the backlog is dropped (parameter sets kept) and a key frame requested, so the picture jumps ahead instead of lagging. Low-latency decoding where the decoder offers it (Android 11+). Frames are rendered as soon as they are decoded. The output's crop gives the picture size.
- `OpusPlayer`: MediaCodec Opus decoder (csd rebuilt from the fixed format) into a low-latency AudioTrack; at most 200 ms queued, older packets dropped. Failure turns sound off, never the picture.
- `ScreenView(player, modifier, control, onInput)`: a SurfaceView letterboxed to the video's aspect inside the given space, on black. With `control`, each finger becomes a pointer 0..9 with coordinates 0..1 of the video (`VideoGeometry.viewToVideo`) and `t_ms` from the input event's time (`uptimeMillis`), down/move/up batched per input frame; a finger landing on a bar is ignored, a drag leaving the picture is held at the edge; a mouse wheel sends `scroll`. When `control` turns false (the session's `control` became `none`) or the view leaves, every finger still down is sent as `cancel` and forgotten, so pointer numbers start fresh when control comes back (the source lifts its own fingers too, and the core drops input once control is `none`). `ScreenNavButtons(onKey)` draws back, home and recents. All deliberately plain for the Tabletop UI to place. `rememberScreenPlayer` ties a player to the composition.
- `ScreenKeyboard(state, onInput, modifier, privateInput)`: typing on the other device. An invisible 1 dp field receives what the soft keyboard or a hardware keyboard commits; `TypingBuffer` turns each change into `text` events: committed text only (the word being swiped or suggested goes out once committed), an IME replacing committed text (autocorrect) as backspaces over it plus the new text, `"\n"` on its own, backspace with nothing typed as `"\b"` (the field always holds an invisible zero-width space, so that backspace still changes it), backspaces counted per character as the source counts them. The field is reset after a line break and between words once it holds 64 characters, and its cursor is kept at the end. The field is a receiver, never the truth about the other side's text, and is not shown. `rememberScreenKeyboardState()` gives `show()`, `hide()`, `toggle()` and `active` (focused: a hardware keyboard types to the other device); `ScreenKeyboardButton(state)` is a plain keyboard glyph that toggles it. `privateInput` asks the keyboard not to suggest or learn (passwords).

## Per Android version

| | Android 12 (API 31, the HarmonyOS 4.3 tablet) | 13 (33) | 14 (34) | 15 (35) | 16 (36, the ColorOS 16 phone) |
|---|---|---|---|---|---|
| Consent | Every session; dialog without app choice | Same | Every session; the token and `getMediaProjection` result single use; one `createVirtualDisplay` per projection; callback mandatory. The prompt offers "a single app"; AxiHub asks for the whole screen with `createConfigForDefaultDisplay` | Same as 14 | Same as 14 |
| Foreground service | Type `mediaProjection` needed since Android 10 (target 29+) before `getMediaProjection` | Same | Also `FOREGROUND_SERVICE_MEDIA_PROJECTION`; `startForeground` only after the consent; `microphone` type needs RECORD_AUDIO and the app in the foreground | Same; `BOOT_COMPLETED` may not start such a service (not used) | Same |
| Status indicator | Cast icon in the status bar (system) | Same | Same | QPR1+: a large status-bar chip that stops sharing when tapped (→ `onStop`) | The chip |
| Lock screen | Capture would continue on the lock screen: AxiHub ends the session on screen-off | Same | Same | QPR1+: the system stops the projection on lock | Same |
| Sensitive content | FLAG_SECURE windows are black | Same | Same | Sensitive-content protection: the system hides notification contents (OTPs) and can black out windows with sensitive views during sharing | Same; apps can mark views `accessibilityDataSensitive`, and non-tool accessibility services cannot act on them |
| Size changes | Letterboxed mirror until resized | Same | `onCapturedContentResize` | Same | Same |
| Accessibility | No restricted settings | Restricted setting for sideloaded apps: "Allow restricted settings" first | Same | Same, stricter for some install sources | Same; Advanced Protection mode (where enabled) blocks non-tool accessibility services |
| Sound | AudioPlaybackCapture since 10; Opus encoder since 10 | Same | Same | Same | Same |

Everything version-specific is guarded: `MediaProjectionConfig` (34), the microphone service type (30), `ACTION_IME_ENTER` and `KEY_LOW_LATENCY` (30). Android 10 and 11 (the app's minSdk is 29) follow the Android 12 column.

## What ColorOS and HarmonyOS are expected to do differently

None of this is verified on the devices yet.

- **ColorOS 16 (Android 16).** Its own consent dialog wording; the status-bar chip from Android 16. It freezes background apps hard: the hub may be frozen when a request arrives (nothing can be done until it runs again), and the capture service, being a foreground service of type mediaProjection started from the foreground, should not be frozen during a session, but ColorOS may still kill it if "Allow background activity" is off. The accessibility service of a sideloaded app needs "Allow restricted settings" (the app op read `default` with a reject time on this phone, see the README), and the menu item may be in a different place than AOSP's ⋮. ColorOS is also known to switch accessibility services off after the app is force-stopped or "cleaned up"; the setup step's "switch it off and on" covers the visible symptom. Whether its Settings honours the highlight extra is unknown.
- **HarmonyOS 4.3 (Android 12).** No restricted-settings step. Huawei's own capture dialog. Accessibility is under Settings › Accessibility features › Accessibility; HarmonyOS may warn about enabling an accessibility service from an unknown source. App launch management (manual: auto-launch, secondary launch, run in background) matters for the request to arrive at all. The codec stack is Huawei's (Kirin or other SoC encoders): the size fallback list exists for encoders that refuse sizes. Whether the Opus encoder exists in this Android 12 build is unknown; without it the session has no sound. Before 12L the mirror's scaling into a different-aspect surface is not documented as uniform; the letterbox maths assume it is (it has been in AOSP since long before), which only matters in the moment between a turn and the resize.

## Permissions and why

| Permission or declaration | Why |
|---|---|
| `FOREGROUND_SERVICE_MEDIA_PROJECTION` | Android 14+: the capture service's foreground type |
| `FOREGROUND_SERVICE_MICROPHONE` | Android 14+: the capture service adds the microphone type while the device's sound is captured (playback capture counts as recording, and a background service needs a while-in-use type for it) |
| `RECORD_AUDIO` | Android files AudioPlaybackCapture under it. The microphone is never recorded. Asked only when a viewer wants sound |
| `android.hardware.microphone`, not required | So the permission does not hide the app on devices without a microphone |
| Service `ScreenCaptureService`, `foregroundServiceType="mediaProjection|microphone"` | The capture; `startForeground` passes only the types in use |
| Service `ScreenInputService`, `BIND_ACCESSIBILITY_SERVICE`, `res/xml/screen_input_service.xml` | Touch, keys and text. Gestures and window content only, no event types |
| Activity `ScreenConsentActivity` (not exported) | The prompt |
| Receiver `ScreenActionReceiver` (not exported) | Decline and Stop |
| Existing: `POST_NOTIFICATIONS`, `FOREGROUND_SERVICE` | The request and the "being viewed" notice |

## Known limits compared with the adb engine

- **Consent every session**, and someone at the device to accept it (the adb engine needs none once debugging is set up). No session can start while the screen is off or locked, and a session ends when the screen turns off.
- **No real mouse or keyboard.** Touches are injected as accessibility gestures: no hover, no right click, no physical key events, no IME composition (text is set into the field), no `ACTION_CANCEL`; scrolls are finger drags. Drags follow the viewer's `t_ms` pace, but how long a finger is held between a down and an up that arrive apart follows the network. Someone touching the device's own screen cancels the injected gesture.
- **Typing** is text set into the focused field, not key presses: apps that react to individual keys (games, terminal emulators, some search-as-you-type fields) may behave differently. Password fields that already hold text typed on the device are replaced, not appended to. A character made of several code points (an emoji with skin tone or a family emoji, a letter with a combining accent) may need several backspaces on the viewer's side to match what one backspace removes on the device, or the other way round. A backspace with nothing typed in the viewer's keyboard field and an IME deleting the invisible placeholder look the same, so an IME that deletes it on its own (rare) sends one backspace.
- **Secure windows are black** (FLAG_SECURE: banking apps, some video apps, password screens), and on Android 15+ the system also hides sensitive notification contents and windows with sensitive views. On Android 16, views marked `accessibilityDataSensitive` (and those using `filterTouchesWhenObscured`) refuse input from this service, which is not an accessibility tool.
- **Lower quality:** hardware encoder at the device's mercy, no B-frames, a 30 fps default, and the static-screen repeat costs a little bandwidth.
- **Sound** only from apps that allow capture; no call audio; the device keeps playing too.
- **Single-app sharing** is refused (whole screen only), so the engine cannot share one app.
- **The lock key ends the session.**
- **Notices:** with notifications switched off for AxiHub (Android 13+), the "being viewed" notice cannot show; the system's own cast icon or chip still does.

## The loopback lab (debug builds)

Settings › Developer › "Screen engine lab", or:

```
adb shell am start -n dev.axihub/dev.axihub.screen.lab.ScreenLabActivity
```

It runs the real source engine and the real viewer on one device, joined by `LoopbackLink` (an in-memory core: the source's commands go to a local `ScreenPlayer`, input and key-frame requests go back to the source's handler) with an optional delay (0 to 300 ms) and loss (0 to 5 %, dropping to the next key frame and asking for one, like the core). It shows the session, fps, kbit/s, capture-to-display latency (meaningful here because both ends share the clock), key frames and requests, sound packets, and the setup steps still open. With "Touch" on (and AxiHub screen control switched on), touching the small picture taps the real screen at the matching place; "Key frame" asks for one. The picture shows itself inside itself, as expected. Touch is sent only while the session's `control` is `touch`: switching AxiHub screen control off in Accessibility during a session turns it off (the pipe's status line shows `changed: … control none`), switching it on again turns it back on.

The keyboard glyph next to back/home/recents shows the viewer's keyboard. On one device the focused field is that keyboard's own hidden field, so by default ("Typing: show here instead of sending") the lab does not send what is typed but shows it: "Would type" (the text that would result, Enter shown as ⏎) and "Last events" (the `text` events, with `\b` and `\n` visible). This is how the diffing is checked with swipe typing, suggestions, autocorrect and backspace. Turning that switch off sends the events through the pipe, which only types somewhere when another app's field has the input focus (split screen); real typing is tested between the two devices.

## Wiring (for the agent that connects it)

Everything below is in `dev.axihub.screen`, in the app process. The engine never imports the generated bindings: the adapter converts between its types and the generated ones, field for field (names are the contract's in camelCase; `ScreenControl.NONE/TOUCH` ↔ `"none"/"touch"`, `TouchAction` and `ScreenKey` likewise; `ScreenInput.Touch.tMs: Long?` ↔ the optional `t_ms`; `bitrate: Int`, `ptsUs: Long`, video data `ByteArray`).

### Source (this device is viewed)

- On `screen_start_requested { session_id, from, request }` call
  `ScreenSource.requested(context, sessionId, peer = from, peerName = <that paired device's name from the hub state>, request, commands)`.
  It may be called on the core's event thread: the engine never calls the core back on the thread that calls it.
- `commands` is one object implementing `ScreenSourceCommands`, each method calling the hub command of the same name for that session:

  | Method | Calls | Called on |
  |---|---|---|
  | `accept(sessionId, width, height, rotation, audio, control, handler)` | `screen_accept`, wrapping `handler` (it is always `ScreenSource.handler`) in the generated `ScreenSourceHandler` callback interface, whose `input`, `keyframe_requested` and `set_bitrate` forward to it (converting the events) | the capture thread, before the first packet |
  | `decline(sessionId, reason)` | `screen_decline` | the engine's own `axihub-screen-core` thread |
  | `pushVideo(sessionId, config, key, ptsUs, data)` | `screen_push_video` | the encoder thread, for every packet: must not block for long |
  | `pushAudio(sessionId, ptsUs, data)` | `screen_push_audio` | the sound thread |
  | `sourceChanged(sessionId, width, height, rotation, control)` | `screen_source_changed` (a full snapshot: after a turn or resize, then a config packet and a key frame follow; or with the same size when `control` changed) | the capture thread |
  | `end(sessionId, reason)` | `screen_end` | the `axihub-screen-core` thread |

  Exceptions thrown by these methods are caught and logged by the engine.
- On `screen_stopped { session_id, reason }` call `ScreenSource.stoppedByCore(sessionId, reason)`.
- `screen_changed` for a source session comes from the core; the engine's own view of it is `ScreenSource.session: StateFlow<ScreenSession?>` (the last session, `ended` with its `error`, until the next request). The UI shows "Screen is being viewed by …" while it is `live` (the notice is already shown by the capture service) with a Stop that calls `ScreenSource.stopHere(context)`.
- Capabilities at `hub_start`: `screen_source` when the user has switched screen sharing on (a settings switch the UI agent adds; `ScreenSetup.controlReady(ScreenAccess.read(context))` says whether touch will work, `ScreenSetup.summary(...)` says it in one line), and `screen_sink: true`.
- Nothing else is needed: the consent prompt, the capture service, the notices, the accessibility service and `control` changes mid-session are the engine's own. The manifest entries are in place.

### Viewer (this device views another)

- `val player = ScreenPlayer(sessionId = null, requestKeyframe = { hub.screenRequestKeyframe(id) }, log = { controller.log(it) })`, or `rememberScreenPlayer(...)` in a composable (it releases the player when it leaves). `sessionId = null` accepts the packets of any session, which is right because each player belongs to one session and `screen_start` takes the sink before it returns the id; `requestKeyframe` must then read the id from a variable set when `screen_start` returns (calls before that can be dropped: the source starts with a key frame).
- `screen_start(deviceId, request, sink = player)` with the generated `ScreenPacketSink` callback forwarding `video`, `audio` and `ended` to the player.
- On each `screen_changed` for that session: `player.expect(PxSize(width, height))`, and keep the session for the UI. `player.ended` (StateFlow) turns true on the sink's `ended`.
- `ScreenView(player, modifier, control = session.state == live && session.control == touch, onInput = { events -> hub.screenInput(id, events) })`. `control` follows the session, so it turns off and on with `screen_changed`; fingers still down are cancelled when it turns off.
- `ScreenNavButtons(onKey = { hub.screenInput(id, keyInput(it)) })` for back, home and recents (`ScreenKey` also has notifications, lock, volume up and down for other controls).
- Typing: `val keyboard = rememberScreenKeyboardState()`; place `ScreenKeyboard(keyboard, onInput = { hub.screenInput(id, it) }, privateInput = <a "private" toggle, optional>)` anywhere in the page (it is invisible) and `ScreenKeyboardButton(keyboard)` (or call `keyboard.show()` / `hide()` / `toggle()` from your own control) while `control` is on; `keyboard.active` says whether keys go to the other device.
- On leaving the page: `screen_stop(id)` and `player.release()` (not needed with `rememberScreenPlayer`).
- `player.stats` (fps, kbit/s, key frames, requests) can feed a quality indicator; its `latencyMs` is only meaningful on one device and is null otherwise.

### Setup

Show `ScreenSetup.steps(ScreenAccess.read(context), wantAudio)` like the other setup steps (each a `SetupStep` with title, how, why, targets, button label); `ScreenAccess.open(context, step)` opens the right screen. Read the state again when the app comes back to the foreground.
## Test plan for the two devices

Install the debug APK on both, then on each device:

1. **Lab, video:** Settings › Developer › Screen engine lab › Start (1280, 30 fps, 6 Mbit/s). The prompt shows the whole screen only (Android 14+). Expect a live picture within a second, 25 to 30 fps while moving, about 10 fps on a still screen, latency under 100 ms, key frames counted. Check the notice and its Stop; on the phone, the status-bar chip and its stop.
2. **Lab, rotation:** turn the device both ways and upside down. The picture follows within a second at the new aspect; the log shows "display now …"; no decoder errors.
3. **Lab, loss and delay:** drop 5 %, delay 150 ms: the picture recovers after each loss (key frame requests counted), no freeze longer than about half a second.
4. **Lab, sizes:** 800, 1600, 1920; and each frame rate. Watch the log for "the encoder refused".
5. **Setup:** switch on AxiHub screen control, following `ScreenSetup` (on the phone through "Allow restricted settings"); check the steps disappear once done, and what the ColorOS and HarmonyOS screens are really called (update the words).
6. **Lab, touch:** Touch on: tap, long press (a context menu appears), drag an icon slowly and quickly (it should follow the pace of the finger, with delay 0 and 150 ms), fling a long list (it keeps scrolling about as far as a fling on the device itself), scroll with a wheel or a two-finger touchpad gesture if a mouse is attached, pinch with two fingers in a map, swipe between home pages, back/home/recents. Touch the device's own screen during a drag: the drag stops cleanly.
7. **Control on and off mid-session:** during a session, switch AxiHub screen control off in Accessibility: the pipe's status shows `control none`, touches stop, nothing stays pressed; switch it on: `control touch`, touches work again.
8. **Keyboard diffing (lab, "show here"):** show the keyboard; type letters, swipe a word (nothing is sent until it is committed), accept a suggestion and let autocorrect change a word (backspaces plus the new word), backspace past everything typed (one `\b` per press), Enter (`\n` alone), an emoji and its backspace, a hardware keyboard if one is attached (letters, Backspace, Enter). "Would type" must always equal what the keyboard shows was meant.
9. **Lab, sound:** Sound on, play music: the viewer plays it (on one device it is heard twice). Check what happens when the microphone permission is refused (session without sound, log line).
10. **Lock:** lock the device during a session: the session ends with "the screen was locked"; unlock, start again.
11. **Stopping:** Stop on the notice; the status-bar chip (phone); Stop in the lab; each ends cleanly, and a new session starts after.
12. **Background:** with the lab closed (once the core is wired: from the other device), with AxiHub in the background, screen on: the request notification arrives; with the accessibility service on, the prompt opens by itself.
13. **Phone to tablet and back** once wired through the core, then from the PC. Typing for real: from the tablet, type into a chat field and a search field on the phone (Enter sends or searches), backspace, autocorrect; type a password a character at a time into a login field (it must arrive whole), backspace in it, then move to another field and back (the password field starts again from empty).
14. **Secure content:** open a banking app or a password screen: black in the picture (expected).
15. **Battery and heat:** a 10-minute session at 1600/30: note battery drop and whether ColorOS kills the service.

## Sources

- Media projection (consent per session, single-use token, mandatory callback, resize, app screen sharing and `createConfigForDefaultDisplay`, status-bar chip and auto-stop on lock from Android 15 QPR1): https://developer.android.com/media/grow/media-projection
- Capture video and audio playback (AudioPlaybackCapture requirements, capturable usages and capture policy): https://developer.android.com/media/platform/av-capture
- Foreground service types (mediaProjection and microphone prerequisites): https://developer.android.com/develop/background-work/services/fgs/service-types
- `GestureDescription` (20 strokes, 60 s, zero-length paths are taps, `continueStroke` only from `willContinue` strokes): https://developer.android.com/reference/android/accessibilityservice/GestureDescription and AOSP `core/java/android/accessibilityservice/GestureDescription.java`
- AOSP `services/accessibility/java/com/android/server/accessibility/MotionEventInjector.java` (a new gesture cancels one in progress; a continuation must start where the last stroke ended; no timeout for a finger left down)
- Android 15 QPR1 stopping screen shares on lock: https://www.androidauthority.com/android-15-qpr1-stop-screen-shares-3489652 and https://issuetracker.google.com/issues/378542616
- Android 16 `accessibilityDataSensitive` and `filterTouchesWhenObscured` against non-tool accessibility services: https://developer.android.com/blog/posts/enhancing-android-security-stop-malware-from-snooping-on-your-app-data
- Restricted settings for sideloaded apps (Android 13+): https://support.google.com/android/answer/12623953
- scrcpy's use of `KEY_REPEAT_PREVIOUS_FRAME_AFTER` for static screens and encoder size fallbacks: https://github.com/Genymobile/scrcpy (doc/develop.md, server ScreenEncoder)
