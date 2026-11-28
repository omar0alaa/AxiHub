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
    /// Run an embedded session (no window): print stream statistics, optionally prove the
    /// input path with harmless events, stop, and check nothing was left behind.
    Embed(EmbedArgs),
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

#[derive(clap::Args)]
struct EmbedArgs {
    serial: String,
    /// The low-resolution thumbnail profile (480 px, 15 fps) instead of the full one.
    #[arg(long)]
    preview: bool,
    /// Seconds to stream after the tests, for the frame rate and bit rate.
    #[arg(long, default_value_t = 8)]
    duration: u64,
    /// Use an adb forward tunnel instead of reverse.
    #[arg(long)]
    forward: bool,
    /// Also forward the device's audio (Opus) and report how much arrived.
    #[arg(long)]
    audio: bool,
    /// Do not wake the device's screen at start.
    #[arg(long)]
    no_power_on: bool,
    /// Turn the device's screen off when the session ends (puts a device that was asleep back).
    #[arg(long)]
    power_off_on_close: bool,
    /// Prove the key path: volume down then volume up, timing each until the next frame.
    #[arg(long)]
    volume_test: bool,
    /// Prove the touch path: a short upward drag in the lower middle of the screen (too short
    /// to unlock a lock screen).
    #[arg(long)]
    swipe_test: bool,
    /// Prove the touch path without acting on anything: a finger down in the middle, a 1 % move,
    /// then CANCEL (Android delivers a cancelled gesture to no click or scroll handler).
    #[arg(long)]
    touch_cancel_test: bool,
    /// Mouse-mode latency: N times, wait until the screen has been still for 300 ms, move the HID
    /// mouse pointer 10 px (alternating left and right) and time the next frame. Only meaningful
    /// when the screen goes still between moves (static content).
    #[arg(long)]
    mouse_latency_probe: Option<u32>,
    /// End-to-end latency from a key: N pairs of volume down / volume up (the volume ends where it
    /// started). Before each press, wait until the screen has been still for 400 ms, then time the
    /// frame that shows the volume panel's change.
    #[arg(long)]
    key_latency_probe: Option<u32>,
    /// Ask for a fresh key frame N times, 1 s apart (each restarts the device's capture, as a
    /// viewer joining a running stream does), and count the new configurations that arrive.
    #[arg(long)]
    reset_test: Option<u32>,
    /// Turn the device's display off for 2 s while streaming, then on again.
    #[arg(long)]
    screen_off_test: bool,
    /// Switch to mouse mode (HID mouse and keyboard on the device), move the pointer a little
    /// and back, switch back to touch.
    #[arg(long)]
    mouse_test: bool,
    /// Ask for the device clipboard and print only its length.
    #[arg(long)]
    clipboard_get_test: bool,
    #[arg(long)]
    max_size: Option<u16>,
    #[arg(long)]
    max_fps: Option<f32>,
    #[arg(long)]
    bit_rate: Option<u32>,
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
        Cmd::Embed(e) => run_embed(adb, e).await,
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

async fn run_embed(adb: Adb, a: EmbedArgs) {
    use axihub_devicetools::embed::protocol::{CopyKey, Position};
    use axihub_devicetools::embed::{EmbedEvent, EmbedOptions, TouchAction, TunnelMode, VideoItem, keycodes};
    use axihub_devicetools::{EmbedPhase, InputMode};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    let mut o = if a.preview { EmbedOptions::preview(&a.serial) } else { EmbedOptions::new(&a.serial) };
    if a.forward {
        o.tunnel = TunnelMode::Forward;
    }
    if a.no_power_on {
        o.power_on = false;
    }
    if a.audio {
        o.audio = true;
    }
    if a.power_off_on_close {
        o.power_off_on_close = true;
    }
    if let Some(v) = a.max_size {
        o.profile.max_size = v;
    }
    if let Some(v) = a.max_fps {
        o.profile.max_fps = Some(v);
    }
    if let Some(v) = a.bit_rate {
        o.profile.video_bit_rate = v;
    }
    let t0 = Instant::now();
    let session = adb.embed().start(o).await.unwrap_or_else(|e| fail(e));
    let mut events = session.subscribe();
    tokio::spawn(async move {
        while let Ok(e) = events.recv().await {
            match &e {
                EmbedEvent::Log { text } => eprintln!("[{:>6} ms] device: {text}", t0.elapsed().as_millis()),
                EmbedEvent::Ended(_) => {}
                other => eprintln!("[{:>6} ms] {}", t0.elapsed().as_millis(), serde_json::to_string(other).unwrap_or_default()),
            }
        }
    });
    let mut video = session.take_video().unwrap();
    // Frame arrival times and sizes, for rates and the input-to-frame times.
    #[derive(Default)]
    struct Seen {
        frames: Vec<(Instant, usize)>,
        size: (u32, u32),
        sizes: Vec<(u32, u32)>,
    }
    let seen = Arc::new(Mutex::new(Seen::default()));
    let s2 = seen.clone();
    let reader = tokio::spawn(async move {
        while let Some(item) = video.recv().await {
            let mut s = s2.lock().unwrap();
            match item {
                VideoItem::Session { width, height, .. } => {
                    s.size = (width, height);
                    s.sizes.push((width, height));
                }
                VideoItem::Packet(p) if !p.config => s.frames.push((Instant::now(), p.data.len())),
                _ => {}
            }
        }
    });
    let info = match session.wait_ready(Duration::from_secs(20)).await {
        Ok(i) => i,
        Err(e) => {
            let end = session.wait().await;
            eprintln!("{}", serde_json::to_string_pretty(&end).unwrap());
            fail(e)
        }
    };
    let first = loop {
        if let Some(f) = seen.lock().unwrap().frames.first() {
            break f.0;
        }
        if session.status().phase == EmbedPhase::Ended {
            fail(session.wait().await.message);
        }
        if t0.elapsed() > Duration::from_secs(30) {
            fail("no frame within 30 s");
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let ttff = first.duration_since(t0).as_millis();
    let c = session.control();
    let (w, h) = seen.lock().unwrap().size;
    let at = |fx: f64, fy: f64| Position { x: (w as f64 * fx) as i32, y: (h as f64 * fy) as i32, frame_width: w as u16, frame_height: h as u16 };
    let mut tests = serde_json::Map::new();
    // Time from sending an input until the next frame arrives.
    let next_frame_after = |since: Instant| {
        let s = seen.clone();
        async move {
            for _ in 0..1000 {
                if let Some(f) = s.lock().unwrap().frames.iter().find(|f| f.0 > since) {
                    return Some(f.0.duration_since(since).as_millis() as u64);
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            None
        }
    };
    let quiet = |ms: u64| tokio::time::sleep(Duration::from_millis(ms));
    if a.volume_test {
        quiet(1500).await;
        let t = Instant::now();
        c.press(keycodes::VOLUME_DOWN).unwrap_or_else(|e| fail(e));
        let down = next_frame_after(t).await;
        quiet(1500).await;
        let t = Instant::now();
        c.press(keycodes::VOLUME_UP).unwrap_or_else(|e| fail(e));
        let up = next_frame_after(t).await;
        tests.insert("volume_down_to_next_frame_ms".into(), serde_json::json!(down));
        tests.insert("volume_up_to_next_frame_ms".into(), serde_json::json!(up));
        quiet(1500).await;
    }
    if a.swipe_test {
        quiet(800).await;
        let t = Instant::now();
        // A 4 % drag: far below what any lock screen takes as an unlock.
        c.touch(TouchAction::Down, 0, at(0.5, 0.80), 1.0).unwrap();
        for i in 1..=4 {
            quiet(16).await;
            c.touch(TouchAction::Move, 0, at(0.5, 0.80 - 0.01 * i as f64), 1.0).unwrap();
        }
        c.touch(TouchAction::Up, 0, at(0.5, 0.76), 1.0).unwrap();
        tests.insert("swipe_to_next_frame_ms".into(), serde_json::json!(next_frame_after(t).await));
        quiet(1500).await;
    }
    if a.touch_cancel_test {
        quiet(500).await;
        c.touch(TouchAction::Down, 0, at(0.5, 0.5), 1.0).unwrap();
        quiet(30).await;
        c.touch(TouchAction::Move, 0, at(0.5, 0.51), 1.0).unwrap();
        quiet(30).await;
        c.touch(TouchAction::Cancel, 0, at(0.5, 0.51), 1.0).unwrap();
        tests.insert("touch_cancel_sent_at_ms".into(), serde_json::json!(t0.elapsed().as_millis() as u64));
        quiet(800).await;
    }
    if let Some(n) = a.mouse_latency_probe {
        c.set_input_mode(InputMode::Mouse).unwrap();
        quiet(1000).await;
        let mut times = Vec::new();
        let mut not_still = 0;
        for i in 0..n {
            // Wait for 300 ms without a frame (at most 3 s).
            let start = Instant::now();
            let still = loop {
                let last = seen.lock().unwrap().frames.last().map(|f| f.0);
                if last.is_none_or(|l| l.elapsed() >= Duration::from_millis(300)) {
                    break true;
                }
                if start.elapsed() > Duration::from_secs(3) {
                    break false;
                }
                quiet(10).await;
            };
            if !still {
                not_still += 1;
                continue;
            }
            let t = Instant::now();
            c.hid_mouse_move(0, if i % 2 == 0 { 10 } else { -10 }, 0).unwrap();
            if let Some(ms) = next_frame_after(t).await {
                times.push(ms);
            }
        }
        c.set_input_mode(InputMode::Touch).unwrap();
        times.sort();
        let pick = |q: f64| times.get(((times.len() as f64 - 1.0) * q).round() as usize).copied();
        tests.insert(
            "mouse_latency_probe".into(),
            serde_json::json!({ "samples": times.len(), "screen_never_still": not_still, "min_ms": times.first(), "median_ms": pick(0.5), "p90_ms": pick(0.9), "max_ms": times.last() }),
        );
        quiet(800).await;
    }
    if let Some(n) = a.key_latency_probe {
        let mut times = Vec::new();
        let mut not_still = 0;
        for _ in 0..n {
            for key in [keycodes::VOLUME_DOWN, keycodes::VOLUME_UP] {
                let start = Instant::now();
                let still = loop {
                    let last = seen.lock().unwrap().frames.last().map(|f| f.0);
                    if last.is_none_or(|l| l.elapsed() >= Duration::from_millis(400)) {
                        break true;
                    }
                    if start.elapsed() > Duration::from_secs(4) {
                        break false;
                    }
                    quiet(10).await;
                };
                let t = Instant::now();
                c.press(key).unwrap();
                match (still, next_frame_after(t).await) {
                    (true, Some(ms)) => times.push(ms),
                    _ => not_still += 1,
                }
            }
        }
        times.sort();
        let pick = |q: f64| times.get(((times.len() as f64 - 1.0) * q).round() as usize).copied();
        tests.insert(
            "key_latency_probe".into(),
            serde_json::json!({ "samples": times.len(), "skipped": not_still, "min_ms": times.first(), "median_ms": pick(0.5), "p90_ms": pick(0.9), "max_ms": times.last(), "all_ms": times }),
        );
        quiet(800).await;
    }
    if let Some(n) = a.reset_test {
        let before = seen.lock().unwrap().sizes.len();
        for _ in 0..n {
            c.request_key_frame().unwrap();
            quiet(1000).await;
        }
        let after = seen.lock().unwrap().sizes.len();
        tests.insert("reset_test".into(), serde_json::json!({ "requested": n, "new_sessions_seen": after - before }));
    }
    if a.screen_off_test {
        quiet(500).await;
        c.set_screen_power(false).unwrap();
        quiet(2000).await;
        let frames_before = seen.lock().unwrap().frames.len();
        c.set_screen_power(true).unwrap();
        quiet(1500).await;
        tests.insert("screen_off_then_on".into(), serde_json::json!({"frames_after_turning_on": seen.lock().unwrap().frames.len() - frames_before}));
    }
    if a.mouse_test {
        quiet(500).await;
        c.set_input_mode(InputMode::Mouse).unwrap();
        quiet(800).await;
        let t = Instant::now();
        for _ in 0..10 {
            c.hid_mouse_move(0, 8, 0).unwrap();
            quiet(16).await;
        }
        let moved = next_frame_after(t).await;
        for _ in 0..10 {
            c.hid_mouse_move(0, -8, 0).unwrap();
            quiet(16).await;
        }
        quiet(500).await;
        c.set_input_mode(InputMode::Touch).unwrap();
        tests.insert("mouse_move_to_next_frame_ms".into(), serde_json::json!(moved));
        quiet(800).await;
    }
    if a.clipboard_get_test {
        let r = c.get_clipboard(CopyKey::None).await;
        tests.insert(
            "clipboard_get".into(),
            match r {
                Ok(t) => serde_json::json!({"ok": true, "bytes": t.len()}),
                Err(e) => serde_json::json!({"ok": false, "error": e.to_string()}),
            },
        );
    }
    // The measured window: `duration` seconds from now.
    let win_start = Instant::now();
    quiet(a.duration * 1000).await;
    let (frames, bytes, sizes) = {
        let s = seen.lock().unwrap();
        let fr: Vec<_> = s.frames.iter().filter(|f| f.0 >= win_start).collect();
        (fr.len(), fr.iter().map(|f| f.1).sum::<usize>(), s.sizes.clone())
    };
    let secs = win_start.elapsed().as_secs_f64();
    let stop_t = Instant::now();
    let end = session.stop().await;
    let stop_ms = stop_t.elapsed().as_millis();
    reader.abort();
    let left = session.leftovers().await;
    // Serials and device names are left out of the report on purpose.
    let report = serde_json::json!({
        "tunnel": info.tunnel,
        "audio_codec": info.audio_codec,
        "ready_ms": info.millis_to_ready,
        "first_frame_ms": ttff,
        "sizes": sizes,
        "window_s": secs,
        "fps": frames as f64 / secs,
        "kbit_per_s": bytes as f64 * 8.0 / secs / 1000.0,
        "frames_in_window": frames,
        "tests": tests,
        "end": { "reason": end.reason, "message": end.message, "issues": end.issues, "stats": end.stats },
        "stop_ms": stop_ms,
        "leftovers": match left { Ok(l) => serde_json::json!({"clean": l.is_clean(), "detail": l}), Err(e) => serde_json::json!({"error": e.to_string()}) },
    });
    print_json(&report);
}
