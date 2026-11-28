# 04 Protocol

**Status:** draft 1, updated 2026-11-13 with the results of spike S1 (an early experiment that is not part of the public repository). The spike implemented identity, discovery, both pairing methods and the hello exchange between two instances on one PC. On the same day the S2 build of the same code discovered, paired and pinged between the PC, the phone and the tablet over the local network. Tests on a LAN without internet, remotely, and with the Linux machine are still pending.

## Identity

- On first run a device generates an Ed25519 key pair.
- iroh needs the raw private key in memory, so it cannot stay inside a hardware keystore. It is kept in a file encrypted with a key the platform protects: Android Keystore, DPAPI on Windows, KWallet or the Secret Service on Linux.
- The public key is the device ID, written as 64 lowercase hexadecimal characters. It is also the address iroh uses to reach the device.
- A device also has a user-editable name and a type: `phone`, `tablet`, `desktop`, `laptop`.

## Transport

- iroh endpoint, QUIC, application protocol identifier `axihub/0`.
- Both ends are authenticated by their keys as part of the QUIC handshake.
- A connection carries:
  - one long-lived bidirectional **control stream** for messages,
  - any number of short-lived **data streams** for bulk content such as files and icons.
- The device that dialled opens the control stream and sends the first message.
- Before closing a connection, the closing side finishes its stream and waits for the acknowledgement. Closing straight after a send can lose the last message.
- Connection close codes: `0` normal, `1` not paired, `2` pairing failed, `3` duplicate connection closed by the tie-break. A device that is closed with code `1` removes the other device from its trust list.
- Two connections between the same pair of devices do occur, for example when a restarted device dials in while its old connection still looks alive. The core keeps one session per device. When a second connection finishes its hello, each side decides independently:
  1. If the same device dialled both, keep the newer.
  2. If different devices dialled them and they became ready more than five seconds apart, keep the newer (one side restarted while the other held a stale connection).
  3. Otherwise keep the connection dialled by the device with the lower device ID.

  The other connection is closed with code `3`. The device with the higher ID also waits 1.5 seconds before automatic dials, which makes simultaneous dials rarer. If the two sides ever decide differently, both connections close and the connection manager dials again.
- After a failed dial, cached local addresses for that device are dropped. A device that restarts on a new port otherwise slows the first reconnect (about a second instead of milliseconds in spike S2).

## Discovery

- **Paired devices** are dialled by public key, together with any addresses already known from local discovery. iroh tries every route at once (local network, direct over the internet, relay), keeps several paths open and moves between them.
- **Devices on the same network** are found through mDNS, using iroh's companion crate `iroh-mdns-address-lookup`. AxiHub devices advertise under their own service name, `axihub0`, so other iroh applications do not appear in the list. Each advertises its public key, name and type; the name travels in a field limited to 245 bytes of UTF-8. In the advertisement the key appears as 52 characters of lowercase base32, not as the hexadecimal device ID.
- The device name is advertised on the local network only. By default iroh would also publish it to a public lookup server, where anyone holding the key could read it, so the core strips it from everything that leaves the LAN.
- Discovery must be told which network interfaces to use: it joins and sends on the device's own local-network addresses. Left to the operating system, Windows chose a Hyper-V virtual adapter on my PC and the device was invisible to the rest of the network (found and fixed on 2026-11-13).
- The local advertisement should list only real local-network addresses. By default it also includes the public address and virtual adapters; filtering them is still to do.
- With relays and internet lookup switched off ("local network only"), discovery and connection still work.
- Fallback: enter or scan the other device's public key manually.

## Pairing

Pairing ends with each device storing the other's public key in its trust list. Two ways to get there:

### QR code (one device has a camera)

1. Device A shows a QR code containing its public key, name and a one-time secret that expires after two minutes.
2. Device B scans it and connects to A by key. The QUIC handshake proves B is talking to the device from the QR code.
3. B sends `pair.request` with a proof derived from the one-time secret. This proves B saw the code.
4. A checks the proof, shows "Pair with B?", and on approval both store each other's key.

### Confirmation code (no camera, for example desktop to desktop)

1. The user picks device B from the nearby list on device A.
2. A connects and sends `pair.request`.
3. Each side picks a random number and sends only a commitment to it (`pair.commit`). Once both commitments are exchanged, each reveals its number (`pair.nonce`) and checks it against the other's commitment.
4. Both devices show the same six-digit code, derived from both public keys, both random numbers, and a secret bound to this connection (the TLS exporter).
5. The user confirms the codes match on both devices (`pair.confirm`). Both store each other's key.

The commit-and-reveal step exists because of a weakness found in spike S1. If the code came only from the keys and the connection, an attacker sitting between the two devices could try values offline until both sides showed the same code. With the commitments, neither side can steer the code.

### Rules

- An unpaired connection may only send `pair.*` messages. Anything else closes the connection.
- A device accepts pairing requests only while its pairing screen is open.
- Pairing requests are rate-limited per requesting key and never auto-accepted. A single shared limit would let any stranger on the network block pairing.
- Still to define: the exact QR and token format, and whether it should also carry network addresses.
- A pairing in progress can be cancelled by either side. The other side sees it end as declined or failed, with the reason.
- Pairing by confirmation code works on the local network only. Pairing with a device elsewhere uses a token, which carries the key needed to reach it.
- Unpairing on one device sends `pair.revoke` and deletes the key. The other side deletes its copy on receipt, or on its next failed connection.

## Message envelope

Messages on the control stream are JSON, each prefixed with a 4-byte big-endian length.

```json
{
  "v": 0,
  "id": 1042,
  "type": "clipboard.update",
  "re": null,
  "body": { }
}
```

| Field | Meaning |
|---|---|
| `v` | Protocol version |
| `id` | Sender's message counter, unique per connection |
| `type` | `<capability>.<action>` |
| `re` | The `id` this message replies to, if any |
| `body` | Content defined by the message type |

- Unknown message types are ignored, with an `error.unsupported` reply if the message expected one.
- Unknown fields are ignored. This is how the protocol grows without breaking older clients.
- JSON is chosen for easy debugging while the design is moving. Switching to a binary schema before any public release is an open decision.

## Hello

The first message each side sends after connecting.

```json
{
  "type": "hub.hello",
  "body": {
    "name": "Pixel phone",
    "device_type": "phone",
    "platform": "android",
    "app_version": "0.1.0",
    "capabilities": [
      { "id": "clipboard", "roles": ["source", "sink"], "v": 1 },
      { "id": "notifications", "roles": ["source"], "v": 1 },
      { "id": "screen", "roles": ["source"], "v": 1, "modes": ["scrcpy-adb"] }
    ]
  }
}
```

A feature is available between two devices when one offers a role and the other offers its counterpart.

## Capability catalog

Roles: **source** provides the thing, **sink** consumes it. Phase refers to [06 Roadmap](06-roadmap.md).

| ID | Source does | Sink does | Phase |
|---|---|---|---|
| `status` | Reports battery, charging, network | Displays it | 1 |
| `clipboard` | Announces clipboard changes | Applies them locally | 2 |
| `notifications` | Forwards notifications and accepts actions | Shows them, sends replies and dismissals | 2 |
| `files` | Offers files | Accepts and stores them | 2 |
| `link` | Sends a URL or text snippet | Opens or shows it | 2 |
| `ring` | n/a | Rings loudly so it can be found | 2 |
| `screen` | Lets its screen be viewed and controlled | Views and controls | 3 (built in core 0.6.0 without adb; the adb engine is the desktop shell's) |
| `media` | Reports playback, accepts play/pause/seek/volume | Shows controls | 3 (built in core 0.6.0) |
| `storage` | Exposes its file system for browsing | Browses it | 3 (built in core 0.6.0) |
| `sms` | Lists conversations, sends messages | Shows and composes | 4 (built in core 0.6.0) |
| `calls` | Has the phone line, reports call state | Answers, hangs up, dials (audio travels outside the protocol) | 4 (built in core 0.6.0; sketched below as `telephony`) |
| `input` | Sends keyboard and pointer events | Applies them | 5 |
| `command` | n/a | Runs predefined actions: lock, sleep, custom | 5 |
| `display` | Sends a video stream to extend its desktop | Acts as an extra monitor | 6 |
| `camera` | Streams its camera and microphone | Uses them as webcam and mic | 6 |
| `hotspot` | Toggles its hotspot on request | Requests it | 6 |

## Phase 2 messages (as built, core 0.3.0, 2026-11-14)

All capabilities below are version 1 in the hello. A device sends a capability's messages only to a device whose last hello offers the counterpart role, and drops messages of a capability the sender did not announce or that the user switched off for that device. Phase 1 peers (core 0.2.1) announce only `status`, so they never see these messages. The message `id`/`re` fields are not used by these messages. Unknown fields are ignored.

### Data streams

Bulk content travels on extra bidirectional QUIC streams beside the control stream, opened by the device that **wants** the content (so a receiver chooses offsets and limits):

1. The requester opens a stream and writes one framed envelope (same framing as the control stream) naming the request, then finishes its side.
2. The other device answers with a framed `stream.ok {..}` followed by the content, or `stream.error {"message": "..."}`, and finishes. A stream it must abandon midway (a cancelled transfer) is reset.

| Request | Body | Answer (`stream.ok` body, then) | Who asks whom |
|---|---|---|---|
| `clipboard.data` | `{hash}` | `{size}`, the raw bytes | clipboard sink → source |
| `notifications.icon` | `{hash}` | `{size}`, the PNG bytes | notifications sink → source |
| `history.fetch` | `{collection, epoch, since}` | `{epoch, head, reset, policy}`, then framed `history.items {items: [...]}` (at most ~256 KiB each) and `history.end {count}` | sink → source |
| `files.get` | `{transfer, item, offset}` | `{size}`, the bytes of the item from `offset` | receiver → sender |

Requests are accepted only on a hub session (paired, hello done) and are checked like control messages.

### Clipboard

```json
{ "type": "clipboard.update",
  "body": { "seq": 1794608108123, "origin": "<device id>", "kind": "text", "mime": "text/plain",
            "size": 5, "hash": "<sha256 hex>", "time": 1794608108000,
            "text": "hello", "stream": false } }
```

- `hash` is the SHA-256 of the content (text with line endings normalised to `\n`), `origin` the device where it was copied.
- Text up to 64 KiB is inline. Images and longer text carry `"stream": true` and no `text`; the receiver fetches them with `clipboard.data {hash}` if `size` is within its limit, and checks the hash.
- `seq` increases per sender (it starts from the clock at start); a receiver ignores an update older than the newest it has seen from that sender.
- A device does not announce content it received (echo prevention), nor content flagged sensitive.

### Notifications

Source → sink:

```json
{ "type": "notifications.posted",
  "body": { "key": "0|com.whatsapp|1|null|10123", "seq": 42, "app_id": "com.whatsapp", "app_name": "WhatsApp",
            "title": "Sara", "text": "On my way", "time": 1794500000000, "icon": "<sha256 hex>",
            "actions": [ { "id": "reply", "label": "Reply", "input": true } ],
            "state": "active", "dismissed_at": null, "keep": true, "tombstone": false } }

{ "type": "notifications.removed", "body": { "key": "...", "seq": 43, "dismissed_at": 1794500100000, "keep": true } }

{ "type": "notifications.policy", "body": { "apps": { "com.bank": "off", "com.otp": "no_history" } } }
```

Sink → source:

```json
{ "type": "notifications.dismiss", "body": { "key": "..." } }
{ "type": "notifications.action", "body": { "key": "...", "action_id": "reply", "text": "See you soon" } }
```

- `seq` is the source's per-collection counter; it increases with every change. A sink replaces a stored item only with a higher `seq`.
- `keep: false` marks an app in `no_history`: the sink deletes the item when it is dismissed. `tombstone: true` (in backfill) is a dismissed item whose content was not kept: delete any copy.
- `notifications.removed` with `seq: 0` answers a `notifications.dismiss` for a key the source has no longer showing; the sink forgets its pending dismissal.
- `notifications.policy` lists every app whose mode is not `sync` (the full list each time). A sink deletes dismissed items of `no_history` apps and everything of `off` apps from that source.
- `apps` modes, the `epoch` and the `head` also travel in the `history.fetch` answer, so a sink that was away catches up with them.
- **Backfill.** After each connect, a sink sends `history.fetch {"collection": "notifications", "epoch": "<last epoch seen or empty>", "since": <highest seq held without gaps>}`. The source answers with every item (tombstones included) whose `seq > since` and whose last change is within its retention; `reset: true` and `since` treated as 0 when the epochs differ (the source's history started over). The sink then holds everything up to `head`. The `collection` field makes the same exchange carry `sms` in phase 4.
- A sink sends its stored, not yet confirmed `notifications.dismiss` messages after each connect.

### Files

```json
{ "type": "files.offer",
  "body": { "transfer": "<id>", "items": [ { "name": "album/day 1/photo.jpg", "size": 2481032, "mime": "image/jpeg" } ] } }
{ "type": "files.accept",  "body": { "transfer": "<id>" } }
{ "type": "files.decline", "body": { "transfer": "<id>", "reason": "..." } }
{ "type": "files.cancel",  "body": { "transfer": "<id>" } }
{ "type": "files.done",    "body": { "transfer": "<id>" } }
```

- The sender offers; the receiver accepts (automatically between paired devices by default) and pulls each item with `files.get {transfer, item, offset}` on its own data stream, one after the other, then sends `files.done`. A `files.get` that overtakes `files.accept` counts as acceptance.
- **Resume:** after an interruption the receiver asks again with `offset` = the bytes it already stored.
- `files.cancel` from either side stops the transfer; running streams are reset and partial data deleted. `files.decline` with a reason is also the answer to an offer from a device the receiver switched `files` off for.
- Transfer IDs are chosen by the sender (24 hex characters; the receiver accepts 1 to 64 of `[A-Za-z0-9_-]`). Names are relative with `/`; the receiver sanitises them.

### Link and ring

```json
{ "type": "link.send",  "body": { "text": "https://example.com" } }
{ "type": "ring.start", "body": {} }
{ "type": "ring.stop",  "body": {} }
{ "type": "ring.ended", "body": {} }
```

- `link.send`: at most 64 KiB of text.
- `ring.start` and `ring.stop` go from the requester (source role) to the device that rings (sink role); `ring.ended` goes back when the ringing device was silenced locally.

## Phase 3 messages (as built, core 0.6.0, 2026-11-28)

The capabilities `sms`, `calls` and `media` are version 1; `notifications` is announced as version 2 (it gained the requests below). The same rules as in phase 2: a device sends a capability's messages only to a device whose last hello offers the counterpart role, and drops messages of a capability the sender did not announce or that the user switched off for that device. A 0.4.0 core announces none of the new capabilities, so it never receives their messages; it ignores the new optional fields. Unknown fields are ignored. `storage` and `screen` are version 1 too.

### Hello and status additions

```json
{ "type": "hub.hello", "body": { "name": "Pixel phone", "...": "...", "model": "Pixel 9" } }
{ "type": "status.update", "body": { "battery_percent": 80, "charging": false, "network": "wifi", "updated_at": 1794608108000, "wifi_name": "Home network" } }
```

- `model` (string) and `wifi_name` (string, at most 64 bytes) are left out when unknown. A receiver keeps the stored model when a hello has none.

### Data stream requests added

| Request | Body | Answer (`stream.ok` body, then) | Who asks whom |
|---|---|---|---|
| `history.fetch` | `{collection: "sms" \| "calls", epoch, since}` | `{epoch, head, reset}`, then `history.items` / `history.end` frames as for notifications | sink → source |
| `notifications.apps` | `{}` | `{apps: [{app_id, app_name, mode, last_seen}]}`, nothing after | notifications sink → source |
| `notifications.set_mode` | `{app_id, mode}` | `{}`, nothing after; `stream.error` when the source does not allow it (`allow_remote_app_modes`) | notifications sink → source |
| `media.art` | `{hash}` | `{size}`, the picture's bytes (PNG or JPEG) | media sink → source |

A 0.4.0 source answers the two `notifications.*` requests with `stream.error {"message": "unsupported request ..."}`.

### Notifications

```json
{ "type": "notifications.apps_changed", "body": {} }
```

- Source → sink, when an app is seen for the first time (or with a new name) or a mode changes. The sink tells its shell, which asks `notifications.apps` again.

### SMS and the call log: synced collections

`sms` and `calls` reuse the history exchange of notifications under their own collections (`"sms"`, `"calls"`), each with its own sequence numbers and epoch on the source.

```json
{ "type": "sms.changed",
  "body": { "items": [
    { "id": "4711", "seq": 3042, "thread": "12", "address": "+15550100", "contact_name": "Sara",
      "direction": "incoming", "body": "Are you coming?", "attachments": 0, "kind": "sms",
      "time": 1794608108000, "read": false, "status": "received", "sim": 0 },
    { "id": "4690", "seq": 3043, "removed": true } ] } }

{ "type": "calls.log",
  "body": { "items": [ { "id": "981", "seq": 77, "number": "+15550100", "contact_name": "Sara",
                         "kind": "missed", "time": 1794608000000, "duration_s": 0, "sim": null } ] } }
```

- Source → sink. Each item carries the source's `seq`, which increases with every change; a sink replaces its copy only with a higher `seq`. `{id, seq, removed: true}` is a deleted item (a tombstone): delete any copy. The same items, tombstones included, form the `history.items` frames of a backfill. A frame (live or backfill) holds at most 200 items or about 256 KiB.
- The source gives an item a new `seq` only when something in it changed.
- **Backfill** as for notifications: `history.fetch {collection, epoch, since}`; the answer has no `policy`. The source serves everything after `since` (no retention on the source); tombstones are kept there for 180 days.

### SMS

Source → sink:

```json
{ "type": "sms.info", "body": { "default_app_id": "com.google.android.apps.messaging",
                                "sims": [ { "slot": 0, "label": "Work" }, { "slot": 1, "label": "Home" } ] } }
{ "type": "sms.send_state", "body": { "request_id": "<24 hex>", "state": "sending", "error": null, "message_id": null } }
```

Sink → source:

```json
{ "type": "sms.send", "body": { "request_id": "<24 hex>", "address": "+15550100", "body": "On my way", "sim": 1 } }
{ "type": "sms.mark_read", "body": { "thread": "12" } }
```

- `sms.info` goes to each sink after connecting and whenever it changes; the sink uses `default_app_id` for the duplicate rule ([10](10-phase3-contract.md)).
- The source answers `sms.send` at once with `sms.send_state {state: "sending"}` (or `failed` for a bad address or text), then with `sent` (and `message_id`) or `failed` (and `error`) once its shell reports the result. Request IDs are chosen by the sink (1 to 64 characters).

### Calls

Source → sink:

```json
{ "type": "calls.state",
  "body": { "calls": [ { "id": "c1", "state": "ringing", "direction": "incoming", "number": "+15550100",
                         "contact_name": "Sara", "started_at": 1794608108000, "connected_at": null,
                         "sim": null, "muted": false } ] } }
{ "type": "calls.info", "body": { "dialer_app_id": "com.google.android.dialer" } }
{ "type": "calls.result", "body": { "request_id": "<24 hex>", "ok": false, "error": "not supported here" } }
```

Sink → source:

```json
{ "type": "calls.action", "body": { "request_id": "<24 hex>", "call_id": "c1", "action": "answer" } }
{ "type": "calls.dial",   "body": { "request_id": "<24 hex>", "number": "+15550199", "sim": 1 } }
```

- `calls.state` is the full list of calls in progress (at most 8), sent on every change and to a sink right after it connects when a call is in progress. A sink drops the list when the connection ends.
- `action` is `answer`, `decline`, `hang_up`, `silence`, `mute` or `unmute`. Every `calls.action` and `calls.dial` gets one `calls.result`; the sink gives up after 10 s.

### Media

Source → sink:

```json
{ "type": "media.state",
  "body": { "sessions": [ { "id": "player1", "app_id": "com.music", "app_name": "Music", "title": "A song",
                            "artist": "An artist", "album": "An album", "duration_ms": 200000,
                            "position_ms": 1000, "position_at": 1794608108000, "rate": 1.0, "state": "playing",
                            "art": "<sha256 hex>", "actions": ["pause", "next", "seek"] } ],
            "volume": { "level": 7, "max": 15, "muted": false }, "updated_at": 1794608108000 } }
```

Sink → source:

```json
{ "type": "media.command", "body": { "session_id": "player1", "action": "seek", "position_ms": 30000 } }
{ "type": "media.volume",  "body": { "level": 3 } }
```

- `media.state` is the full state, sent at most four times a second, and to a sink right after it connects. `art` is the SHA-256 of the picture, which the sink fetches with `media.art {hash}` and checks.
- `media.command` and `media.volume` get no answer: the next `media.state` shows the effect.

### Storage

All on data streams the browsing device opens (requests accepted only when the serving device shares storage with it):

| Request | Body | Answer (`stream.ok` body, then) |
|---|---|---|
| `storage.roots` | `{}` | `{roots: [StorageRoot]}`, nothing after |
| `storage.list` | `{root, path, cursor, limit, sort, descending}` | `{listing: StorageListing}`, nothing after |
| `storage.thumb` | `{root, path, max_px}` | `{size, entry_size, modified}` and `size` bytes of a JPEG or PNG; `{size: 0}` when there is none |
| `storage.get` | `{root, path, offset}` | `{size}` (the whole file's) and the bytes from `offset` |
| `storage.expand` | `{root, paths: [...]}` | `{count}`, then framed `storage.items {items: [{path, name, size, mime}]}` (at most 500 each) and `storage.end {}` |

```json
{ "type": "files.offer",
  "body": { "transfer": "<id>", "items": [ { "name": "notes.txt", "size": 21, "mime": "text/plain" } ],
            "target": { "root": "internal", "dir": "Documents" } } }
```

- `root` is a root ID (1 to 64 of `A-Z a-z 0-9 _ - .`); `path` is relative, `/`-separated, plain names only (see [10](10-phase3-contract.md#storage) for what is refused). The serving device checks both before anything else and answers `stream.error` otherwise.
- A copy (`storage_fetch`) pulls each file with `storage.get` on its own stream, one after the other, resuming from the bytes held; it sends no `files.*` message.
- `files.offer` with `target` (`send_files_to`) asks the receiver to store the items in that folder of its storage; it declines (`files.decline` with the reason) when it cannot. A receiver older than 0.6.0 never gets one (it does not announce `storage`).

### Screen

Control stream:

```json
{ "type": "screen.start",    "body": { "session_id": "<id>", "request": { "max_size": 1600, "max_fps": 30, "bitrate": 6000000, "audio": false, "control": true } } }
{ "type": "screen.state",    "body": { "session_id": "<id>", "state": "live", "width": 1080, "height": 2400, "rotation": 0,
                                       "audio": false, "control": "touch", "error": null } }
{ "type": "screen.stop",     "body": { "session_id": "<id>", "reason": "stopped by the viewer" } }
{ "type": "screen.input",    "body": { "session_id": "<id>", "events": [ { "type": "touch", "action": "down", "pointer": 0, "x": 0.5, "y": 0.4, "t_ms": 1234 } ] } }
{ "type": "screen.keyframe", "body": { "session_id": "<id>" } }
```

- Viewer → source: `screen.start`, `screen.input`, `screen.keyframe`. Source → viewer: `screen.state` (`awaiting_consent`, then `live` with the picture's size, rotation, sound and control, again on every change, or `ended` with `error`). Either way: `screen.stop`. Session IDs are chosen by the viewer (1 to 64 of `A-Z a-z 0-9 _ -`).
- `events` use the `ScreenInput` shapes of [10](10-phase3-contract.md#screen-without-debugging), tagged by `type`; `t_ms` is left out when unknown.

Data stream, opened by the viewer once the source is `live` (and again after a reconnection):

| Request | Body | Answer |
|---|---|---|
| `screen.stream` | `{session_id}` | `stream.ok {}`, then packets until the session ends |

Each packet: a 14-byte header, then the data.

| Bytes | Field |
|---|---|
| 0 | kind: 0 video, 1 audio |
| 1 | flags: 1 `config` (SPS and PPS), 2 key frame |
| 2..10 | `pts_us`, signed, big-endian |
| 10..14 | data length, big-endian (1 byte to 8 MiB) |

Video is H.264 Annex B, sound Opus packets (48 kHz stereo). The source drops video up to the next key frame when the stream falls behind (see 10); it never drops `config` packets.

## Message sketches

Enough to show the shape of each early capability. Full definitions are written when each is built. The clipboard, notifications and files sketches below are superseded by the phase 2 messages above, and the telephony sketch by the phase 3 `calls` messages.

### Clipboard

```json
{ "type": "clipboard.update",
  "body": { "seq": 88, "origin": "<device id>", "mime": "text/plain",
            "text": "hello", "hash": "<sha256>" } }
```

- Content larger than 64 KB, and images, are sent on a data stream. The message carries `stream` instead of `text`.
- `origin` and `hash` stop a change from echoing around the hub: a device does not re-announce content it just received.
- Content flagged sensitive by the platform is never announced.

### Notifications

```json
{ "type": "notifications.posted",
  "body": { "key": "<stable id>", "app": "WhatsApp", "package": "com.whatsapp",
            "title": "Sara", "text": "On my way", "time": 1794500000,
            "icon": "<hash>", "actions": [ { "id": "a1", "label": "Reply", "input": true } ] } }

{ "type": "notifications.removed", "body": { "key": "<stable id>" } }

{ "type": "notifications.action",
  "body": { "key": "<stable id>", "action": "a1", "text": "See you soon" } }
```

- Icons are requested once by hash and cached.
- Dismissing on any device dismisses on the source.

### Files

```json
{ "type": "files.offer",
  "body": { "transfer": "<id>",
            "items": [ { "name": "photo.jpg", "size": 2481032, "mime": "image/jpeg" } ] } }

{ "type": "files.accept", "re": 1042, "body": { "transfer": "<id>" } }
```

- Each file travels on its own data stream, which starts with the transfer ID and item index.
- A receiver can request a start offset to resume an interrupted file.
- Offers between my own paired devices are accepted automatically by default.

### Screen

```json
{ "type": "screen.start", "body": { "mode": "scrcpy-adb" } }

{ "type": "screen.ready", "re": 1050,
  "body": { "mode": "scrcpy-adb", "adb_host": "10.0.0.24", "adb_port": 41873 } }
```

The video itself runs through ADB and scrcpy, outside this protocol. A native stream mode for desktop sources is defined in phase 5.

### Telephony

```json
{ "type": "telephony.call",
  "body": { "call": "<id>", "state": "ringing", "number": "+1555...", "name": "Sara" } }

{ "type": "telephony.answer", "body": { "call": "<id>" } }
```

Call audio travels over Bluetooth, outside this protocol. The hub connection adds what Bluetooth lacks: contact names, call history, and choosing which computer takes the call.

## Versioning

- `axihub/0` means "unstable": any version may break any other while the project is personal.
- Each capability carries its own version in the hello, so one can change without touching the rest.
- The protocol is frozen as `axihub/1` before any public release.
