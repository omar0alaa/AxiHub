//! Parsers for adb and scrcpy text output. All pure functions, tested against output captured
//! from the real devices (see `tests/fixtures`) as well as hand-written edge cases.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// One line of `adb devices -l`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawDevice {
    pub serial: String,
    /// The state words as adb printed them: `device`, `unauthorized`, `offline`,
    /// `no permissions`, ...
    pub state: String,
    pub model: Option<String>,
    pub product: Option<String>,
    pub transport_id: Option<String>,
    pub usb_path: Option<String>,
}

/// The first word of every state adb prints in `adb devices` (adb's connection state names).
fn is_state_word(w: &str) -> bool {
    matches!(
        w,
        "device" | "offline" | "unauthorized" | "authorizing" | "connecting" | "bootloader" | "recovery" | "rescue" | "sideload" | "host"
            | "unknown" | "no" | "detached"
    )
}

pub fn parse_devices(text: &str) -> Vec<RawDevice> {
    let mut v = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('*') || line.starts_with("List of devices") {
            continue;
        }
        // The serial may contain spaces: adb lists a re-advertised wireless-debugging service as
        // "adb-XYZ-abc (2)._adb-tls-connect._tcp". It is everything before the first word that
        // starts an adb state.
        let words: Vec<&str> = line.split_whitespace().collect();
        let state_at = words.iter().skip(1).position(|w| is_state_word(w)).map(|p| p + 1).unwrap_or(1);
        if state_at >= words.len() {
            continue;
        }
        let serial = words[..state_at].join(" ");
        let it = words[state_at..].iter().copied();
        let mut state_words = Vec::new();
        let (mut model, mut product, mut transport_id, mut usb_path) = (None, None, None, None);
        let mut in_kv = false;
        for tok in it {
            // The state can be several words ("no permissions; see [url]"), so words come
            // first and key:value pairs after. A URL in the state contains a colon, so only
            // treat known keys as pairs.
            if let Some((k, val)) = tok.split_once(':')
                && matches!(k, "model" | "product" | "device" | "transport_id" | "usb") {
                    in_kv = true;
                    match k {
                        "model" => model = Some(val.to_string()),
                        "product" => product = Some(val.to_string()),
                        "transport_id" => transport_id = Some(val.to_string()),
                        "usb" => usb_path = Some(val.to_string()),
                        _ => {}
                    }
                    continue;
                }
            if !in_kv {
                state_words.push(tok);
            }
        }
        if state_words.is_empty() {
            continue;
        }
        v.push(RawDevice {
            serial,
            state: state_words.join(" "),
            model,
            product,
            transport_id,
            usb_path,
        });
    }
    v
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceKind {
    /// `_adb-tls-connect._tcp`: the address `adb connect` takes.
    Connect,
    /// `_adb-tls-pairing._tcp`: the address `adb pair` takes, only while the pairing dialog
    /// is open on the device.
    Pairing,
}

/// A wireless-debugging service seen on the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WirelessService {
    /// The mDNS instance name, for example `adb-0a1b2c3d-xYz9Ab`.
    pub name: String,
    pub kind: ServiceKind,
    /// `host:port`.
    pub address: String,
    pub host: String,
    pub port: u16,
}

/// `adb mdns services`; lines look like `<name>\t_adb-tls-connect._tcp\t10.0.0.27:37013`.
pub fn parse_mdns_services(text: &str) -> Vec<WirelessService> {
    let mut v = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let kind = if parts[1].starts_with("_adb-tls-connect") {
            ServiceKind::Connect
        } else if parts[1].starts_with("_adb-tls-pairing") {
            ServiceKind::Pairing
        } else {
            continue;
        };
        let Some((host, port)) = parts[2].rsplit_once(':') else { continue };
        let Ok(port) = port.parse::<u16>() else { continue };
        v.push(WirelessService {
            name: parts[0].to_string(),
            kind,
            address: parts[2].to_string(),
            host: host.trim_matches(|c| c == '[' || c == ']').to_string(),
            port,
        });
    }
    v
}

/// `getprop` output: `[key]: [value]` per line.
pub fn parse_getprop(text: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some((key, val)) = rest.split_once("]: [") else { continue };
        let Some(val) = val.strip_suffix(']') else { continue };
        m.insert(key.to_string(), val.to_string());
    }
    m
}

/// `ip -o -4 addr show`: the non-loopback IPv4 addresses.
pub fn parse_ip_addrs(text: &str) -> Vec<String> {
    let mut v = Vec::new();
    for line in text.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if let Some(i) = toks.iter().position(|t| *t == "inet")
            && let Some(cidr) = toks.get(i + 1) {
                let addr = cidr.split('/').next().unwrap_or(cidr);
                if !addr.starts_with("127.") && !v.contains(&addr.to_string()) {
                    v.push(addr.to_string());
                }
            }
    }
    v
}

/// PIDs of processes whose name is exactly `name`, from `ps -A -o PID,NAME`.
pub fn parse_ps_pids(text: &str, name: &str) -> Vec<u32> {
    let mut v = Vec::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(pid), Some(n)) = (it.next(), it.next()) else { continue };
        if n == name
            && let Ok(p) = pid.parse() {
                v.push(p);
            }
    }
    v
}

/// `adb version`: the protocol number in `Android Debug Bridge version 1.0.41`.
pub fn parse_adb_protocol_version(text: &str) -> Option<u32> {
    let line = text.lines().find(|l| l.contains("Android Debug Bridge version"))?;
    line.rsplit('.').next()?.trim().parse().ok()
}

/// `adb version`: the build string in `Version 37.0.1-15733141`.
pub fn parse_adb_build_version(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.trim().strip_prefix("Version "))
        .map(|s| s.trim().to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairOutcome {
    Paired { message: String },
    Failed { reason: String },
}

pub fn parse_pair_output(text: &str) -> PairOutcome {
    let t = text.trim();
    if t.to_lowercase().contains("successfully paired") {
        PairOutcome::Paired { message: t.to_string() }
    } else if t.is_empty() {
        PairOutcome::Failed { reason: "adb printed nothing".into() }
    } else {
        PairOutcome::Failed { reason: t.to_string() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectOutcome {
    Connected,
    AlreadyConnected,
    Failed { reason: String },
}

pub fn parse_connect_output(text: &str) -> ConnectOutcome {
    let t = text.trim();
    let low = t.to_lowercase();
    if low.contains("already connected") {
        ConnectOutcome::AlreadyConnected
    } else if low.contains("connected to") && !low.contains("failed") && !low.contains("cannot") {
        ConnectOutcome::Connected
    } else {
        ConnectOutcome::Failed { reason: if t.is_empty() { "adb printed nothing".into() } else { t.to_string() } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn devices_from_real_capture() {
        let v = parse_devices(&fx("devices-l.txt"));
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].serial, "TABLET0SERIAL001");
        assert_eq!(v[0].state, "device");
        assert_eq!(v[0].model.as_deref(), Some("SLG_W09"));
        assert_eq!(v[0].product.as_deref(), Some("SLG-W29"));
        assert_eq!(v[0].transport_id.as_deref(), Some("7"));
        assert_eq!(v[1].serial, "adb-0a1b2c3d-xYz9Ab._adb-tls-connect._tcp");
        assert_eq!(v[1].model.as_deref(), Some("PJE110"));
    }

    #[test]
    fn devices_edge_cases() {
        let t = "* daemon started successfully\nList of devices attached\n\
                 10.0.0.20:41234     device product:CPH2573 model:CPH2573 device:OP5D0DL1 transport_id:1\n\
                 adb-XYZ-abc._adb-tls-connect._tcp unauthorized transport_id:2\n\
                 0123456789     no permissions; see [http://developer.android.com/tools/device.html] usb:1-2\n\
                 ABCD offline transport_id:9\n\
                 adb-XYZ-abc (2)._adb-tls-connect._tcp device product:P1 model:M1 device:D1 transport_id:4\n\n";
        let v = parse_devices(t);
        assert_eq!(v.len(), 5);
        // A re-advertised wireless-debugging service: the serial keeps its space.
        assert_eq!(v[4].serial, "adb-XYZ-abc (2)._adb-tls-connect._tcp");
        assert_eq!(v[4].state, "device");
        assert_eq!(v[4].transport_id.as_deref(), Some("4"));
        assert_eq!(v[1].serial, "adb-XYZ-abc._adb-tls-connect._tcp");
        assert_eq!(v[0].state, "device");
        assert_eq!(v[1].state, "unauthorized");
        assert_eq!(v[2].state, "no permissions; see [http://developer.android.com/tools/device.html]");
        assert_eq!(v[2].usb_path.as_deref(), Some("1-2"));
        assert_eq!(v[3].state, "offline");
    }

    #[test]
    fn mdns_from_real_capture() {
        let v = parse_mdns_services(&fx("mdns-services.txt"));
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "adb-0a1b2c3d-xYz9Ab");
        assert_eq!(v[0].kind, ServiceKind::Connect);
        assert_eq!(v[0].address, "10.0.0.27:37013");
        assert_eq!(v[0].port, 37013);
        assert_eq!(v[0].host, "10.0.0.27");
    }

    #[test]
    fn mdns_pairing_and_noise() {
        let t = "List of discovered mdns services\n\
                 adb-ABC\t_adb-tls-pairing._tcp.\t10.0.0.20:37001\n\
                 junk\t_other._tcp\t1.2.3.4:5\n\
                 bad\t_adb-tls-connect._tcp\tnoport\n";
        let v = parse_mdns_services(t);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].kind, ServiceKind::Pairing);
    }

    #[test]
    fn getprop_from_real_captures() {
        let t = parse_getprop(&fx("getprop-tablet.txt"));
        assert_eq!(t["ro.product.model"], "SLG-W09");
        assert_eq!(t["ro.build.version.release"], "12");
        assert_eq!(t["ro.build.version.sdk"], "31");
        let p = parse_getprop(&fx("getprop-phone.txt"));
        assert_eq!(p["ro.product.manufacturer"], "OnePlus");
        assert_eq!(p["ro.build.version.sdk"], "36");
        assert_eq!(p["ro.serialno"], "0a1b2c3d");
    }

    #[test]
    fn ip_from_real_captures() {
        assert_eq!(parse_ip_addrs(&fx("ip-addr-tablet.txt")), vec!["10.0.0.85"]);
        assert_eq!(
            parse_ip_addrs(&fx("ip-addr-phone.txt")),
            vec!["100.64.0.19", "10.0.0.27", "172.31.0.202"]
        );
    }

    #[test]
    fn ps_matches_exact_name_only() {
        let t = "  PID NAME\n    1 init\n 4242 axihub-worker\n 4300 axihub-worker-old\n 9162 dev.axihub\n";
        assert_eq!(parse_ps_pids(t, "axihub-worker"), vec![4242]);
        assert!(parse_ps_pids(&fx("ps-tablet.txt"), "axihub-worker").is_empty());
    }

    #[test]
    fn adb_version() {
        let t = "Android Debug Bridge version 1.0.41\nVersion 37.0.1-15733141\nInstalled as x\nRunning on Windows 10.0.26200\n";
        assert_eq!(parse_adb_protocol_version(t), Some(41));
        assert_eq!(parse_adb_build_version(t).as_deref(), Some("37.0.1-15733141"));
        assert_eq!(parse_adb_protocol_version("nope"), None);
    }

    #[test]
    fn pair_and_connect() {
        assert!(matches!(
            parse_pair_output("Successfully paired to 10.0.0.27:40000 [guid=adb-0a1b2c3d-xYz9Ab]"),
            PairOutcome::Paired { .. }
        ));
        assert!(matches!(
            parse_pair_output("Failed: Wrong password or connection was dropped"),
            PairOutcome::Failed { .. }
        ));
        assert_eq!(parse_connect_output("connected to 10.0.0.27:37013"), ConnectOutcome::Connected);
        assert_eq!(parse_connect_output("already connected to 10.0.0.27:37013"), ConnectOutcome::AlreadyConnected);
        assert!(matches!(
            parse_connect_output("failed to connect to '10.0.0.27:1': Connection refused"),
            ConnectOutcome::Failed { .. }
        ));
        assert!(matches!(parse_connect_output("cannot connect to 1.2.3.4:5: timed out"), ConnectOutcome::Failed { .. }));
    }
}
