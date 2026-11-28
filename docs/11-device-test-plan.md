# 11 Device test plan for 0.6.0

Everything in 0.6.0 ([10 Phase 3 contract](10-phase3-contract.md)) was built while no phone or tablet was connected. It has run against a simulated phone (`axihub-cli simulate phone`), in unit tests and in rendered screens, and against the released 0.4.0 core for compatibility. This is the order in which to meet real devices. Each step says what should happen; write down what did.

The reference devices are an Android 16 phone with two SIMs (ColorOS), an Android 12 tablet without telephony or Google services (HarmonyOS 4.3), and a Windows 11 PC.

## 0. Before installing

1. Copy the desktop app's data folder (`%APPDATA%\AxiHub`) somewhere safe. 0.6.0 adds tables and a column to `history.db`; the migration is tested, the copy is the way back.
2. Note which devices are paired and that clipboard, notifications and files work on the installed versions, so a regression can be told from an old problem.

## 1. Install and regression

1. Install the desktop 0.6.0 build over the existing one. Install the Android 0.6.0 APK over 0.5.0 on the tablet first (it is only a viewer), leave the phone on the old version.
2. With the phone still on the old version: pairing is kept on all three, clipboard both ways, a notification from the phone reaches the PC and the tablet, a file each way, ring, the phone's screen through the debugging route. The PC and tablet must show nothing broken for the phone (no Messages, Calls or Files papers for it: it does not offer them yet).
3. Install 0.6.0 on the phone over 0.5.0. Pairing and identity are kept. Repeat the checks of step 2.
4. Settings › About says 0.6.0 on each device. The PC's phone page shows the phone's model.

## 2. Texts (phone as the source)

1. On the phone: Settings › texts switch. Android asks for SMS and Phone, optionally Contacts. On ColorOS a sideloaded app may first need "Allow restricted settings" (App info), and ColorOS has its own "Send SMS" permission level: set it to Allow.
2. The first import runs (newest first). On the PC the Messages paper fills; years of old texts must not pop up as notifications.
3. Receive a text from another phone: it appears once on the PC (Messages, its Overview card and a toast or Windows notification with Reply), not also as a notification of the messaging app. The same on the tablet.
4. Reply from the PC, from each SIM. The state goes Sending, then Sent; the text is in the phone's own messaging app.
5. Turn the phone's mobile signal off and send: after a while "Not sent" with Try again; it must not say Sent.
6. Delete a text on the phone: it disappears on the PC. Search on the PC finds an old message and shows the matching line.
7. Known limit: opening a conversation on the PC does not mark it read on the phone (Android does not let a non-default app do that).

## 3. Calls without PC audio (phone as the source)

1. On the phone: Settings › calls switch (Phone, Call log, answer and place calls; Do Not Disturb access for Silence).
2. Call the phone from another phone. The PC shows the small call window at the bottom right without taking keyboard focus; the tablet shows its call surface, and says it cannot carry the sound.
3. Decline from the PC. Call again, Silence. Call again, Answer from the PC: the call is answered on the phone (sound on the phone).
4. Hang up from the PC. Dial a number from the PC's dial pad with each SIM.
5. The call history on the PC matches the phone's; a missed call shows on the Overview.
6. Known limits: hold, swap and keypad tones are refused in words.

## 4. Media

1. Notification access on the phone is already granted for notifications. Play music on the phone: the PC and tablet show what is playing with the cover; play, pause, next, previous and volume work from both.
2. Play something on the PC: the phone and tablet show it and can control it.

## 5. Files

1. On the phone: Settings › files switch. Try media access only first, then all-files access.
2. From the PC: the Files paper shows the phone's storage, photos have thumbnails, videos show their length. Copy several photos and one large video to the PC (progress, then the files are in the receive folder). Drag a file from the PC into a phone folder. Quick look opens an image.
3. From the tablet: browse the phone and the PC's shared folder; copy here; upload.
4. On the PC: Settings › "Folders your devices can open": add a folder, see it from the tablet; remove it, it is gone.

## 6. The screen without the debugging option

1. On the phone: Settings › screen switch, then the setup steps for "AxiHub screen control" (Accessibility; on ColorOS through "Allow restricted settings"). Note what the menus are really called.
2. In a debug build: Settings › Developer › Screen engine lab on the phone, then on the tablet (video, rotation, touch, sound). See `android/docs/screen-engine.md` for the lab's steps.
3. From the PC: "Show it now" on the phone's page. The phone asks; choose the whole screen. The picture appears; tap, swipe, scroll, back/home/recents, type into a text field, type a password into a login field.
4. Rotate the phone. Lock the phone: the session ends and says why. Decline a request; ignore one for a minute; ask from the tablet while the PC is viewing (busy).
5. From the tablet: see the phone's screen, touch it, type with the tablet's keyboard.
6. On the phone during a session: the "being viewed" bar and its Stop; the system's own indicator.
7. Sound (the least certain part): ask for sound and play music. If it misbehaves, note it and carry on without sound.
8. Known limits: someone has to accept on the device every time; nothing works while it is locked; protected apps show black.

## 7. Call sound on the PC (Bluetooth hands-free)

This step changes system state and is done together, not unattended.

1. The phone is paired with the PC over Bluetooth, and Phone Link is not taking its calls.
2. Remove the old test package's hold on the phone, build the phone-line package and register it (`phoneline/README.md`, "One-time setup").
3. In the app: the Calls paper's setup card, "Let AxiHub use the phone line", Windows asks once.
4. Incoming call: answer on the PC, two-way sound through the PC, mute, move the sound to the phone and back, hang up. Dial from the PC.
5. Afterwards decide how the package is shipped (a signing certificate), see `phoneline/INTEGRATION.md`.

## 8. Over time

- Leave everything running for a day: battery use of the phone with the sources on, whether ColorOS freezes or kills the app, whether the accessibility service gets switched off after the app is "cleaned up".
- Away from home (relay): texts and notifications still arrive; the PC's Settings › Network shows the relay state.
