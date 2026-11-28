# 10 Phase 3 contract: messages, calls, media, storage and the screen without debugging

The interface between the shared core and the app shells for the next set of features: SMS with history, calls, media control, browsing another device's storage, and viewing an Android screen without adb. It also fills the gaps the Tabletop rebuild of the desktop app found. It extends [08 App contract](08-app-contract.md) and [09 Phase 2 contract](09-phase2-contract.md) and follows the same conventions: plain data that serialises to JSON, `snake_case` names, times in Unix milliseconds, commands that return a result or a `{kind, message}` error, and events that carry the full current value.

**Status:** written 2026-11-28 before implementation, for core 0.6.0, and updated the same day to match the core as built: everything in this file is built (part A: the gaps, SMS, calls and media; part B: storage and the screen). The Rust and Kotlin signatures are in [core/README.md](../core/README.md#phase-3); the wire messages in [04 Protocol](04-protocol.md#phase-3-messages-as-built-core-060-2026-11-28). What changed from the first draft is listed at the end. When the core's real API differs for a good reason, this file is updated to match and the shells follow.

## Compatibility

- Devices running the 0.4.0 core (the 0.4.0 and 0.5.0 apps) must keep working with a 0.6.0 device for everything they already do. No existing message changes meaning. New hello and status fields are optional and ignored by older cores.
- Every feature here is a capability with roles, announced in the hello. A device is never sent messages of a capability it did not announce.
- Every capability can be switched off per device with `set_capability_enabled`, as before.

## Capabilities added

| ID | Source | Sink |
|---|---|---|
| `sms` | has the phone line: reports messages, sends them, serves history. Only with `HubConfig.sms_source` | shows conversations, keeps history, asks the source to send |
| `calls` | has the phone line: reports calls, performs answer, decline, hang up and dial. Only with `HubConfig.calls_source` | shows calls and call history, asks for actions |
| `media` | reports what is playing here and performs commands. Only with `HubConfig.media_source` | shows and controls |
| `storage` | serves folders of this device. Only when a storage provider is set | browses and fetches |
| `screen` | captures this device's screen and injects input. Only with `HubConfig.screen_source` | views and controls. Only with `HubConfig.screen_sink` |

`HubConfig` additions (all default false or empty): `sms_source`, `calls_source`, `media_source`, `screen_source`, `screen_sink`, and `model: string` (the device's model name as the platform reports it, for example the phone's marketing name or the PC's maker and model; empty when unknown).

Every device offers the sink role of `sms`, `calls` and `media`; the source role only with its flag. `notifications` is announced as version 2 (a source answers the requests of [A source's notification apps](#a-sources-notification-apps-from-another-device)); the new capabilities are version 1.

## Gaps from the desktop rebuild

### Device model, Wi-Fi name

- `SelfInfo.model: string | null` and `PairedDevice.model: string | null`: from `HubConfig.model`, carried in the hello (optional field), kept while offline. A hello without one (an older core) keeps the stored value.
- `DeviceStatus.wifi_name: string | null`: the name of the Wi-Fi network the device is on, when the platform's status provider can read it without extra permissions the user has not granted; otherwise null. Never guessed. The status provider supplies it in `LocalStatus.wifi_name` (new, default null); a change of the name is a status change like any other (sent at most every 30 s per device). The built-in desktop provider leaves it null: on Windows 11 (24H2 and later) reading the network name needs location access, which the app has not asked for; a shell that has the permission wraps the provider and fills it.

### Network health

```ts
interface NetworkHealth {
  relay: "off" | "connecting" | "connected" | "unreachable"; // "off" when local_network_only
  relay_name: string | null;       // host name of the relay in use
  relay_latency_ms: number | null;
  discovery: "running" | "restarting" | "stopped";
  local_addresses: string[];       // this device's LAN addresses that discovery announces
  updated_at: number;
}
```

`get_network_health` returns it; `network_health_changed` is sent when anything but `relay_latency_ms` and `updated_at` changes. The relay is `connected` when iroh's home relay is connected, `unreachable` when connecting to it failed or no home relay was found within 20 s of binding (no internet), `connecting` otherwise. The latency is the best recent one iroh measured to that relay. Discovery is `restarting` while mDNS is rebuilt or the endpoint replaced (switching `local_network_only`). The value is read from state the core holds, on its one-second tick: no traffic, no interface listing. On Android the first event batch after start carries the current value.

### Clipboard per device

`get_last_clipboard_for(device_id) -> ClipboardRecord | null`, with `interface ClipboardRecord { device: DeviceId; direction: "sent" | "received"; content: ClipboardContent; time: number }`: the most recent content exchanged with that device in either direction (this run only, like `get_last_clipboard`). New event `clipboard_exchanged` with a `ClipboardRecord`, sent for every send (one per device it goes to) and every receive, so a device page can show "last copied". `ClipboardReceived` is still sent as before.

### A source's notification apps, from another device

So a computer can show and change which of the phone's apps sync.

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `list_remote_notification_apps` | `source: DeviceId` | `NotificationApp[]` | Asks the source now. `unreachable` when it is not connected; `failed` when it runs an older core |
| `set_remote_notification_app_mode` | `source, app_id, mode` | — | The source applies it as if set locally and tells every device. Refused (`failed`) when the source's `NotificationSettings.allow_remote_app_modes` is false |

`NotificationSettings.allow_remote_app_modes: boolean` (default true) on the source; `NotificationSettingsPatch` gains the same field. Event on every sink: `remote_notification_apps_changed { source }` after a source's list (an app seen for the first time, or with a new name) or modes change while connected. The source gets the same event about itself, so its own settings view reloads after a change made from afar. Both commands with `source` = this device act locally. A source that is not one (`notification_source` false) gives `failed`.

### Activity

A record of what happened between devices, kept by the core so every shell shows the same thing and it survives restarts.

```ts
interface ActivityEntry {
  id: number;                      // increases; newest highest
  time: number;
  device: DeviceId | null;         // the other device, when there is one
  kind: string;                    // see the list below
  detail: Record<string, string>;  // small facts for the sentence the shell writes; never content
}
```

Kinds the core records itself: `paired`, `unpaired`, `connected`, `disconnected` (only after a connection that lasted, not for retries), `clipboard_sent`, `clipboard_received` (`detail.kind`, `detail.size`; never the text), `files_sent`, `files_received`, `files_failed` (`detail.count`, `detail.bytes`, `detail.first_name`), `link_sent`, `link_received`, `ring_sent`, `ring_received`, `sms_sent`, `sms_failed`, `call_incoming`, `call_missed`, `call_answered`, `call_outgoing`, `screen_viewed`, `screen_shared` (with `detail.seconds` when it ended). A shell may add its own with `add_activity(kind, device_id, detail)` (for example `screen_viewed` for an adb session, which the core does not see).

`list_activity(device_id: DeviceId | null, before_id: number | null, limit: number) -> ActivityEntry[]` (newest first; `limit` 0 means 100, at most 500), `clear_activity(device_id: DeviceId | null) -> number`, event `activity_added` with the entry. Stored in `history.db` with `detail` encrypted like notification text (the time, device and kind are clear); kept for `NotificationSettings.history_days`.

As built:

- `connected` is recorded when a device comes online and the record does not already show it connected; `disconnected` when its last session ended and it is still offline 30 s later (`time` is when it went offline, `detail.seconds` how long it was connected). Reconnects after a network change and failed dials leave no trace. A restart of this device starts afresh, so the first connection after it is recorded again.
- The `files_*` kinds are recorded when a transfer ends done or failed (a cancelled or declined one is not). The `call_*` kinds are recorded on the devices that show the phone's calls, from the changes of its call list: `call_incoming` when an incoming call appears; when a call ends, `call_missed` (incoming, never connected), `call_answered` (incoming, connected) or `call_outgoing`. `sms_*` on the device that asked to send. `screen_viewed` on the viewer and `screen_shared` on the source when a session that was live ends.
- The `detail` keys of each kind (each value a string; a key is left out when unknown):

  | Kind | `detail` |
  |---|---|
  | `paired` | `method`: `code` or `token` |
  | `unpaired`, `connected`, `ring_sent`, `ring_received` | none |
  | `disconnected` | `seconds` connected |
  | `clipboard_sent`, `clipboard_received` | `kind` (`text` or `image`), `size` (bytes) |
  | `files_sent`, `files_received`, `files_failed` | `count`, `bytes`, `first_name` |
  | `link_sent`, `link_received` | `size` |
  | `sms_sent`, `sms_failed` | `name` (the contact's name from this device's copy of the phone's messages, else the address), `address`, `sim` |
  | `call_incoming`, `call_missed` | `name` (the contact's name, else the number), `number`, `contact_name`, `sim` |
  | `call_answered`, `call_outgoing` | the same, and `seconds` connected |
  | `screen_viewed`, `screen_shared` | `seconds` live |
- `add_activity`: `kind` is 1 to 64 bytes of `a-z`, `0-9` and `_`; at most 16 detail entries, keys 1 to 64 bytes, values at most 1 KiB; `device_id` must be a device ID or null. It returns the stored entry and also sends `activity_added`.

### Shell-only items (not in the core)

For the desktop shell: what closing the main window does (hide to the tray or quit), a command that returns the firewall rule to add when local discovery is blocked (shown to the user, never run by the app), and installing the screen tools from a file the user chose instead of downloading.

## SMS

```ts
interface SmsMessage {
  source: DeviceId;                // the phone
  id: string;                      // stable on the source for the life of the message
  seq: number;                     // per-source counter in collection "sms"; increases with every change
  thread: string;                  // conversation id, stable on the source
  address: string;                 // the other party as the phone stores it (a number or a sender name)
  contact_name: string | null;     // resolved on the source
  direction: "incoming" | "outgoing";
  body: string;                    // for an MMS: its text part
  attachments: number;             // MMS parts not carried (0 for SMS)
  kind: "sms" | "mms";
  time: number;
  read: boolean;
  status: "received" | "sending" | "sent" | "failed";
  sim: number | null;              // SIM slot, when the phone has more than one
}

interface PostedSms {              // what sms_upsert takes: SmsMessage without source and seq
  id: string; thread: string; address: string; contact_name: string | null;
  direction: "incoming" | "outgoing"; body: string; attachments: number; kind: "sms" | "mms";
  time: number; read: boolean; status: "received" | "sending" | "sent" | "failed"; sim: number | null;
}

interface SmsThread {
  source: DeviceId; thread: string;
  addresses: string[]; contact_name: string | null;
  last: SmsMessage; unread: number; count: number;
  match: SmsMessage | null;        // with a query: the newest message that matched (`matched` in Rust and Kotlin)
}

interface SmsSendRequest {
  request_id: string; source: DeviceId; address: string; body: string; sim: number | null;
  state: "queued" | "sending" | "sent" | "failed";
  error: string | null;
  message_id: string | null;       // the SmsMessage it became, once the source reports it
  time: number;
}

interface SmsSettings {
  show_from_others: boolean;       // present incoming messages of other devices here (default true)
  keep_days: number;               // 0 (default): keep every synced message; otherwise prune older ones here
}
```

Limits: body 64 KiB, address 256 bytes, contact name 256 bytes, id and thread 128 bytes. `sms_upsert` refuses a call (`invalid_argument`) with an empty or over-long id or thread; a longer body or address is cut. `SimInfo` is `{ slot: number, label: string }` (at most 8).

### On the phone (a source)

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `sms_upsert` | `messages: PostedSms[]` (at most 500 per call) | — | New and changed messages, in any order; also used for the first import of the phone's stored messages. The core stores a message and gives it a new `seq` only when something in it changed, so the shell can re-send what it is unsure about |
| `sms_removed` | `ids: string[]` (at most 500) | — | Deleted on the phone; removed everywhere (sinks that were away learn of it at their next backfill) |
| `sms_set_info` | `default_app_id: string \| null, sims: SimInfo[]` | — | The phone's messaging app (see the duplicate rule) and its SIMs. Kept in memory: call it at every start |
| `sms_send_result` | `request_id, ok: boolean, error: string \| null, message_id: string \| null` | — | The answer to `sms_send_requested`. `not_found` for a request that is unknown, already answered or older than 15 minutes; `unreachable` when the device that asked is no longer connected |

The phone's own messages are listed with the same commands as a sink's (`source` = this device), and `sms_changed` is sent for them too, with `present: false`. Commands of this table need `HubConfig.sms_source`; otherwise `invalid_argument`.

| Event | Payload | When |
|---|---|---|
| `sms_send_requested` | `{ request_id, address, body, sim: number \| null, from: DeviceId }` | Another device asks to send. The shell sends, then calls `sms_send_result`, and reports the stored message through `sms_upsert` as usual |
| `sms_mark_read_requested` | `{ thread, from: DeviceId }` | Another device opened the conversation. The shell marks it read on the phone when it is allowed to; otherwise ignores it |

### On every device (a sink)

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `list_sms_threads` | `source: DeviceId, before_time: number \| null, before_thread: string \| null, limit: number, query: string \| null` | `SmsThread[]` | Newest conversation first (by its newest message's time). Next page: `before_time` = the last thread's `last.time`, `before_thread` = its `thread`. `limit` 0 means 50, at most 500. `query` matches name, address and message text, ignoring case. `addresses` and `contact_name` come from the conversation's 50 most recent messages |
| `list_sms` | `source, thread, before_time: number \| null, before_id: string \| null, limit: number` | `SmsMessage[]` | Newest first, by time (then id). Next page: the last message's `time` and `id`. `limit` 0 means 50, at most 500 |
| `send_sms` | `source, address, body, sim: number \| null` | `SmsSendRequest` | `unreachable` when the phone is not connected (nothing is queued for later). Returns at once in state `queued`; progress through `sms_send_changed`. Fails when the phone does not take it within 60 s, or does not report the result within 5 minutes after taking it |
| `sms_mark_read` | `source, thread` | — | Marks it read here at once (`sms_history_changed`), and asks the phone if it is connected. With `source` = this phone: only `sms_mark_read_requested` for its own shell |
| `list_sms_sims` | `source` | `SimInfo[]` | What the phone last reported in this run (empty before it connected) |
| `get_phone_apps` | `source` | `PhoneApps` | `{ messaging_app_id: string \| null, dialer_app_id: string \| null }`: the phone's messaging and dialler apps, as it announced them (`sms_set_info`, `calls_set_info`), so a sink can leave those apps' own notifications out of the phone's notification list (Messages and Calls show the same). Each is null while unknown (not announced since this device started, or a 0.4.0 phone) and while `sms` / `calls` is off for that phone. Kept while the phone is away; cleared by unpairing. With `source` = this device: what its own shell set |
| `clear_sms_history` | `source: DeviceId \| null` | — | This device's copy only; it is filled again by the next backfill unless `sms` is off for that device. `invalid_argument` for this phone's own messages |
| `get_sms_settings` / `update_sms_settings` | `patch: SmsSettingsPatch` | `SmsSettings` | `keep_days` 0 to 36500; a change prunes at once |

| Event | Payload | When |
|---|---|---|
| `sms_changed` | `{ item: SmsMessage, is_new: boolean, backfill: boolean, present: boolean }` | A message arrived or changed live. `present`: `is_new && !backfill && direction == "incoming" && !read && show_from_others`, and the message is at most an hour old, so an import of old messages is never presented |
| `sms_removed` | `{ source, ids: string[] }` | Messages deleted on the phone, live |
| `sms_history_changed` | `{ source: DeviceId }` | Bulk change: a backfill, a live change of more than 50 messages (an import), clearing, pruning, marking read here. Views reload. No `sms_changed` is sent for these |
| `sms_send_changed` | `SmsSendRequest` | Every state change of a request made on this device (`queued` when it is made, `sending` when the phone took it, then `sent` with `message_id` or `failed` with `error`) |
| `phone_apps_changed` | `{ source: DeviceId }` | What `get_phone_apps` returns for that source changed: the phone announced a different app, `sms` or `calls` was switched on or off for it, its capabilities changed, or it was unpaired. Also on the phone itself when its shell sets a different app. Read the new value with `get_phone_apps` |

Rules:

- SMS uses the phase 2 history machinery under collection `"sms"`: each device keeps its own encrypted copy, a sink backfills on connect from the highest `seq` it holds, and a new epoch on the source makes sinks start over. So the tablet and the computer can read conversations while the phone is unreachable. Sending needs the phone connected. A deleted message is kept as a tombstone (no content) on the phone for 180 days so devices that were away learn of the deletion. The phone serves its whole store in a backfill (no retention there); `keep_days` applies to each sink's own copy.
- Everything but the IDs, the thread, the time and an unread flag is encrypted at rest (the flag is clear so the thread list counts unread messages without decrypting every message).
- **No duplicates.** A phone's messaging app also posts a notification for each incoming message. When a sink exchanges `sms` with a source, the core sets `present: false` on that source's notifications whose `app_id` is the source's `default_app_id`, so the message is presented once, as a message, with reply. The notification is still stored in the notification history. A sink that switched `sms` off for the phone presents those notifications again (they are then its only copy). A view of the phone's current notifications hides those of `get_phone_apps(source).messaging_app_id` (and of `dialer_app_id`, see Calls) for the same reason; while the value is null it shows them.
- The source's shell performs the first import in the background, newest first, and never blocks the hub on it.
- MMS: only the text part and a count of attachments. RCS is not available to third-party apps and is not synced; such conversations appear only through the messaging app's notifications.

## Calls

```ts
interface CallInfo {
  source: DeviceId; id: string;    // stable for the life of the call on the source
  state: "ringing" | "dialing" | "active" | "held";
  direction: "incoming" | "outgoing";
  number: string | null;           // null: hidden or unknown
  contact_name: string | null;
  started_at: number; connected_at: number | null;
  sim: number | null;
  muted: boolean | null;           // null when the source cannot tell
}

interface PostedCall { id; state; direction; number; contact_name; started_at; connected_at; sim; muted; }

interface CallRecord {             // history, collection "calls"
  source: DeviceId; id: string; seq: number;
  number: string | null; contact_name: string | null;
  kind: "incoming" | "outgoing" | "missed" | "declined";
  time: number; duration_s: number; sim: number | null;
}

type CallAction = "answer" | "decline" | "hang_up" | "silence" | "mute" | "unmute";
```

### On the phone (a source)

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `calls_set` | `calls: PostedCall[]` (at most 8) | — | The full list of calls in progress, on every change; an empty list when none. `started_at` 0: now. An unchanged list is not sent again |
| `calls_set_info` | `dialer_app_id: string \| null` | — | The phone's dialler app, for the duplicate rule. Kept in memory: call it at every start |
| `call_log_upsert` | `records: PostedCallRecord[]` (at most 500 per call) | — | From the phone's call log; same idempotent rule as `sms_upsert`. `PostedCallRecord` is `CallRecord` without `source` and `seq` (`time` 0: now) |
| `call_log_removed` | `ids: string[]` (at most 500) | — | Entries deleted from the phone's call log; removed everywhere |
| `call_request_result` | `request_id, ok: boolean, error: string \| null` | — | The answer to the two events below. `not_found` for an unknown or already answered request (or one older than 2 minutes); `unreachable` when the device that asked is gone |

Commands of this table need `HubConfig.calls_source`; otherwise `invalid_argument`. Limits: number 64 bytes, contact name 256 bytes, ids 128 bytes.

| Event | Payload | When |
|---|---|---|
| `call_action_requested` | `{ request_id, call_id, action: CallAction, from: DeviceId }` | The shell performs it with the platform's telephony API |
| `dial_requested` | `{ request_id, number, sim: number \| null, from: DeviceId }` | The shell places the call |

### On every device (a sink)

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `list_calls` | `source: DeviceId \| null` | `CallInfo[]` | Calls in progress on one source (this phone included) or on all connected ones |
| `call_action` | `source, call_id, action: CallAction` | — | Returns when the phone confirms; `unreachable` when it is not connected; `failed` with the phone's reason, or after 10 s without an answer |
| `dial` | `source, number, sim: number \| null` | — | The same |
| `list_call_history` | `source, before_time: number \| null, before_id: string \| null, limit: number, query: string \| null` | `CallRecord[]` | Newest first, by time (then id); next page with the last record's `time` and `id`. `limit` 0 means 50, at most 500. `query` matches number and name, ignoring case |

| Event | Payload | When |
|---|---|---|
| `calls_changed` | `{ source: DeviceId, calls: CallInfo[], ring: boolean }` | Any change. `ring` is true once, when a new incoming call starts ringing and the capability is on for that source: the shell shows its incoming-call surface. An empty list also arrives when the source disconnects |
| `call_history_changed` | `{ source: DeviceId }` | Views reload |

Rules:

- The hub connection carries call **state and control**. Call **audio** does not travel through the core: on Windows the shell routes it over Bluetooth hands-free (`PhoneLineTransportDevice`), on Linux through PipeWire, and a tablet can control a call but not carry its audio. A shell that cannot carry audio still offers decline, silence and hang up, and answer when the user wants the phone's own speaker or headset.
- Like SMS, the phone's dialler notification for an incoming call is not presented by a sink that exchanges `calls` with that source (the dialler is named by `calls_set_info`). A sink reads it with `get_phone_apps(source).dialer_app_id` (null while unknown or while `calls` is off for that phone) and learns of a change from `phone_apps_changed` (both under SMS), to leave the dialler's notifications out of the phone's notification list.
- Call history is synced like SMS, under collection `"calls"`, and kept on sinks without a time limit (a phone's own call log is short). `call_history_changed` is sent for every live change and after a backfill that changed something.
- A sink that connects while a call is in progress gets the phone's list at once, so its incoming-call surface can show a call that was already ringing (`ring` is true for it).

## Media

```ts
type MediaAction = "play" | "pause" | "toggle" | "next" | "previous" | "seek" | "stop";

interface MediaSession {
  id: string;                      // stable while the session exists on the source
  app_id: string; app_name: string;
  title: string; artist: string; album: string;
  duration_ms: number | null;
  position_ms: number | null;      // at position_at; the viewer advances it by rate while playing
  position_at: number;
  rate: number;                    // 1.0 normally
  state: "playing" | "paused" | "stopped" | "buffering";
  art: string | null;              // SHA-256 hex of the picture; see get_media_art
  actions: MediaAction[];          // what this session accepts
}

interface MediaVolume { level: number; max: number; muted: boolean; }

interface MediaState {
  source: DeviceId;
  sessions: MediaSession[];        // the one the device treats as current comes first
  volume: MediaVolume | null;      // the device's media volume
  updated_at: number;
}

interface PostedMediaSession {     // MediaSession with art_key instead of art
  id; app_id; app_name; title; artist; album; duration_ms; position_ms; position_at; rate; state; actions;
  art_key: string | null;          // the shell's own cheap identity for the picture; null: none
}
```

| Command (source) | Arguments | Notes |
|---|---|---|
| `media_set` | `sessions: PostedMediaSession[]` (at most 16), `volume: MediaVolume \| null` | The full current state, on every real change (not on every tick of the position). The core sends at most four updates a second (changes in between are merged; the newest goes out) and nothing when the state did not change. `position_at` 0: now. Needs `HubConfig.media_source` |
| `media_art` | `art_key, image: bytes` (PNG or JPEG, at most 512 KiB) | The answer to `media_art_requested`. `invalid_argument` for anything else |

| Event (source) | Payload | When |
|---|---|---|
| `media_art_requested` | `{ art_key }` | The core does not have this picture yet. Asked once per key until answered |
| `media_command_requested` | `{ session_id, action: MediaAction, position_ms: number \| null, from: DeviceId }` | |
| `media_volume_requested` | `{ level: number, from: DeviceId }` | |

| Command (sink) | Arguments | Returns | Notes |
|---|---|---|---|
| `list_media` | — | `MediaState[]` | Every connected source that has reported |
| `get_media` | `source` | `MediaState \| null` | `source` may be this device (its own state as sinks see it) |
| `media_command` | `source, session_id, action, position_ms: number \| null` | — | `unreachable` when not connected; `invalid_argument` for `seek` without `position_ms`. No confirmation: the next state shows the effect |
| `set_media_volume` | `source, level` | — | The same |
| `get_media_art` / `get_media_art_bytes` | `hash` | path or bytes, or null until fetched | As for notification icons; pictures live in `<data_dir>/art/<hash>.png` or `.jpg`, the newest 64 are kept. A sink fetches a picture as soon as a state names it, and sends `media_changed` again when it arrives |

Event (sink): `media_changed` with a `MediaState` (empty `sessions` when nothing plays or the source disconnects). On Android a batch keeps the last `media_changed` of each source.

Rules: nothing is stored. A source's shell leaves out sessions of private or incognito players when the platform marks them. The device's own AxiHub sounds are never reported.

## Storage

```ts
interface StorageRoot {
  id: string; name: string;
  kind: "internal" | "removable" | "folder";
  total: number | null; free: number | null;
  writable: boolean;
}

interface StorageEntry {
  name: string;
  path: string;                    // relative to the root, "/"-separated, no leading slash
  dir: boolean;
  size: number;                    // 0 for folders
  modified: number;
  mime: string | null;
  thumbnail: boolean;              // storage_thumbnail can return a picture
  duration_ms: number | null;      // video and sound length, when the provider knows it
}

interface StorageListing { root: string; path: string; entries: StorageEntry[]; next: string | null; }

interface SharedFolder { id: string; name: string; path: string; writable: boolean; }

interface StorageSettings {        // on a device that serves folders with the built-in provider
  shared_folders: SharedFolder[];
}
```

### Serving (a source)

- **Android:** the shell sets a provider: `set_storage_provider(provider | null)`, a callback interface `StorageProvider` with `roots()`, `list(root, path, cursor, limit, sort, descending) -> StorageListing`, `stat(root, path) -> StorageEntry`, `read(root, path, offset, max_len) -> bytes`, `thumbnail(root, path, max_px) -> bytes | null` (JPEG or PNG), and, for writable roots, `create(root, dir_path, name, mime, size) -> handle`, `write(handle, data)`, `finish(handle) -> location` and `abort(handle)`. Errors are `FileAccessError.Failed(reason)`. Called on background threads.
- **Desktop:** the core's built-in provider (`DirStorageProvider`) serves `StorageSettings.shared_folders`. The default is one folder, the receive folder, writable (`id` `received`). `get_storage_settings` / `update_storage_settings(patch)` (`shared_folders` replaces the list; at most 32, IDs 1 to 64 of `A-Z a-z 0-9 - _`, absolute paths). A folder that does not exist is not served. Thumbnails are made from PNG and JPEG pictures only (no video: there is no safe decoder for it in the core); `duration_ms` is null.
- The capability is announced as source only while a provider has at least one root. When that changes (a provider set or removed, the shared folders or the receive folder changed), the core sends the hello again and `self_changed`.

### Browsing (a sink)

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `storage_roots` | `device_id` | `StorageRoot[]` | `unreachable` when not connected; `failed` when the device serves nothing (an older core, or storage switched off on either side) |
| `storage_list` | `device_id, root, path, cursor: string \| null, limit: number, sort: "name" \| "modified" \| "size", descending: boolean` | `StorageListing` | Folders first. `limit` 0 means 200, at most 500; `next` continues |
| `storage_thumbnail` | `device_id, root, path, max_px: number` | `string \| null` | Path of a cached picture in `<data_dir>/thumbs/` (`.jpg` or `.png`), or null when there is none. `storage_thumbnail_bytes` returns the bytes. The cache is keyed by device, root, path, size, modified time and `max_px` (16 to 1024), capped at 200 MiB; a picture already cached for an entry of the last listing is returned without asking the other device |
| `storage_fetch` | `device_id, root, paths: string[], dest_dir: string \| null` | `Transfer` | Copies files and folders here (folders keep their structure, relative to their parent) through the ordinary transfer machinery: an incoming transfer with `origin: "storage"`, started in `transferring`, with progress, resume and cancel. `dest_dir` null: the receive folder (on Android the transfer writer). At most 10 000 files, 16 folders deep |
| `storage_open` | `device_id, root, path` | `string` | Fetches one file into `<data_dir>/open/` and returns its path, for a quick look. Refused over 256 MiB; the folder is emptied at start |
| `send_files_to` | `device_id, paths: string[], root, dir_path` | `Transfer` | `send_files` into a folder of the other device. The receiver declines (`declined` with the reason) when that root is not writable or the folder does not exist; files are stored under their own names, never replacing one (`name (1).ext`) |

`Transfer` gains `origin: "send" | "storage"` (default `"send"`).

Rules:

- Read and copy only: nothing on the other device is deleted, renamed or moved in this version.
- Paths are checked on the serving side, twice. The core refuses any path that is not plain relative syntax before a provider sees it: no `..` or `.`, no empty parts, no absolute paths, drive letters or UNC names, no `\` or `:` (alternate data streams), no control characters, no trailing dot or space, no Windows device names (`CON`, `NUL.txt`, `COM1`, ...). The built-in provider then resolves every path and checks it after canonicalisation, so a link or junction that points out of a shared folder is neither listed nor followed (one that stays inside is). A shell's provider must keep its own accesses inside its roots the same way; on Android it also leaves out `Android/data` and `Android/obb`. The sink checks the same syntax before asking.
- Bounds: a listing page has at most 500 entries and the built-in provider reads at most 20 000 entries of a folder; thumbnails come from pictures of at most 40 MiB, decoded with size and memory limits (16 384 pixels a side, 256 MiB), and an answer is at most 1 MiB.
- Storage switched off for a device on either side, or an unpaired device, gets nothing.
- Listings and thumbnails travel as data-stream requests (`storage.roots`, `storage.list`, `storage.thumb`, `storage.get`, `storage.expand`), not on the control stream.

## Screen without debugging

For a device that cannot or should not use adb: its AxiHub app captures the screen itself, after the system's consent prompt, and injects touches through its accessibility service. Lower quality than the adb engine and it needs someone to accept the prompt on the device, but it needs no developer options and it works from a tablet as well as from a computer.

```ts
interface ScreenRequest {
  max_size: number;                // longest side in pixels (default 1600)
  max_fps: number;                 // default 30
  bitrate: number;                 // bits per second (default 6 000 000)
  audio: boolean;                  // ask for the device's sound too
  control: boolean;                // ask to send input
}

interface ScreenSession {
  id: string;
  peer: DeviceId;
  role: "viewer" | "source";
  state: "requesting" | "awaiting_consent" | "starting" | "live" | "ended";
  width: number; height: number;   // of the video, 0 until live
  rotation: 0 | 90 | 180 | 270;
  codec: "h264";
  audio: boolean;                  // sound is part of the stream
  control: "none" | "touch";       // what the source will accept
  error: string | null;            // why it ended, when not by the viewer
  started_at: number;
}

type ScreenInput =
  | { type: "touch"; action: "down" | "move" | "up" | "cancel"; pointer: number; x: number; y: number; t_ms?: number } // x, y in 0..1 of the video
  | { type: "scroll"; x: number; y: number; dx: number; dy: number }
  | { type: "key"; key: "back" | "home" | "recents" | "notifications" | "lock" | "volume_up" | "volume_down" }
  | { type: "text"; text: string };
```

- `t_ms` is the time of the touch on the viewer's monotonic clock. Only differences between events of one session mean anything; the source uses them to replay a drag at the pace it was made instead of the pace it arrived. Optional: a source falls back to arrival times.
- `scroll`: `dx` and `dy` are mouse-wheel notches (fractions allowed). Positive `dy` moves towards the end of the content (the wheel turned down), positive `dx` to the right.
- `text`: `"\n"` alone presses the focused field's Enter action; `"\b"` deletes one character backwards. Everything else is inserted at the cursor.
- `rotation` is information only. Frames always arrive upright, as the device's user sees them.

### Viewer (a sink)

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `screen_start` | `device_id, request: ScreenRequest, sink: ScreenPacketSink` | `ScreenSession` | Returns at once in `requesting`. `unreachable` when not connected; `failed` when a session with that device already runs |
| `screen_stop` | `session_id` | — | |
| `screen_input` | `session_id, events: ScreenInput[]` | — | Dropped unless the session is live with `control: "touch"` |
| `screen_request_keyframe` | `session_id` | — | After a decoder error |
| `list_screen_sessions` | — | `ScreenSession[]` | Sessions that have not ended, both roles |

`ScreenPacketSink` (a callback object, because events are too slow for video): `video(session_id, config: boolean, key: boolean, pts_us, data)` with H.264 in Annex B (the `config` packet carries SPS and PPS), `audio(session_id, pts_us, data)` with Opus packets (48 kHz stereo), `ended(session_id)`. `pts_us` is the capture time on the source's monotonic clock: only differences mean anything on another device, and video and sound share the clock. The source sends a `config` packet before every key frame, so any key frame is a complete starting point; the core never drops `config` packets when it drops frames.

### Source

| Event | Payload | When |
|---|---|---|
| `screen_start_requested` | `{ session_id, from: DeviceId, request: ScreenRequest }` | The shell asks the user (the system capture prompt), then answers |
| `screen_stopped` | `{ session_id, reason }` | The viewer stopped, the connection was lost for 10 s, or the core gave up. The shell stops capturing |

| Command | Arguments | Notes |
|---|---|---|
| `screen_accept` | `session_id, width, height, rotation, audio: boolean, control: "none" \| "touch", handler: ScreenSourceHandler` | The capture is running |
| `screen_decline` | `session_id, reason: string` | The user said no, or the device cannot |
| `screen_push_video` | `session_id, config, key, pts_us, data` | |
| `screen_push_audio` | `session_id, pts_us, data` | |
| `screen_source_changed` | `session_id, width, height, rotation, control: "none" \| "touch"` | The device was rotated or resized (followed by a `config` packet and a key frame), or what the source accepts as input changed (the user switched the control service on or off during the session). The viewer gets `screen_changed` |
| `screen_end` | `session_id, reason` | The user stopped sharing on the device |

`ScreenSourceHandler`: `input(session_id, events)`, `keyframe_requested(session_id)`, `set_bitrate(session_id, bitrate)`.

Event on both sides: `screen_changed` with the `ScreenSession`.

Rules:

- One viewer per source at a time; a second request is declined as busy.
- A request nobody answers on the source ends after 60 s (`error`: no answer).
- Video is sent on one data stream per session, in order. When the stream falls more than about 300 ms behind, the core drops frames up to the next key frame, asks the shell for one and lowers the bitrate through `set_bitrate`; it raises it again slowly when the stream keeps up.
- The desktop shell prefers the adb engine when a device is reachable that way (higher quality, real mouse and keyboard, sound), and offers this one otherwise. Both feed the same player.
- The source's shell shows, for the whole session, that the screen is being viewed and by which device, with a way to stop.

### As built (core 0.6.0)

- **Numbers** are `i32` where the Android engine's contract (`ScreenContract.kt`) has `Int`: `ScreenRequest.max_size`, `max_fps`, `bitrate`, the width, height and rotation of a session and of `screen_accept` / `screen_source_changed`, `ScreenInput.Touch.pointer`, and `set_bitrate`'s bitrate; `pts_us` and `t_ms` are `i64` (`Long`), coordinates `f32` (`Float`). So the generated callback interfaces and commands match the engine's shapes one to one, and its adapter only converts between same-named types.
- **Requests** are made safe on both sides: 0 or less means the default (1600 px, 30 fps, 6 Mbit/s); otherwise `max_size` 320 to 4096, `max_fps` 1 to 60, `bitrate` 250 000 to 40 000 000. `audio` and `control` are granted only when asked for.
- **States.** On the source a session goes `awaiting_consent` → `live` → `ended`. On the viewer it goes `requesting` → `awaiting_consent` → `starting` (the source accepted) → `live` (the first video packet arrived) → `ended`.
- **Busy:** a request to a source that already shares its screen ends at once with `error` "busy: another device is viewing this screen". A viewer may run one session per device (`failed` otherwise).
- **Timeouts:** the source ends an unanswered request after 60 s ("no answer", and `screen_stopped` for its shell); the viewer gives up after 75 s. When the connection is lost, both sides wait 10 s; if it comes back the viewer opens a new stream and asks for a key frame, and the session goes on; otherwise it ends ("the connection was lost"; `screen_stopped` on the source).
- **Stopping:** `screen_stop` works on either role (on the source it is `screen_end` with "stopped on this device"). The source's shell gets `screen_stopped` with "the viewer stopped", "no answer" or "the connection was lost"; not for its own `screen_end` or `screen_decline`. The viewer's `error` is the source's reason.
- **Falling behind:** the source queues pushed packets (a push takes a short lock and never waits for the network). When the oldest queued packet is more than 300 ms old, or more than 32 MiB are queued, the queued video is dropped except `config` packets, video is then dropped up to the next key frame, sound is dropped while behind, the shell is asked for a key frame (`keyframe_requested`) and the bitrate goes to 70 % (`set_bitrate`, not below 250 000). After 4 s without a drop, while the queue stays under 100 ms, the bitrate goes up by 20 % every 2 s, up to what the viewer asked for.
- **Input:** at most 256 events per call; coordinates clamped to 0..1, wheel steps to ±100, `pointer` to 0..31; texts of 1 to 4096 bytes. Dropped unless the session is live with `control: "touch"`, checked on both sides.
- **Callbacks:** `ScreenPacketSink` and `ScreenSourceHandler` are called on one thread per session, in order, never while the core holds a lock. `ended` is the sink's last call. A slow sink slows its stream, which makes the source drop frames; it never blocks the core.
- **Activity:** `screen_viewed` (viewer) and `screen_shared` (source) with `seconds` of the live part, when a session that was live ends.
- On Android, screen events are never dropped from an event batch.
- Wire messages: [04 Protocol](04-protocol.md#screen).

## What each shell builds

| | Desktop (Windows now, Linux next) | Android |
|---|---|---|
| Start | `media_source: true`, `screen_sink: true`, `model` from the system | `sms_source` and `calls_source` when the device has telephony and the permissions are granted; `media_source: true`; `screen_source` when the user enabled it; `screen_sink: true`; `model` |
| SMS | Conversation view in the phone's page; send; toast with reply when `present` | Source on the phone (provider observer, send, first import); the same conversation view on a device that is not the source |
| Calls | Incoming-call surface with answer, decline and silence; in-call controls; dial pad; call history. Audio through Bluetooth hands-free on Windows, with a control that moves the sound between the PC and the phone | Source on the phone (telephony state, answer, end, dial, call log). On the tablet: the incoming-call surface without audio |
| Media | What is playing on each device, with controls; this PC's own sessions as a source | Media sessions through the notification listener as a source; the same controls as a sink |
| Storage | A file browser in a device's page: thumbnails, copy to this PC, drag in to upload, quick look. Shared folders setting | Provider over shared storage (all-files access, with a fallback to media collections); the browser as a sink |
| Screen | The existing player, fed by `ScreenPacketSink` when adb is not available | Source: capture, encode, accessibility input, the consent flow, the "being viewed" notice. Sink: a viewer screen with touch |
| Gaps | Model and Wi-Fi name on device pages, network health in settings, the phone's notification apps, activity from the core, last clipboard per device | Model, Wi-Fi name, activity from the core |

Also, for the shells built against 0.6.0 (any `HubEvent` match needs arms for the new variants or a wildcard): Android calls `sms_set_info` and `calls_set_info` at every start (the messaging and dialler apps, the SIMs); every sink hides the notifications of `get_phone_apps` from a phone's notification list; answers `sms_send_requested` with `sms_send_result` and `call_action_requested` / `dial_requested` with `call_request_result`, and answers `media_art_requested` with `media_art`. A status provider that can read the Wi-Fi name fills `LocalStatus.wifi_name`.

## Differences from the first draft (2026-11-28)

Built in core 0.6.0: everything in this file. Part A (the gaps, SMS, calls, media):

- **Paging by time, not by `seq`.** `list_sms` and `list_call_history` take `before_time` and `before_id` instead of `before_seq`, and `list_sms_threads` takes `before_thread` beside `before_time`. A conversation is read in time order, and `seq` is not: marking a message read gives it a new `seq` (sinks must learn of the change), which would move it to the top of a `seq`-ordered page; a first import, newest first, gives the oldest messages the highest `seq`. The pair keeps messages with the same millisecond apart at page boundaries.
- **`present` for SMS** also needs the message to be unread and at most an hour old, and a live change of more than 50 messages is handled like a backfill (one `sms_history_changed`, no `sms_changed`). Otherwise the phone's first import, which reaches connected sinks as live changes, would present years of messages.
- **Send timeouts.** A send request fails when the phone does not take it within 60 s, or does not report the result within 5 minutes after taking it (`sending`). The draft's single 60 s would report as failed a message the phone is still sending on a weak signal.
- **Added:** `calls_set_info(dialer_app_id)` (the dialler rule needs to know the dialler app, as SMS knows the messaging app from `sms_set_info`); `call_log_removed(ids)` (entries deleted from the phone's call log would otherwise stay on sinks forever); `LocalStatus.wifi_name` (how the status provider supplies the Wi-Fi name); `NotificationSettingsPatch.allow_remote_app_modes`.
- **Renamed:** `get_media_art_png` is `get_media_art_bytes`, because a picture may be JPEG.
- **Specified:** `notifications` is announced as version 2 (a 0.4.0 source refuses the new requests, which gives `failed`); `remote_notification_apps_changed` is also sent on the source itself; the activity's `connected`/`disconnected` rule (30 s grace) and the details of each kind; what is clear and what is encrypted in `history.db` for SMS, calls and activity; tombstones of deleted messages and call log entries (kept 180 days on the phone); SMS settings limits; `clipboard_exchanged` is one event per device; the phone's own messages are listed with the sink commands; on Android a batch keeps the last `network_health_changed` and the last `media_changed` of each source, and the first batch after start carries the network health.
- **Not done by the core's built-in desktop status provider:** the Wi-Fi name (it needs location access on Windows 11 24H2 and later); a shell that has the permission supplies it.

Part B (storage, the screen) and the additions that came with it:

- **`StorageProvider`** has the upload calls itself (`create` returns a handle for its own `write`, `finish` and `abort`) instead of handing them to the transfer writer, and gained `stat(root, path)` (a fetch needs a file's size and whether it is a folder). One object, one place for the provider's own containment checks.
- **`storage_fetch`** needs the files under the chosen folders: a new data-stream request, `storage.expand`. The transfer it makes starts in `transferring` (no offer: the other device does not track it; it only answers reads).
- **`storage_thumbnail`**'s cache key includes `max_px`, and the cached file keeps the picture's extension (`.jpg` or `.png`), so a web view can show it. Desktop thumbnails are made from PNG and JPEG pictures only: there is no safe decoder for video in the core, so `thumbnail` is false for videos there.
- **`send_files_to`** stores every file under its own name in the chosen folder (a folder's structure is not recreated on the other device in this version), never replacing one; the receiver declines with the reason when the root is read-only or the folder does not exist.
- **`StorageSettings`** uses a named record, `SharedFolder`, and `StorageSettingsPatch` (`shared_folders` replaces the list). The default share (the receive folder) has the ID `received` and is writable.
- **`StorageEntry.duration_ms`** added (the provider fills it when it knows; the desktop one leaves it null).
- **Screen numbers** are `i32` (Kotlin `Int`), as the Android engine's contract has them, and `pts_us` / `t_ms` `i64`. The viewer has a `starting` state between the source's acceptance and the first packet. The viewer gives up after 75 s (the source's own 60 s answer normally comes first). A lost connection gets 10 s to come back, and the session then goes on. `screen_stop` works on either role. The thresholds of the drop rule and of the bitrate steps are stated above.
- **`SmsThread.match`** added: with a query, the newest message of the conversation that matched (`matched` in Rust and Kotlin, where `match` is a keyword).
- **Activity:** each kind's `detail` keys are listed; `call_answered` and `call_outgoing` are recorded when the call ends, with `seconds` (the length is not known before).
- **`get_phone_apps(source) -> PhoneApps`** and the event **`phone_apps_changed { source }`** added (after part B, found by the desktop wiring): a shell could not tell which of a phone's current notifications belong to its messaging app or dialler, so a new text showed both in Messages and in the phone's notification list. The core already knew both apps for the `present: false` rule; now a shell can ask. No existing event fired for both apps, so the event is new. A sink now keeps a phone's dialler app while the phone is away, as it already kept the messaging app (before, it was forgotten at a disconnect until the next `calls.info`). A marker on each synced notification (`covered_by`) was considered and not chosen: notifications are stored and backfilled before the apps may be known, and a capability switch would change the marker of every stored item.
- `HubConfig.screen_source` and `screen_sink` added as planned. Rust only: a hidden `StartOptions.timing` lets tests shorten the 30 s disconnect grace and the screen's 60 s and 10 s waits.
