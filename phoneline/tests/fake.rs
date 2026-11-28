//! The phone-line state machine, driven through the `PhoneLineBackend` trait on the fake.

use axihub_phoneline::fake::{FakeBackend, FakeConfig, FakeOp, FakePhone};
use axihub_phoneline::{
    AccessStatus, AudioRoute, AudioTarget, CallDirection, CallStatus, PhoneLineBackend, PhoneLineEvent, PhoneState, Subscription,
};
use std::time::Duration;

const PIXEL: &str = "fake:pixel";

fn fake(scenario: &str) -> FakeBackend {
    let mut cfg = FakeConfig::scenario(scenario).unwrap();
    cfg.connect_delay = Duration::from_millis(5);
    FakeBackend::new(cfg)
}

fn drain(rx: &Subscription) -> Vec<PhoneLineEvent> {
    rx.try_iter().collect()
}

fn states(events: &[PhoneLineEvent]) -> Vec<PhoneState> {
    events
        .iter()
        .filter_map(|e| match e {
            PhoneLineEvent::PhoneChanged { phone } => Some(phone.state),
            _ => None,
        })
        .collect()
}

fn call_statuses(events: &[PhoneLineEvent]) -> Vec<Vec<CallStatus>> {
    events
        .iter()
        .filter_map(|e| match e {
            PhoneLineEvent::CallsChanged { calls, .. } => Some(calls.iter().map(|c| c.status).collect()),
            _ => None,
        })
        .collect()
}

#[test]
fn setup_goes_not_registered_registered_connecting_connected() {
    let f = fake("default");
    let rx = f.subscribe();
    let p = f.status(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::NotRegistered);
    assert_eq!(p.address.as_deref(), Some("AA:BB:CC:00:11:22"));
    assert_eq!(p.access, None);
    assert!(p.line.is_none());

    let p = f.register(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::Registered);
    assert_eq!(p.access, Some(AccessStatus::Allowed));

    let p = f.connect(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::Connected);
    assert!(p.line.as_ref().is_some_and(|l| l.can_dial));

    assert_eq!(states(&drain(&rx)), vec![PhoneState::Registered, PhoneState::Connecting, PhoneState::Connected]);

    // Connecting again is a no-op.
    assert_eq!(f.connect(PIXEL).unwrap().state, PhoneState::Connected);
    assert!(drain(&rx).is_empty());
}

#[test]
fn connect_needs_registration_first() {
    let f = fake("default");
    let e = f.connect(PIXEL).unwrap_err();
    assert_eq!(e.kind(), "not_registered");
    assert!(e.to_string().contains("Register it first"));
}

#[test]
fn incoming_call_answer_route_and_hang_up() {
    let f = fake("ready");
    let rx = f.subscribe();
    let ring = f.ring(PIXEL, Some("+15550100"), Some("Test caller")).unwrap();
    assert_eq!(ring.status, CallStatus::Incoming);
    assert_eq!(ring.direction, CallDirection::Incoming);
    assert_eq!(f.calls(PIXEL).unwrap().len(), 1);

    let c = f.answer(PIXEL, None, None).unwrap();
    assert_eq!(c.status, CallStatus::Talking);
    assert_eq!(c.audio, AudioRoute::Pc, "answering on the hands-free device brings the audio here");

    let c = f.route_audio(PIXEL, None, AudioTarget::Phone).unwrap();
    assert_eq!(c.audio, AudioRoute::Phone);
    let c = f.route_audio(PIXEL, Some(&c.id), AudioTarget::Pc).unwrap();
    assert_eq!(c.audio, AudioRoute::Pc);

    let c = f.set_muted(PIXEL, None, true).unwrap();
    assert!(c.muted);

    f.hang_up(PIXEL, None).unwrap();
    assert!(f.calls(PIXEL).unwrap().is_empty());

    use CallStatus::*;
    assert_eq!(
        call_statuses(&drain(&rx)),
        vec![vec![Incoming], vec![Talking], vec![Talking], vec![Talking], vec![Talking], vec![Ended], vec![]],
        "every change is a snapshot; an ended call shows once, then the list is empty"
    );
}

#[test]
fn answer_can_leave_audio_on_the_phone() {
    let f = fake("ready");
    f.ring(PIXEL, None, None).unwrap();
    let c = f.answer(PIXEL, None, Some(AudioTarget::Phone)).unwrap();
    assert_eq!(c.audio, AudioRoute::Phone);
    assert!(c.number.is_none());
}

#[test]
fn reject_and_remote_hang_up() {
    let f = fake("ready");
    f.ring(PIXEL, Some("+15550100"), None).unwrap();
    f.reject(PIXEL, None).unwrap();
    assert!(f.calls(PIXEL).unwrap().is_empty());

    f.ring(PIXEL, Some("+15550100"), None).unwrap();
    f.remote_hang_up(PIXEL).unwrap();
    assert!(f.calls(PIXEL).unwrap().is_empty());
    assert_eq!(f.remote_hang_up(PIXEL).unwrap_err().kind(), "no_call");
}

#[test]
fn dial_then_the_other_party_answers() {
    let f = fake("ready");
    let c = f.dial(PIXEL, "+1 555 0100", None).unwrap().unwrap();
    assert_eq!(c.status, CallStatus::Dialing);
    assert_eq!(c.direction, CallDirection::Outgoing);
    assert_eq!(c.number.as_deref(), Some("+15550100"));
    let c = f.remote_answer(PIXEL).unwrap();
    assert_eq!(c.status, CallStatus::Talking);
    f.hang_up(PIXEL, Some(&c.id)).unwrap();
    assert!(f.calls(PIXEL).unwrap().is_empty());
}

#[test]
fn bad_numbers_are_refused_before_anything_happens() {
    let f = fake("ready");
    let e = f.dial(PIXEL, "call me", None).unwrap_err();
    assert_eq!(e.kind(), "invalid_argument");
    assert!(f.calls(PIXEL).unwrap().is_empty());
}

#[test]
fn nothing_to_act_on_is_a_clear_error() {
    let f = fake("ready");
    for e in [
        f.answer(PIXEL, None, None).unwrap_err(),
        f.reject(PIXEL, None).unwrap_err(),
        f.hang_up(PIXEL, None).unwrap_err(),
        f.route_audio(PIXEL, None, AudioTarget::Pc).unwrap_err(),
        f.set_muted(PIXEL, None, true).unwrap_err(),
    ] {
        assert_eq!(e.kind(), "no_call");
        assert!(e.to_string().contains("Pixel phone"), "{e}");
    }
    let e = f.answer(PIXEL, Some("fake-call-99"), None).unwrap_err();
    assert_eq!(e.kind(), "no_call");
    // A "nothing to act on" error is not a fault of the phone.
    assert!(f.status(PIXEL).unwrap().last_error.is_none());
}

#[test]
fn calls_need_a_connected_link() {
    let f = fake("default");
    f.register(PIXEL).unwrap();
    assert_eq!(f.ring(PIXEL, None, None).unwrap_err().kind(), "not_connected");
    assert_eq!(f.dial(PIXEL, "+15550100", None).unwrap_err().kind(), "not_connected");
}

#[test]
fn no_identity_refuses_everything_but_listing() {
    let f = fake("no-identity");
    let list = f.list_phones().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].state, PhoneState::NoIdentity);
    for e in [f.request_access(PIXEL).unwrap_err(), f.register(PIXEL).unwrap_err(), f.connect(PIXEL).unwrap_err()] {
        assert_eq!(e.kind(), "no_identity");
        assert!(e.to_string().contains("package identity"));
    }
    let env = f.environment();
    assert!(env.identity.is_none());
    assert!(!env.capabilities.register);
    assert!(env.problem.unwrap().contains("package identity"));
}

#[test]
fn another_app_holding_the_phone_denies_access() {
    let f = fake("held-by-other-app");
    let rx = f.subscribe();
    let e = f.register(PIXEL).unwrap_err();
    assert_eq!(e.kind(), "access_denied");
    assert!(e.to_string().contains("Phone Link"));
    let p = f.status(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::AccessDenied);
    assert_eq!(p.access, Some(AccessStatus::DeniedBySystem));
    assert_eq!(states(&drain(&rx)), vec![PhoneState::AccessDenied]);

    // The other app lets go (Phone Link's calls turned off): registering works at once.
    f.set_holder(PIXEL, None).unwrap();
    assert_eq!(f.register(PIXEL).unwrap().state, PhoneState::Registered);
}

#[test]
fn another_app_taking_the_phone_drops_our_registration() {
    let f = fake("ready");
    f.ring(PIXEL, None, None).unwrap();
    f.set_holder(PIXEL, Some("Phone Link")).unwrap();
    let p = f.status(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::AccessDenied);
    assert_eq!(p.registered, Some(false));
    assert!(f.calls(PIXEL).unwrap().is_empty());
}

#[test]
fn unregister_releases_the_phone_and_its_calls() {
    let f = fake("ready");
    f.ring(PIXEL, None, None).unwrap();
    let rx = f.subscribe();
    let p = f.unregister(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::NotRegistered);
    assert!(p.line.is_none());
    let ev = drain(&rx);
    assert!(ev.iter().any(|e| matches!(e, PhoneLineEvent::CallsChanged { calls, .. } if calls.is_empty())));
}

#[test]
fn disconnect_is_not_supported_like_windows_unless_linux_like() {
    let f = fake("ready");
    let e = f.disconnect(PIXEL).unwrap_err();
    assert_eq!(e.kind(), "not_supported");
    assert!(e.to_string().contains("unregister"));
    assert!(!f.environment().capabilities.disconnect);

    let mut cfg = FakeConfig::scenario("linux-like").unwrap();
    cfg.connect_delay = Duration::ZERO;
    let l = FakeBackend::new(cfg);
    assert!(l.environment().capabilities.disconnect);
    l.register(PIXEL).unwrap();
    l.connect(PIXEL).unwrap();
    assert_eq!(l.disconnect(PIXEL).unwrap().state, PhoneState::Registered);
}

#[test]
fn link_drop_loses_calls_but_keeps_registration() {
    let f = fake("ready");
    f.ring(PIXEL, None, None).unwrap();
    f.answer(PIXEL, None, None).unwrap();
    let rx = f.subscribe();
    f.drop_link(PIXEL).unwrap();
    let p = f.status(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::Registered);
    assert!(p.last_error.unwrap().contains("dropped"));
    let ev = drain(&rx);
    assert_eq!(call_statuses(&ev), vec![vec![CallStatus::Lost], vec![]]);
    // Reconnecting clears the error.
    assert!(f.connect(PIXEL).unwrap().last_error.is_none());
}

#[test]
fn scripted_failures_happen_once_and_are_remembered() {
    let f = fake("default");
    f.register(PIXEL).unwrap();
    f.fail_next(FakeOp::Connect, "The phone did not answer the hands-free connection.");
    let rx = f.subscribe();
    let e = f.connect(PIXEL).unwrap_err();
    assert_eq!(e.kind(), "platform");
    let p = f.status(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::Registered);
    assert_eq!(p.last_error.as_deref(), Some("The phone did not answer the hands-free connection."));
    assert_eq!(states(&drain(&rx)), vec![PhoneState::Connecting, PhoneState::Registered]);
    // The next attempt works.
    assert_eq!(f.connect(PIXEL).unwrap().state, PhoneState::Connected);
}

#[test]
fn a_phone_that_will_not_route_audio_to_the_pc() {
    let f = fake("no-audio-routing");
    f.ring(PIXEL, None, None).unwrap();
    let e = f.answer(PIXEL, None, Some(AudioTarget::Pc)).unwrap_err();
    assert_eq!(e.kind(), "call_failed");
    let c = f.answer(PIXEL, None, Some(AudioTarget::Phone)).unwrap();
    assert_eq!(c.audio, AudioRoute::Phone);
    assert_eq!(f.route_audio(PIXEL, None, AudioTarget::Pc).unwrap_err().kind(), "call_failed");
}

#[test]
fn faults_put_a_phone_in_the_error_state() {
    let f = fake("ready");
    f.set_fault(PIXEL, Some("Windows could not open this phone.")).unwrap();
    let p = f.status(PIXEL).unwrap();
    assert_eq!(p.state, PhoneState::Error);
    assert_eq!(p.detail, "Windows could not open this phone.");
    assert_eq!(f.connect(PIXEL).unwrap_err().kind(), "platform");
    f.set_fault(PIXEL, None).unwrap();
    assert_eq!(f.status(PIXEL).unwrap().state, PhoneState::Connected);
}

#[test]
fn unsupported_system() {
    let f = fake("unsupported");
    assert_eq!(f.status(PIXEL).unwrap().state, PhoneState::Unsupported);
    assert_eq!(f.register(PIXEL).unwrap_err().kind(), "unsupported");
    assert!(f.environment().calls_contract.is_none());
}

#[test]
fn phones_come_and_go() {
    let f = fake("no-phones");
    assert!(f.list_phones().unwrap().is_empty());
    let rx = f.subscribe();
    f.add_phone(FakePhone::work());
    assert_eq!(f.list_phones().unwrap()[0].name, "Work phone");
    f.remove_phone("fake:work").unwrap();
    assert_eq!(f.status("fake:work").unwrap_err().kind(), "phone_not_found");
    let ev = drain(&rx);
    assert!(matches!(ev[0], PhoneLineEvent::PhoneAdded { .. }));
    assert!(matches!(ev[1], PhoneLineEvent::PhoneRemoved { .. }));
}

#[test]
fn two_phones_are_independent() {
    let f = fake("two-phones");
    f.register(PIXEL).unwrap();
    f.connect(PIXEL).unwrap();
    assert_eq!(f.status("fake:work").unwrap().state, PhoneState::NotRegistered);
    f.ring(PIXEL, None, None).unwrap();
    assert!(f.calls("fake:work").unwrap().is_empty());
}

#[test]
fn ids_match_case_insensitively() {
    let f = fake("ready");
    assert_eq!(f.status("FAKE:PIXEL").unwrap().id, PIXEL);
}
