---
name: AxiHub
description: A front-desk key rack for your own devices. One lacquered slot per device, and each slot has a lamp that is lit while the device is in.
colors:
  ground: "oklch(97.4% 0.005 182)"
  ground-sunk: "oklch(95.2% 0.007 182)"
  surface: "oklch(99.4% 0.002 182)"
  line: "oklch(89.5% 0.009 186)"
  line-strong: "oklch(81% 0.013 186)"
  ink: "oklch(23% 0.022 205)"
  ink-muted: "oklch(44% 0.02 200)"
  ink-faint: "oklch(53% 0.016 200)"
  ink-on-accent: "oklch(98.5% 0.006 180)"
  rail: "oklch(30.5% 0.047 186)"
  rail-hover: "oklch(34% 0.05 186)"
  rail-line: "oklch(40% 0.045 186)"
  rail-rule: "oklch(96% 0.01 180 / 0.09)"
  rail-ink: "oklch(96% 0.01 180)"
  rail-ink-muted: "oklch(80% 0.028 182)"
  accent: "oklch(39% 0.068 186)"
  accent-hover: "oklch(34% 0.065 186)"
  accent-soft: "oklch(92.5% 0.025 184)"
  accent-ink: "oklch(36% 0.068 186)"
  live: "oklch(62% 0.165 148)"
  live-halo: "oklch(72% 0.17 148 / 0.32)"
  live-on-rail: "oklch(80% 0.19 146)"
  live-halo-on-rail: "oklch(80% 0.19 146 / 0.3)"
  lamp-off: "oklch(62% 0.012 200)"
  lamp-off-on-rail: "oklch(66% 0.03 186)"
  lamp-glass: "oklch(86% 0.008 200)"
  lamp-glass-on-rail: "oklch(22% 0.03 188)"
  brass: "oklch(55% 0.11 72)"
  brass-on-rail: "oklch(83% 0.12 82)"
  danger: "oklch(52% 0.19 27)"
  danger-hover: "oklch(46% 0.18 27)"
  danger-soft: "oklch(95% 0.03 27)"
  warn: "oklch(52% 0.13 62)"
  mock-bg: "oklch(93.5% 0.03 305)"
  mock-ink: "oklch(38% 0.11 305)"
  mock-line: "oklch(85% 0.05 305)"
  qr-dark: "oklch(20% 0.02 205)"
  qr-light: "oklch(100% 0 0)"
typography:
  display:
    fontFamily: "Hanken Grotesk Variable, Segoe UI Variable Text, Segoe UI, Noto Sans, Cantarell, system-ui, sans-serif"
    fontSize: "2.125rem"
    fontWeight: 700
    lineHeight: 1.1
    letterSpacing: "-0.022em"
  headline:
    fontFamily: "Hanken Grotesk Variable, Segoe UI Variable Text, Segoe UI, Noto Sans, Cantarell, system-ui, sans-serif"
    fontSize: "1.625rem"
    fontWeight: 700
    lineHeight: 1.15
    letterSpacing: "-0.02em"
  title:
    fontFamily: "Hanken Grotesk Variable, Segoe UI Variable Text, Segoe UI, Noto Sans, Cantarell, system-ui, sans-serif"
    fontSize: "1rem"
    fontWeight: 620
    lineHeight: 1.15
    letterSpacing: "-0.005em"
  body:
    fontFamily: "Hanken Grotesk Variable, Segoe UI Variable Text, Segoe UI, Noto Sans, Cantarell, system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 420
    lineHeight: 1.5
  body-sm:
    fontFamily: "Hanken Grotesk Variable, Segoe UI Variable Text, Segoe UI, Noto Sans, Cantarell, system-ui, sans-serif"
    fontSize: "0.8125rem"
    fontWeight: 420
    lineHeight: 1.5
  label:
    fontFamily: "Hanken Grotesk Variable, Segoe UI Variable Text, Segoe UI, Noto Sans, Cantarell, system-ui, sans-serif"
    fontSize: "0.75rem"
    fontWeight: 420
    lineHeight: 1.35
  code:
    fontFamily: "Hanken Grotesk Variable, Segoe UI Variable Text, Segoe UI, Noto Sans, Cantarell, system-ui, sans-serif"
    fontSize: "3.25rem"
    fontWeight: 700
    lineHeight: 1
    letterSpacing: "0.05em"
    fontFeature: "\"tnum\" 1, \"zero\" 1"
  mono:
    fontFamily: "JetBrains Mono Variable, Cascadia Mono, Hack, Noto Sans Mono, ui-monospace, monospace"
    fontSize: "0.78rem"
    fontWeight: 420
    lineHeight: 1.55
rounded:
  sm: "6px"
  md: "8px"
  slot: "10px"
  lg: "12px"
  pill: "999px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "20px"
  "6": "24px"
  "8": "32px"
  "10": "40px"
  "12": "48px"
  "16": "64px"
components:
  button:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "0 16px"
    height: "36px"
  button-hover:
    backgroundColor: "{colors.ground-sunk}"
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.ink-on-accent}"
    rounded: "{rounded.md}"
    padding: "0 16px"
    height: "36px"
  button-primary-hover:
    backgroundColor: "{colors.accent-hover}"
  button-danger:
    backgroundColor: "{colors.danger}"
    textColor: "{colors.ink-on-accent}"
    rounded: "{rounded.md}"
    padding: "0 16px"
    height: "36px"
  button-danger-quiet:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.danger}"
    rounded: "{rounded.md}"
  button-ghost:
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
  button-sm:
    typography: "{typography.body-sm}"
    padding: "0 12px"
    height: "30px"
  input:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "36px"
  slot:
    textColor: "{colors.rail-ink}"
    rounded: "{rounded.slot}"
    padding: "8px 20px 8px 12px"
    height: "56px"
  slot-hover:
    backgroundColor: "{colors.rail-hover}"
  slot-selected:
    backgroundColor: "{colors.ground}"
    textColor: "{colors.ink}"
  mock-strip:
    backgroundColor: "{colors.mock-bg}"
    textColor: "{colors.mock-ink}"
    typography: "{typography.body-sm}"
    height: "36px"
  switch-on:
    backgroundColor: "{colors.accent}"
    rounded: "{rounded.pill}"
    width: "40px"
    height: "24px"
  dialog:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.lg}"
    width: "28rem"
  token-well:
    backgroundColor: "{colors.ground-sunk}"
    rounded: "{rounded.md}"
    typography: "{typography.mono}"
  page-tab:
    textColor: "{colors.ink-muted}"
    typography: "{typography.body}"
    padding: "8px 0 12px"
  page-tab-selected:
    textColor: "{colors.ink}"
    borderColor: "{colors.accent}"
  app-monogram:
    backgroundColor: "{colors.ground-sunk}"
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.pill}"
    width: "32px"
    height: "32px"
  meter:
    backgroundColor: "{colors.ground-sunk}"
    fillColor: "{colors.accent}"
    rounded: "{rounded.pill}"
    height: "4px"
  dropzone:
    borderColor: "{colors.line-strong}"
    rounded: "{rounded.lg}"
    padding: "20px"
  dropzone-active:
    backgroundColor: "{colors.accent-soft}"
    borderColor: "{colors.accent}"
  screen-lead:
    borderColor: "{colors.accent}"
    textColor: "{colors.ink}"
    padding: "20px 0 0"
  choice:
    textColor: "{colors.ink}"
    padding: "16px 0"
  choice-selected:
    backgroundColor: "{colors.accent}"
    rounded: "{rounded.pill}"
    width: "16px"
    height: "16px"
  pair-code-input:
    backgroundColor: "{colors.surface}"
    typography: "{typography.title}"
    rounded: "{rounded.md}"
    height: "36px"
---

# Design System: AxiHub

## Overview

**Creative North Star: "The Front-Desk Key Rack"**

The window is a hotel front desk's key rack. A lacquered teal rail holds one slot per device, this device included, and every slot carries a small round lamp that is lit while that device is in. The open slot takes the page's colour and reaches into it through concave fillets, so a tab and its page read as one piece of material. Everything to the right of the rail is quiet paper: type, hairlines and label/value rows carry the structure, and colour is only spent where it means something.

The app is opened for a glance and closed again, so density is moderate and the reading order is fixed: which devices are in (lamps), how they connect (one-line state under each name), then the detail page. Light is the default and dark follows the system; both themes keep the same jobs for every hue. The rail is the only dark mass in light mode; in dark mode it sinks to near-black lacquer below the page.

This system rejects the category default of a grey sidebar list with green dots and a grid of device tiles. Pages are ruled, not carded.

**Key Characteristics:**
- A lacquer rail of device slots; the open slot fuses with the page through 12px concave fillets.
- Lamps drawn as lenses: lit green with a highlight and halo, unlit as dark glass in a rim.
- One hue per meaning: teal for action, green for live, brass for attention, lilac for mock, red and amber for trouble.
- Hanken Grotesk for everything a person reads; JetBrains Mono only for things a machine wrote.
- Hairline-ruled sections and label/value rows instead of cards.

## Colors

A cool, low-chroma teal world (hue 182 to 205) with a few saturated signals, each owning exactly one meaning. All values are OKLCH; the light theme is listed in the frontmatter, and the dark theme redefines the same tokens.

### Primary
- **Rack Lacquer** (`rail`): the device rail and the start-screen mark plate. In light mode a deep lacquer teal; in dark mode near-black (oklch 14.5% 0.02 196). Its hover step (`rail-hover`), divider (`rail-line`) and slot hairline (`rail-rule`) stay in the same hue.
- **Desk Teal** (`accent`): primary buttons, switches that are on, the expiry bar and transfer progress, completed pairing steps, the underline of the open view tab, a drop target that will take the files, and the 2px top rule that marks a featured block. `accent-ink` is the same teal tuned for text and icons (success messages, the selected slot's device icon); `accent-soft` is the selection background and the current-step halo. In dark mode it lifts to a pale mint teal (oklch 79% 0.09 180) with dark ink on it.

### Secondary
- **Lamp Green** (`live`, `live-on-rail`): the lit lamp, for online and connecting only. `live-on-rail` is a brighter green tuned for the lacquer; the brand mark's lamp node uses it while the hub runs and goes unlit (current colour at 35%) when the hub fails. Halos (`live-halo`, `live-halo-on-rail`) are a 3px ring around a lit lamp.
- **Key Brass** (`brass`, `brass-on-rail`): keyboard focus rings and the unseen-change dot on a slot. Nothing else. The dot also means "something arrived from this device while its page was closed": a new notification, files received or waiting, a link.

### Tertiary
- **Mock Lilac** (`mock-bg`, `mock-ink`, `mock-line`, hue 305): the mock strip across the top of the page, the "Mock" pill by the wordmark, and inline mock notes in settings. It exists so that brass and amber keep their own meanings.

### Neutral
- **Desk Ground** (`ground`): the page, and the colour the open slot takes on.
- **Sunk Ground** (`ground-sunk`): button hover, switch track off, segmented track, battery track, copyable token and path wells.
- **Paper Surface** (`surface`): resting buttons, inputs, the log pane, dialogs, menus, toasts.
- **Hairline** (`line`) and **Strong Hairline** (`line-strong`): section and row rules, then control borders and dashed "not built yet" rules.
- **Ink**, **Muted Ink**, **Faint Ink** (`ink`, `ink-muted`, `ink-faint`): values and titles; labels and descriptions; timestamps, placeholders and debug log lines.
- **Rail Ink** (`rail-ink`, `rail-ink-muted`): slot names; slot detail lines and unselected icons.
- **Unlit Lens** (`lamp-glass`, `lamp-glass-on-rail`, `lamp-off`, `lamp-off-on-rail`): the dark glass fill and the rim of an unlit lamp, off and on the rail.
- **Trouble** (`danger`, `danger-hover`, `danger-soft`, `warn`): errors, destructive actions and critical battery; `warn` for low battery, urgent countdowns and warn-level log lines.
- **QR Plate** (`qr-dark`, `qr-light`): the QR code stays dark on white in both themes.

### Named Rules
**The One Lamp Rule.** Lamp green means live: online or connecting. It never marks success, decoration or brand. A device that is not live shows dark glass, never grey-green.

**The Brass Attention Rule.** Brass is attention you have not given yet: the keyboard focus ring and the unseen-change dot. It is never a fill, a badge or a warning.

**The Lilac Mock Rule.** Simulated data is marked in its own lilac hue on every screen while the mock backend runs. Mock marking never borrows brass, amber or the accent.

**The Teal Success Rule.** Success and completion use the accent teal (`accent-ink`), not green, so green stays the lamp's.

## Typography

**Display Font:** Hanken Grotesk Variable (with Segoe UI Variable Text, Segoe UI, Noto Sans, Cantarell, system-ui)
**Body Font:** Hanken Grotesk Variable
**Label/Mono Font:** JetBrains Mono Variable (with Cascadia Mono, Hack, Noto Sans Mono, ui-monospace)

**Character:** One humanist grotesk at fine-grained variable weights (420 regular, 520 medium, 620 semibold, 700 bold) carries every human-facing word; a mono with ligatures off appears only for device IDs, pairing tokens, file paths and logs. Headings tighten their tracking as they grow; numbers that change use tabular lining figures.

### Hierarchy
- **Display** (700, 2.125rem, 1.1): the device name at the top of a device page. Drops to the headline size when the page is narrower than 560px.
- **Headline** (700, 1.625rem, 1.15): page titles (Add a device, Settings, Activity log). Dialog, empty-state and start-screen titles step down to 1.25rem semibold; the pairing-progress title is 1.25rem bold.
- **Title** (620, 1rem, 1.15): section titles above a hairline, method titles on Add device, the state line beside the big lamp.
- **Body** (420, 0.875rem, 1.5): values, controls and running text; descriptions cap at 54 to 62ch. Values in fact rows are medium (520).
- **Body small** (420, 0.8125rem): descriptions under titles, fact details, small buttons, the mock strip.
- **Label** (420, 0.75rem, 1.35): slot detail lines, timestamps, phase pills, menu group labels. Sentence case, never uppercase.
- **Code** (700, 3.25rem, 1, 0.05em, tabular figures and slashed zero): the six-digit pairing code, the largest type in the app; 2.5rem on narrow pages.
- **Mono** (0.78rem, 1.55; the `--text-mono` token, used by every mono string): log lines, device IDs, pairing tokens and exported paths.

### Named Rules
**The Machine Text Rule.** Mono is for strings a machine produced and a person may need to copy or compare character by character. Labels, numbers and the pairing code stay in Hanken Grotesk.

**The Big Code Rule.** On a pairing screen the code is the biggest thing on screen; it is compared, not read, so it gets tabular figures and a slashed zero.

## Layout

A two-column shell: the rail at a fixed 264px, then the page column. Pages sit at the top left of their column with a 52rem measure (62rem on Add device, 68rem on the log) and padding of 40px top, 48px sides, 64px bottom. Spacing is a 4px base scale; sections open 40px apart, rows are padded 12px or 16px vertically, and a section head sits 12px above its hairline.

Device pages read in a fixed order: a three-column head (44px device icon, name and kind line, actions at top right), a lamp-led state line, a one-line status note (ping results, "ringing"), then the page's **views as text tabs**, then the open view's ruled sections of rows with a 9.5rem label column. Add device and first run use the same ruled sections, not cards.

A device page holds up to five views, each shown only when it can hold something for that device (`deviceTabs` in `src/lib/features.ts`):

- **Overview** (always): what is happening now. While its screen is open, a Screen section (one line, Show window, Stop); active notifications (three, then "N more active"), transfers in progress, the clipboard (for an Android device with its automatic-clipboard row), status, and "Not available yet".
- **Screen** (Android devices, second, whatever the capabilities: the mirror needs nothing from the AxiHub app): one lead block for where the user stands (get the tools, then connect, then allow, then open, then open), Input, While it is open, Keep wireless debugging on, Connection. See **Screen View** below.
- **Notifications** (when the device is a notification source this computer can show): a state note when offline or switched off, Active, History (search, app filter, day groups, older pages as you scroll), and "On this computer" (show its notifications here, clear the history here, a footnote saying app modes are set on the device).
- **Files** (when files or links can be used): the drop target with Choose files, Transfers, Links of this session, where received files go.
- **Details** (always): Connection with Ping, Capabilities and their switches, Pairing and Unpair.

The head carries only the device's small actions: **Send files…**, **Send link…**, **Ring** (a primary "Stop ringing" while it rings). Each appears only when the feature is available with the device, and is disabled, with the reason in its tooltip, while the device is offline. Ping moved to Details.

Responsive behaviour is driven by the window and by the page container:
- **Window 600 to 879px:** the rail compacts to 76px. Slots become centred icons with the lamp tucked at the icon's upper right; the wordmark and mock pill hide (the mock strip still marks the page).
- **Window below 600px:** the rail becomes a top bar of tabs. Every device tab is icon plus lamp, the brand mark is hidden, the open tab joins the page through bottom fillets, and tabs that overflow scroll sideways under an edge fade.
- **Page container below 820px:** padding drops to 32px; Add device's two columns stack.
- **Page container below 560px:** padding drops to 24px/16px; fact rows stack label over value; the device head's actions move under the name.

### Named Rules
**The Views Not Widgets Rule.** A device page grows by views, not by panels. Each view is one column of ruled sections read top to bottom; nothing sits side by side, and the Overview repeats only what is about "now" (active notifications, running transfers, the clipboard).

**The Ruled Page Rule.** Structure comes from type and 1px hairlines: a section is a title over a rule, followed by rows each closed by a rule. A block that needs emphasis gets a 2px accent rule along its top, never a box.

**The Reaching Tab Rule.** The open slot is not highlighted; it becomes the page. It takes the page ground and grows concave fillets where it meets the page, on the right edge in the rail and on the bottom edge in the narrow top bar.

## Elevation & Depth

Flat by default. The page, rail and rows sit on one plane and depth is conveyed by tone (lacquer against ground, sunk wells against paper). Shadows appear only on things that float above the window: menus, toasts and dialogs. The lamp's glow is light, not elevation: a 3px halo ring and a small specular highlight on the lens.

### Shadow Vocabulary
- **Pop** (`box-shadow: 0 1px 2px oklch(20% 0.02 200 / 0.08), 0 8px 24px -6px oklch(20% 0.03 200 / 0.18)`): menus and toasts.
- **Dialog** (`box-shadow: 0 2px 6px oklch(20% 0.02 200 / 0.1), 0 24px 48px -12px oklch(20% 0.03 200 / 0.3)`): modal dialogs, over a teal-tinted scrim.
- **Lamp halo** (`box-shadow: 0 0 0 3px var(--live-halo)`): a lit lamp only.
- **Chip** (`--shadow-chip`, `box-shadow: 0 1px 2px oklch(20% 0.02 200 / 0.12)`): the chosen option of a segmented control, a 1px lift on its sunk track. Deepens to neutral black in dark mode like the other two.

Dark mode deepens both floating shadows to neutral black.

### Named Rules
**The Float-Only Shadow Rule.** If it does not float over the window, it has no shadow, except the 1px chip under a segmented control's chosen option. Rows, sections, wells and the log pane are flat.

## Shapes

Gently rounded, never pill-shaped controls: 8px for buttons, inputs, menus, wells and the log pane; 6px for menu items and small strip buttons; 12px for dialogs; 10px on the outer corners of a rail slot (left side in the rail, top in the narrow top bar). Pills are reserved for status: the Mock badge, phase tags, switches, the battery and expiry tracks. Lamps, the unseen dot and step dots are circles. The signature form is the concave 12px fillet where the open slot meets the page.

The brand mark is a rhombus of four peer nodes joined edge to edge and across, one node lit as a lamp.

## Components

### Buttons
Plain and solid, with a one-pixel press.
- **Shape:** gently rounded (8px), 36px tall, 16px side padding, medium weight, a 16px Lucide icon at 1.75 to 1.9 stroke when present.
- **Default:** paper surface with a strong hairline border; hover sinks to `ground-sunk`.
- **Primary:** solid desk teal with on-accent ink; hover deepens to `accent-hover`.
- **Danger / Danger quiet:** solid red with on-accent ink for the confirming action in a dialog; the quiet variant is red text on a bordered paper button that tints `danger-soft` on hover.
- **Ghost:** no fill, no border; hover sinks.
- **Sizes:** small 30px with 0.8125rem text; large 44px with 1rem text; icon-only buttons are square.
- **States:** active translates down 1px; disabled is 50% opacity; busy swaps the icon for a spinning loader.

### Chips
- **Mock pill:** lilac fill, lilac ink, 12px semibold, pill radius, beside the wordmark.
- **Phase tag:** a strong-hairline pill outline in muted ink on "not built yet" rows.

### Cards / Containers
There are no cards. Containers exist only for objects:
- **Wells** (pairing token, exported path): `ground-sunk`, 8px radius, no border, mono text with a copy button.
- **Log pane:** paper surface, hairline border, 8px radius, mono lines in a time/level/message grid.
- **QR plate:** white, 8px radius, inset hairline; dims to 10% when expired.
- **Dialog:** paper, 12px radius, hairline border, 24px body padding, a ground-coloured action footer under a hairline.

### Inputs / Fields
- **Style:** paper surface, strong hairline border, 8px radius, 36px tall; textareas resize vertically from 5rem and take pasted tokens at 0.8rem.
- **Focus:** the border goes transparent and a 2px brass outline sits flush.
- **Error / Disabled:** red border with a 0.8125rem red message below.
- **Switch:** 40x24 pill; off is a sunk track with a muted knob, on is teal with an on-accent knob.
- **Segmented:** a sunk 8px track; the chosen option is a paper chip with a 1px shadow.

### Navigation
The rail is the navigation. Device slots are tabs (arrow keys move and open), 56px tall: device icon, name in semibold, a 12px state line in muted rail ink, and the lamp at the right. This device is first and separated by 12px. Resting slots are separated by `rail-rule` hairlines; hover lifts to `rail-hover`; focus is a 2px brass-on-rail outline inset. Utility slots (Add device, Activity log, Settings) sit at the foot under a `rail-line` divider, 40px tall with medium names and no lamp.

### The Lamp
The system's signature. A 10px lens (14px beside a page's state line, 8px on compact and narrow tabs).
- **Online:** lit green with a specular highlight at upper left and a 3px halo.
- **Connecting:** dark glass with a green rim and a green core that warms between 25% and 75% on a 1.4s alternate loop; under reduced motion it holds half-lit.
- **Offline:** dark glass with a darker rim, an inner shadow and a faint highlight.
On the rail it switches to the brighter on-rail green and darker on-rail glass.

### Mock Strip
A 36px lilac band across the top of the page column with a flask icon, a one-line explanation (the long reason hides below 600px) and a Simulate menu button outlined in mock line.

### View Tabs
Text tabs on a hairline under the state line: medium weight in muted ink; the open one in ink and semibold with a 2px accent underline that sits on the hairline. A count follows a label in faint tabular figures (active notifications), never a pill or badge. Arrow keys move and open; below 560px the row scrolls sideways.

### Notification Rows
A ruled row: a 32px app monogram (two letters on sunk ground in a hairline ring; real icons once the core provides them), then a meta line (app in muted medium, time in faint), the title in semibold on one line, and the text in ink (up to four lines; two in History, in muted ink). Active rows carry their actions under the text: Reply as a small default button that opens a reply line (input and a primary Send), other actions as small ghost buttons, and Dismiss as a small icon-only ghost button at the row's top right. History rows are read-only; an item still active carries an outlined "Active" tag like the phase tag. Offline, Reply and the actions are disabled with the reason as a tooltip; Dismiss stays, because the core delivers it later.

History is grouped by day ("Today", "Yesterday", a weekday, then a date); each day label is a small semibold muted heading on a hairline that stays at the top while its day scrolls past. Search and the app filter (a default button with a chevron, opening the standard menu) sit under the section head.

### Transfer Rows and the Meter
A ruled row: an arrow icon (up for sending, down for receiving), the name in semibold ("photo.jpg and 2 more"), a status line in muted small text ("Sending · 4.2 MB of 12 MB · 3.1 MB/s"; "Failed: …" in danger), and while running the **meter**: a 4px pill track on sunk ground with a teal fill, the expiry bar's sibling. Actions sit at the right: Cancel while running, Accept and Decline when waiting for this user, Show in folder once received.

### Drop Target and Drop Veil
The drop target on the Files view is the one outlined container phase 2 adds, because it is an object, a place to put things: a 1.5px dashed strong hairline, 12px radius, an icon, a title and a hint, and Choose files…. With files over it, it turns solid teal on accent-soft. Dropping works anywhere on the page and on any device's tab: while files are dragged over the window, a **drop veil** covers the page column (a dashed 2px border inset 8px, ground at 90%, no shadow) saying where they would go, in teal when the device can take them and in muted ink with the reason when it cannot. The tab under the pointer in the rail gets a 2px inset ring (teal on the open tab, rail ink elsewhere), or dims when it cannot take them.

### State Note
A plain sentence about the device's state that changes what a view means ("Pixel phone is offline. What you see is this computer's copy…"): body text in muted ink, its first words in ink and semibold, under a 2px strong-hairline rule. Not a banner, not a box, no icon. **Error variant** (`state-note--error`, phase 3): the same sentence with its rule and first words in danger red, for a refusal the user has to act on (the ColorOS grant refusal).

### Screen View (phase 3)
The Android device's screen opens in scrcpy's own window; the view is the remote control around it, never a picture of the screen. It reads top to bottom in the order the user meets things, and only one of these leads at a time (`screenPanel` in `src/lib/screen.ts`):

- **Screen lead block** (`screen-lead`): the featured block of the view, under a 2px accent top rule like Pairing Progress, 40rem wide. A 28px muted Lucide icon in a 2rem column, a 1.25rem bold title, one or two muted sentences, then the one action as a **large primary button**: "Download the screen tools" (with a faint note on size), "Open screen" (or "Open again" after the window was closed), or, while open, Show window and Stop as default buttons. While the tools download, the action becomes a status line and the **meter**. A note under the text (`screen-lead__note`) says how the last session ended, in muted ink, or danger red when it went wrong. The icon drops below 560px.
- **Not connected, not allowed, adb in the way** are **State Notes** with the route-specific help under them as ruled sections: numbered steps, the pairing form, the connected devices AxiHub cannot identify, the three ways past an adb conflict as setting rows (the destructive one is a danger-quiet button behind a confirmation dialog).
- **Input** is a **Choice Rows** group (touch, mouse), then **While it is open** (sound, screen off) as setting rows with switches. Both set the next session when none is open and apply to the open one otherwise (a footnote says the window reopens in place).
- **Keep wireless debugging on** (connected devices that have it, never HarmonyOS): a note, then either a teal "Set up" line or a default button with a faint note that it changes one permission; a refusal is an error State Note with the device's own instruction and "Try again".
- **Connection** facts: connected by, how it was recognised (with "Not <device>? Forget it" for a remembered or chosen match), model, system.

Words: the view says "screen tools", "connection", "cable", "wireless debugging" (Android's own name for the setting) and "Allow USB debugging?" (the device's prompt). "adb" and port numbers appear only in Settings and in the conflict explanation, once, in brackets.

### Choice Rows
For a choice between two or three options that each need a sentence (the input mode), where a segmented control would hide the difference. A radiogroup of ruled rows: a 16px lens (a 1.5px strong-hairline ring; chosen, a teal ring 5px thick around an on-accent centre), the option in semibold, its one-line description in muted small text. Arrow keys move the choice; the whole row is the hit target; a row being applied says "· switching…" in faint ink after its title.

### Numbered Steps and Help Disclosures
- **Steps** (`steps-list`): a decimal list at body size, numbers in faint semibold tabular figures, the names of settings and buttons the user must find in semibold. For instructions carried out on another device, in order.
- **Disclosure** (`disclosure`): a `details` whose summary is a small accent-ink line with a turning chevron, for help most people will not need ("Still not connecting?", "Plugged in, but nothing shows up?", "Use a USB cable instead"). Its content mounts only while open, so a form inside it does no work (discovery) while closed. Hints inside use a small muted bullet list.

### Pair Form
The six-digit wireless-debugging code: a 11.5ch input in tabular figures with a slashed zero and wide tracking, beside a primary Pair button. Above it, either a teal line saying where the pairing dialog was found on the network (with "Type the address instead") or a labelled address input. Errors use the field error style under the form. Connecting by address uses the same form with a default Connect button.

### Candidate Rows
A device connected over adb that AxiHub cannot match to a paired device: a ruled row with a cable or Wi-Fi icon, what it is and how it is connected in medium weight, what to do in muted small text, and "This is <device>" as a small default button when it can be chosen.

### Incoming Events
What arrives while the user is elsewhere follows one rule, the one pairing set:
- **A decision someone is waiting for gets a prompt** (the modal dialog; Escape declines): files that need accepting, and this computer being rung (Escape stops it; a bell above the title swings gently, still under reduced motion).
- **Something that arrived and may need a click gets a toast** with that one click: a link (Open, or Copy for plain text; 12 s), a received file (Show in folder; 10 s), a transfer that failed (Show). Files sent get one only when their device's page is not open. Phase 3: an Android device that connected over adb without its clipboard worker (Start; 15 s), the worker started by itself or failing, and a mirror that closed unexpectedly (Show). A mirror window the user closed is not news.
- **Everything else is the brass dot on the device's tab**: new notifications (the system notification is the alert), files starting to arrive. Clipboard content arrives silently.

### Pairing Progress
A block under a 2px accent top rule: peer icon and title, a row of step dots (outlined, then teal with a soft halo when current, then solid teal when done), the six-digit code at display size, and the actions.

## Do's and Don'ts

### Do:
- **Do** give every device one slot in the rail, this device included, with its lamp and a one-line state.
- **Do** use lamp green only for online and connecting, and leave the brand mark's lamp unlit when the hub is not running.
- **Do** draw an unlit lamp as dark glass in a rim, not as a grey dot.
- **Do** mark simulated data in lilac (hue 305) on every screen while the mock backend runs.
- **Do** structure pages with section titles over 1px hairlines and label/value rows; mark a featured block with a 2px accent top rule.
- **Do** show keyboard focus with a 2px brass outline, and only for keyboard focus.
- **Do** use Lucide icons at one stroke weight (1.75) and Hanken Grotesk for every human-facing word.
- **Do** keep motion short and ease-out (120 to 260ms) and only where it explains a change; honour reduced motion.
- **Do** give a device page more room by adding a view, and show a view or an action only when its feature is available with that device (from the capabilities, never from which backend runs).
- **Do** let the system notification be the alert for a synced notification; in the app, mark the device's tab.
- **Do** give every state of the Screen view one lead and one obvious next action, and name the device's own settings and prompts exactly as the device shows them.
- **Do** keep the mirror in scrcpy's own window, titled with the device's name; the page is its remote control.

### Don't:
- **Don't** use green for success, decoration or the brand; success is teal.
- **Don't** use brass for warnings, badges or fills, and don't use brass or amber to mark mock data.
- **Don't** wrap page sections, device facts, Add device methods or first-run content in bordered cards or tiles.
- **Don't** put shadows on anything that does not float over the window.
- **Don't** set labels in uppercase or add small labels above titles.
- **Don't** show controls for capabilities that are not built or not implemented by this device's hub; list them as dashed "Not available yet" rows with a phase tag.
- **Don't** use badges or coloured counts for unread or active items; a count is faint tabular figures after a label.
- **Don't** box notification or transfer rows; they are ruled rows like every other list.
- **Don't** use mono for numbers, labels or the pairing code.
- **Don't** use lamp green for an open mirror session: the lamp means the AxiHub connection, and a device can be mirrored over a cable while its AxiHub connection is offline.
- **Don't** say "adb", "server" or port numbers outside Settings and the conflict explanation.
