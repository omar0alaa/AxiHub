//! `axihub-phoneline`: a small command-line front end over `axihub-phoneline`, for driving every
//! operation by hand (and for the test plan in README.md). The library itself never prints;
//! everything printed here is this file.
//!
//! Exit codes: 0 done, 1 the operation failed, 2 no phone found, 3 no package identity,
//! 64 bad usage.

use axihub_phoneline::backend::{BackendChoice, open};
use axihub_phoneline::fake::{FakeBackend, FakeConfig, FakeOp, SCENARIOS};
use axihub_phoneline::model::{self, NO_PHONES, find_phone};
use axihub_phoneline::{
    AudioRoute, AudioTarget, BackendKind, Environment, Error, HelperBackend, LineCall, PhoneLineBackend, PhoneLineEvent, PhoneStatus, package,
};
use clap::{Parser, Subcommand};
use serde::Serialize;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(name = "axihub-phoneline", version, about = "AxiHub phone line: take a paired phone's calls on this computer (Bluetooth hands-free)")]
struct Cli {
    /// Use the scripted fake instead of the real phone line: `--fake`, or `--fake=SCENARIO` (see
    /// `scenarios`). Also selectable with AXIHUB_PHONELINE=fake[:SCENARIO].
    #[arg(long, global = true, num_args = 0..=1, require_equals = true, default_missing_value = "default", value_name = "SCENARIO")]
    fake: Option<String>,
    /// Run the backend in a helper process: the path to axihub-phoneline-host.exe.
    #[arg(long, global = true, value_name = "EXE")]
    helper: Option<PathBuf>,
    /// The phone: its index in `list`, its id, its Bluetooth address or part of its name.
    /// Default: the first phone.
    #[arg(long, global = true)]
    phone: Option<String>,
    /// Act on this call id instead of the obvious one.
    #[arg(long, global = true)]
    call: Option<String>,
    /// Print results as JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Package identity, Windows build, calls API version, Developer Mode, privacy setting, what works.
    Env,
    /// Phones that can carry calls, with their state.
    List,
    /// One phone's state.
    Status,
    /// Ask Windows for access to the phone.
    Access,
    /// Make AxiHub the app that takes this phone's calls (asks for access first).
    Register,
    /// Release the phone so another app (Phone Link) can take its calls.
    Unregister,
    /// Bring up the hands-free link (needs registration).
    Connect,
    /// Drop the hands-free link but stay registered (not available on Windows).
    Disconnect,
    /// Calls on the phone's line now.
    Calls,
    /// Answer the ringing call.
    Answer {
        /// Then move its audio here: pc or phone.
        #[arg(long, value_name = "pc|phone")]
        to: Option<AudioTarget>,
    },
    /// Decline the ringing call.
    Reject,
    /// End the active call.
    Hangup,
    /// Place a call on the phone's line.
    Dial {
        number: String,
        /// Then move its audio here: pc or phone.
        #[arg(long, value_name = "pc|phone")]
        to: Option<AudioTarget>,
    },
    /// Move the call's audio to this computer (pc) or back to the phone.
    Route {
        #[arg(value_name = "pc|phone")]
        to: AudioTarget,
    },
    Mute,
    Unmute,
    /// Print every change until stdin ends; type commands (`help` lists them).
    Watch,
    /// The identity package that gives this program package identity.
    #[command(subcommand)]
    Package(PackageCmd),
    /// List the fake's scenarios.
    Scenarios,
}

#[derive(Subcommand)]
enum PackageCmd {
    /// Whether the identity package is registered for this user, and where. Read-only.
    Status,
    /// Register a signed identity package for this user (changes system state).
    Register {
        /// The signed AxiHub.PhoneLine .msix (absolute path).
        #[arg(long)]
        msix: PathBuf,
        /// The folder with axihub-phoneline-host.exe (absolute path).
        #[arg(long)]
        external: PathBuf,
    },
    /// Remove the identity package for this user (changes system state; also releases any phone
    /// the package holds).
    Unregister,
}

fn print_json<T: Serialize>(v: &T) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_else(|e| format!("{{\"error\":\"{e}\"}}")));
}

fn exit_code(e: &Error) -> i32 {
    match e {
        Error::NoIdentity(_) => 3,
        Error::PhoneNotFound(_) => 2,
        _ => 1,
    }
}

fn fail(e: &Error, json: bool) -> ! {
    if json {
        print_json(&serde_json::json!({ "error": e }));
    } else {
        eprintln!("error: {e}");
    }
    std::process::exit(exit_code(e));
}

fn yes_no(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "yes",
        Some(false) => "no",
        None => "unknown",
    }
}

fn print_phone(i: usize, p: &PhoneStatus) {
    let state = serde_json::to_value(p.state).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    println!("[{i}] {}  {}  {}", p.name, p.address.as_deref().unwrap_or("(no address)"), state);
    println!("    {}", p.detail);
    let routing = p.audio_routing.map(|r| format!("{r:?}")).unwrap_or_else(|| "unknown".into());
    println!(
        "    registered: {}  connected: {}  access: {}  audio routing: {}  in-band ringing: {}",
        yes_no(p.registered),
        yes_no(p.connected),
        p.access.map(|a| format!("{a:?}")).unwrap_or_else(|| "not asked yet".into()),
        routing,
        yes_no(p.in_band_ringing)
    );
    if let Some(l) = &p.line {
        println!(
            "    line: {}  can dial: {}  network: {}",
            l.name,
            if l.can_dial { "yes" } else { "no" },
            l.network_name.as_deref().unwrap_or("not reported")
        );
    }
    if let Some(e) = &p.last_error {
        println!("    last error: {e}");
    }
    println!("    id: {}", p.id);
}

fn print_call(c: &LineCall) {
    let who = match (&c.number, &c.name) {
        (Some(n), Some(m)) => format!("{m} ({n})"),
        (Some(n), None) => n.clone(),
        (None, Some(m)) => m.clone(),
        (None, None) => "unknown number".into(),
    };
    let dir = match c.direction {
        model::CallDirection::Incoming => "from",
        model::CallDirection::Outgoing => "to",
        model::CallDirection::Unknown => "with",
    };
    let audio = match c.audio {
        AudioRoute::Pc => "this computer",
        AudioRoute::Phone => "the phone",
        AudioRoute::Unknown => "unknown",
    };
    println!(
        "call {}  {:?}  {dir} {who}  audio: {audio}  muted: {}",
        c.id,
        c.status,
        if c.muted { "yes" } else { "no" }
    );
}

fn print_env(env: &Environment) {
    println!("backend:          {:?} ({})", env.backend, env.platform);
    println!("Windows:          {}", env.os_version.as_deref().unwrap_or("n/a"));
    println!(
        "calls API:        {}",
        env.calls_contract.map(|c| format!("CallsPhoneContract {c}")).unwrap_or_else(|| "not present".into())
    );
    match &env.identity {
        Some(id) => println!("package identity: yes, {}", id.full_name),
        None => println!("package identity: NO"),
    }
    println!("Developer Mode:   {}", yes_no(env.developer_mode));
    println!("phone-call privacy setting: {}", env.phone_calls_consent.as_deref().unwrap_or("unknown"));
    let c = env.capabilities;
    let mut can: Vec<&str> = Vec::new();
    for (on, name) in [
        (c.register, "register"),
        (c.connect, "connect"),
        (c.disconnect, "disconnect"),
        (c.calls, "calls"),
        (c.answer, "answer"),
        (c.hang_up, "hang up"),
        (c.dial, "dial"),
        (c.route_audio, "route audio"),
        (c.mute, "mute"),
    ] {
        if on {
            can.push(name);
        }
    }
    println!("can:              {}", if can.is_empty() { "nothing (see below)".into() } else { can.join(", ") });
    if let Some(p) = &env.problem {
        println!("problem:          {p}");
    }
}

/// The plain explanation printed before any command when the real backend runs without identity.
fn explain_no_identity() {
    let status = package::status();
    eprintln!("NOTE: this program has no Windows package identity.");
    eprintln!("  Windows only lets a program with package identity register for, connect to or control a phone's calls.");
    eprintln!("  Listing phones and reading their state still works; register, connect, answer, dial and route will be refused.");
    match status {
        Ok(s) => eprintln!("  {}", s.advice(false)),
        Err(e) => eprintln!("  (could not check the identity package: {e})"),
    }
    eprintln!();
}

struct Runner {
    backend: Arc<dyn PhoneLineBackend>,
    fake: Option<Arc<FakeBackend>>,
    phone: Option<String>,
    call: Option<String>,
    json: bool,
}

impl Runner {
    fn phone_id(&self) -> Result<String, Error> {
        let list = self.backend.list_phones()?;
        if list.is_empty() {
            return Err(Error::PhoneNotFound(NO_PHONES.into()));
        }
        let p = find_phone(&list, self.phone.as_deref()).map_err(Error::PhoneNotFound)?;
        if self.phone.is_none() && list.len() > 1 && !self.json {
            eprintln!("(using {} - choose another with --phone)", p.name);
        }
        Ok(p.id.clone())
    }

    fn show_phone(&self, p: &PhoneStatus) {
        if self.json {
            print_json(p);
        } else {
            print_phone(0, p);
        }
    }

    fn show_call(&self, c: &LineCall) {
        if self.json {
            print_json(c);
        } else {
            print_call(c);
        }
    }

    /// Run one command. Errors come back for the caller to print.
    fn run(&self, cmd: &Cmd) -> Result<(), Error> {
        let call = self.call.as_deref();
        match cmd {
            Cmd::Env => {
                let env = self.backend.environment();
                if self.json { print_json(&env) } else { print_env(&env) }
            }
            Cmd::List => {
                let list = self.backend.list_phones()?;
                if self.json {
                    print_json(&list);
                } else if list.is_empty() {
                    println!("{NO_PHONES}");
                } else {
                    for (i, p) in list.iter().enumerate() {
                        print_phone(i, p);
                    }
                }
            }
            Cmd::Status => self.show_phone(&self.backend.status(&self.phone_id()?)?),
            Cmd::Access => self.show_phone(&self.backend.request_access(&self.phone_id()?)?),
            Cmd::Register => self.show_phone(&self.backend.register(&self.phone_id()?)?),
            Cmd::Unregister => self.show_phone(&self.backend.unregister(&self.phone_id()?)?),
            Cmd::Connect => self.show_phone(&self.backend.connect(&self.phone_id()?)?),
            Cmd::Disconnect => self.show_phone(&self.backend.disconnect(&self.phone_id()?)?),
            Cmd::Calls => {
                let calls = self.backend.calls(&self.phone_id()?)?;
                if self.json {
                    print_json(&calls);
                } else if calls.is_empty() {
                    println!("no calls");
                } else {
                    calls.iter().for_each(print_call);
                }
            }
            Cmd::Answer { to } => self.show_call(&self.backend.answer(&self.phone_id()?, call, *to)?),
            Cmd::Reject => {
                self.backend.reject(&self.phone_id()?, call)?;
                println!("declined");
            }
            Cmd::Hangup => {
                self.backend.hang_up(&self.phone_id()?, call)?;
                println!("hung up");
            }
            Cmd::Dial { number, to } => match self.backend.dial(&self.phone_id()?, number, *to)? {
                Some(c) => self.show_call(&c),
                None => println!("dialling (Windows did not hand back the call; `calls` or `watch` shows it)"),
            },
            Cmd::Route { to } => self.show_call(&self.backend.route_audio(&self.phone_id()?, call, *to)?),
            Cmd::Mute => self.show_call(&self.backend.set_muted(&self.phone_id()?, call, true)?),
            Cmd::Unmute => self.show_call(&self.backend.set_muted(&self.phone_id()?, call, false)?),
            Cmd::Watch => self.watch(),
            Cmd::Package(_) | Cmd::Scenarios => unreachable!("handled before a backend is opened"),
        }
        Ok(())
    }

    fn watch(&self) {
        let events = self.backend.subscribe();
        let start = Instant::now();
        let json = self.json;
        std::thread::spawn(move || {
            while let Ok(e) = events.recv() {
                if json {
                    println!("{}", serde_json::to_string(&serde_json::json!({ "event": e })).unwrap_or_default());
                    continue;
                }
                let t = start.elapsed().as_secs_f64();
                match &e {
                    PhoneLineEvent::PhoneAdded { phone } => println!("[{t:7.3}] EVENT phone added: {} ({:?})", phone.name, phone.state),
                    PhoneLineEvent::PhoneChanged { phone } => println!(
                        "[{t:7.3}] EVENT phone changed: {} -> {:?}{}",
                        phone.name,
                        phone.state,
                        phone.last_error.as_deref().map(|e| format!("  (last error: {e})")).unwrap_or_default()
                    ),
                    PhoneLineEvent::PhoneRemoved { phone_id } => println!("[{t:7.3}] EVENT phone removed: {phone_id}"),
                    PhoneLineEvent::CallsChanged { calls, .. } => {
                        if calls.is_empty() {
                            println!("[{t:7.3}] EVENT calls: none");
                        }
                        for c in calls {
                            print!("[{t:7.3}] EVENT ");
                            print_call(c);
                        }
                    }
                    PhoneLineEvent::BackendLost { message } => println!("[{t:7.3}] EVENT backend lost: {message}"),
                }
            }
        });
        if !json {
            println!("watching. Type a command and Enter (`help` lists them); end of input or `quit` stops.");
        }
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let line = line.trim().trim_start_matches('\u{feff}').to_string();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if !json {
                println!("> {line}");
            }
            match self.watch_command(&line) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => println!("error: {e}"),
            }
            // Let the events the command caused print before the next command's output.
            std::thread::sleep(Duration::from_millis(80));
        }
        std::thread::sleep(Duration::from_millis(150));
    }

    /// One line typed in `watch`. Returns false to stop.
    fn watch_command(&self, line: &str) -> Result<bool, Error> {
        let mut words = line.split_whitespace();
        let verb = words.next().unwrap_or("").to_ascii_lowercase();
        let rest: Vec<&str> = words.collect();
        let arg = rest.first().copied();
        let target = |s: Option<&str>| -> Result<Option<AudioTarget>, Error> { s.map(|s| s.parse::<AudioTarget>().map_err(Error::InvalidArgument)).transpose() };
        let fake = || self.fake.clone().ok_or_else(|| Error::InvalidArgument(format!("`{verb}` drives the fake; start with --fake to use it.")));
        match verb.as_str() {
            "quit" | "q" | "exit" => return Ok(false),
            "help" | "?" => println!(
                "commands: env list status access register unregister connect disconnect calls\n          answer [pc|phone]  reject  hangup  dial <number> [pc|phone]  route pc|phone  mute  unmute\n          sleep <ms>  quit\nfake only: ring [number] [name...]  remote-answer  remote-hangup  drop  take <app name>  release\n          fail <op> <message...>  fault <message...>  clear-fault"
            ),
            "sleep" => std::thread::sleep(Duration::from_millis(arg.and_then(|s| s.parse().ok()).unwrap_or(500))),
            "env" => self.run(&Cmd::Env)?,
            "list" => self.run(&Cmd::List)?,
            "status" => self.run(&Cmd::Status)?,
            "access" => self.run(&Cmd::Access)?,
            "register" => self.run(&Cmd::Register)?,
            "unregister" => self.run(&Cmd::Unregister)?,
            "connect" => self.run(&Cmd::Connect)?,
            "disconnect" => self.run(&Cmd::Disconnect)?,
            "calls" => self.run(&Cmd::Calls)?,
            "answer" | "a" => self.run(&Cmd::Answer { to: target(arg)? })?,
            "reject" | "r" => self.run(&Cmd::Reject)?,
            "hangup" | "h" => self.run(&Cmd::Hangup)?,
            "dial" | "d" => {
                let number = arg.ok_or_else(|| Error::InvalidArgument("dial needs a number".into()))?;
                self.run(&Cmd::Dial { number: number.into(), to: target(rest.get(1).copied())? })?
            }
            "route" => {
                let to = target(arg)?.ok_or_else(|| Error::InvalidArgument("route needs pc or phone".into()))?;
                self.run(&Cmd::Route { to })?
            }
            "pc" | "l" => self.run(&Cmd::Route { to: AudioTarget::Pc })?,
            "phone" | "p" => self.run(&Cmd::Route { to: AudioTarget::Phone })?,
            "mute" | "m" => self.run(&Cmd::Mute)?,
            "unmute" | "u" => self.run(&Cmd::Unmute)?,
            "ring" => {
                let name = (rest.len() > 1).then(|| rest[1..].join(" "));
                let c = fake()?.ring(&self.phone_id()?, Some(arg.unwrap_or("+15550100")), name.as_deref())?;
                println!("(fake) ringing: {}", c.id);
            }
            "remote-answer" => {
                fake()?.remote_answer(&self.phone_id()?)?;
                println!("(fake) the other party answered");
            }
            "remote-hangup" => {
                fake()?.remote_hang_up(&self.phone_id()?)?;
                println!("(fake) the other party hung up");
            }
            "drop" => {
                fake()?.drop_link(&self.phone_id()?)?;
                println!("(fake) the Bluetooth link dropped");
            }
            "take" => {
                let app = if rest.is_empty() { "Phone Link".to_string() } else { rest.join(" ") };
                fake()?.set_holder(&self.phone_id()?, Some(&app))?;
                println!("(fake) {app} took the phone's calls");
            }
            "release" => {
                fake()?.set_holder(&self.phone_id()?, None)?;
                println!("(fake) the other app released the phone");
            }
            "fail" => {
                let op: FakeOp = arg.ok_or_else(|| Error::InvalidArgument("fail needs an operation".into()))?.parse().map_err(Error::InvalidArgument)?;
                let msg = if rest.len() > 1 { rest[1..].join(" ") } else { "Scripted failure.".into() };
                fake()?.fail_next(op, &msg);
                println!("(fake) the next {op:?} will fail");
            }
            "fault" => {
                let msg = if rest.is_empty() { "Scripted fault.".to_string() } else { rest.join(" ") };
                fake()?.set_fault(&self.phone_id()?, Some(&msg))?;
            }
            "clear-fault" => fake()?.set_fault(&self.phone_id()?, None)?,
            other => println!("unknown command {other:?}; type help"),
        }
        Ok(true)
    }
}

fn main() {
    let cli = Cli::parse();

    match &cli.cmd {
        Cmd::Scenarios => {
            if cli.json {
                print_json(&SCENARIOS.iter().map(|(n, d)| serde_json::json!({ "name": n, "description": d })).collect::<Vec<_>>());
            } else {
                for (n, d) in SCENARIOS {
                    println!("{n:<20} {d}");
                }
            }
            return;
        }
        Cmd::Package(p) => {
            let r = match p {
                PackageCmd::Status => package::status().map(|s| {
                    if cli.json {
                        print_json(&s);
                    } else {
                        if s.registrations.is_empty() {
                            println!("{} is not registered for this user.", s.package_name);
                        }
                        for r in &s.registrations {
                            println!("registered: {}", r.full_name);
                            println!("  publisher:         {}", r.publisher);
                            println!("  package files:     {}", r.installed_path.as_deref().unwrap_or("?"));
                            println!("  external location: {}", r.external_path.as_deref().unwrap_or("? (not a package with external location)"));
                            println!("  development mode:  {}  signature: {}", yes_no(r.development_mode), r.signature.as_deref().unwrap_or("?"));
                        }
                        let id = axihub_phoneline::identity::current();
                        println!("this program: {}", s.this_exe_dir.as_deref().unwrap_or("?"));
                        println!("identity:     {}", id.as_ref().map(|i| i.full_name.as_str()).unwrap_or("none"));
                        println!("{}", s.advice(id.is_some()));
                    }
                }),
                PackageCmd::Register { msix, external } => package::register(msix, external).map(|_| println!("registered")),
                PackageCmd::Unregister => package::unregister().map(|n| println!("removed {n} registration(s)")),
            };
            if let Err(e) = r {
                fail(&e, cli.json);
            }
            return;
        }
        _ => {}
    }

    // Choose the backend: flags first, then AXIHUB_PHONELINE.
    let choice = match (&cli.fake, &cli.helper) {
        (Some(s), None) => BackendChoice::Fake(s.clone()),
        (fake, Some(exe)) => BackendChoice::Helper {
            exe: exe.clone(),
            args: fake.as_ref().map(|s| vec!["--fake".to_string(), s.clone()]).unwrap_or_default(),
        },
        (None, None) => BackendChoice::from_env(),
    };
    let (backend, fake): (Arc<dyn PhoneLineBackend>, Option<Arc<FakeBackend>>) = match &choice {
        // Built here rather than through `open` so `watch` can drive the fake's controls.
        BackendChoice::Fake(name) => match FakeConfig::scenario(name) {
            Some(cfg) => {
                let f = Arc::new(FakeBackend::new(cfg));
                (f.clone(), Some(f))
            }
            None => fail(&open(&choice).err().unwrap_or_else(|| Error::InvalidArgument(name.clone())), cli.json),
        },
        BackendChoice::Helper { exe, args } => match HelperBackend::spawn(exe, args) {
            Ok(h) => (Arc::new(h), None),
            Err(e) => fail(&e, cli.json),
        },
        BackendChoice::System => match open(&choice) {
            Ok(b) => (b, None),
            Err(e) => fail(&e, cli.json),
        },
    };

    let env = backend.environment();
    if !cli.json && env.identity.is_none() && matches!(env.backend, BackendKind::Windows | BackendKind::Helper) {
        explain_no_identity();
    } else if !cli.json && env.backend == BackendKind::Unsupported {
        eprintln!("NOTE: {}\n", env.problem.as_deref().unwrap_or("calls are not available here"));
    }

    let runner = Runner { backend, fake, phone: cli.phone.clone(), call: cli.call.clone(), json: cli.json };
    if let Err(e) = runner.run(&cli.cmd) {
        fail(&e, cli.json);
    }
}
