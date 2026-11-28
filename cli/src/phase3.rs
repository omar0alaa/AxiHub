//! Phase 3 commands (SMS, calls, media, network health, activity, a source's notification apps)
//! and how their events print. Enough to act as a fake phone from a script or by hand (post and
//! import SMS, answer send requests, set calls, post media state) and to read everything as a
//! sink. Shares the parser and helpers of `phase2`.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use axihub_core::*;

use crate::phase2::{Cmd, device, device_name, parse_bool, wait_online};

/// Flags a phase 3 command takes; `true` means the flag takes a value.
pub const FLAGS: &[(&str, bool)] = &[
    ("--read", false),
    ("--contact", true),
    ("--time", true),
    ("--sim", true),
    ("--threads", true),
    ("--keep-days", true),
    ("--duration", true),
    ("--artist", true),
    ("--album", true),
    ("--state", true),
    ("--art", true),
    ("--volume", true),
    ("--position", true),
    ("--allow-remote-modes", true),
    ("--to", true),
    ("--size", true),
    ("--fps", true),
    ("--bitrate", true),
    ("--record", true),
    ("--desc", false),
    ("--sort", true),
    ("--read-only", false),
    ("--label", true),
];

/// Answer `sms_send_requested` automatically (as a phone whose sending always works).
static SMS_AUTO: AtomicBool = AtomicBool::new(false);
/// Answer `call_action_requested` and `dial_requested` automatically with success.
static CALLS_AUTO: AtomicBool = AtomicBool::new(false);

fn e(err: CoreError) -> String {
    format!("{err} ({})", serde_json::to_value(&err).ok().and_then(|v| v["kind"].as_str().map(str::to_string)).unwrap_or_default())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Parses a contract enum from its JSON name (`"hang_up"`, `"playing"`, ...).
fn parse_enum<T: serde::de::DeserializeOwned>(what: &str, s: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(s.to_string())).map_err(|_| format!("not a {what}: {s}"))
}

fn name(e: impl serde::Serialize) -> String {
    serde_json::to_value(e).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

fn opt(v: &Option<String>) -> &str {
    v.as_deref().unwrap_or("-")
}

/// Runs a phase 3 command. `None` if the words are not one.
pub async fn execute(hub: &Hub, c: &Cmd, one_shot: bool) -> Option<Result<(), String>> {
    let w: Vec<&str> = c.words.iter().map(String::as_str).collect();
    let r = match w.as_slice() {
        // ---- gaps ----
        ["health"] => {
            let h = hub.get_network_health();
            println!(
                ">>> relay {} {} {} ms; discovery {}; announced {:?}",
                name(h.relay),
                opt(&h.relay_name),
                h.relay_latency_ms.map(|l| l.to_string()).unwrap_or("-".into()),
                name(h.discovery),
                h.local_addresses
            );
            Ok(())
        }
        ["clip", "last", target] => match device(hub, target) {
            Ok(id) => hub.get_last_clipboard_for(&id).map_err(e).map(|r| match r {
                Some(r) => crate::phase2::print_clip(&format!("{} {}", name(r.direction), device_name(hub, &r.device)), &r.content),
                None => println!(">>> nothing exchanged with {} yet", device_name(hub, &id)),
            }),
            Err(x) => Err(x),
        },
        ["notify", "remote-apps", target] => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                hub.list_remote_notification_apps(&id).await.map_err(e).map(|apps| {
                    println!(">>> {} app(s) on {}", apps.len(), device_name(hub, &id));
                    for a in apps {
                        println!("    {:<40} {:<24} {}", a.app_id, a.app_name, a.mode.as_str());
                    }
                })
            }
            Err(x) => Err(x),
        },
        ["notify", "remote-mode", target, app, mode] => match (device(hub, target), NotificationAppMode::parse(mode)) {
            (Ok(id), Some(m)) => {
                wait_online(hub, &id, 10).await;
                hub.set_remote_notification_app_mode(&id, app, m).await.map_err(e).map(|_| println!(">>> '{app}' on {} is now {mode}", device_name(hub, &id)))
            }
            (Err(x), _) => Err(x),
            (_, None) => Err("mode is sync, no_history or off".into()),
        },
        ["activity", "clear", rest @ ..] if rest.len() <= 1 => {
            let id = match rest.first() {
                Some(t) => match device(hub, t) {
                    Ok(id) => Some(id),
                    Err(x) => return Some(Err(x)),
                },
                None => None,
            };
            hub.clear_activity(id.as_deref()).map_err(e).map(|n| println!(">>> cleared {n} entr{}", if n == 1 { "y" } else { "ies" }))
        }
        ["activity", "add", kind, rest @ ..] => (|| {
            let mut detail = HashMap::new();
            let mut dev = None;
            for word in rest {
                match word.split_once('=') {
                    Some((k, v)) => {
                        detail.insert(k.to_string(), v.to_string());
                    }
                    None => dev = Some(device(hub, word)?),
                }
            }
            let entry = hub.add_activity(kind, dev.as_deref(), detail).map_err(e)?;
            println!(">>> activity #{} added", entry.id);
            Ok(())
        })(),
        ["activity", rest @ ..] if rest.len() <= 1 => (|| {
            let id = rest.first().map(|t| device(hub, t)).transpose()?;
            let list = hub.list_activity(id.as_deref(), c.num("--before")?, c.num("--limit")?.unwrap_or(30)).map_err(e)?;
            println!(">>> {} activity entr{}", list.len(), if list.len() == 1 { "y" } else { "ies" });
            for a in list {
                print_activity("   ", hub, &a);
            }
            Ok(())
        })(),

        // ---- SMS, the phone's side ----
        ["sms", "post", id, thread, address, dir, text @ ..] if !text.is_empty() => (|| {
            let direction = match *dir {
                "in" | "incoming" => SmsDirection::Incoming,
                "out" | "outgoing" => SmsDirection::Outgoing,
                _ => return Err("direction is in or out".to_string()),
            };
            let m = PostedSms {
                id: id.to_string(),
                thread: thread.to_string(),
                address: address.to_string(),
                contact_name: c.get("--contact").map(str::to_string),
                direction,
                body: text.join(" "),
                attachments: 0,
                kind: SmsKind::Sms,
                time: c.num("--time")?.unwrap_or(0),
                read: c.has("--read") || direction == SmsDirection::Outgoing,
                status: if direction == SmsDirection::Outgoing { SmsStatus::Sent } else { SmsStatus::Received },
                sim: c.num("--sim")?,
            };
            hub.sms_upsert(vec![m]).map_err(e)?;
            println!(">>> message '{id}' reported");
            Ok(())
        })(),
        ["sms", "import", count] => (|| {
            let count: u64 = count.parse().map_err(|_| "count: not a number".to_string())?;
            let threads: u64 = c.num("--threads")?.unwrap_or(20).max(1);
            let start = now().saturating_sub(count * 60_000);
            let all: Vec<PostedSms> = (0..count)
                .rev()
                .map(|i| PostedSms {
                    id: format!("imp{i}"),
                    thread: format!("t{}", i % threads),
                    address: format!("+1555{:07}", i % threads),
                    contact_name: Some(format!("Contact {}", i % threads)),
                    direction: if i % 3 == 0 { SmsDirection::Outgoing } else { SmsDirection::Incoming },
                    body: format!("Synthetic message {i}"),
                    attachments: 0,
                    kind: SmsKind::Sms,
                    time: start + i * 60_000,
                    read: true,
                    status: SmsStatus::Received,
                    sim: None,
                })
                .collect();
            for chunk in all.chunks(500) {
                hub.sms_upsert(chunk.to_vec()).map_err(e)?;
            }
            println!(">>> imported {count} synthetic message(s) in {threads} conversation(s)");
            Ok(())
        })(),
        ["sms", "remove", ids @ ..] if !ids.is_empty() => {
            hub.sms_removed(ids.iter().map(|s| s.to_string()).collect()).map_err(e).map(|_| println!(">>> removed"))
        }
        ["sms", "info"] => (|| {
            let sims = c
                .all("--sim")
                .iter()
                .map(|s| match s.split_once(':') {
                    Some((slot, label)) => slot.parse().map(|slot| SimInfo { slot, label: label.to_string() }).map_err(|_| format!("--sim {s}: slot:label")),
                    None => Err(format!("--sim {s}: slot:label")),
                })
                .collect::<Result<Vec<_>, _>>()?;
            hub.sms_set_info(c.get("--app").map(str::to_string), sims).map_err(e)?;
            println!(">>> set");
            Ok(())
        })(),
        ["sms", "result", request_id, verdict, rest @ ..] => {
            let ok = matches!(*verdict, "ok" | "sent");
            let (error, message_id) = if ok { (None, rest.first().map(|s| s.to_string())) } else { (Some(rest.join(" ")), None) };
            hub.sms_send_result(request_id, ok, error, message_id).await.map_err(e).map(|_| println!(">>> answered"))
        }
        ["sms", "auto", onoff] => parse_bool(onoff).map(|on| {
            SMS_AUTO.store(on, Ordering::SeqCst);
            println!(">>> send requests are {} answered", if on { "automatically" } else { "no longer" });
        }),

        // ---- SMS, any device ----
        ["sms", "threads", target] => (|| {
            let id = device(hub, target)?;
            let list = hub.list_sms_threads(&id, None, None, c.num("--limit")?.unwrap_or(20), c.get("--query")).map_err(e)?;
            println!(">>> {} conversation(s) of {}", list.len(), device_name(hub, &id));
            for t in list {
                println!(
                    "    {:<16} {:<24} {:>4} msg {:>3} unread  last: {} {:?}",
                    t.thread,
                    t.contact_name.clone().unwrap_or_else(|| t.addresses.join(", ")),
                    t.count,
                    t.unread,
                    name(t.last.direction),
                    t.last.body.chars().take(60).collect::<String>()
                );
            }
            Ok(())
        })(),
        ["sms", "list", target, thread] => (|| {
            let id = device(hub, target)?;
            let list = hub.list_sms(&id, thread, None, None, c.num("--limit")?.unwrap_or(20)).map_err(e)?;
            println!(">>> {} message(s)", list.len());
            for m in list.iter().rev() {
                print_sms("   ", m);
            }
            Ok(())
        })(),
        ["sms", "send", target, address, text @ ..] if !text.is_empty() => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                match hub.send_sms(&id, address, &text.join(" "), c.num("--sim").ok().flatten()).await {
                    Ok(r) => {
                        println!(">>> send request {} queued", r.request_id);
                        if one_shot {
                            wait_send(hub, &r.request_id).await
                        } else {
                            Ok(())
                        }
                    }
                    Err(x) => Err(e(x)),
                }
            }
            Err(x) => Err(x),
        },
        ["sms", "read", target, thread] => match device(hub, target) {
            Ok(id) => hub.sms_mark_read(&id, thread).await.map_err(e).map(|_| println!(">>> marked read")),
            Err(x) => Err(x),
        },
        ["phone-apps", target] => match device(hub, target) {
            Ok(id) => hub.get_phone_apps(&id).map_err(e).map(|a| println!(">>> {}", serde_json::to_string(&a).unwrap_or_default())),
            Err(x) => Err(x),
        },
        ["sms", "sims", target] => match device(hub, target) {
            Ok(id) => hub.list_sms_sims(&id).map_err(e).map(|s| println!(">>> {}", serde_json::to_string(&s).unwrap_or_default())),
            Err(x) => Err(x),
        },
        ["sms", "clear", rest @ ..] if rest.len() <= 1 => {
            let id = match rest.first().map(|t| device(hub, t)).transpose() {
                Ok(id) => id,
                Err(x) => return Some(Err(x)),
            };
            hub.clear_sms_history(id.as_deref()).map_err(e).map(|_| println!(">>> cleared"))
        }
        ["sms", "settings"] => (|| {
            let patch = SmsSettingsPatch { show_from_others: c.bool("--show-from-others")?, keep_days: c.num("--keep-days")? };
            let s = hub.update_sms_settings(patch).map_err(e)?;
            println!(">>> {}", serde_json::to_string(&s).unwrap_or_default());
            Ok(())
        })(),

        // ---- calls, the phone's side ----
        ["calls", "set", "none"] => hub.calls_set(vec![]).map_err(e).map(|_| println!(">>> no calls")),
        ["calls", "set", id, state, dir, rest @ ..] if rest.len() <= 1 => (|| {
            let state: CallState = parse_enum("call state", state)?;
            let direction = match *dir {
                "in" | "incoming" => CallDirection::Incoming,
                "out" | "outgoing" => CallDirection::Outgoing,
                _ => return Err("direction is in or out".to_string()),
            };
            let call = PostedCall {
                id: id.to_string(),
                state,
                direction,
                number: rest.first().map(|s| s.to_string()),
                contact_name: c.get("--contact").map(str::to_string),
                started_at: 0,
                connected_at: if state == CallState::Active { Some(now()) } else { None },
                sim: c.num("--sim")?,
                muted: None,
            };
            hub.calls_set(vec![call]).map_err(e)?;
            println!(">>> one call: '{id}' {}", name(state));
            Ok(())
        })(),
        ["calls", "info"] => hub.calls_set_info(c.get("--app").map(str::to_string)).map_err(e).map(|_| println!(">>> set")),
        ["calls", "log", id, kind, number] => (|| {
            let kind: CallKind = parse_enum("call kind", kind)?;
            let rec = PostedCallRecord {
                id: id.to_string(),
                number: Some(number.to_string()),
                contact_name: c.get("--contact").map(str::to_string),
                kind,
                time: c.num("--time")?.unwrap_or(0),
                duration_s: c.num("--duration")?.unwrap_or(0),
                sim: c.num("--sim")?,
            };
            hub.call_log_upsert(vec![rec]).map_err(e)?;
            println!(">>> call log entry '{id}' reported");
            Ok(())
        })(),
        ["calls", "result", request_id, verdict, rest @ ..] => {
            let ok = *verdict == "ok";
            hub.call_request_result(request_id, ok, if ok { None } else { Some(rest.join(" ")) }).await.map_err(e).map(|_| println!(">>> answered"))
        }
        ["calls", "auto", onoff] => parse_bool(onoff).map(|on| {
            CALLS_AUTO.store(on, Ordering::SeqCst);
            println!(">>> call requests are {} answered", if on { "automatically" } else { "no longer" });
        }),

        // ---- calls, any device ----
        ["calls", "list", rest @ ..] if rest.len() <= 1 => (|| {
            let id = rest.first().map(|t| device(hub, t)).transpose()?;
            let list = hub.list_calls(id.as_deref()).map_err(e)?;
            println!(">>> {} call(s) in progress", list.len());
            for call in list {
                print_call("   ", hub, &call);
            }
            Ok(())
        })(),
        ["calls", "action", target, call_id, action] => match (device(hub, target), parse_enum::<CallAction>("call action", action)) {
            (Ok(id), Ok(a)) => {
                wait_online(hub, &id, 10).await;
                hub.call_action(&id, call_id, a).await.map_err(e).map(|_| println!(">>> the phone confirmed"))
            }
            (Err(x), _) | (_, Err(x)) => Err(x),
        },
        ["calls", "dial", target, number] => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                hub.dial(&id, number, c.num("--sim").ok().flatten()).await.map_err(e).map(|_| println!(">>> the phone is dialling"))
            }
            Err(x) => Err(x),
        },
        ["calls", "history", target] => (|| {
            let id = device(hub, target)?;
            let list = hub.list_call_history(&id, None, None, c.num("--limit")?.unwrap_or(20), c.get("--query")).map_err(e)?;
            println!(">>> {} call(s) in the history of {}", list.len(), device_name(hub, &id));
            for r in list {
                println!("    {} {:<9} {:<16} {:<20} {} s", r.time, name(r.kind), opt(&r.number), opt(&r.contact_name), r.duration_s);
            }
            Ok(())
        })(),

        // ---- media, a source's side ----
        ["media", "set", "none"] => hub.media_set(vec![], None).map_err(e).map(|_| println!(">>> nothing plays")),
        ["media", "set", title @ ..] if !title.is_empty() => (|| {
            let state: MediaPlayback = parse_enum("playback state", c.get("--state").unwrap_or("playing"))?;
            let volume = match c.get("--volume") {
                Some(v) => {
                    let (l, m) = v.split_once('/').ok_or("--volume level/max")?;
                    Some(MediaVolume { level: l.parse().map_err(|_| "--volume level/max")?, max: m.parse().map_err(|_| "--volume level/max")?, muted: false })
                }
                None => None,
            };
            let s = PostedMediaSession {
                id: "cli".into(),
                app_id: "axihub.cli".into(),
                app_name: "AxiHub CLI".into(),
                title: title.join(" "),
                artist: c.get("--artist").unwrap_or("").into(),
                album: c.get("--album").unwrap_or("").into(),
                duration_ms: Some(180_000),
                position_ms: Some(0),
                position_at: now(),
                rate: 1.0,
                state,
                actions: vec![MediaAction::Play, MediaAction::Pause, MediaAction::Toggle, MediaAction::Next, MediaAction::Previous, MediaAction::Seek],
                // The picture's path is its key: the event printer answers the core's request with the file.
                art_key: c.get("--art").map(str::to_string),
            };
            hub.media_set(vec![s], volume).map_err(e)?;
            println!(">>> playing");
            Ok(())
        })(),

        // ---- media, any device ----
        ["media", "list"] => {
            let list = hub.list_media();
            println!(">>> {} source(s)", list.len());
            for m in list {
                print_media("   ", hub, &m);
            }
            Ok(())
        }
        ["media", "get", target] => match device(hub, target) {
            Ok(id) => hub.get_media(&id).map_err(e).map(|m| match m {
                Some(m) => print_media(">>>", hub, &m),
                None => println!(">>> nothing reported"),
            }),
            Err(x) => Err(x),
        },
        ["media", "cmd", target, session, action] => match (device(hub, target), parse_enum::<MediaAction>("media action", action)) {
            (Ok(id), Ok(a)) => {
                wait_online(hub, &id, 10).await;
                hub.media_command(&id, session, a, c.num("--position").ok().flatten()).await.map_err(e).map(|_| println!(">>> sent"))
            }
            (Err(x), _) | (_, Err(x)) => Err(x),
        },
        ["media", "volume", target, level] => match (device(hub, target), level.parse::<u32>()) {
            (Ok(id), Ok(l)) => {
                wait_online(hub, &id, 10).await;
                hub.set_media_volume(&id, l).await.map_err(e).map(|_| println!(">>> sent"))
            }
            (Err(x), _) => Err(x),
            (_, Err(_)) => Err("level: not a number".into()),
        },
        ["media", "art", hash] => {
            let mut r = hub.get_media_art(hash).map_err(e);
            if matches!(r, Ok(None)) {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                r = hub.get_media_art(hash).map_err(e);
            }
            r.map(|p| println!(">>> {}", p.unwrap_or_else(|| "not cached".into())))
        }
        ["storage", ..] | ["screen", ..] => return crate::view::execute(hub, c, one_shot).await,
        _ => return None,
    };
    Some(r)
}

/// Waits until a send request made here finishes (one-shot `sms send`).
async fn wait_send(hub: &Hub, request_id: &str) -> Result<(), String> {
    let mut rx = hub.subscribe();
    loop {
        match rx.recv().await {
            Ok(HubEvent::SmsSendChanged(r)) if r.request_id == request_id => match r.state {
                SmsSendState::Sent => return Ok(()),
                SmsSendState::Failed => return Err(r.error.unwrap_or_default()),
                _ => {}
            },
            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(x) => return Err(x.to_string()),
        }
    }
}

fn print_sms(prefix: &str, m: &SmsMessage) {
    println!(
        "{prefix} {} #{} {} {} {:<16} {:?}{}{}",
        m.time,
        m.seq,
        m.id,
        if m.direction == SmsDirection::Incoming { "<-" } else { "->" },
        m.contact_name.clone().unwrap_or_else(|| m.address.clone()),
        m.body,
        if m.read { "" } else { " (unread)" },
        if m.status == SmsStatus::Failed { " (failed)" } else { "" }
    );
}

fn print_call(prefix: &str, hub: &Hub, c: &CallInfo) {
    println!(
        "{prefix} {} '{}' {} {} {} {}{}",
        device_name(hub, &c.source),
        c.id,
        name(c.direction),
        name(c.state),
        opt(&c.number),
        opt(&c.contact_name),
        c.muted.map(|m| if m { " (muted)" } else { "" }).unwrap_or("")
    );
}

fn print_media(prefix: &str, hub: &Hub, m: &MediaState) {
    println!(
        "{prefix} {}: {} session(s){}",
        device_name(hub, &m.source),
        m.sessions.len(),
        m.volume.as_ref().map(|v| format!(", volume {}/{}{}", v.level, v.max, if v.muted { " muted" } else { "" })).unwrap_or_default()
    );
    for s in &m.sessions {
        println!(
            "{prefix}   '{}' {} {:?} by {:?} ({}){}",
            s.id,
            name(s.state),
            s.title,
            s.artist,
            s.app_name,
            s.art.as_ref().map(|a| format!(" art={}", &a[..12])).unwrap_or_default()
        );
    }
}

fn print_activity(prefix: &str, hub: &Hub, a: &ActivityEntry) {
    let mut detail: Vec<String> = a.detail.iter().map(|(k, v)| format!("{k}={v}")).collect();
    detail.sort();
    println!(
        "{prefix} #{} {} {:<18} {} {}",
        a.id,
        a.time,
        a.kind,
        a.device.as_deref().map(|d| device_name(hub, d)).unwrap_or_else(|| "-".into()),
        detail.join(" ")
    );
}

/// Prints a phase 3 event as a line (and answers what a fake phone answers automatically).
/// Returns false for other events.
pub fn print_event(hub: &Hub, ev: &HubEvent) -> bool {
    match ev {
        HubEvent::NetworkHealthChanged(h) => {
            println!(">>> NETWORK relay {} {}, discovery {}, announced {:?}", name(h.relay), opt(&h.relay_name), name(h.discovery), h.local_addresses)
        }
        HubEvent::ClipboardExchanged(_) => {} // printed as CLIPBOARD already
        HubEvent::RemoteNotificationAppsChanged(s) => println!(">>> NOTIFICATION APPS of {} changed", device_name(hub, &s.source)),
        HubEvent::ActivityAdded(a) => print_activity(">>> ACTIVITY", hub, a),
        HubEvent::SmsChanged(c) => {
            let tag = format!("{}{}", if c.is_new { "NEW" } else { "CHANGED" }, if c.present { " (present)" } else { "" });
            print_sms(&format!(">>> SMS {tag} from {}:", device_name(hub, &c.item.source)), &c.item);
        }
        HubEvent::SmsRemoved(r) => println!(">>> SMS REMOVED on {}: {}", device_name(hub, &r.source), r.ids.join(", ")),
        HubEvent::SmsHistoryChanged(s) => println!(">>> SMS HISTORY of {} changed", device_name(hub, &s.source)),
        HubEvent::SmsSendChanged(r) => println!(
            ">>> SMS SEND {} {}{}{}",
            r.request_id,
            name(r.state),
            r.error.as_ref().map(|e| format!(" ({e})")).unwrap_or_default(),
            r.message_id.as_ref().map(|m| format!(" as '{m}'")).unwrap_or_default()
        ),
        HubEvent::SmsSendRequested(r) => {
            println!(">>> SMS SEND REQUESTED by {}: {} to {} {:?} (answer: sms result {} ok|fail ...)", device_name(hub, &r.from), r.request_id, r.address, r.body, r.request_id);
            if SMS_AUTO.load(Ordering::SeqCst) {
                let (hub, r) = (hub.clone(), r.clone());
                tokio::spawn(async move {
                    let id = format!("{}o", r.request_id);
                    let sent = PostedSms {
                        id: id.clone(),
                        thread: r.address.clone(),
                        address: r.address.clone(),
                        contact_name: None,
                        direction: SmsDirection::Outgoing,
                        body: r.body.clone(),
                        attachments: 0,
                        kind: SmsKind::Sms,
                        time: 0,
                        read: true,
                        status: SmsStatus::Sent,
                        sim: r.sim,
                    };
                    let stored = hub.sms_upsert(vec![sent]);
                    let answer = hub.sms_send_result(&r.request_id, stored.is_ok(), stored.err().map(|x| x.to_string()), Some(id)).await;
                    println!(">>> answered {} automatically: {answer:?}", r.request_id);
                });
            }
        }
        HubEvent::SmsMarkReadRequested(r) => println!(">>> SMS MARK READ requested by {}: thread {}", device_name(hub, &r.from), r.thread),
        HubEvent::CallsChanged(c) => {
            println!(">>> CALLS on {}: {} call(s){}", device_name(hub, &c.source), c.calls.len(), if c.ring { " RING" } else { "" });
            for call in &c.calls {
                print_call("   ", hub, call);
            }
        }
        HubEvent::CallHistoryChanged(s) => println!(">>> CALL HISTORY of {} changed", device_name(hub, &s.source)),
        HubEvent::PhoneAppsChanged(s) => match hub.get_phone_apps(&s.source) {
            Ok(a) => println!(">>> PHONE APPS of {}: {}", device_name(hub, &s.source), serde_json::to_string(&a).unwrap_or_default()),
            Err(x) => println!(">>> PHONE APPS of {} changed ({x})", device_name(hub, &s.source)),
        },
        HubEvent::CallActionRequested(r) => {
            println!(">>> CALL ACTION requested by {}: {} on '{}' ({})", device_name(hub, &r.from), name(r.action), r.call_id, r.request_id);
            auto_answer_call(hub, &r.request_id);
        }
        HubEvent::DialRequested(r) => {
            println!(">>> DIAL requested by {}: {} ({})", device_name(hub, &r.from), r.number, r.request_id);
            auto_answer_call(hub, &r.request_id);
        }
        HubEvent::MediaChanged(m) => print_media(">>> MEDIA", hub, m),
        HubEvent::MediaArtRequested(r) => {
            // The CLI uses the picture's path as its key.
            match std::fs::read(&r.art_key) {
                Ok(bytes) => {
                    let res = hub.media_art(&r.art_key, bytes);
                    println!(">>> MEDIA ART requested for {}: {}", r.art_key, if res.is_ok() { "sent".to_string() } else { format!("{res:?}") });
                }
                Err(x) => println!(">>> MEDIA ART requested for {}: cannot read it ({x})", r.art_key),
            }
        }
        HubEvent::MediaCommandRequested(r) => println!(
            ">>> MEDIA COMMAND from {}: {} on '{}'{}",
            device_name(hub, &r.from),
            name(r.action),
            r.session_id,
            r.position_ms.map(|p| format!(" at {p} ms")).unwrap_or_default()
        ),
        HubEvent::MediaVolumeRequested(r) => println!(">>> MEDIA VOLUME from {}: {}", device_name(hub, &r.from), r.level),
        _ => return false,
    }
    true
}

fn auto_answer_call(hub: &Hub, request_id: &str) {
    if CALLS_AUTO.load(Ordering::SeqCst) {
        let (hub, id) = (hub.clone(), request_id.to_string());
        tokio::spawn(async move {
            let r = hub.call_request_result(&id, true, None).await;
            println!(">>> answered {id} automatically: {r:?}");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase2::split_line;

    #[test]
    fn phase3_words_and_flags_parse() {
        let c = Cmd::parse(&split_line(r#"sms post 1 t1 +15550100 in "hello there" --read --sim 1"#)).unwrap();
        assert_eq!(c.words, vec!["sms", "post", "1", "t1", "+15550100", "in", "hello there"]);
        assert!(c.has("--read"));
        assert_eq!(c.num::<u32>("--sim").unwrap(), Some(1));
        assert_eq!(parse_enum::<CallAction>("action", "hang_up").unwrap(), CallAction::HangUp);
        assert!(parse_enum::<CallAction>("action", "explode").is_err());
        assert_eq!(name(MediaPlayback::Buffering), "buffering");
    }
}
