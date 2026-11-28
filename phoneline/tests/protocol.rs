//! The helper protocol end to end: a `HelperBackend` talking to `serve` over in-process pipes,
//! and to the real `axihub-phoneline-host` binary running the fake.

use axihub_phoneline::fake::{FakeBackend, FakeConfig};
use axihub_phoneline::protocol::{HelperBackend, serve};
use axihub_phoneline::{AudioTarget, BackendKind, CallStatus, PhoneLineBackend, PhoneLineEvent, PhoneState};
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const PIXEL: &str = "fake:pixel";

/// A helper in a thread: `serve` on one end of two pipes, the client on the other.
fn pair(fake: Arc<FakeBackend>) -> HelperBackend {
    let (req_r, req_w) = std::io::pipe().unwrap();
    let (resp_r, resp_w) = std::io::pipe().unwrap();
    std::thread::spawn(move || {
        let _ = serve(fake, BufReader::new(req_r), resp_w);
    });
    HelperBackend::connect(BufReader::new(resp_r), req_w).unwrap()
}

fn quick(scenario: &str) -> Arc<FakeBackend> {
    let mut cfg = FakeConfig::scenario(scenario).unwrap();
    cfg.connect_delay = Duration::from_millis(5);
    Arc::new(FakeBackend::new(cfg))
}

#[test]
fn every_operation_crosses_the_pipe() {
    let fake = quick("default");
    let h = pair(fake.clone());
    assert_eq!(h.environment().backend, BackendKind::Fake, "the hello carries the helper's environment");
    let events = h.subscribe();

    assert_eq!(h.list_phones().unwrap().len(), 1);
    assert_eq!(h.request_access(PIXEL).unwrap().state, PhoneState::NotRegistered);
    assert_eq!(h.register(PIXEL).unwrap().state, PhoneState::Registered);
    assert_eq!(h.connect(PIXEL).unwrap().state, PhoneState::Connected);

    fake.ring(PIXEL, Some("+15550100"), None).unwrap();
    let c = h.answer(PIXEL, None, Some(AudioTarget::Pc)).unwrap();
    assert_eq!(c.status, CallStatus::Talking);
    assert_eq!(h.route_audio(PIXEL, None, AudioTarget::Phone).unwrap().audio, axihub_phoneline::AudioRoute::Phone);
    assert!(h.set_muted(PIXEL, None, true).unwrap().muted);
    assert_eq!(h.calls(PIXEL).unwrap().len(), 1);
    h.hang_up(PIXEL, None).unwrap();

    let d = h.dial(PIXEL, "+15550100", None).unwrap().unwrap();
    assert_eq!(d.status, CallStatus::Dialing);
    h.hang_up(PIXEL, Some(&d.id)).unwrap();
    fake.ring(PIXEL, None, None).unwrap();
    h.reject(PIXEL, None).unwrap();
    assert_eq!(h.status(PIXEL).unwrap().state, PhoneState::Connected);
    assert_eq!(h.unregister(PIXEL).unwrap().state, PhoneState::NotRegistered);

    // Errors keep their kind and words.
    let e = h.disconnect(PIXEL).unwrap_err();
    assert_eq!(e.kind(), "not_supported");
    let e = h.status("nope").unwrap_err();
    assert_eq!(e.kind(), "phone_not_found");

    // Events arrive too.
    std::thread::sleep(Duration::from_millis(300));
    let got: Vec<PhoneLineEvent> = events.try_iter().collect();
    assert!(got.iter().any(|e| matches!(e, PhoneLineEvent::PhoneChanged { phone } if phone.state == PhoneState::Connected)));
    assert!(got.iter().any(|e| matches!(e, PhoneLineEvent::CallsChanged { calls, .. } if calls.iter().any(|c| c.status == CallStatus::Incoming))));
}

#[test]
fn a_helper_that_goes_away_is_reported() {
    let (req_r, req_w) = std::io::pipe().unwrap();
    let (resp_r, mut resp_w) = std::io::pipe().unwrap();
    // A pretend helper: greets, then dies without answering.
    let t = std::thread::spawn(move || {
        let fake = quick("default");
        let env = fake.environment();
        let hello = serde_json::json!({ "type": "hello", "protocol": 1, "environment": env });
        writeln!(resp_w, "{hello}").unwrap();
        drop(req_r);
        // resp_w drops here: the helper's stdout closes.
    });
    let h = HelperBackend::connect(BufReader::new(resp_r), req_w).unwrap();
    let events = h.subscribe();
    t.join().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let e = h.list_phones().unwrap_err();
    assert_eq!(e.kind(), "helper");
    assert!(!h.is_alive());
    assert!(h.environment().problem.unwrap().contains("stopped"));
    assert!(events.try_iter().any(|e| matches!(e, PhoneLineEvent::BackendLost { .. })));
}

#[test]
fn a_wrong_protocol_version_is_refused() {
    let (_req_r, req_w) = std::io::pipe().unwrap();
    let (resp_r, mut resp_w) = std::io::pipe().unwrap();
    let env = quick("default").environment();
    writeln!(resp_w, "{}", serde_json::json!({ "type": "hello", "protocol": 99, "environment": env })).unwrap();
    let e = HelperBackend::connect(BufReader::new(resp_r), req_w).err().unwrap();
    assert_eq!(e.kind(), "helper");
    assert!(e.to_string().contains("protocol 99"));
}

#[test]
fn garbage_requests_get_an_answer_not_silence() {
    let (req_r, mut req_w) = std::io::pipe().unwrap();
    let (resp_r, resp_w) = std::io::pipe().unwrap();
    let fake = quick("default");
    std::thread::spawn(move || {
        let _ = serve(fake, BufReader::new(req_r), resp_w);
    });
    writeln!(req_w, r#"{{"id":5,"op":"fly"}}"#).unwrap();
    drop(req_w);
    let lines: Vec<String> = std::io::BufRead::lines(BufReader::new(resp_r)).map(|l| l.unwrap()).collect();
    assert!(lines[0].contains("\"hello\""));
    assert!(lines[1].contains("\"id\":5") && lines[1].contains("\"kind\":\"helper\""), "{}", lines[1]);
}

#[test]
fn the_real_host_binary_runs_the_fake() {
    let exe = Path::new(env!("CARGO_BIN_EXE_axihub-phoneline-host"));
    let h = HelperBackend::spawn(exe, &["--fake".into(), "ready".into()]).unwrap();
    assert_eq!(h.environment().backend, BackendKind::Fake);
    let phones = h.list_phones().unwrap();
    assert_eq!(phones[0].state, PhoneState::Connected);
    let d = h.dial(PIXEL, "+15550100", Some(AudioTarget::Pc)).unwrap().unwrap();
    assert_eq!(d.audio, axihub_phoneline::AudioRoute::Pc);
    h.hang_up(PIXEL, None).unwrap();
    drop(h); // closes stdin; the host exits
}
