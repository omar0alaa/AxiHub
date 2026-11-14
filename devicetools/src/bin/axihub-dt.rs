//! `axihub-dt`: a small command-line front end over `axihub-devicetools`, for testing the
//! library by hand. The library itself never prints; everything printed here is this file.

use axihub_devicetools::adb::{Adb, AdbOptions, MismatchPolicy};
use axihub_devicetools::bundle::{BundleEvent, FetchOptions, ToolBundle, ensure_bundle};
use axihub_devicetools::devices::{ConnectionType, DeviceEvent, DeviceInfo};
use axihub_devicetools::identity::KnownDevice;
use axihub_devicetools::session::{
    InputMode, Mirror, MirrorOptions, SessionConfig, SessionEvent, SwitchStrategy, VirtualDisplay,
    WindowGeometry,
};
use clap::{Parser, Subcommand};
use serde::Serialize;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "axihub-dt", about = "AxiHub device tools: scrcpy/adb bundle, devices, mirroring")]
struct Cli {
    /// Where the tool bundle is stored. Default: the user's local data directory.
    #[arg(long, global = true)]
    tools_dir: Option<PathBuf>,
    /// Use an already unpacked scrcpy folder (with adb, scrcpy, scrcpy-server) as it is,
    /// without fetching or verifying anything.
    #[arg(long, global = true)]
    use_dir: Option<PathBuf>,
    /// adb server port (default 5037). Another port keeps AxiHub's adb separate from yours.
    #[arg(long, global = true, default_value_t = 5037)]
    adb_port: u16,
    /// Allow replacing a running adb server that has a different protocol version.
    #[arg(long, global = true)]
    replace_server: bool,
    /// Print results as JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Download, verify and unpack the pinned scrcpy release (or reuse an existing bundle).
    Fetch {
        /// Download again even if a valid bundle exists.
        #[arg(long)]
        force: bool,
        /// Download from this URL instead (the pinned checksum still has to match).
        #[arg(long)]
        url_override: Option<String>,
    },
    /// Show the bundle and the adb server.
    Status,
    /// Start or stop the adb server on the chosen port.
    Server {
        #[arg(value_parser = ["start", "stop"])]
        action: String,
    },
    /// List devices (USB and wireless) with details.
    Devices {
        /// Also read each device's AxiHub identity.
        #[arg(long)]
        identities: bool,
        /// JSON file with known AxiHub devices for IP matching: [{"device_id","name","addresses":[]}]
        #[arg(long)]
        known: Option<PathBuf>,
    },
    /// Print device changes until interrupted.
    Watch {
        #[arg(long, default_value_t = 1000)]
        interval_ms: u64,
        /// Do not start the adb server when it is down; report it and keep watching.
        #[arg(long)]
        no_restart: bool,
    },
    /// List wireless-debugging services on the network.
    Discover,
    /// Pair with a device: address and code from its pairing dialog.
    Pair { address: String, code: String },
    /// adb connect host:port.
    Connect { address: String },
    /// Read the AxiHub identity file from a device.
    Identity { serial: String },
    /// Open a mirror window.
    Mirror(MirrorArgs),
    /// Control the clipboard worker on a device.
    Worker {
        #[arg(value_parser = ["start", "stop", "status"])]
        action: String,
        serial: String,
    },
    /// Read whether wireless debugging is on.
    WirelessState { serial: String },
    /// Try to grant dev.axihub WRITE_SECURE_SETTINGS.
    Grant { serial: String },
}

#[derive(clap::Args)]
struct MirrorArgs {
    serial: String,
    /// Mouse mode (device sees a real mouse and keyboard). Default is touch mode.
    #[arg(long)]
    mouse: bool,
    #[arg(long)]
    no_audio: bool,
    /// Turn the device's own screen off.
    #[arg(long)]
    screen_off: bool,
    /// Keep the device awake.
    #[arg(long)]
    stay_awake: bool,
    #[arg(long)]
    title: Option<String>,
    /// Window position and size as X,Y,WIDTHxHEIGHT, for example 100,80,400x860.
    #[arg(long)]
    window: Option<String>,
    /// Virtual-display mode: open just this app (package name) in its own window.
    #[arg(long)]
    app: Option<String>,
    /// Virtual display size, WIDTHxHEIGHT[/DPI] (needs --app).
    #[arg(long, requires = "app")]
    display_size: Option<String>,
    /// Stop after this many seconds. Without it, run until the window is closed or Ctrl+C.
    #[arg(long)]
    duration: Option<u64>,
    /// Once the window is open, wait this many seconds, switch input mode, and repeat.
    #[arg(long)]
    switch_after: Option<u64>,
    /// How many switches to do with --switch-after.
    #[arg(long, default_value_t = 1)]
    switch_count: u32,
    #[arg(long, value_parser = ["auto", "overlap", "sequential"], default_value = "auto")]
    switch_strategy: String,
    /// Extra scrcpy argument (repeatable).
    #[arg(long = "arg")]
    extra: Vec<String>,
}

fn default_tools_dir() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("AxiHub").join("devicetools")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
            .unwrap_or_else(std::env::temp_dir)
            .join("axihub")
            .join("devicetools")
    }
}

fn print_json<T: Serialize>(v: &T) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}")));
}

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1);
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let base = cli.tools_dir.clone().unwrap_or_else(default_tools_dir);

    if let Cmd::Fetch { force, url_override } = &cli.cmd {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let json = cli.json;
        let printer = tokio::spawn(async move {
            let mut last_pct = u64::MAX;
            while let Some(e) = rx.recv().await {
                if json {
                    println!("{}", serde_json::to_string(&e).unwrap());
                    continue;
                }
                match e {
                    BundleEvent::Checking => eprintln!("checking for an existing bundle"),
                    BundleEvent::Reusing { dir } => eprintln!("valid bundle found, reusing {}", dir.display()),
                    BundleEvent::Downloading { received, total } => {
                        let pct = total.map(|t| received * 100 / t.max(1)).unwrap_or(0);
                        if pct / 10 != last_pct / 10 || total.is_none() {
                            last_pct = pct;
                            match total {
                                Some(t) => eprintln!("downloading: {:.1} of {:.1} MB ({pct}%)", received as f64 / 1e6, t as f64 / 1e6),
                                None => eprintln!("downloading: {:.1} MB", received as f64 / 1e6),
                            }
                        }
                    }
                    BundleEvent::Verifying => eprintln!("verifying checksum"),
                    BundleEvent::Verified => eprintln!("checksum matches the pinned value"),
                    BundleEvent::Extracting { done, total } => {
                        if total.is_some_and(|t| done == t) {
                            eprintln!("extracted {done} files");
                        }
                    }
                    BundleEvent::Ready { dir, reused } => eprintln!("ready: {} ({})", dir.display(), if reused { "reused" } else { "installed" }),
                }
            }
        });
        let r = ensure_bundle(
            &base,
            FetchOptions { spec: None, url_override: url_override.clone(), force: *force },
            Some(tx),
        )
        .await;
        let _ = printer.await;
        match r {
            Ok(b) => {
                if cli.json {
                    print_json(&b)
                } else {
                    println!("adb:    {}\nscrcpy: {}", b.adb.display(), b.scrcpy.display());
                }
            }
            Err(e) => fail(e),
        }
        return;
    }

    // Everything else needs a bundle.
    let bundle = match &cli.use_dir {
        Some(d) => ToolBundle::from_existing_dir(d).unwrap_or_else(|e| fail(e)),
        None => match ToolBundle::detect(&base, &axihub_devicetools::ReleaseSpec::pinned(axihub_devicetools::Platform::current().unwrap_or_else(|e| fail(e)))).await {
            Some(b) => b,
            None => fail(format!("no valid tool bundle in {}. Run `axihub-dt fetch` first.", base.display())),
        },
    };
    let adb = Adb::new(
        bundle.clone(),
        AdbOptions {
            port: cli.adb_port,
            on_version_mismatch: if cli.replace_server { MismatchPolicy::Replace } else { MismatchPolicy::Fail },
            ..AdbOptions::default()
        },
    );

    match cli.cmd {
        Cmd::Fetch { .. } => unreachable!(),
        Cmd::Status => {
            let st = adb.server_status().await;
            if cli.json {
                print_json(&serde_json::json!({ "bundle": bundle, "adb_server": st }));
            } else {
                println!("bundle: {} (scrcpy {})", bundle.dir.display(), bundle.version);
                println!("adb:    {}", bundle.adb.display());
                println!(
                    "server: port {} {} (bundled adb protocol {:?}, server {:?}, compatible {:?})",
                    st.port,
                    if st.running { "running" } else { "not running" },
                    st.bundled_protocol,
                    st.server_protocol,
                    st.compatible
                );
            }
        }
        Cmd::Server { action } => {
            if action == "start" {
                match adb.ensure_server().await {
                    Ok(s) => println!(
                        "adb server {} on port {} (protocol {:?})",
                        match (s.started, s.replaced) {
                            (true, true) => "started (it replaced a server with another protocol version)",
                            (true, false) => "started",
                            _ => "already running",
                        },
                        s.port,
                        s.server_protocol
                    ),
                    Err(e) => fail(e),
                }
            } else {
                match adb.kill_server().await {
                    Ok(()) => println!("adb server on port {} stopped", adb.port()),
                    Err(e) => fail(e),
                }
            }
        }
        Cmd::Devices { identities, known } => {
            let mut devices = adb.list_devices().await.unwrap_or_else(|e| fail(e));
            if identities {
                let known: Vec<KnownDevice> = match known {
                    Some(p) => serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| fail(e))).unwrap_or_else(|e| fail(e)),
                    None => Vec::new(),
                };
                adb.resolve_identities(&mut devices, &known).await;
            }
            if cli.json {
                print_json(&devices);
            } else if devices.is_empty() {
                println!("No devices. Plug one in with USB debugging on, or pair/connect over wireless debugging (`axihub-dt discover`).");
            } else {
                for d in &devices {
                    print_device(d);
                }
            }
        }
        Cmd::Watch { interval_ms, no_restart } => {
            let mut w = adb.watch_devices_with(axihub_devicetools::WatchOptions {
                interval: Duration::from_millis(interval_ms),
                restart_server: !no_restart,
            });
            loop {
                tokio::select! {
                    e = w.next() => match e {
                        Some(e) => {
                            if cli.json { println!("{}", serde_json::to_string(&e).unwrap()); } else { print_event(&e); }
                        }
                        None => break,
                    },
                    _ = tokio::signal::ctrl_c() => break,
                }
            }
        }
        Cmd::Discover => match adb.discover_wireless().await {
            Ok(list) => {
                if cli.json {
                    print_json(&list);
                } else if list.is_empty() {
                    println!("No wireless-debugging services found. Is wireless debugging on, and are both on the same Wi-Fi network (not a guest network)?");
                } else {
                    for s in &list {
                        println!("{:?}\t{}\t{}", s.kind, s.name, s.address);
                    }
                }
            }
            Err(e) => fail(e),
        },
        Cmd::Pair { address, code } => match adb.pair(&address, &code).await {
            Ok(r) => println!("{}", r.message),
            Err(e) => fail(e),
        },
        Cmd::Connect { address } => match adb.connect(&address).await {
            Ok(r) => println!("{} {}", if r.already_connected { "already connected to" } else { "connected to" }, r.address),
            Err(e) => fail(e),
        },
        Cmd::Identity { serial } => match adb.read_identity(&serial).await {
            Ok((status, id)) => print_json(&serde_json::json!({ "status": status, "identity": id })),
            Err(e) => fail(e),
        },
        Cmd::Worker { action, serial } => {
            let r = match action.as_str() {
                "start" => adb.worker_start(&serial).await.map(|r| serde_json::to_value(r).unwrap()),
                "stop" => adb.worker_stop(&serial).await.map(|r| serde_json::to_value(r).unwrap()),
                _ => adb.worker_status(&serial).await.map(|r| serde_json::to_value(r).unwrap()),
            };
            match r {
                Ok(v) => print_json(&v),
                Err(e) => fail(e),
            }
        }
        Cmd::WirelessState { serial } => match adb.wireless_debugging_state(&serial).await {
            Ok(s) => print_json(&s),
            Err(e) => fail(e),
        },
        Cmd::Grant { serial } => match adb.grant_write_secure_settings(&serial).await {
            Ok(o) => print_json(&o),
            Err(e) => fail(e),
        },
        Cmd::Mirror(m) => run_mirror(adb, m, cli.json).await,
    }
}

fn print_device(d: &DeviceInfo) {
    let conn = match d.connection {
        ConnectionType::Usb => "usb",
        ConnectionType::WirelessMdns => "wireless",
        ConnectionType::WirelessTcpIp => "wireless (ip)",
    };
    println!(
        "{}  [{}]  {:?}  {}  Android {} (API {})",
        d.serial,
        conn,
        d.state,
        d.display_name(),
        d.android_version.as_deref().unwrap_or("?"),
        d.api_level.map(|a| a.to_string()).unwrap_or_else(|| "?".into())
    );
    if !d.addresses.is_empty() {
        println!("    addresses: {}", d.addresses.join(", "));
    }
    if d.harmonyos {
        println!("    HarmonyOS");
    }
    if let axihub_devicetools::WirelessSupport::Unsupported(why) = &d.wireless_debugging {
        println!("    no wireless debugging: {why}");
    }
    if !d.alternate_serials.is_empty() {
        println!("    also seen as: {}", d.alternate_serials.join(", "));
    }
    if let Some(p) = &d.problem {
        println!("    problem: {}\n    what to do: {}", p.summary, p.action);
    }
    if let Some(id) = &d.axihub {
        println!("    AxiHub id: {} ({:?}){}", id.device_id, id.source, id.name.as_ref().map(|n| format!(" \"{n}\"")).unwrap_or_default());
    } else if !matches!(d.identity_status, axihub_devicetools::IdentityStatus::NotChecked) {
        println!("    AxiHub id: none ({:?})", d.identity_status);
    }
}

fn print_event(e: &DeviceEvent) {
    match e {
        DeviceEvent::Added(d) => {
            println!("+ added");
            print_device(d);
        }
        DeviceEvent::Changed(d) => {
            println!("~ changed");
            print_device(d);
        }
        DeviceEvent::Removed { serial } => println!("- removed {serial}"),
        DeviceEvent::Error { message } => println!("! {message}"),
        DeviceEvent::ServerStarted { port, replaced } => {
            println!("* the adb server on port {port} was down and was started{}", if *replaced { " (replacing another)" } else { "" })
        }
        DeviceEvent::ServerStopped { port } => println!("* the adb server on port {port} is not running (not starting it)"),
    }
}

fn parse_window(s: &str) -> Option<WindowGeometry> {
    let (x, rest) = s.split_once(',')?;
    let (y, size) = rest.split_once(',')?;
    let (w, h) = size.split_once('x')?;
    Some(WindowGeometry { x: x.trim().parse().ok()?, y: y.trim().parse().ok()?, width: w.trim().parse().ok()?, height: h.trim().parse().ok()? })
}

fn parse_display(app: &str, size: Option<&str>) -> Option<VirtualDisplay> {
    let mut v = VirtualDisplay::app(app);
    if let Some(s) = size {
        let (wh, dpi) = match s.split_once('/') {
            Some((a, b)) => (a, Some(b.parse().ok()?)),
            None => (s, None),
        };
        if !wh.is_empty() {
            let (w, h) = wh.split_once('x')?;
            v.size = Some((w.parse().ok()?, h.parse().ok()?));
        }
        v.dpi = dpi;
    }
    Some(v)
}

async fn run_mirror(adb: Adb, m: MirrorArgs, json: bool) {
    let mut opts = MirrorOptions::new(m.serial.clone());
    opts.input_mode = if m.mouse { InputMode::Mouse } else { InputMode::Touch };
    opts.audio = !m.no_audio;
    opts.turn_screen_off = m.screen_off;
    opts.stay_awake = m.stay_awake;
    opts.window_title = m.title.clone();
    if let Some(w) = &m.window {
        opts.window = Some(parse_window(w).unwrap_or_else(|| fail("--window must look like 100,80,400x860")));
    }
    if let Some(app) = &m.app {
        opts.virtual_display = Some(parse_display(app, m.display_size.as_deref()).unwrap_or_else(|| fail("--display-size must look like 1280x800 or 1280x800/240")));
    }
    opts.extra_args = m.extra.clone();

    let config = SessionConfig {
        switch_strategy: match m.switch_strategy.as_str() {
            "overlap" => SwitchStrategy::Overlap,
            "sequential" => SwitchStrategy::Sequential,
            _ => SwitchStrategy::Auto,
        },
        ..SessionConfig::default()
    };
    let (handle, mut events) = Mirror::new(adb, config).start(opts).await.unwrap_or_else(|e| fail(e));

    // Print events until the session ends.
    let jsonp = json;
    let printer = tokio::spawn(async move {
        loop {
            match events.recv().await {
                Ok(e) => {
                    if jsonp {
                        println!("{}", serde_json::to_string(&e).unwrap());
                    } else {
                        match &e {
                            SessionEvent::Started { pid, orphan_protection } => println!("started scrcpy pid {pid} (dies with this process: {orphan_protection})"),
                            SessionEvent::WindowOpened { geometry, millis_since_start } => println!("window open after {millis_since_start} ms at {geometry:?}"),
                            SessionEvent::Log { text } => println!("  scrcpy: {text}"),
                            SessionEvent::Issue(i) => println!("issue ({:?}): {}{}", i.severity, i.message, i.hint.as_ref().map(|h| format!(" {h}")).unwrap_or_default()),
                            SessionEvent::SwitchStarted { to } => println!("switching to {to:?}"),
                            SessionEvent::SwitchFinished(r) => println!("switched {:?} -> {:?} ({:?}): new window after {} ms, old closed after {} ms, total {} ms; geometry {:?} -> {:?} ({:?})", r.from, r.to, r.strategy, r.window_ready_ms, r.old_closed_ms, r.total_ms, r.geometry_requested, r.geometry_after, r.geometry_source),
                            SessionEvent::SwitchFailed { to, message } => println!("switch to {to:?} failed: {message}"),
                            SessionEvent::Ended(end) => println!("ended: {:?} (exit {:?}): {}", end.reason, end.exit_code, end.message),
                        }
                    }
                    if matches!(e, SessionEvent::Ended(_)) {
                        return;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return,
            }
        }
    });

    let h2 = handle.clone();
    let driver = tokio::spawn(async move {
        if let Some(every) = m.switch_after {
            if h2.wait_for_window(Duration::from_secs(30)).await.is_err() {
                return;
            }
            for _ in 0..m.switch_count {
                tokio::time::sleep(Duration::from_secs(every)).await;
                let to = h2.status().input_mode.other();
                if let Err(e) = h2.switch_input_mode(to).await {
                    eprintln!("switch failed: {e}");
                    return;
                }
            }
            tokio::time::sleep(Duration::from_secs(every)).await;
            h2.stop().await;
        } else if let Some(d) = m.duration {
            if h2.wait_for_window(Duration::from_secs(30)).await.is_ok() {
                tokio::time::sleep(Duration::from_secs(d)).await;
            }
            h2.stop().await;
        }
    });

    tokio::select! {
        end = handle.wait() => { let _ = end; }
        _ = tokio::signal::ctrl_c() => { handle.stop().await; }
    }
    let _ = printer.await;
    driver.abort();
}
