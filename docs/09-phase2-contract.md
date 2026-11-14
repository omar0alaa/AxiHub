# 09 Phase 2 contract: everyday sync

The interface between the shared core and the app shells for phase 2 of [06 Roadmap](06-roadmap.md): clipboard, notification sync with history, file and link sending, and ring. It extends [08 App contract](08-app-contract.md) and follows the same conventions: plain data that serialises to JSON, `snake_case` names, times in Unix milliseconds, commands that return a result or a `{kind, message}` error, and events that carry the full current value.

**Status:** written 2026-11-13 before implementation; updated 2026-11-14 to match the core as built (core 0.3.0, `core/`), including the desktop shell's requests of 2026-11-14, and again for core 0.4.0 (see the end). The Rust and Kotlin signatures, threading and the data directory are in [core/README.md](../core/README.md). The wire messages are in [04 Protocol](04-protocol.md). What changed from the first draft is listed at the end.

## How the pieces divide

- **The core** owns the protocol, the rules (deduplication, what is skipped, rate limits, history storage and backfill, transfers) and the per-device capability switches.
- **Each shell** owns the platform side: reading and writing the local clipboard, reading and showing notifications, choosing files, and all UI. A shell hands local happenings to the core with a command and reacts to what arrives through events.
- Every capability here can be switched off per device with the existing `set_capability_enabled`. A capability switched off for a device neither sends to it nor accepts from it (file offers from it are declined).

Capability IDs added in this phase, with their roles in the hello (every device offers both roles unless noted):

| ID | Source | Sink |
|---|---|---|
| `clipboard` | announces local copies | applies received content |
| `notifications` | forwards its notifications, performs actions, serves history. **Only when the shell starts the core with `HubConfig.notification_source = true`** (Android) | shows them, keeps history, sends actions and dismissals |
| `files` | offers files, serves them | accepts and stores them |
| `link` | sends a link or text | opens or shows it |
| `ring` | asks another device to ring | rings |

A feature works with a device when that device's `PairedDevice.capabilities` lists the capability with the counterpart role and it is not in `disabled_capabilities`; `paired_changed` reports both. Devices running the phase 1 apps (core 0.2.1) announce only `status` and are never sent phase 2 messages.

Start-up additions to `HubConfig`: `notification_source: boolean` (default false) and `default_receive_dir: string` (the platform's default folder for received files, from the shell; empty: the core's guess).

## Clipboard

```ts
interface ClipboardContent {
  kind: "text" | "image";
  mime: string;                 // "text/plain", "image/png", ...
  text: string | null;          // for kind "text"
  data_path: string | null;     // for kind "image": a file the receiver can read
  size: number;                 // bytes; filled in by the core
  origin: DeviceId;             // the device where it was copied; filled in by the core
  time: number;                 // 0 from the shell: now
}

interface ClipboardSettings {
  auto_send: boolean;           // send local copies automatically (default true)
  auto_apply: boolean;          // put received content on the local clipboard (default true)
  max_image_bytes: number;      // default 10 MiB (10485760); also the limit for long text
}
```

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `clipboard_local_changed` | `content: ClipboardContent \| null`, `sensitive: boolean` | — | The shell calls this when the local clipboard changes. `content` may be null only when `sensitive` is true (a shell that does not read private content has nothing to pass). The core drops the change if `sensitive` (and forgets the previous content, so `send_clipboard` cannot send stale content), if it is the content the core itself just delivered, or if `auto_send` is off (then it is kept for `send_clipboard`). For an image the core reads `data_path` and keeps its own copy. `invalid_argument` for an image or text over `max_image_bytes` |
| `send_clipboard` | `device_id: DeviceId \| null` | — | Sends the current local content now, to one device or to every connected device that takes it, whatever `auto_send` says. `not_found` if there is no content; `unreachable` if the device (or every device) is not connected; `failed` if the capability is off or unsupported for that device |
| `get_clipboard_settings` / `update_clipboard_settings` | `patch` | `ClipboardSettings` | |
| `get_last_clipboard` | — | `ClipboardContent \| null` | The most recent content synced in either direction (this run only) |

| Event | Payload | When |
|---|---|---|
| `clipboard_received` | `{ from: DeviceId, content: ClipboardContent, apply: boolean }` | Content arrived from another device. When `apply` is true the shell writes it to the local clipboard. Images arrive as a file in `<data_dir>/clipboard/` (the last eight are kept) |

Rules:

- Content marked sensitive by its source (password managers) is never sent.
- A device never re-announces content it has just received: the core compares the SHA-256 of the content (text with line endings normalised to `\n`) with the last 16 contents received. Because clipboards re-encode images, a local image change within 3 seconds after applying a received image also counts as its echo.
- Only the newest content matters: each device has an outbox holding only the newest update, and a receiver ignores updates older than the newest it has seen from that sender, including an image whose download finishes after a newer update arrived.
- Text up to 64 KiB travels inline; images and longer text are fetched by the receiver on a data stream, up to the receiver's `max_image_bytes`.
- Content is not queued for devices that are offline.
- On Android, automatic reading needs the shell worker (see [02 Feasibility](02-feasibility.md)); without it the manual path is the only source.

## Notifications and history

```ts
interface NotificationAction { id: string; label: string; input: boolean; }

interface NotificationItem {
  source: DeviceId;             // the device the notification belongs to
  key: string;                  // stable for the life of the notification on its source
  seq: number;                  // per-source counter, increases with every change
  app_id: string;
  app_name: string;
  title: string;
  text: string;
  time: number;                 // when it was posted on the source
  icon: string | null;          // SHA-256 hex of the PNG; see get_notification_icon
  actions: NotificationAction[];
  state: "active" | "dismissed";
  dismissed_at: number | null;
}

interface PostedNotification {  // what notification_posted takes
  key: string; app_id: string; app_name: string; title: string; text: string;
  time: number;                 // 0: now
  actions: NotificationAction[];
  icon_png: bytes | null;       // at most 512 KiB
}

type NotificationAppMode = "sync" | "no_history" | "off";
// sync: shown on other devices and kept in history
// no_history: shown on other devices, not stored anywhere after dismissal
// off: never leaves the source device

interface NotificationApp { app_id: string; app_name: string; mode: NotificationAppMode; last_seen: number | null; }
interface HistoryApp { app_id: string; app_name: string; count: number; }

interface NotificationSettings {
  show_from_others: boolean;    // present other devices' notifications here (default true)
  history_days: number;         // how long history is kept (default 30, 1 to 3650)
  silent_devices: DeviceId[];   // received, stored and listed, but not presented here (default [])
}
```

Limits applied by the core: key up to 512 bytes, app ID and name up to 256, title 1 KiB, text 32 KiB, 10 actions.

### On the device where notifications originate (a source)

Needs `HubConfig.notification_source = true`; otherwise these fail with `invalid_argument`.

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `notification_posted` | `notification: PostedNotification` | — | For every new or updated notification. The core applies the app's mode, assigns `seq`, stores and forwards it |
| `notification_removed` | `key` | — | Dismissed or cancelled locally. Unknown or already dismissed keys are ignored |
| `list_notification_apps` | — | `NotificationApp[]` | Apps that have posted here (including `off` ones), sorted by name |
| `set_notification_app_mode` | `app_id, mode` | — | Default for an app not yet seen is `sync`. Takes effect at once here and on every device (see Privacy) |

| Event | Payload | When |
|---|---|---|
| `notification_action_requested` | `{ key, action_id, text: string \| null, from: DeviceId }` | Another device asked for an action or reply. The shell performs it on the real notification |
| `notification_dismiss_requested` | `{ key, from: DeviceId }` | Another device dismissed it. The core has already marked it dismissed and told every device; the shell cancels the real notification (its later `notification_removed` is ignored) |

### On every device (a sink)

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `list_notifications` | `source: DeviceId, state: "active" \| "all", before_seq: number \| null, limit: number, query: string \| null, app_id: string \| null` | `NotificationItem[]` | Ordered by `seq`, highest first (the order of the last change, not of posting). Page with `before_seq` = the last `seq` of the previous page. `limit` 0 means 50, at most 500. `query` matches title, text and app name, ignoring case. `source` may be this device (its own history) |
| `list_notification_history_apps` | `source: DeviceId` | `HistoryApp[]` | The apps present in this device's stored copy of that device's notifications (active and dismissed), with counts, sorted by name: the history view's app filter |
| `notification_action` | `source, key, action_id, text: string \| null` | — | `unreachable` when the source is not connected |
| `notification_dismiss` | `source, key` | — | Dismissed here at once (`notification_changed`). When the source is offline the dismissal is remembered (stored) and delivered on reconnect |
| `get_notification_icon` | `hash` | `string \| null` | Absolute path of the PNG, always `<data_dir>/icons/<hash>.png` (a shell may expose that one folder to its web view), or null until fetched; a fetch starts when a source using it is connected. Icons of new notifications are fetched before their `notification_changed` (up to 3 s) |
| `get_notification_icon_png` | `hash` | `bytes \| null` | The same icon as bytes, for a UI that cannot read files |
| `clear_notification_history` | `source: DeviceId \| null` | — | Deletes this device's copy of **dismissed** notifications, of one device or all. Active notifications are kept. Other devices keep theirs |
| `get_notification_settings` / `update_notification_settings` | `patch` | `NotificationSettings` | `silent_devices` in a patch replaces the list. A lower `history_days` prunes at once |

| Event | Payload | When |
|---|---|---|
| `notification_changed` | `{ item: NotificationItem, is_new: boolean, backfill: boolean, stored: boolean, present: boolean }` | A notification from another device arrived, changed, was dismissed or was removed. `is_new`: new here, or posted again with a new title or text. `backfill`: arrived while catching up; never presented. `stored`: the item is in this device's storage after the change (false when a `no_history` item is dismissed or an `off` app's items are removed: history views drop it). `present`: the core's decision for the shell, `is_new && !backfill && show_from_others && source not in silent_devices`. The shell presents when `present` is true and withdraws its presentation when `state` becomes `dismissed` |
| `notification_history_changed` | `{ source: DeviceId }` | The stored history of a device changed in bulk (backfill, clear, expiry, a mode change on the source). Views reload |

During backfill, `notification_changed` is sent only for items that changed something a view may show (an item this device already held, or one still active); purely historical items arrive silently and are covered by `notification_history_changed`.

Rules:

- **Each device keeps its own copy of the history**, so the tablet can show the phone's notifications while the phone is off. The copy is in `<data_dir>/history.db` (SQLite), with titles, text and action labels encrypted with a key derived from the device's secret. Details and what an attacker with the data directory can read: [core/README.md](../core/README.md#notification-history-storage-and-encryption).
- **Backfill.** On connect, each sink asks each source for everything after the highest `seq` it holds without gaps for it, within the source's retention, together with the source's list of apps that are not `sync`. Backfilled items are stored and are not presented as new. If the source's history started over (a new history epoch), the sink drops its old copy and takes everything.
- **Privacy.** The source decides. `off`: nothing of the app leaves the source, and the source does not store it either (only the app's entry in `list_notification_apps`); switching an app to `off` removes its items everywhere. `no_history`: shown on other devices while active; when dismissed, the content is deleted on every device (the source keeps only a tombstone without content, so devices that were away learn of the dismissal); switching an app to `no_history` deletes its dismissed history everywhere. A sink that was offline during a mode change applies it at its next backfill. Sinks also apply a source's mode to late messages.
- Ongoing notifications (media players, downloads, the hub's own) and the shell's own presentations of synced notifications are never forwarded; the shell filters these before calling `notification_posted`.
- Dismissal syncs both ways. Updates to the same `key` replace the earlier item; an update with a lower `seq` than the stored one is ignored.
- Retention: each device deletes dismissed items whose last change (post or dismissal) is older than its `history_days`, hourly and when the setting changes. Active items are kept while they are active, up to three times that period (a source that never reported their end). A source serves backfill only within its own retention, and a sink does not store dismissed items older than its own.
- SMS, in phase 4, reuses this storage and backfill under its own capability: the store and the `history.fetch` messages are generic over a `collection` (`"notifications"` now, `"sms"` then), with per-collection sequence numbers, epochs, sync positions and group modes.

## Files and links

```ts
interface TransferItem { name: string; size: number; mime: string | null; }

type TransferState = "offered" | "transferring" | "done" | "failed" | "cancelled" | "declined";

interface Transfer {
  id: string;
  peer: DeviceId;
  direction: "outgoing" | "incoming";
  items: TransferItem[];        // incoming: sanitised names, "/"-separated relative paths
  bytes_total: number;
  bytes_done: number;
  state: TransferState;
  error: string | null;         // why it failed; while transferring, set when it waits to resume
  saved_paths: string[];        // filled as incoming items complete
  started_at: number;
}

interface FileSettings {
  receive_dir: string;          // default: HubConfig.default_receive_dir, else Downloads/AxiHub
  auto_accept: boolean;         // from paired devices (default true)
  open_links: boolean;          // open received links at once (true) or notify (false, default)
}
```

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `send_files` | `device_id, paths: string[]` | `Transfer` | Desktop. Folders are sent as their files, keeping the structure (empty folders are skipped). At most 10 000 files. `unreachable` when the device is not connected; `failed` when `files` is off or unsupported for it; `invalid_argument` for a missing path |
| `send_streams` | `device_id, items: TransferItem[], source: TransferSource, observer?: TransferItemObserver` | `Transfer` | Android: items read through a callback, `source.read(item, offset, max_len) -> bytes`, because a shared item is a content URI. The optional `observer.item_finished(transfer_id, item, ok)` (0.4.0) is called once for every data stream the other device opened for an item, after the last `read` of that stream: `ok` when every byte was sent, not `ok` when the stream failed, the connection dropped or the transfer was cancelled. After `ok == false` the item may be asked for again (resume), so reopen on demand; items nobody asked for get no call. Lets a shell close the file descriptor of each item as it is done |
| `set_transfer_writer` | `writer: TransferWriter \| null` | — | Android: where received files go (MediaStore Downloads so other apps can open them). Callbacks `begin(transfer_id, item, name, mime, size) -> resume offset`, `write(transfer_id, item, data)`, `finish(transfer_id, item) -> location`, `abort(transfer_id, item, discard)`. Null: the built-in writer into `receive_dir` |
| `accept_transfer` / `decline_transfer` | `id` | — | Only needed when `auto_accept` is off |
| `cancel_transfer` | `id` | — | Either side, at any time. A finished transfer is left as it is |
| `list_transfers` | — | `Transfer[]` | Active and recent, newest first. Finished ones are kept in memory for the life of the core, at most 100 (the oldest are dropped first); they are not kept across a restart |
| `clear_finished_transfers` | — | `number` | Forgets finished transfers; returns how many, and sends `transfers_cleared` when it removed any |
| `get_file_settings` / `update_file_settings` | `patch` | `FileSettings` | `receive_dir` must be absolute; an empty string restores the default |
| `send_link` | `device_id, text: string` | — | A URL or a short text, at most 64 KiB. `unreachable` when the device is not connected (no dial, fails at once) |

| Event | Payload | When |
|---|---|---|
| `transfer_changed` | `Transfer` | Every real change (state, error text, saved paths), once; and progress at most four times a second per transfer while the bytes done change and it is not finished. An unchanged transfer is never repeated (0.3.0 could send a cancel three times) |
| `transfers_cleared` | `{ ids: string[] }` | Finished transfers were removed from the list: by `clear_finished_transfers`, or because more than 100 finished ones were kept and the oldest were dropped. The view drops those ids. Never sent with no ids (0.4.0) |
| `link_received` | `{ from: DeviceId, text: string }` | The shell opens it or shows a notification, by `open_links` |

Rules:

- Each file travels on its own stream, one after the other. An interrupted file resumes from the bytes already stored when the device is connected again: the transfer stays `transferring` with `error` saying it waits, for up to 10 minutes, then fails. Resuming needs both cores to keep running (transfers are not kept across a restart; partial files older than a week are deleted).
- Received files never overwrite: a name that exists gets a numbered suffix (`name (1).ext`).
- File names from the other device are sanitised (no `..`, separators, reserved characters or Windows device names; at most 150 bytes per name and 16 levels); nothing can be written outside `receive_dir`. Partial data lives in `<receive_dir>/.axihub-partial/`.
- An offer nobody answers fails after 30 minutes.

## Ring

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `ring` | `device_id` | — | As the requester (source role) |
| `stop_ring` | `device_id` | — | As the requester |
| `ring_ended` | `device_id: DeviceId \| null` | — | As the ringing device (sink role): the user silenced it here. Tells the device that asked (null: every device that asked) |

| Event | Payload | Where | When |
|---|---|---|---|
| `ring_requested` | `{ from: DeviceId }` | ringing device | The shell plays a loud sound at full volume, ignoring silent mode, until stopped locally (then it calls `ring_ended`) or by `ring_stopped` |
| `ring_stopped` | `{ from: DeviceId }` | ringing device | The requester stopped it |
| `ring_state_changed` | `{ device_id: DeviceId, ringing: boolean }` | requester | `true` when its request went out; `false` after `stop_ring`, when the other device reports `ring_ended`, or when the connection to it is lost (then the device may still be ringing) |

## What each shell builds

| | Desktop (Windows now, Linux next) | Android |
|---|---|---|
| Start | `notification_source: false`; `default_receive_dir` = the user's Downloads + `AxiHub` | `notification_source: true`; `set_transfer_writer` with a MediaStore writer |
| Clipboard | Clipboard listener (`clipboard_local_changed`, null content for private copies) and writer (on `clipboard_received` with `apply`); a hotkey for `send_clipboard` | Writer in the foreground service; quick-settings tile and share entry for `send_clipboard`; the shell worker when it is available |
| Notifications, source | Deferred | Notification listener service → `notification_posted` / `notification_removed`; per-app modes UI; perform `notification_action_requested`, cancel on `notification_dismiss_requested` |
| Notifications, sink | Toasts with reply when `present`; withdraw on `dismissed`; a history view per device (`list_notifications`, `list_notification_history_apps`, reload on `notification_history_changed`, drop items with `stored: false`); per-device "silent" switch | Android notifications grouped by source device, with reply; the same history view |
| Files | Drag and drop, a file picker (`send_files`); a transfers list (`transfer_changed`, `clear_finished_transfers`) | Share sheet target and picker (`send_streams`); a transfers list; received files exposed to other apps through the writer |
| Link | Open in the default browser or show a toast, by `open_links` | Open or notify, by `open_links` |
| Ring | Play a sound; `ring_ended` when the user stops it; show `ring_state_changed` for rings it requested | Play at alarm volume; the same |

## Changes in core 0.4.0 (2026-11-14)

- `PairedDevice.addresses` ([08](08-app-contract.md)); the nearby list no longer flaps; `nearby_changed` is not sent without a change.
- `transfer_changed` is sent once per real change (before, a cancelled transfer could be reported up to three times with the same content).
- New event `transfers_cleared { ids }`.
- `send_streams` takes an optional `TransferItemObserver` (a separate trait, because UniFFI foreign traits cannot have default methods; `TransferSource` is unchanged, so no existing implementer breaks).
- The patch records (`SettingsPatch`, `ClipboardSettingsPatch`, `NotificationSettingsPatch`, `FileSettingsPatch`) have a default (`null`/`None`) for every field, so Kotlin names only what changes.
- No wire change.

## Differences from the first draft (2026-11-13)

- `clipboard_local_changed` takes `content: ClipboardContent | null` (null only with `sensitive`). `size` and `origin` are filled in by the core.
- `notification_posted` takes one record, `PostedNotification`, instead of eight arguments.
- `notification_source` and `default_receive_dir` added to `HubConfig`.
- `notification_changed` gained `stored` and `present`; `NotificationSettings` gained `silent_devices` (a per-device "do not present", separate from the capability switch).
- Added: `list_notification_history_apps`, `get_notification_icon_png`, `send_streams`, `set_transfer_writer`, `clear_finished_transfers`, `ring_ended`, the `ring_state_changed` event, `FileSettings.open_links`.
- Specified: `get_notification_icon` paths are under `<data_dir>/icons/`; `clear_notification_history` keeps active items; history is ordered by `seq`; the errors of `send_files`, `send_link`, `send_clipboard` and `notification_action` for an offline device (`unreachable`, at once, without dialling); how long finished transfers stay listed; `dismiss_requested` arrives after the core already dismissed.
