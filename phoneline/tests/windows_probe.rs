//! The real Windows implementation, read-only, from a test process (which has no package
//! identity). It must report "no identity" and refuse to change anything, without panicking,
//! whether or not a phone is paired and in range.
#![cfg(windows)]

use axihub_phoneline::{BackendKind, PhoneState, open_system};

#[test]
fn without_identity_it_explains_and_refuses() {
    let b = open_system();
    let env = b.environment();
    assert!(env.identity.is_none(), "the test runner has no package identity");
    assert!(env.problem.is_some());
    assert!(!env.capabilities.register);
    if env.backend == BackendKind::Unsupported {
        // An older Windows: everything says so.
        assert!(env.problem.unwrap().contains("Windows 11"));
        return;
    }
    assert_eq!(env.backend, BackendKind::Windows);
    assert!(env.calls_contract.unwrap() >= axihub_phoneline::win::MIN_CALLS_CONTRACT);

    // Listing works without identity; each phone is reported as `no_identity`.
    let phones = b.list_phones().expect("listing needs no identity");
    for p in &phones {
        assert_eq!(p.state, PhoneState::NoIdentity, "{p:?}");
        // These fail before reaching Windows, so nothing on the system changes.
        assert_eq!(b.register(&p.id).unwrap_err().kind(), "no_identity");
        assert_eq!(b.connect(&p.id).unwrap_err().kind(), "no_identity");
        assert_eq!(b.dial(&p.id, "+15550100", None).unwrap_err().kind(), "no_identity");
    }
    assert_eq!(b.status("no-such-phone").unwrap_err().kind(), "phone_not_found");
}

#[test]
fn identity_detection_says_none() {
    assert!(axihub_phoneline::identity::current().is_none());
    assert!(!axihub_phoneline::identity::launched_for_phone_call());
}

#[test]
fn package_status_is_read_only_and_works() {
    let s = axihub_phoneline::package::status().expect("listing this user's packages needs no elevation");
    assert_eq!(s.package_name, "AxiHub.PhoneLine");
    assert!(!s.advice(false).is_empty());
}
