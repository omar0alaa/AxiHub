mod common;

use axihub_devicetools::devices::{ConnectionType, DeviceEvent, DeviceState};
use axihub_devicetools::{AdbOptions, WatchOptions, WirelessSupport};
use axihub_devicetools::identity::{IdentitySource, IdentityStatus, KnownDevice};
use axihub_devicetools::wireless::{GrantOutcome, WirelessDebugging};
use axihub_devicetools::worker::{WorkerStart, WorkerStatus, WorkerStop};
use axihub_devicetools::Error;
use common::*;
use serde_json::json;
use std::time::Duration;

const WL: &str = "adb-0a1b2c3d-xYz9Ab._adb-tls-connect._tcp";

#[tokio::test]
async fn lists_usb_and_wireless_devices_with_details() {
    let fake = Fake::new(json!({ "devices": [tablet("TABLET0SERIAL001"), phone(WL)] }));
    let devs = fake.adb().list_devices().await.unwrap();
    assert_eq!(devs.len(), 2);

    let t = devs.iter().find(|d| d.serial == "TABLET0SERIAL001").unwrap();
    assert_eq!(t.connection, ConnectionType::Usb);
    assert_eq!(t.state, DeviceState::Online);
    assert_eq!(t.model.as_deref(), Some("SLG-W09"));
    assert_eq!(t.manufacturer.as_deref(), Some("HUAWEI"));
    assert_eq!(t.android_version.as_deref(), Some("12"));
    assert_eq!(t.api_level, Some(31));
    assert_eq!(t.addresses, vec!["10.0.0.85"]);
    assert!(t.problem.is_none());

    let p = devs.iter().find(|d| d.serial == WL).unwrap();
    assert_eq!(p.connection, ConnectionType::WirelessMdns);
    assert_eq!(p.api_level, Some(36));
    assert_eq!(p.android_version.as_deref(), Some("16"));
    assert_eq!(p.display_name(), "OnePlus PJE110");

    // Serialisable for the desktop app.
    let j = serde_json::to_value(&devs).unwrap();
    assert_eq!(j[0]["connection"], "usb");
}

#[tokio::test]
async fn unauthorised_and_offline_devices_say_what_to_do() {
    let fake = Fake::new(json!({ "devices": [
        { "serial": "USBUNAUTH", "state": "unauthorized" },
        { "serial": "10.0.0.9:5555", "state": "offline" },
        { "serial": "NOPERM", "state": "no permissions" },
    ] }));
    let adb = fake.adb();
    let devs = adb.list_devices().await.unwrap();
    let get = |s: &str| devs.iter().find(|d| d.serial == s).unwrap();

    assert_eq!(get("USBUNAUTH").state, DeviceState::Unauthorized);
    assert!(get("USBUNAUTH").problem.as_ref().unwrap().action.contains("Allow USB debugging"));
    assert_eq!(get("10.0.0.9:5555").state, DeviceState::Offline);
    assert!(get("10.0.0.9:5555").problem.as_ref().unwrap().action.contains("wireless debugging"));
    assert_eq!(get("NOPERM").state, DeviceState::NoPermissions);

    // A command against them gives the same advice as an error.
    let e = adb.shell("USBUNAUTH", "getprop", Duration::from_secs(5)).await.unwrap_err();
    match e {
        Error::DeviceNotReady { action, .. } => assert!(action.contains("Allow USB debugging"), "{action}"),
        other => panic!("{other}"),
    }
    let e = adb.shell("10.0.0.9:5555", "getprop", Duration::from_secs(5)).await.unwrap_err();
    assert!(matches!(e, Error::DeviceNotReady { .. }), "{e}");
    let e = adb.shell("MISSING", "getprop", Duration::from_secs(5)).await.unwrap_err();
    assert!(matches!(e, Error::DeviceNotFound(_)), "{e}");
}

#[tokio::test]
async fn the_same_phone_over_usb_and_wireless_is_one_entry() {
    let mut usb = phone("0a1b2c3d");
    usb["ip"] = json!([]);
    let fake = Fake::new(json!({ "devices": [phone(WL), usb] }));
    let devs = fake.adb().list_devices().await.unwrap();
    assert_eq!(devs.len(), 1);
    assert_eq!(devs[0].serial, "0a1b2c3d", "USB preferred");
    assert_eq!(devs[0].alternate_serials, vec![WL.to_string()]);
    assert_eq!(devs[0].addresses, vec!["10.0.0.27"], "addresses are merged");
}

#[tokio::test]
async fn discovery_pairing_and_connecting() {
    let fake = Fake::new(json!({
        "devices": [phone(WL)],
        "mdns": [
            ["adb-0a1b2c3d-xYz9Ab", "_adb-tls-connect._tcp", "10.0.0.27:37013"],
            ["adb-0a1b2c3d-pair", "_adb-tls-pairing._tcp", "10.0.0.27:40111"]
        ],
        "pair_code": "123456"
    }));
    let adb = fake.adb();
    let found = adb.discover_wireless().await.unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].address, "10.0.0.27:37013");

    assert!(adb.pair("10.0.0.27:40111", "123456").await.unwrap().message.contains("Successfully paired"));
    match adb.pair("10.0.0.27:40111", "000000").await.unwrap_err() {
        Error::PairFailed { message } => assert!(message.contains("Wrong password") && message.contains("pairing dialog"), "{message}"),
        other => panic!("{other}"),
    }
    assert!(matches!(adb.pair("10.0.0.27:40111", "12345").await.unwrap_err(), Error::InvalidArgument(_)));
    assert!(matches!(adb.pair("nonsense", "123456").await.unwrap_err(), Error::InvalidArgument(_)));

    assert!(!adb.connect("10.0.0.27:37013").await.unwrap().already_connected);
    match adb.connect("10.0.0.27:1").await.unwrap_err() {
        Error::ConnectFailed { message, .. } => assert!(message.contains("Connection refused")),
        other => panic!("{other}"),
    }
}

#[tokio::test]
async fn discovery_reports_when_mdns_is_unavailable() {
    let fake = Fake::new(json!({ "mdns_available": false }));
    let e = fake.adb().discover_wireless().await.unwrap_err();
    assert!(matches!(e, Error::DiscoveryUnavailable(_)), "{e}");
}

async fn next(w: &mut axihub_devicetools::DeviceWatcher) -> DeviceEvent {
    tokio::time::timeout(Duration::from_secs(30), w.next()).await.expect("no event").unwrap()
}

#[tokio::test]
async fn watcher_reports_added_changed_removed() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let mut w = fake.adb().watch_devices(Duration::from_millis(150));
    // No server was running: the watcher starts it and says so before anything else.
    match next(&mut w).await {
        DeviceEvent::ServerStarted { port, replaced } => assert_eq!((port, replaced), (fake.port, false)),
        other => panic!("{other:?}"),
    }
    match next(&mut w).await {
        DeviceEvent::Added(d) => assert_eq!((d.serial.as_str(), d.api_level), ("TAB1", Some(31))),
        other => panic!("{other:?}"),
    }
    // A second device is plugged in.
    fake.set(json!({ "devices": [tablet("TAB1"), phone("PHONE1")] }));
    match next(&mut w).await {
        DeviceEvent::Added(d) => assert_eq!(d.serial, "PHONE1"),
        other => panic!("{other:?}"),
    }
    // The tablet loses its authorisation.
    fake.set(json!({ "devices": [{ "serial": "TAB1", "state": "unauthorized" }, phone("PHONE1")] }));
    match next(&mut w).await {
        DeviceEvent::Changed(d) => {
            assert_eq!(d.serial, "TAB1");
            assert_eq!(d.state, DeviceState::Unauthorized);
            assert!(d.problem.is_some());
        }
        other => panic!("{other:?}"),
    }
    // The phone is unplugged.
    fake.set(json!({ "devices": [{ "serial": "TAB1", "state": "unauthorized" }] }));
    match next(&mut w).await {
        DeviceEvent::Removed { serial } => assert_eq!(serial, "PHONE1"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn watcher_survives_a_server_that_cannot_be_used() {
    let fake = Fake::new(json!({}));
    // A foreign protocol server: the watcher reports an error once and keeps going.
    let mut theirs = std::process::Command::new(fake.path().join(exe_name("adb")))
        .args(["fork-server", "40"])
        .env("ANDROID_ADB_SERVER_PORT", fake.port.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_until(Duration::from_secs(5), || fake.server_version() == Some(40)).await);
    let mut w = fake.adb().watch_devices(Duration::from_millis(100));
    match tokio::time::timeout(Duration::from_secs(5), w.next()).await.unwrap().unwrap() {
        DeviceEvent::Error { message } => assert!(message.contains("different protocol")),
        other => panic!("{other:?}"),
    }
    // No second identical error while nothing changes.
    assert!(tokio::time::timeout(Duration::from_millis(600), w.next()).await.is_err());
    kill_server(fake.port);
    let _ = theirs.wait();
}

fn with_axihub(mut d: serde_json::Value, files: serde_json::Value) -> serde_json::Value {
    d["packages"] = json!({ "dev.axihub": "0.2.0" });
    d["files"] = files;
    d
}

#[tokio::test]
async fn identity_from_the_file_with_every_failure_mode() {
    let path = "/sdcard/Android/data/dev.axihub/files/axihub-device.json";
    let good = format!(r#"{{"device_id": "{ID}", "name": "Pixel phone", "app_version": "0.3.0"}}"#);
    let fake = Fake::new(json!({ "devices": [
        with_axihub(phone("GOOD"), json!({ path: good })),
        with_axihub(phone("NOFILE"), json!({})),
        phone("NOAPP"),
        with_axihub(phone("BADJSON"), json!({ path: "{ not json" })),
        with_axihub(phone("SHORTID"), json!({ path: r#"{"device_id":"abc"}"# })),
    ] }));
    let adb = fake.adb();

    let (st, id) = adb.read_identity("GOOD").await.unwrap();
    assert_eq!(st, IdentityStatus::Found);
    let id = id.unwrap();
    assert_eq!((id.device_id.as_str(), id.name.as_deref(), id.app_version.as_deref()), (ID, Some("Pixel phone"), Some("0.3.0")));
    assert_eq!(id.source, IdentitySource::File);

    assert_eq!(adb.read_identity("NOFILE").await.unwrap().0, IdentityStatus::FileMissing);
    assert_eq!(adb.read_identity("NOAPP").await.unwrap().0, IdentityStatus::AppNotInstalled);
    assert!(matches!(adb.read_identity("BADJSON").await.unwrap().0, IdentityStatus::Invalid(_)));
    assert!(matches!(adb.read_identity("SHORTID").await.unwrap().0, IdentityStatus::Invalid(_)));
}

#[tokio::test]
async fn identities_resolve_by_file_then_by_ip() {
    let path = "/sdcard/Android/data/dev.axihub/files/axihub-device.json";
    let mut by_file = with_axihub(phone("BYFILE"), json!({ path: format!(r#"{{"device_id":"{ID}"}}"#) }));
    by_file["ip"] = json!(["10.0.0.50"]);
    let mut old_app = with_axihub(tablet("OLDAPP"), json!({}));
    old_app["ip"] = json!(["10.0.0.85"]);
    let mut stranger = tablet("STRANGER");
    stranger["ip"] = json!(["10.9.9.9"]);
    stranger["props"]["ro.serialno"] = json!("STRANGER");
    let fake = Fake::new(json!({ "devices": [by_file, old_app, stranger] }));
    let adb = fake.adb();

    let other_id = "f".repeat(64);
    let known = vec![
        KnownDevice { device_id: other_id.clone(), name: Some("Tablet".into()), addresses: vec!["10.0.0.85".into(), "fe80::1".into()] },
        // The file's own device is also known, by an address it no longer has: the file wins.
        KnownDevice { device_id: ID.into(), name: None, addresses: vec!["10.0.0.99".into()] },
    ];
    let mut devs = adb.list_devices().await.unwrap();
    adb.resolve_identities(&mut devs, &known).await;
    let get = |s: &str| devs.iter().find(|d| d.serial == s).unwrap();

    assert_eq!(get("BYFILE").axihub.as_ref().unwrap().device_id, ID);
    assert_eq!(get("BYFILE").identity_status, IdentityStatus::Found);

    let t = get("OLDAPP");
    assert_eq!(t.axihub.as_ref().unwrap().device_id, other_id);
    assert_eq!(t.axihub.as_ref().unwrap().source, IdentitySource::IpAddress);
    assert_eq!(t.identity_status, IdentityStatus::MatchedByIp);

    // No file, no known address: no identity, and the reason is kept.
    let s = get("STRANGER");
    assert!(s.axihub.is_none());
    assert_eq!(s.identity_status, IdentityStatus::AppNotInstalled);
}

#[tokio::test]
async fn worker_status_start_stop() {
    let mut with_class = with_axihub(phone("OK"), json!({}));
    with_class["worker_class"] = json!(true);
    let no_class = with_axihub(phone("NOCLASS"), json!({}));
    let fake = Fake::new(json!({ "devices": [with_class, no_class, phone("NOAPP")] }));
    let adb = fake.adb();

    assert_eq!(adb.worker_status("OK").await.unwrap(), WorkerStatus::NotRunning);
    match adb.worker_start("OK").await.unwrap() {
        WorkerStart::Started { pids } => assert_eq!(pids, vec![4242]),
        other => panic!("{other:?}"),
    }
    assert!(matches!(adb.worker_status("OK").await.unwrap(), WorkerStatus::Running { .. }));
    assert!(matches!(adb.worker_start("OK").await.unwrap(), WorkerStart::AlreadyRunning { .. }));
    assert!(matches!(adb.worker_stop("OK").await.unwrap(), WorkerStop::Stopped { .. }));
    assert_eq!(adb.worker_stop("OK").await.unwrap(), WorkerStop::NotRunning);

    // The worker class is not in the app yet: reported cleanly, with the app version.
    match adb.worker_start("NOCLASS").await.unwrap() {
        WorkerStart::DidNotStart { message, app_version } => {
            assert_eq!(app_version.as_deref(), Some("0.2.0"));
            assert!(message.contains("WorkerMain") && message.contains("0.2.0"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(adb.worker_start("NOAPP").await.unwrap(), WorkerStart::AppNotInstalled { .. }));

    // The exact command the app's worker is started with.
    let log = fake.adb_log();
    assert!(
        log.iter().any(|l| l.ends_with("shell CLASSPATH=$(pm path dev.axihub | head -n1 | cut -d: -f2) nohup app_process / --nice-name=axihub-worker dev.axihub.worker.WorkerMain >/dev/null 2>&1 &")),
        "{log:#?}"
    );
}

#[tokio::test]
async fn secure_settings_grant_outcomes() {
    let mut ok = with_axihub(phone("OK"), json!({}));
    ok["grant"] = json!("ok");
    let mut coloros = with_axihub(phone("COLOROS"), json!({}));
    coloros["grant"] = json!("coloros");
    let mut undeclared = with_axihub(phone("UNDECLARED"), json!({}));
    undeclared["grant"] = json!("notdeclared");
    let fake = Fake::new(json!({ "devices": [ok, coloros, undeclared, phone("NOAPP")] }));
    let adb = fake.adb();

    assert_eq!(adb.secure_settings_granted("OK").await.unwrap(), Some(false));
    assert_eq!(adb.grant_write_secure_settings("OK").await.unwrap(), GrantOutcome::Granted);
    assert_eq!(adb.secure_settings_granted("OK").await.unwrap(), Some(true));

    match adb.grant_write_secure_settings("COLOROS").await.unwrap() {
        GrantOutcome::NeedsDeveloperOption { message } => {
            assert!(message.contains("Disable permission monitoring") && message.contains("Developer options"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(adb.grant_write_secure_settings("UNDECLARED").await.unwrap(), GrantOutcome::PermissionNotDeclared { .. }));
    assert!(matches!(adb.grant_write_secure_settings("NOAPP").await.unwrap(), GrantOutcome::AppNotInstalled { .. }));
}

#[tokio::test]
async fn wireless_debugging_state_is_read() {
    let fake = Fake::new(json!({ "devices": [phone("P"), tablet("T"), { "serial": "N" }] }));
    let adb = fake.adb();
    assert_eq!(adb.wireless_debugging_state("P").await.unwrap(), WirelessDebugging::Enabled);
    // The tablet is HarmonyOS: its setting reads 0, but that is "unsupported", not "off".
    assert!(matches!(adb.wireless_debugging_state("T").await.unwrap(), WirelessDebugging::Unsupported(r) if r.contains("HarmonyOS")));
    assert!(matches!(adb.wireless_debugging_state("N").await.unwrap(), WirelessDebugging::Unknown(_)));
}

fn count(fake: &Fake, needle: &str) -> usize {
    fake.adb_log().iter().filter(|l| l.contains(needle)).count()
}

#[tokio::test]
async fn listing_again_does_not_ask_every_device_again() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1"), phone("PHONE1")] }));
    let adb = fake.adb();
    let first = adb.list_devices().await.unwrap();
    assert_eq!(count(&fake, "getprop;"), 2, "one properties round trip per online device");
    // Nothing changed: the same answer without touching the devices.
    let second = adb.list_devices().await.unwrap();
    assert_eq!(first, second);
    assert_eq!(count(&fake, "getprop;"), 2, "the second listing reused the properties");
    assert_eq!(count(&fake, "devices -l"), 2, "only the device list itself is read again");
    // A fresh read when asked for.
    adb.list_devices_fresh().await.unwrap();
    assert_eq!(count(&fake, "getprop;"), 4);
    // The cheap listing never asks.
    let basic = adb.list_devices_basic().await.unwrap();
    assert!(basic.iter().all(|d| d.api_level.is_none()));
    assert_eq!(count(&fake, "getprop;"), 4);
    // The public details call reads one device and refreshes what the listing reuses.
    let one = adb.device_details(basic.into_iter().find(|d| d.serial == "PHONE1").unwrap()).await;
    assert_eq!(one.api_level, Some(36));
    assert_eq!(count(&fake, "getprop;"), 5);

    // A device that went offline and came back is read again, not served from before.
    fake.set(json!({ "devices": [tablet("TAB1"), { "serial": "PHONE1", "state": "offline" }] }));
    adb.list_devices().await.unwrap();
    fake.set(json!({ "devices": [tablet("TAB1"), phone("PHONE1")] }));
    let before = count(&fake, "getprop;");
    adb.list_devices().await.unwrap();
    assert_eq!(count(&fake, "getprop;"), before + 1, "only the returning device was read");
}

#[tokio::test]
async fn the_cache_lifetime_is_an_option() {
    let fake = Fake::new(json!({ "devices": [phone("P")] }));
    let adb = fake.adb_with(AdbOptions { details_ttl: Duration::ZERO, ..AdbOptions::default() });
    adb.list_devices().await.unwrap();
    adb.list_devices().await.unwrap();
    assert_eq!(count(&fake, "getprop;"), 2, "a lifetime of zero asks every time");

    let fake2 = Fake::new(json!({ "devices": [phone("P")] }));
    let timed = fake2.adb_with(AdbOptions { details_ttl: Duration::from_secs(3), ..AdbOptions::default() });
    timed.list_devices().await.unwrap();
    timed.list_devices().await.unwrap();
    assert_eq!(count(&fake2, "getprop;"), 1);
    tokio::time::sleep(Duration::from_millis(3200)).await;
    timed.list_devices().await.unwrap();
    assert_eq!(count(&fake2, "getprop;"), 2, "expired after its lifetime");
}

#[tokio::test]
async fn harmonyos_and_unsupported_wireless_debugging_are_reported_on_the_device() {
    let mut old = phone("OLD");
    old["props"]["ro.build.version.sdk"] = json!("29");
    old["props"]["ro.serialno"] = json!("old");
    let fake = Fake::new(json!({ "devices": [tablet("TAB"), phone("PHONE"), old] }));
    let adb = fake.adb();
    let devs = adb.list_devices().await.unwrap();
    let get = |s: &str| devs.iter().find(|d| d.serial == s).unwrap();

    assert!(get("TAB").harmonyos);
    assert!(matches!(&get("TAB").wireless_debugging, WirelessSupport::Unsupported(r) if r.contains("HarmonyOS")));
    assert!(!get("PHONE").harmonyos);
    assert_eq!(get("PHONE").wireless_debugging, WirelessSupport::Supported);
    assert!(matches!(&get("OLD").wireless_debugging, WirelessSupport::Unsupported(r) if r.contains("Android 11")));

    // Serialised for the desktop app.
    let j = serde_json::to_value(get("TAB")).unwrap();
    assert_eq!(j["harmonyos"], true);
    assert_eq!(j["wireless_debugging"]["support"], "unsupported");

    // The state: unsupported is not off; a phone with it switched off is off.
    assert!(matches!(adb.wireless_debugging_state("TAB").await.unwrap(), WirelessDebugging::Unsupported(_)));
    assert!(matches!(adb.wireless_debugging_state("OLD").await.unwrap(), WirelessDebugging::Unsupported(_)));
    assert_eq!(adb.wireless_debugging_state("PHONE").await.unwrap(), WirelessDebugging::Enabled);
    let mut off = phone("OFF");
    off["wifi"] = json!("0");
    fake.set(json!({ "devices": [off] }));
    assert_eq!(adb.wireless_debugging_state("OFF").await.unwrap(), WirelessDebugging::Disabled);

    // Detection only reads: nothing was written to the device (the fake logs every adb call).
    assert!(fake.adb_log().iter().all(|l| !l.contains("settings put") && !l.contains("svc ")), "{:?}", fake.adb_log());

    // A device whose properties were not read (not online) claims nothing.
    fake.set(json!({ "devices": [{ "serial": "U", "state": "unauthorized" }] }));
    let u = adb.list_devices().await.unwrap();
    assert!(!u[0].harmonyos);
    assert_eq!(u[0].wireless_debugging, WirelessSupport::Unknown);
}

#[tokio::test]
async fn a_device_that_is_not_ready_reads_correctly_in_the_error() {
    let fake = Fake::new(json!({ "devices": [
        { "serial": "USBUNAUTH", "state": "unauthorized" },
        { "serial": "10.0.0.9:5555", "state": "offline" },
        { "serial": "NOPERM", "state": "no permissions" },
        { "serial": "REC", "state": "recovery" },
    ] }));
    let adb = fake.adb();
    let msg = |e: Error| e.to_string();

    // `wait_for_online` with no patience left reports the state and the advice.
    let m = msg(adb.wait_for_online("USBUNAUTH", Duration::ZERO).await.unwrap_err());
    assert!(m.starts_with("device USBUNAUTH is unauthorised. Unlock the device and tap Allow"), "{m}");
    let m = msg(adb.wait_for_online("10.0.0.9:5555", Duration::ZERO).await.unwrap_err());
    assert!(m.starts_with("device 10.0.0.9:5555 is offline. The device stopped answering"), "{m}");
    let m = msg(adb.wait_for_online("NOPERM", Duration::ZERO).await.unwrap_err());
    assert!(m.starts_with("device NOPERM is not accessible (no permissions). "), "{m}");
    let m = msg(adb.wait_for_online("REC", Duration::ZERO).await.unwrap_err());
    assert!(m.starts_with("device REC is in 'recovery' mode. Start the device normally"), "{m}");
    // The same through a call that needs the device (the path `require_online` guards).
    let mirror = axihub_devicetools::Mirror::new(adb.clone(), axihub_devicetools::SessionConfig::default());
    let m = msg(mirror.start(axihub_devicetools::MirrorOptions::new("USBUNAUTH")).await.err().unwrap());
    assert!(m.starts_with("device USBUNAUTH is unauthorised. Unlock the device"), "{m}");
    assert!(!m.contains(".."), "{m}");
    assert!(!m.contains(" is The "), "{m}");
    // And the serialised form the desktop shows.
    let e = adb.wait_for_online("USBUNAUTH", Duration::ZERO).await.unwrap_err();
    let j = serde_json::to_value(&e).unwrap();
    assert_eq!(j["kind"], "device_not_ready");
    assert!(j["message"].as_str().unwrap().contains("is unauthorised. "));
}

#[tokio::test]
async fn a_watcher_that_may_restart_the_server_says_when_it_does() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let mut w = fake.adb().watch_devices_with(WatchOptions { interval: Duration::from_millis(120), restart_server: true });
    assert!(matches!(next(&mut w).await, DeviceEvent::ServerStarted { .. }));
    assert!(matches!(next(&mut w).await, DeviceEvent::Added(_)));
    // The server dies (the user ran `adb kill-server`): the watcher starts it again and says so.
    kill_server(fake.port);
    assert!(wait_until(Duration::from_secs(3), || fake.server_version().is_none()).await);
    assert!(matches!(next(&mut w).await, DeviceEvent::ServerStarted { port, replaced: false } if port == fake.port));
    assert!(fake.server_version().is_some());
    // Same device, so no Added or Removed follows.
    assert!(tokio::time::timeout(Duration::from_millis(700), w.next()).await.is_err());
}

#[tokio::test]
async fn a_watcher_told_not_to_restart_never_starts_a_server() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let opts = WatchOptions { interval: Duration::from_millis(120), restart_server: false };

    // No server at all: reported once, nothing started, however long it watches.
    let mut w = fake.adb().watch_devices_with(opts);
    assert!(matches!(next(&mut w).await, DeviceEvent::ServerStopped { port } if port == fake.port));
    assert!(tokio::time::timeout(Duration::from_millis(800), w.next()).await.is_err(), "reported once per outage");
    assert!(fake.server_version().is_none(), "the watcher must not start a server");
    assert!(fake.adb_log().iter().all(|l| !l.contains("start-server") && !l.contains("devices")), "{:?}", fake.adb_log());

    // Somebody else starts one: the devices appear, without a ServerStarted from the watcher.
    let other = fake.adb();
    let st = other.ensure_server().await.unwrap();
    assert!(st.started);
    match next(&mut w).await {
        DeviceEvent::Added(d) => assert_eq!((d.serial.as_str(), d.api_level, d.harmonyos), ("TAB1", Some(31), true)),
        other => panic!("{other:?}"),
    }

    // The server goes away again: ServerStopped, then Removed for what was known.
    kill_server(fake.port);
    match next(&mut w).await {
        DeviceEvent::ServerStopped { .. } => {}
        other => panic!("{other:?}"),
    }
    match next(&mut w).await {
        DeviceEvent::Removed { serial } => assert_eq!(serial, "TAB1"),
        other => panic!("{other:?}"),
    }
    assert!(tokio::time::timeout(Duration::from_millis(600), w.next()).await.is_err());
    assert!(fake.server_version().is_none(), "still not restarted");
}

#[tokio::test]
async fn a_watcher_told_not_to_restart_leaves_a_mismatched_server_alone() {
    let fake = Fake::new(json!({ "devices": [tablet("TAB1")] }));
    let mut theirs = std::process::Command::new(fake.path().join(exe_name("adb")))
        .args(["fork-server", "40"])
        .env("ANDROID_ADB_SERVER_PORT", fake.port.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    assert!(wait_until(Duration::from_secs(5), || fake.server_version() == Some(40)).await);
    // Even with the Replace policy, a watcher that may not restart does not kill it.
    let adb = fake.adb_with(AdbOptions { on_version_mismatch: axihub_devicetools::MismatchPolicy::Replace, ..AdbOptions::default() });
    let mut w = adb.watch_devices_with(WatchOptions { interval: Duration::from_millis(100), restart_server: false });
    match next(&mut w).await {
        DeviceEvent::Error { message } => assert!(message.contains("left alone"), "{message}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(fake.server_version(), Some(40));
    kill_server(fake.port);
    let _ = theirs.wait();
}

#[test]
fn the_names_the_desktop_needs_are_at_the_crate_root() {
    // Compile-time check: these used to need `parse::` or `session::state::` paths.
    use axihub_devicetools::{IssueSeverity, ScrcpyIssue, ServiceKind, SessionStatus, WirelessService};
    let _ = (std::any::type_name::<WirelessService>(), std::any::type_name::<ServiceKind>());
    let _ = (std::any::type_name::<ScrcpyIssue>(), std::any::type_name::<IssueSeverity>());
    let _ = std::any::type_name::<SessionStatus>();
}
