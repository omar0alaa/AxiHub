//! `axihub-cli`: drives the AxiHub core through its public async API. It is the reference
//! client for shells and a tool for testing against real devices.
//!
//! ```text
//! axihub-cli [options] <command>
//!
//! options:
//!   --data-dir DIR       default: %APPDATA%\AxiHub-cli (Windows), ~/.local/share/axihub-cli
//!   --name NAME          device name on first run
//!   --type TYPE          desktop (default), laptop, phone, tablet
//!   --port P             fixed UDP port (default: the last one, else random)
//!   --local-only BOOL    set local-network-only mode (saved) before starting
//!   --log LEVEL          debug, info (default), warn, error
//!   --iroh-log FILTER    tracing filter for iroh's messages (default "warn")
//!   --json               print events as JSON lines, exactly as the core emits them
//!   --yes                answer every pairing question with yes (testing only)
//!   --notif-source       act as a notification source (enables `notify post/remove`)
//!   --sms-source, --calls-source, --media-source, --phone (all four), --model NAME
//!   --mdns-service NAME  private mDNS service name (testing; real devices use axihub0)
//!
//! commands:
//!   id                         this device's identity, settings and addresses
//!   run [--secs N] [--open]    run the hub and print events; --open accepts pairing requests
//!   nearby [--secs N]          list devices on the local network (default 8 s)
//!   discovery [--secs N]       run N s (default 20), then print local discovery's counters
//!   paired [--secs N]          list paired devices after N s of connecting (default 5)
//!   pair <device>              pair by confirmation code with a nearby device
//!   offer [--secs N]           print a pairing token and wait for a device to use it
//!   accept <token>             pair using another device's token
//!   ping <device> [--count N]  round trip to a paired device
//!   unpair <device>            unpair and tell the device
//!   cap <device> <capability> on|off
//!   set [--set-name X] [--start-at-login BOOL]   (use --local-only BOOL for that setting)
//!   logs                       export the log and print the file's path
//!   shell                      run the hub and read commands from stdin (all commands below,
//!                              plus paired, nearby, ping, cap, pair, confirm <session> y|n, quit)
//!   ... phase 2 and 3 commands: see usage.txt (clip, notify, send, transfers, transfer, files,
//!   link, ring; health, activity, sms, calls, media)
//! ```
//! `<device>` is a name, a full ID or an ID prefix of at least 6 characters.

use std::{
    process::ExitCode,
    time::{Duration, Instant},
};

mod phase2;
mod h264;
mod phase3;
mod simulate;
mod view;

use axihub_core::*;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::{broadcast, mpsc},
};

struct Opts {
    data_dir: String,
    name: String,
    device_type: DeviceType,
    port: u16,
    local_only: Option<bool>,
    log: LogLevel,
    iroh_log: String,
    json: bool,
    yes: bool,
    secs: Option<u64>,
    count: u32,
    open: bool,
    set_name: Option<String>,
    set_start_at_login: Option<bool>,
    notif_source: bool,
    sms_source: bool,
    calls_source: bool,
    media_source: bool,
    model: String,
    screen_sink: bool,
    screen_source: bool,
    mdns_service: Option<String>,
    args: Vec<String>,
}

fn usage() -> ! {
    eprintln!("{}", include_str!("usage.txt"));
    std::process::exit(2)
}

fn parse_bool(s: &str) -> bool {
    match s {
        "true" | "on" | "yes" | "1" => true,
        "false" | "off" | "no" | "0" => false,
        _ => usage(),
    }
}

fn default_data_dir() -> String {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return format!("{appdata}\\AxiHub-cli");
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        return format!("{xdg}/axihub-cli");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    format!("{home}/.local/share/axihub-cli")
}

fn parse_args() -> Opts {
    let mut o = Opts {
        data_dir: default_data_dir(),
        name: String::new(),
        device_type: DeviceType::Desktop,
        port: 0,
        local_only: None,
        log: LogLevel::Info,
        iroh_log: String::new(),
        json: false,
        yes: false,
        secs: None,
        count: 3,
        open: false,
        set_name: None,
        set_start_at_login: None,
        notif_source: false,
        sms_source: false,
        calls_source: false,
        media_source: false,
        model: String::new(),
        screen_sink: false,
        screen_source: false,
        mdns_service: None,
        args: vec![],
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut val = || it.next().unwrap_or_else(|| usage());
        match a.as_str() {
            "--data-dir" => o.data_dir = val(),
            "--name" => o.name = val(),
            "--type" => o.device_type = DeviceType::parse(&val()).unwrap_or_else(|| usage()),
            "--port" => o.port = val().parse().unwrap_or_else(|_| usage()),
            "--local-only" => o.local_only = Some(parse_bool(&val())),
            "--log" => {
                o.log = match val().as_str() {
                    "debug" => LogLevel::Debug,
                    "info" => LogLevel::Info,
                    "warn" => LogLevel::Warn,
                    "error" => LogLevel::Error,
                    _ => usage(),
                }
            }
            "--iroh-log" => o.iroh_log = val(),
            "--json" => o.json = true,
            "--yes" => o.yes = true,
            "--secs" => o.secs = Some(val().parse().unwrap_or_else(|_| usage())),
            "--count" => o.count = val().parse().unwrap_or_else(|_| usage()),
            "--open" => o.open = true,
            "--set-name" => o.set_name = Some(val()),
            "--notif-source" => o.notif_source = true,
            "--screen-sink" => o.screen_sink = true,
            "--screen-source" => o.screen_source = true,
            "--sms-source" => o.sms_source = true,
            "--calls-source" => o.calls_source = true,
            "--media-source" => o.media_source = true,
            "--phone" => {
                o.notif_source = true;
                o.sms_source = true;
                o.calls_source = true;
                o.media_source = true;
            }
            "--model" => o.model = val(),
            "--mdns-service" => o.mdns_service = Some(val()),
            "-h" | "--help" => usage(),
            // Options of the phase 2 commands, parsed with the command (phase2::Cmd).
            _ if phase2::FLAGS.iter().chain(phase3::FLAGS).chain(simulate::FLAGS).any(|(f, _)| *f == a) => {
                let takes = phase2::FLAGS.iter().chain(phase3::FLAGS).chain(simulate::FLAGS).any(|(f, v)| *f == a && *v);
                if takes {
                    let v = val();
                    o.args.push(a);
                    o.args.push(v);
                } else {
                    o.args.push(a);
                }
            }
            _ if a.starts_with("--") => usage(),
            _ => o.args.push(a),
        }
    }
    if o.args.is_empty() {
        usage();
    }
    o
}

#[tokio::main]
async fn main() -> ExitCode {
    let o = parse_args();
    // `simulate h264 <file>`: a test stream for an independent decoder, without a hub.
    if let [s, h, file] = o.args.iter().map(String::as_str).collect::<Vec<_>>().as_slice()
        && *s == "simulate"
        && *h == "h264"
    {
        return match simulate::write_test_stream(std::path::Path::new(file), 90) {
            Ok(()) => {
                println!(">>> wrote 90 frames ({}x{}, 6 s at 15 fps) to {file}", simulate::SCREEN_W, simulate::SCREEN_H);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let mut cfg = HubConfig::new(o.data_dir.clone(), o.device_type);
    cfg.default_device_name = o.name.clone();
    cfg.app_version = format!("cli {}", env!("CARGO_PKG_VERSION"));
    cfg.port = o.port;
    cfg.log_level = o.log;
    cfg.iroh_log_filter = o.iroh_log.clone();
    cfg.notification_source = o.notif_source;
    cfg.sms_source = o.sms_source;
    cfg.calls_source = o.calls_source;
    cfg.media_source = o.media_source;
    cfg.model = o.model.clone();
    cfg.screen_sink = o.screen_sink;
    cfg.screen_source = o.screen_source;
    // `simulate phone|tablet`: the roles, model and status of a simulated device.
    let sim = match o.args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["simulate", kind, ..] => match simulate::Kind::parse(kind) {
            Some(k) => Some(simulate::prepare(k, &mut cfg)),
            None => usage(),
        },
        _ => None,
    };
    let options = StartOptions {
        settings: o.local_only.map(|v| SettingsPatch { local_network_only: Some(v), ..Default::default() }),
        mdns_service: o.mdns_service.clone(),
        status_provider: sim.as_ref().map(|s| s.status.clone()),
        ..Default::default()
    };
    let hub = match Hub::start(cfg, options).await {
        Ok(h) => h,
        Err(e) => {
            eprintln!("start failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    let rx = hub.subscribe();
    if !o.json {
        // What happened during start, before this subscription existed.
        for e in hub.recent_logs(200) {
            println!("{}", format_log_line(&e));
        }
    }
    let shell = o.args.first().is_some_and(|a| a == "shell" || a == "simulate");
    let printer = tokio::spawn(print_events(hub.clone(), rx, o.json, o.yes, shell));
    let result = match sim {
        Some(prep) => match phase2::Cmd::parse(&o.args) {
            Ok(cmd) => simulate::run(&hub, prep, &cmd, &o.data_dir).await,
            Err(e) => Err(e),
        },
        None => run(&hub, &o).await,
    };
    let code = match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    };
    hub.shutdown().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    printer.abort();
    code
}

async fn run(hub: &Hub, o: &Opts) -> Result<(), String> {
    let args: Vec<&str> = o.args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["id"] => {
            let me = hub.get_self();
            let s = hub.get_settings();
            println!("id            {}", me.id);
            println!("name          {}", me.name);
            println!("type          {} ({}, app {})", me.device_type.as_str(), me.platform.as_str(), me.app_version);
            println!("data dir      {}", hub.data_dir().display());
            println!("settings      local_network_only={} start_at_login={}", s.local_network_only, s.start_at_login);
            println!("endpoint      {} (the LAN advertisement is filtered; see the [mdns] line)", hub.local_addrs().join(" "));
            println!("model         {}", me.model.as_deref().unwrap_or("(none)"));
            println!("core          {}", core_version());
            Ok(())
        }
        ["run"] => {
            hub.set_pairing_open(o.open);
            println!(">>> running as '{}' {}; pairing {}. Ctrl-C to stop.", hub.get_self().name, hub.get_self().id, if o.open { "open" } else { "closed" });
            wait(o.secs.unwrap_or(u64::MAX / 2)).await;
            Ok(())
        }
        ["nearby"] => {
            tokio::time::sleep(Duration::from_secs(o.secs.unwrap_or(8))).await;
            let list = hub.list_nearby();
            println!(">>> {} nearby device(s)", list.len());
            for d in list {
                println!("    '{}' ({}) {} paired={}", d.name, d.device_type.as_str(), d.id, d.paired);
            }
            Ok(())
        }
        ["discovery"] => {
            tokio::time::sleep(Duration::from_secs(o.secs.unwrap_or(20))).await;
            let st = hub.discovery_status().ok_or("discovery is not running")?;
            let s = &st.stats;
            println!(">>> discovery #{} on {:?} ({})", st.generation, st.interfaces, st.reason);
            println!(
                "    sent      {} queries, {} answers ({} forced by the floor, {} held back), {} failed, {} timed out",
                s.queries_sent, s.responses_sent, s.forced_responses, s.suppressed_responses, s.send_failures, s.send_timeouts
            );
            println!("    last sent {:?} ago; last error {:?}", s.since_last_sent, s.last_error);
            println!(
                "    heard     {} queries, {} answers from others, {} own answers back; swarm {}",
                s.queries_received, s.responses_received, s.own_responses_heard, s.swarm_size
            );
            println!("    interface reads {}; stopped {:?}", st.interface_reads, s.stopped);
            for d in hub.list_nearby() {
                println!("    nearby '{}' ({}) {} paired={}", d.name, d.device_type.as_str(), d.id, d.paired);
            }
            Ok(())
        }
        ["paired"] => {
            tokio::time::sleep(Duration::from_secs(o.secs.unwrap_or(5))).await;
            print_paired(&hub.list_paired());
            Ok(())
        }
        ["pair", target] => {
            let id = wait_nearby(hub, target, 30).await.ok_or(format!("'{target}' was not found on the local network within 30 s"))?;
            let s = hub.pair_with_nearby(&id).await.map_err(|e| e.to_string())?;
            finish_pairing(hub, &s.session_id).await
        }
        ["offer"] => {
            let offer = hub.create_pairing_offer().map_err(|e| e.to_string())?;
            println!(">>> TOKEN {}", offer.token);
            println!(">>> valid until {} (Unix ms); waiting for a device to use it", offer.expires_at);
            let mut rx = hub.subscribe();
            let end = Instant::now() + Duration::from_secs(o.secs.unwrap_or(130));
            while Instant::now() < end {
                match tokio::time::timeout(Duration::from_secs(1), rx.recv()).await {
                    Ok(Ok(HubEvent::PairingChanged(s))) if s.direction == PairingDirection::Incoming && s.stage.is_final() => {
                        hub.cancel_pairing_offer();
                        if s.stage != PairingStage::Paired {
                            return Err(format!("pairing ended: {:?}", s.stage));
                        }
                        // Stay a moment so the automatic connection and hello can happen.
                        wait_online(hub, &s.peer.id, 5).await;
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        print_paired(&hub.list_paired());
                        return Ok(());
                    }
                    _ => {}
                }
            }
            hub.cancel_pairing_offer();
            Err("nobody used the token".into())
        }
        ["accept", token] => {
            let s = hub.accept_pairing_token(token).await.map_err(|e| e.to_string())?;
            finish_pairing(hub, &s.session_id).await
        }
        ["ping", target] => {
            let id = find_paired(hub, target)?;
            wait_online(hub, &id, 8).await;
            let mut failed = 0;
            for i in 0..o.count {
                match hub.ping(&id).await {
                    Ok(p) => println!(">>> ping {}: {:.1} ms {:?}", i + 1, p.rtt_ms, p.path),
                    Err(e) => {
                        failed += 1;
                        println!(">>> ping {}: FAILED: {e}", i + 1);
                    }
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            if failed == 0 { Ok(()) } else { Err(format!("{failed} of {} pings failed", o.count)) }
        }
        ["unpair", target] => {
            let id = find_paired(hub, target)?;
            wait_online(hub, &id, 5).await;
            hub.unpair(&id).await.map_err(|e| e.to_string())?;
            println!(">>> unpaired {id}");
            tokio::time::sleep(Duration::from_secs(2)).await; // let pair.revoke go out
            Ok(())
        }
        ["cap", target, cap, onoff] => {
            let id = find_paired(hub, target)?;
            hub.set_capability_enabled(&id, cap, parse_bool(onoff)).map_err(|e| e.to_string())?;
            print_paired(&hub.list_paired());
            Ok(())
        }
        ["set"] => {
            let patch = SettingsPatch {
                device_name: o.set_name.clone(),
                start_at_login: o.set_start_at_login,
                local_network_only: None, // --local-only was applied before start
            };
            let s = hub.update_settings(patch).await.map_err(|e| e.to_string())?;
            println!(">>> {}", serde_json::to_string(&s).unwrap_or_default());
            Ok(())
        }
        ["logs"] => {
            tokio::time::sleep(Duration::from_secs(o.secs.unwrap_or(0))).await;
            let path = hub.export_logs().map_err(|e| e.to_string())?;
            println!(">>> log written to {path}");
            Ok(())
        }
        ["shell"] => shell(hub, o).await,
        _ => {
            let cmd = phase2::Cmd::parse(&o.args)?;
            // Let the connection manager connect first: most commands need the other device.
            tokio::time::sleep(Duration::from_millis(500)).await;
            match execute_any(hub, &cmd, true).await {
                Some(r) => r,
                None => usage(),
            }
        }
    }
}

/// Reads commands from stdin until `quit` or the end of input. Events print as they arrive.
async fn shell(hub: &Hub, o: &Opts) -> Result<(), String> {
    hub.set_pairing_open(o.open);
    println!(
        ">>> shell on '{}' {}{}; type 'help'. Pairing is {}.",
        hub.get_self().name,
        hub.get_self().id,
        roles(o),
        if o.open { "open" } else { "closed (--open to accept requests)" }
    );
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        let line = tokio::select! {
            l = lines.next_line() => match l {
                Ok(Some(l)) => l,
                _ => return Ok(()),
            },
            _ = tokio::signal::ctrl_c() => return Ok(()),
        };
        let words = phase2::split_line(&line);
        if matches!(words.first().map(String::as_str), Some("quit" | "exit")) {
            return Ok(());
        }
        if let Err(e) = shell_line(hub, &words).await {
            println!(">>> error: {e}");
        }
    }
}

/// One line of shell input (everything but `quit`): also used by `simulate`.
pub async fn shell_line(hub: &Hub, words: &[String]) -> Result<(), String> {
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    match w.as_slice() {
        [] => Ok(()),
        ["help"] => {
            println!("{}", include_str!("usage.txt"));
            Ok(())
        }
        ["paired"] => {
            print_paired(&hub.list_paired());
            Ok(())
        }
        ["nearby"] => {
            for d in hub.list_nearby() {
                println!("    '{}' ({}) {} paired={}", d.name, d.device_type.as_str(), d.id, d.paired);
            }
            Ok(())
        }
        ["ping", target] => match phase2::device(hub, target) {
            Ok(id) => hub.ping(&id).await.map(|p| println!(">>> ping {:.1} ms {:?}", p.rtt_ms, p.path)).map_err(|e| e.to_string()),
            Err(e) => Err(e),
        },
        ["cap", target, cap, onoff] => match (phase2::device(hub, target), phase2::parse_bool(onoff)) {
            (Ok(id), Ok(on)) => hub.set_capability_enabled(&id, cap, on).map_err(|e| e.to_string()),
            (Err(e), _) | (_, Err(e)) => Err(e),
        },
        ["pair", target] => match wait_nearby(hub, target, 10).await {
            Some(id) => hub.pair_with_nearby(&id).await.map(|s| println!(">>> pairing {}", s.session_id)).map_err(|e| e.to_string()),
            None => Err(format!("'{target}' is not nearby")),
        },
        ["offer"] => hub.create_pairing_offer().map(|o| println!(">>> TOKEN {}", o.token)).map_err(|e| e.to_string()),
        ["accept", token] => hub.accept_pairing_token(token).await.map(|s| println!(">>> pairing {}", s.session_id)).map_err(|e| e.to_string()),
        ["confirm", session, answer] => {
            let yes = matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes" | "true" | "1" | "on");
            hub.confirm_pairing(session, yes).map_err(|e| e.to_string())
        }
        _ => match phase2::Cmd::parse(words) {
            Ok(cmd) => execute_any(hub, &cmd, false).await.unwrap_or_else(|| Err("unknown command; type 'help'".into())),
            Err(e) => Err(e),
        },
    }
}

async fn wait(secs: u64) {
    tokio::select! {
        _ = tokio::time::sleep(Duration::from_secs(secs)) => {}
        _ = tokio::signal::ctrl_c() => println!(">>> stopping"),
    }
}

fn matches(target: &str, id: &str, name: &str) -> bool {
    name == target || id == target || (target.len() >= 6 && id.starts_with(target))
}

async fn wait_nearby(hub: &Hub, target: &str, secs: u64) -> Option<String> {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if let Some(d) = hub.list_nearby().into_iter().find(|d| matches(target, &d.id, &d.name)) {
            println!(">>> found '{}' {}", d.name, d.id);
            return Some(d.id);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    None
}

fn find_paired(hub: &Hub, target: &str) -> Result<String, String> {
    hub.list_paired()
        .into_iter()
        .find(|d| matches(target, &d.id, &d.name))
        .map(|d| d.id)
        .ok_or_else(|| format!("'{target}' is not paired"))
}

/// Gives the connection manager a moment to connect, so the first ping reuses its session.
async fn wait_online(hub: &Hub, id: &str, secs: u64) {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if hub.list_paired().iter().any(|d| d.id == id && d.state == ConnectionState::Online) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn finish_pairing(hub: &Hub, session_id: &str) -> Result<(), String> {
    let mut rx = hub.subscribe();
    loop {
        match rx.recv().await {
            Ok(HubEvent::PairingChanged(s)) if s.session_id == session_id && s.stage.is_final() => {
                return if s.stage == PairingStage::Paired {
                    // Stay a moment so the automatic connection and hello can happen.
                    wait_online(hub, &s.peer.id, 5).await;
                    print_paired(&hub.list_paired());
                    Ok(())
                } else {
                    Err(format!("pairing {:?}: {}", s.stage, s.error.unwrap_or_default()))
                };
            }
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn print_paired(list: &[PairedDevice]) {
    println!(">>> {} paired device(s)", list.len());
    for d in list {
        let status = d
            .status
            .as_ref()
            .map(|s| {
                format!(
                    " battery={} charging={} network={}",
                    s.battery_percent.map(|b| format!("{b}%")).unwrap_or("none".into()),
                    s.charging.map(|c| c.to_string()).unwrap_or("?".into()),
                    s.network.map(|n| n.as_str()).unwrap_or("?")
                )
            })
            .unwrap_or_default();
        println!(
            "    '{}' ({}, {}) {} {:?}{}{}{} caps=[{}]{}",
            d.name,
            d.device_type.as_str(),
            d.platform.map(|p| p.as_str()).unwrap_or("?"),
            d.id,
            d.state,
            d.path.map(|p| format!(" {p:?}")).unwrap_or_default(),
            d.rtt_ms.map(|r| format!(" {r} ms")).unwrap_or_default(),
            status,
            d.capabilities.iter().map(|c| c.id.as_str()).collect::<Vec<_>>().join(","),
            if d.disabled_capabilities.is_empty() { String::new() } else { format!(" disabled=[{}]", d.disabled_capabilities.join(",")) }
        );
    }
}

/// Prints events, and answers pairing questions (on stdin, or yes with `--yes`; in shell mode
/// with the `confirm` command).
async fn print_events(hub: Hub, mut rx: broadcast::Receiver<HubEvent>, json: bool, yes: bool, shell: bool) {
    let (line_tx, lines) = mpsc::channel::<String>(8);
    let lines = std::sync::Arc::new(tokio::sync::Mutex::new(lines));
    if !yes && !shell {
        tokio::spawn(async move {
            let mut stdin = BufReader::new(tokio::io::stdin()).lines();
            while let Ok(Some(l)) = stdin.next_line().await {
                if line_tx.send(l).await.is_err() {
                    break;
                }
            }
        });
    }
    let mut last_nearby = String::new();
    loop {
        let ev = match rx.recv().await {
            Ok(ev) => ev,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => return,
        };
        if json {
            println!("{}", serde_json::to_string(&ev).unwrap_or_default());
        }
        if !json && (phase2::print_event(&hub, &ev) || phase3::print_event(&hub, &ev) || view::print_event(&hub, &ev)) {
            continue;
        }
        match ev {
            HubEvent::Log(e) if !json => println!("{}", format_log_line(&e)),
            HubEvent::NearbyChanged(list) if !json => {
                let text = list.iter().map(|d| format!("'{}' {} paired={}", d.name, &d.id[..10], d.paired)).collect::<Vec<_>>().join(", ");
                if text != last_nearby {
                    println!(">>> NEARBY ({}): {text}", list.len());
                    last_nearby = text;
                }
            }
            HubEvent::PairingChanged(s) => {
                if !json {
                    println!(
                        ">>> PAIRING {} {:?} {:?} with '{}' ({}): {:?}{}{}",
                        s.session_id,
                        s.direction,
                        s.method,
                        s.peer.name,
                        &s.peer.id[..10],
                        s.stage,
                        s.code.as_ref().map(|c| format!(" code {c}")).unwrap_or_default(),
                        s.error.as_ref().map(|e| format!(" ({e})")).unwrap_or_default()
                    );
                }
                if s.stage == PairingStage::AwaitingConfirmation && shell && !yes {
                    println!(">>> answer with: confirm {} y|n", s.session_id);
                } else if s.stage == PairingStage::AwaitingConfirmation {
                    // Answered in its own task so events keep printing while the user decides.
                    let (hub, lines) = (hub.clone(), lines.clone());
                    tokio::spawn(async move {
                        let accept = if yes {
                            println!(">>> answering yes (--yes)");
                            true
                        } else {
                            match &s.code {
                                Some(c) => println!(">>> Does '{}' show the code {c}? [y/N]", s.peer.name),
                                None => println!(">>> '{}' used this device's pairing token. Pair with it? [y/N]", s.peer.name),
                            }
                            let mut lines = lines.lock().await;
                            let answer = tokio::time::timeout(Duration::from_secs(90), lines.recv()).await;
                            matches!(answer, Ok(Some(l)) if l.trim().eq_ignore_ascii_case("y") || l.trim().eq_ignore_ascii_case("yes"))
                        };
                        if let Err(e) = hub.confirm_pairing(&s.session_id, accept) {
                            println!(">>> could not answer: {e}");
                        }
                    });
                }
            }
            _ => {}
        }
    }
}

/// Runs a phase 2 or phase 3 command; `None` if the words are neither.
async fn execute_any(hub: &Hub, cmd: &phase2::Cmd, one_shot: bool) -> Option<Result<(), String>> {
    match phase2::execute(hub, cmd, one_shot).await {
        Some(r) => Some(r),
        None => phase3::execute(hub, cmd, one_shot).await,
    }
}

/// The source roles this hub plays, for the shell's banner.
fn roles(o: &Opts) -> String {
    let roles: Vec<&str> = [(o.notif_source, "notifications"), (o.sms_source, "sms"), (o.calls_source, "calls"), (o.media_source, "media")]
        .into_iter()
        .filter_map(|(on, r)| on.then_some(r))
        .collect();
    if roles.is_empty() { String::new() } else { format!(" (source of {})", roles.join(", ")) }
}
