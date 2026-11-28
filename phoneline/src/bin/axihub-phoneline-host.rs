//! `axihub-phoneline-host`: the helper the desktop app starts. It is the program the identity
//! package names, so it is the one that runs with package identity and owns the phone line. It
//! speaks the JSON-lines protocol of `axihub_phoneline::protocol` on stdin/stdout and exits when
//! stdin closes.
//!
//! A GUI-subsystem program on Windows, so Windows never opens a console window for it (the app
//! starts it with pipes; Windows itself may start it for a phone call, see below).
//!
//! Arguments: none for the real backend, `--fake [SCENARIO]` for the scripted fake.

#![cfg_attr(windows, windows_subsystem = "windows")]

use axihub_phoneline::backend::{BackendChoice, open};
use axihub_phoneline::{identity, protocol};
use std::io::BufReader;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // The identity package declares `windows.phoneCallActivation` (as Phone Link does), so
    // Windows may start this program with no arguments when a call begins. Nothing is listening
    // on its pipes then; the desktop app's own helper instance handles the call. Leave quietly.
    if args.is_empty() && identity::launched_for_phone_call() {
        return;
    }

    let choice = match args.first().map(String::as_str) {
        None => BackendChoice::from_env(),
        Some("--fake") => BackendChoice::Fake(args.get(1).cloned().unwrap_or_else(|| "default".into())),
        Some("--version") => {
            println!("axihub-phoneline-host {} (protocol {})", env!("CARGO_PKG_VERSION"), protocol::PROTOCOL_VERSION);
            return;
        }
        Some(other) => {
            eprintln!("unknown argument {other}; expected nothing, --fake [SCENARIO] or --version");
            std::process::exit(64);
        }
    };
    // A helper must never become a helper itself.
    let choice = match choice {
        BackendChoice::Helper { .. } => BackendChoice::System,
        c => c,
    };
    let backend = match open(&choice) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let stdin = std::io::stdin();
    let code = match protocol::serve(backend, BufReader::new(stdin.lock()), std::io::stdout()) {
        Ok(()) => 0,
        Err(_) => 1,
    };
    std::process::exit(code);
}
