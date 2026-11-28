//! Phase 2 commands (clipboard, notifications, files, links, ring) and how their events print.
//! The same executor serves one-shot commands (`axihub-cli clip set hello`) and lines typed in
//! `shell` mode.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use axihub_core::*;

/// Flags a phase 2 command takes; `true` means the flag takes a value.
pub const FLAGS: &[(&str, bool)] = &[
    ("--sensitive", false),
    ("--mime", true),
    ("--app-name", true),
    ("--action", true),
    ("--icon", true),
    ("--all", false),
    ("--query", true),
    ("--app", true),
    ("--limit", true),
    ("--before", true),
    ("--auto-send", true),
    ("--auto-apply", true),
    ("--max-image", true),
    ("--show-from-others", true),
    ("--history-days", true),
    ("--receive-dir", true),
    ("--auto-accept", true),
    ("--open-links", true),
    ("--no-wait", false),
];

/// Positional words and flags of one command.
#[derive(Default, Debug)]
pub struct Cmd {
    pub words: Vec<String>,
    pub flags: HashMap<String, Vec<String>>,
}

impl Cmd {
    pub fn parse(tokens: &[String]) -> Result<Cmd, String> {
        let mut c = Cmd::default();
        let mut it = tokens.iter();
        while let Some(t) = it.next() {
            if let Some((name, takes)) = FLAGS.iter().chain(crate::phase3::FLAGS).chain(crate::simulate::FLAGS).find(|(n, _)| n == t) {
                let v = if *takes { it.next().ok_or(format!("{name} needs a value"))?.clone() } else { String::new() };
                c.flags.entry(name.to_string()).or_default().push(v);
            } else if t.starts_with("--") {
                return Err(format!("unknown option {t}"));
            } else {
                c.words.push(t.clone());
            }
        }
        Ok(c)
    }

    pub fn has(&self, f: &str) -> bool {
        self.flags.contains_key(f)
    }

    pub fn get(&self, f: &str) -> Option<&str> {
        self.flags.get(f).and_then(|v| v.last()).map(String::as_str)
    }

    pub fn all(&self, f: &str) -> Vec<String> {
        self.flags.get(f).cloned().unwrap_or_default()
    }

    pub fn bool(&self, f: &str) -> Result<Option<bool>, String> {
        self.get(f).map(parse_bool).transpose()
    }

    pub fn num<T: std::str::FromStr>(&self, f: &str) -> Result<Option<T>, String> {
        self.get(f).map(|v| v.parse::<T>().map_err(|_| format!("{f}: not a number: {v}"))).transpose()
    }
}

pub fn parse_bool(s: &str) -> Result<bool, String> {
    match s {
        "true" | "on" | "yes" | "1" => Ok(true),
        "false" | "off" | "no" | "0" => Ok(false),
        _ => Err(format!("not a yes/no value: {s}")),
    }
}

/// Splits a shell line into words; double quotes group words (`clip set "hello world"`).
pub fn split_line(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if quoted && chars.peek() == Some(&'"') => cur.push(chars.next().unwrap_or('"')),
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

fn matches(target: &str, id: &str, name: &str) -> bool {
    name == target || id == target || (target.len() >= 6 && id.starts_with(target))
}

/// A paired device by name, ID or ID prefix; `self` is this device.
pub fn device(hub: &Hub, target: &str) -> Result<String, String> {
    if target == "self" || target == "me" {
        return Ok(hub.get_self().id);
    }
    hub.list_paired()
        .into_iter()
        .find(|d| matches(target, &d.id, &d.name))
        .map(|d| d.id)
        .ok_or_else(|| format!("'{target}' is not paired"))
}

pub fn device_name(hub: &Hub, id: &str) -> String {
    if id == hub.get_self().id {
        return "this device".into();
    }
    hub.list_paired().into_iter().find(|d| d.id == id).map(|d| format!("'{}'", d.name)).unwrap_or_else(|| id[..10.min(id.len())].to_string())
}

/// Waits (up to `secs`) for a paired device to be online, so commands that need it work.
pub async fn wait_online(hub: &Hub, id: &str, secs: u64) {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if id == hub.get_self().id || hub.list_paired().iter().any(|d| d.id == id && d.state == ConnectionState::Online) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn e(err: CoreError) -> String {
    format!("{err} ({})", serde_json::to_value(&err).ok().and_then(|v| v["kind"].as_str().map(str::to_string)).unwrap_or_default())
}

/// Runs a phase 2 command. `None` if the words are not a phase 2 command. `one_shot`: the
/// process exits afterwards, so wait for the effect (a sent clipboard, a finished transfer).
pub async fn execute(hub: &Hub, c: &Cmd, one_shot: bool) -> Option<Result<(), String>> {
    let w: Vec<&str> = c.words.iter().map(String::as_str).collect();
    let r = match w.as_slice() {
        // ---- clipboard ----
        ["clip", "set", rest @ ..] if !rest.is_empty() => clip_set(hub, ClipboardKind::Text, &rest.join(" "), c, one_shot).await,
        ["clip", "image", path] => clip_set(hub, ClipboardKind::Image, path, c, one_shot).await,
        ["clip", "send"] => hub.send_clipboard(None).await.map_err(e).map(|_| println!(">>> clipboard sent")),
        ["clip", "send", target] => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                hub.send_clipboard(Some(&id)).await.map_err(e).map(|_| println!(">>> clipboard sent"))
            }
            Err(x) => Err(x),
        },
        ["clip", "last"] => {
            match hub.get_last_clipboard() {
                Some(cl) => print_clip("last", &cl),
                None => println!(">>> no clipboard content synced yet"),
            }
            Ok(())
        }
        ["clip", "settings"] => (|| {
            let patch = ClipboardSettingsPatch {
                auto_send: c.bool("--auto-send")?,
                auto_apply: c.bool("--auto-apply")?,
                max_image_bytes: c.num("--max-image")?,
            };
            let s = hub.update_clipboard_settings(patch).map_err(e)?;
            println!(">>> {}", serde_json::to_string(&s).unwrap_or_default());
            Ok(())
        })(),

        // ---- notifications, source side ----
        ["notify", "post", key, app, title, text] => (|| {
            let actions = c
                .all("--action")
                .iter()
                .map(|a| {
                    let p: Vec<&str> = a.splitn(3, ':').collect();
                    NotificationAction {
                        id: p[0].to_string(),
                        label: p.get(1).unwrap_or(&p[0]).to_string(),
                        input: p.get(2).is_some_and(|x| *x == "input"),
                    }
                })
                .collect();
            let icon_png = match c.get("--icon") {
                Some(p) => Some(std::fs::read(p).map_err(|x| format!("{p}: {x}"))?),
                None => None,
            };
            hub.notification_posted(PostedNotification {
                key: key.to_string(),
                app_id: app.to_string(),
                app_name: c.get("--app-name").unwrap_or(app).to_string(),
                title: title.to_string(),
                text: text.to_string(),
                time: 0,
                actions,
                icon_png,
            })
            .map_err(e)?;
            println!(">>> posted '{key}'");
            Ok(())
        })(),
        ["notify", "remove", key] => hub.notification_removed(key).map_err(e).map(|_| println!(">>> removed '{key}'")),
        ["notify", "apps"] => hub.list_notification_apps().map_err(e).map(|apps| {
            println!(">>> {} app(s)", apps.len());
            for a in apps {
                println!("    {:<40} {:<24} {:<10} last seen {:?}", a.app_id, a.app_name, a.mode.as_str(), a.last_seen);
            }
        }),
        ["notify", "mode", app, mode] => match NotificationAppMode::parse(mode) {
            Some(m) => hub.set_notification_app_mode(app, m).map_err(e).map(|_| println!(">>> '{app}' is now {mode}")),
            None => Err("mode is sync, no_history or off".into()),
        },

        // ---- notifications, sink side ----
        ["notify", "list", target] => (|| {
            let id = device(hub, target)?;
            let state = if c.has("--all") { NotificationListState::All } else { NotificationListState::Active };
            let items = hub
                .list_notifications(&id, state, c.num("--before")?, c.num("--limit")?.unwrap_or(50), c.get("--query"), c.get("--app"))
                .map_err(e)?;
            println!(">>> {} notification(s) of {}", items.len(), device_name(hub, &id));
            for i in items {
                print_item("   ", &i);
            }
            Ok(())
        })(),
        ["notify", "action", target, key, action, rest @ ..] => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                let text = if rest.is_empty() { None } else { Some(rest.join(" ")) };
                hub.notification_action(&id, key, action, text).await.map_err(e).map(|_| println!(">>> action sent"))
            }
            Err(x) => Err(x),
        },
        ["notify", "dismiss", target, key] => match device(hub, target) {
            Ok(id) => {
                if one_shot {
                    wait_online(hub, &id, 5).await;
                }
                let r = hub.notification_dismiss(&id, key).await.map_err(e).map(|_| println!(">>> dismissed '{key}'"));
                if one_shot {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                r
            }
            Err(x) => Err(x),
        },
        ["notify", "history-apps", target] => match device(hub, target) {
            Ok(id) => hub.list_notification_history_apps(&id).map_err(e).map(|apps| {
                println!(">>> {} app(s) in the stored history of {}", apps.len(), device_name(hub, &id));
                for a in apps {
                    println!("    {:<40} {:<24} {}", a.app_id, a.app_name, a.count);
                }
            }),
            Err(x) => Err(x),
        },
        ["notify", "silent", target, onoff] => match (device(hub, target), parse_bool(onoff)) {
            (Ok(id), Ok(on)) => {
                let mut list = hub.get_notification_settings().silent_devices;
                list.retain(|d| *d != id);
                if on {
                    list.push(id);
                }
                hub.update_notification_settings(NotificationSettingsPatch { silent_devices: Some(list), ..Default::default() })
                    .map_err(e)
                    .map(|s| println!(">>> {}", serde_json::to_string(&s).unwrap_or_default()))
            }
            (Err(x), _) | (_, Err(x)) => Err(x),
        },
        ["notify", "clear"] => hub.clear_notification_history(None).map_err(e).map(|_| println!(">>> history cleared")),
        ["notify", "clear", target] => match device(hub, target) {
            Ok(id) => hub.clear_notification_history(Some(&id)).map_err(e).map(|_| println!(">>> history cleared")),
            Err(x) => Err(x),
        },
        ["notify", "icon", hash] => {
            let mut r = hub.get_notification_icon(hash).map_err(e);
            if matches!(r, Ok(None)) {
                // A fetch may have started.
                tokio::time::sleep(Duration::from_secs(2)).await;
                r = hub.get_notification_icon(hash).map_err(e);
            }
            r.map(|p| println!(">>> {}", p.unwrap_or_else(|| "not cached (no connected device has it)".into())))
        }
        ["notify", "settings"] => (|| {
            let patch = NotificationSettingsPatch {
                show_from_others: c.bool("--show-from-others")?,
                history_days: c.num("--history-days")?,
                silent_devices: None,
                allow_remote_app_modes: c.bool("--allow-remote-modes")?,
            };
            let s = hub.update_notification_settings(patch).map_err(e)?;
            println!(">>> {}", serde_json::to_string(&s).unwrap_or_default());
            Ok(())
        })(),

        // ---- files and links ----
        ["send", target, paths @ ..] if !paths.is_empty() => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
                match hub.send_files(&id, &paths).await {
                    Ok(t) => {
                        println!(">>> transfer {} offered: {} file(s), {} bytes", t.id, t.items.len(), t.bytes_total);
                        if one_shot && !c.has("--no-wait") { wait_transfer(hub, &t.id).await } else { Ok(()) }
                    }
                    Err(x) => Err(e(x)),
                }
            }
            Err(x) => Err(x),
        },
        ["transfers", "clear"] => {
            println!(">>> forgot {} finished transfer(s)", hub.clear_finished_transfers());
            Ok(())
        }
        ["transfers"] => {
            let list = hub.list_transfers();
            println!(">>> {} transfer(s)", list.len());
            for t in list {
                print_transfer("   ", &t);
            }
            Ok(())
        }
        ["transfer", verb, id] => {
            let r = match *verb {
                "accept" => hub.accept_transfer(id).await,
                "decline" => hub.decline_transfer(id).await,
                "cancel" => hub.cancel_transfer(id).await,
                _ => return Some(Err("transfer accept|decline|cancel <id>".into())),
            };
            match r {
                Ok(()) if *verb == "accept" && one_shot => wait_transfer(hub, id).await,
                Ok(()) => {
                    println!(">>> {verb}ed {id}");
                    Ok(())
                }
                Err(x) => Err(e(x)),
            }
        }
        ["files", "settings"] => (|| {
            let patch = FileSettingsPatch {
                receive_dir: c.get("--receive-dir").map(str::to_string),
                auto_accept: c.bool("--auto-accept")?,
                open_links: c.bool("--open-links")?,
            };
            let s = hub.update_file_settings(patch).map_err(e)?;
            println!(">>> {}", serde_json::to_string(&s).unwrap_or_default());
            Ok(())
        })(),
        ["link", target, rest @ ..] if !rest.is_empty() => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                hub.send_link(&id, &rest.join(" ")).await.map_err(e).map(|_| println!(">>> sent"))
            }
            Err(x) => Err(x),
        },

        // ---- ring ----
        ["ring", target] | ["ring", target, "start"] if *target != "ended" => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                hub.ring(&id).await.map_err(e).map(|_| println!(">>> ringing {}", device_name(hub, &id)))
            }
            Err(x) => Err(x),
        },
        ["ring", target, "stop"] => match device(hub, target) {
            Ok(id) => {
                wait_online(hub, &id, 10).await;
                hub.stop_ring(&id).await.map_err(e).map(|_| println!(">>> stopped"))
            }
            Err(x) => Err(x),
        },
        ["ring", "ended"] => hub.ring_ended(None).await.map_err(e).map(|_| println!(">>> told the requesting devices")),
        _ => return None,
    };
    Some(r)
}

async fn clip_set(hub: &Hub, kind: ClipboardKind, value: &str, c: &Cmd, one_shot: bool) -> Result<(), String> {
    let content = match kind {
        ClipboardKind::Text => ClipboardContent {
            kind,
            mime: "text/plain".into(),
            text: Some(value.to_string()),
            data_path: None,
            size: 0,
            origin: String::new(),
            time: 0,
        },
        ClipboardKind::Image => ClipboardContent {
            kind,
            mime: c.get("--mime").unwrap_or("image/png").to_string(),
            text: None,
            data_path: Some(value.to_string()),
            size: 0,
            origin: String::new(),
            time: 0,
        },
    };
    if one_shot {
        // Give the connections a moment so the change goes out.
        let end = Instant::now() + Duration::from_secs(8);
        while Instant::now() < end && !hub.list_paired().iter().any(|d| d.state == ConnectionState::Online) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    hub.clipboard_local_changed(Some(content), c.has("--sensitive")).map_err(e)?;
    println!(">>> local clipboard set{}", if c.has("--sensitive") { " (sensitive: not sent)" } else { "" });
    if one_shot {
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    Ok(())
}

async fn wait_transfer(hub: &Hub, id: &str) -> Result<(), String> {
    let mut rx = hub.subscribe();
    loop {
        if let Some(t) = hub.list_transfers().into_iter().find(|t| t.id == id)
            && t.state.is_final()
        {
            return if t.state == TransferState::Done { Ok(()) } else { Err(format!("transfer {:?}: {}", t.state, t.error.unwrap_or_default())) };
        }
        let _ = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await;
    }
}

pub fn print_clip(what: &str, c: &ClipboardContent) {
    match c.kind {
        ClipboardKind::Text => {
            let t = c.text.clone().unwrap_or_default();
            let short: String = t.chars().take(200).collect();
            println!(">>> CLIPBOARD {what}: text, {} bytes, from {}: {:?}{}", c.size, &c.origin[..10.min(c.origin.len())], short, if t.len() > short.len() { " ..." } else { "" });
        }
        ClipboardKind::Image => println!(
            ">>> CLIPBOARD {what}: image {} {} bytes, from {}: {}",
            c.mime,
            c.size,
            &c.origin[..10.min(c.origin.len())],
            c.data_path.clone().unwrap_or_default()
        ),
    }
}

pub fn print_item(prefix: &str, i: &NotificationItem) {
    println!(
        "{prefix} #{} [{}] {} '{}' {:?}: {:?}{}{}{}",
        i.seq,
        if i.state == NotificationState::Active { "active" } else { "dismissed" },
        i.app_name,
        i.key,
        i.title,
        i.text,
        if i.actions.is_empty() {
            String::new()
        } else {
            format!(" actions=[{}]", i.actions.iter().map(|a| if a.input { format!("{}(input)", a.id) } else { a.id.clone() }).collect::<Vec<_>>().join(","))
        },
        i.icon.as_ref().map(|h| format!(" icon={}", &h[..12])).unwrap_or_default(),
        i.dismissed_at.map(|t| format!(" dismissed_at={t}")).unwrap_or_default()
    );
}

pub fn print_transfer(prefix: &str, t: &Transfer) {
    println!(
        "{prefix} {} {:?} {:?} {}: {}/{} bytes, {} file(s){}{}",
        t.id,
        t.direction,
        t.state,
        &t.peer[..10],
        t.bytes_done,
        t.bytes_total,
        t.items.len(),
        t.error.as_ref().map(|e| format!(" ({e})")).unwrap_or_default(),
        if t.saved_paths.is_empty() { String::new() } else { format!(" saved: {}", t.saved_paths.join(", ")) }
    );
}

/// Prints a phase 2 event as a line. Returns false for other events.
pub fn print_event(hub: &Hub, ev: &HubEvent) -> bool {
    match ev {
        HubEvent::ClipboardReceived(r) => {
            print_clip(&format!("from {}{}", device_name(hub, &r.from), if r.apply { " (apply)" } else { "" }), &r.content);
        }
        HubEvent::NotificationChanged(c) => {
            let tag = format!(
                "{}{}{}",
                if c.backfill { "BACKFILL" } else if c.is_new { "NEW" } else { "CHANGED" },
                if c.present { " (present)" } else { "" },
                if c.stored { "" } else { " (not stored)" }
            );
            print_item(&format!(">>> NOTIFICATION {tag} from {}:", device_name(hub, &c.item.source)), &c.item);
        }
        HubEvent::NotificationHistoryChanged(s) => println!(">>> NOTIFICATION HISTORY of {} changed", device_name(hub, &s.source)),
        HubEvent::NotificationActionRequested(a) => println!(
            ">>> NOTIFICATION ACTION requested by {}: '{}' action '{}' text {:?}",
            device_name(hub, &a.from),
            a.key,
            a.action_id,
            a.text
        ),
        HubEvent::NotificationDismissRequested(d) => {
            println!(">>> NOTIFICATION DISMISS requested by {}: '{}'", device_name(hub, &d.from), d.key)
        }
        HubEvent::TransferChanged(t) => print_transfer(">>> TRANSFER", t),
        HubEvent::LinkReceived(l) => println!(">>> LINK from {}: {}", device_name(hub, &l.from), l.text),
        HubEvent::RingRequested(r) => println!(">>> RING requested by {} (stop it there, or with 'ring <device> stop')", device_name(hub, &r.from)),
        HubEvent::RingStopped(r) => println!(">>> RING stopped by {}", device_name(hub, &r.from)),
        HubEvent::RingStateChanged(r) => {
            println!(">>> RING STATE of {}: {}", device_name(hub, &r.device_id), if r.ringing { "ringing" } else { "not ringing" })
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_split_with_quotes() {
        assert_eq!(split_line(r#"clip set "hello world" --sensitive"#), vec!["clip", "set", "hello world", "--sensitive"]);
        assert_eq!(split_line(r#"link phone "say \"hi\"""#), vec!["link", "phone", r#"say "hi""#]);
        assert_eq!(split_line(r#"notify post k app "" text"#), vec!["notify", "post", "k", "app", "", "text"]);
        assert!(split_line("   ").is_empty());
    }

    #[test]
    fn flags_parse() {
        let c = Cmd::parse(&split_line("notify post k app t x --action reply:Reply:input --action read --app-name Chat")).unwrap();
        assert_eq!(c.words, vec!["notify", "post", "k", "app", "t", "x"]);
        assert_eq!(c.all("--action"), vec!["reply:Reply:input", "read"]);
        assert_eq!(c.get("--app-name"), Some("Chat"));
        assert!(Cmd::parse(&split_line("x --bogus")).is_err());
        assert!(Cmd::parse(&split_line("x --limit")).is_err());
    }
}
