# AxiHub desktop: design

The desktop app follows the **Tabletop** design. Its specification is not repeated here:

- `design/tabletop/DESIGN.md`: tokens for both themes, type, the device-drawing system, faces, the live screen, the desk layout, components, motion, layout bands, accessibility, the hard-to-build table and the owner's decisions.
- `design/tabletop/spec/desktop-more.md`: Settings, Activity, Transfers, this PC, app modes, prompts and toasts, first run, problems.
- `design/tabletop/index.html` and `sheet.html`: the prototype and the device drawing sheet (the reference for look and motion).

(`design/` is kept out of the public repository; it lives beside the code in the working tree.)

## Summary

- **Idea:** your devices are on a desk. Each is drawn as the object it is, standing on the desk when awake and resting on the wall shelf when asleep. Its dark glass carries a *face*: only what AxiHub really knows (battery, network, unread notifications, the last copy, a transfer). Opening a device picks it up; its page has the live screen as the centrepiece.
- **Type:** Bricolage Grotesque (variable, bundled under `src/assets/fonts`, SIL OFL 1.1). Six sizes: 44 / 32 / 24 / 19 / 15 / 12.5 px (`--t-hero` to `--t-meta`). Tabular figures for every changing number. The device key fingerprint is the only monospace.
- **Colour:** wall, desk, paper and ink, one accent blue for "you can act here", green only for "awake and connected". Tokens in `src/styles/tokens.css`, light on `:root`, dark under `prefers-color-scheme` and `[data-theme]`.
- **Elevation:** resting objects cast a contact and an ambient shadow on the desk; paper has none; floating things (menus, toasts, dialogs, the control hint) use `--pop`.
- **Motion:** springs that keep their velocity when retargeted (`src/motion/spring.ts`): snappy 520/40/1, smooth 260/30/1, bouncy 380/22/1, gentle 140/22/1, drag 900/55/0.6. Reduced motion (system setting or Settings › Appearance) makes every spring jump and every travel a 150 ms crossfade.

## Where it lives in the code

| Part | Files |
| --- | --- |
| Tokens, fonts, object and face styles, components and views | `src/styles/tokens.css`, `fonts.css`, `desk.css`, `app.css`, `more.css` |
| Springs, FLIP, reduced motion | `src/motion/spring.ts` |
| Device models (mm), measuring, faces, desk layout | `src/tabletop/models.ts`, `layout.ts`, `Device.tsx`, `Face.tsx` |
| Icons (one set, 1.75 px strokes on a 24 grid) | `src/ui/icons.tsx` |
| Components (button, switch, segmented, field, dialog, toast, menu) | `src/ui/` |
| Live screens (session lifecycle, retry, pop-outs) | `src/live/` |
| Views | `src/views/` |

## Implementation notes

Where the built app differs from the specification or the prototype, and why:

- **Which drawing a device gets** comes from the model its Android connection reports (`ro.product.model`, through the shell's adb facts), because the core has no model field. Computers and devices never seen over adb get their kind's generic drawing.
- **Faces show only what the core gives:** the network as "Wi-Fi" or "Ethernet" without its name (no SSID in the contract); the last copy only on the device it came from (the core keeps one last clipboard, not one per device).
- **The control hint** sits above the glass as designed, or inside its top edge when there is no room above (the prototype could push it off the stage).
- **One-column device page:** a help card under the device makes the stage grow to hold it; in the prototype it could overlap the cards below.
- **Pop-out windows** are AxiHub's own windows (a second web view joining the running stream), so their entrance is animated inside the window: a system window cannot itself be moved smoothly. Closing one with Close leaves the device's page offering the screen again rather than restarting it by itself.
- **The activity log** is kept by the interface in the web view's storage for a week: the core has no activity log.
- **App notification modes** are shown read-only, listed from the apps in the history: a computer cannot read or change the phone's per-app modes through the contract.
- **The key fingerprint** shows the first 32 hex characters of the device id in eight groups.
- **Mock mode** has a "Mock data" menu in the top bar in place of the prototype's Prototype menu; it never appears with real data.
