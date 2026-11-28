//! A small client for the adb server's own socket protocol (the "smart socket" on the server
//! port), used by embedded sessions instead of running `adb` for every step.
//!
//! Why: on Windows each `adb.exe` run costs tens of milliseconds and holds the library's spawn
//! lock, and a session needs a push, a tunnel, a long-running shell and the tunnel's removal. Over
//! the socket these are a few round trips, the server's shell lives exactly as long as a socket
//! we own, and nothing extra appears in the process list. The server must already be running
//! (callers run `Adb::ensure_server` first), so nothing here can start one.
//!
//! Protocol (adb's `SERVICES.TXT` and `protocol.txt`): a request is its length as four hex digits
//! followed by the text; the answer is `OKAY`, or `FAIL` and a hex-length message. After
//! `host:transport:<serial>` the same socket talks to that device's services (`shell:`, `sync:`,
//! `reverse:`). Forward and reverse commands answer twice: once for "understood", once for the
//! result.

use crate::adb::classify_adb_failure;
use crate::error::{Error, Result};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[derive(Debug, Clone)]
pub(crate) struct Wire {
    pub port: u16,
    pub timeout: Duration,
}

/// Turns a transport failure message into the library's device errors.
fn transport_error(serial: &str, msg: &str) -> Error {
    if let Some(e) = classify_adb_failure(serial, &format!("error: {msg}")) {
        return e;
    }
    if msg.contains("not found") {
        return Error::DeviceNotFound(serial.into());
    }
    Error::Adb(msg.to_string())
}

impl Wire {
    pub fn new(port: u16, timeout: Duration) -> Wire {
        Wire { port, timeout }
    }

    async fn timed<T>(&self, what: &str, f: impl std::future::Future<Output = std::io::Result<T>>) -> Result<T> {
        match tokio::time::timeout(self.timeout, f).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(Error::Adb(format!("{what}: {e}"))),
            Err(_) => Err(Error::Timeout { command: what.to_string(), secs: self.timeout.as_secs().max(1) }),
        }
    }

    pub async fn connect(&self) -> Result<TcpStream> {
        let port = self.port;
        let s = self
            .timed("connecting to the adb server", async move { TcpStream::connect(("127.0.0.1", port)).await })
            .await
            .map_err(|_| Error::Adb(format!("no adb server is answering on port {port}")))?;
        let _ = s.set_nodelay(true);
        Ok(s)
    }

    /// Sends one request and reads its status. `Err(Error::Adb(msg))` carries the server's FAIL text.
    pub async fn request(&self, s: &mut TcpStream, req: &str) -> Result<()> {
        let msg = format!("{:04x}{req}", req.len());
        self.timed(req, s.write_all(msg.as_bytes())).await?;
        self.status(s, req).await
    }

    pub async fn status(&self, s: &mut TcpStream, what: &str) -> Result<()> {
        let mut st = [0u8; 4];
        self.timed(what, s.read_exact(&mut st)).await?;
        match &st {
            b"OKAY" => Ok(()),
            b"FAIL" => Err(Error::Adb(self.read_hex_string(s, what).await.unwrap_or_else(|_| "adb refused the request".into()))),
            other => Err(Error::Adb(format!("{what}: unexpected answer {:?}", String::from_utf8_lossy(other)))),
        }
    }

    async fn read_hex_string(&self, s: &mut TcpStream, what: &str) -> Result<String> {
        let mut len = [0u8; 4];
        self.timed(what, s.read_exact(&mut len)).await?;
        let n = std::str::from_utf8(&len)
            .ok()
            .and_then(|h| usize::from_str_radix(h, 16).ok())
            .ok_or_else(|| Error::Adb(format!("{what}: bad length from the adb server")))?;
        let mut body = vec![0u8; n];
        self.timed(what, s.read_exact(&mut body)).await?;
        Ok(String::from_utf8_lossy(&body).into_owned())
    }

    /// A socket switched to the device's services.
    pub async fn transport(&self, serial: &str) -> Result<TcpStream> {
        let mut s = self.connect().await?;
        match self.request(&mut s, &format!("host:transport:{serial}")).await {
            Ok(()) => Ok(s),
            Err(Error::Adb(msg)) => Err(transport_error(serial, &msg)),
            Err(e) => Err(e),
        }
    }

    /// Starts `cmd` in the device's shell. The returned socket carries its output (stdout and
    /// stderr) until it exits; closing the socket closes the command's input and output.
    pub async fn shell(&self, serial: &str, cmd: &str) -> Result<TcpStream> {
        let mut s = self.transport(serial).await?;
        self.request(&mut s, &format!("shell:{cmd}")).await?;
        Ok(s)
    }

    /// Runs `cmd` and returns its output, waiting at most `limit`.
    pub async fn shell_output(&self, serial: &str, cmd: &str, limit: Duration) -> Result<String> {
        let mut s = self.shell(serial, cmd).await?;
        let mut out = Vec::new();
        match tokio::time::timeout(limit, s.read_to_end(&mut out)).await {
            Ok(Ok(_)) => Ok(String::from_utf8_lossy(&out).into_owned()),
            Ok(Err(e)) => Err(Error::Adb(format!("shell {cmd}: {e}"))),
            Err(_) => Err(Error::Timeout { command: format!("shell {cmd}"), secs: limit.as_secs().max(1) }),
        }
    }

    /// Writes `data` to `remote` on the device (adb's sync protocol, `SEND`).
    pub async fn push(&self, serial: &str, data: &[u8], remote: &str, mode: u32) -> Result<()> {
        let mut s = self.transport(serial).await?;
        self.request(&mut s, "sync:").await?;
        let what = "pushing the server";
        let spec = format!("{remote},{mode}");
        let mut msg = Vec::with_capacity(data.len() + 64);
        msg.extend_from_slice(b"SEND");
        msg.extend_from_slice(&(spec.len() as u32).to_le_bytes());
        msg.extend_from_slice(spec.as_bytes());
        for chunk in data.chunks(64 * 1024) {
            msg.extend_from_slice(b"DATA");
            msg.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
            msg.extend_from_slice(chunk);
        }
        msg.extend_from_slice(b"DONE");
        let mtime = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(0);
        msg.extend_from_slice(&mtime.to_le_bytes());
        self.timed(what, s.write_all(&msg)).await?;
        let mut head = [0u8; 8];
        self.timed(what, s.read_exact(&mut head)).await?;
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        match &head[..4] {
            b"OKAY" => {
                let _ = s.write_all(b"QUIT\0\0\0\0").await;
                Ok(())
            }
            b"FAIL" => {
                let mut m = vec![0u8; len.min(4096)];
                let _ = self.timed(what, s.read_exact(&mut m)).await;
                Err(Error::Adb(format!("could not push to {remote}: {}", String::from_utf8_lossy(&m))))
            }
            other => Err(Error::Adb(format!("{what}: unexpected answer {:?}", String::from_utf8_lossy(other)))),
        }
    }

    /// `adb reverse <remote> <local>`: the device's `remote` socket connects to the computer's
    /// `local` one.
    pub async fn reverse(&self, serial: &str, remote: &str, local: &str) -> Result<()> {
        let mut s = self.transport(serial).await?;
        self.request(&mut s, &format!("reverse:forward:norebind:{remote};{local}")).await?;
        self.status(&mut s, "reverse").await
    }

    pub async fn reverse_remove(&self, serial: &str, remote: &str) -> Result<()> {
        let mut s = self.transport(serial).await?;
        self.request(&mut s, &format!("reverse:killforward:{remote}")).await?;
        self.status(&mut s, "reverse --remove").await
    }

    /// The device's reverse tunnels, one per line: `<transport> <remote> <local>`.
    pub async fn reverse_list(&self, serial: &str) -> Result<String> {
        let mut s = self.transport(serial).await?;
        self.request(&mut s, "reverse:list-forward").await?;
        self.read_hex_string(&mut s, "reverse --list").await
    }

    /// `adb forward <local> <remote>`. With `local` = `tcp:0` adb picks a free port and it is
    /// returned.
    pub async fn forward(&self, serial: &str, local: &str, remote: &str) -> Result<Option<u16>> {
        let mut s = self.connect().await?;
        let req = format!("host-serial:{serial}:forward:norebind:{local};{remote}");
        match self.request(&mut s, &req).await {
            Ok(()) => {}
            Err(Error::Adb(msg)) => return Err(transport_error(serial, &msg)),
            Err(e) => return Err(e),
        }
        self.status(&mut s, "forward").await?;
        if local == "tcp:0" {
            let port = self.read_hex_string(&mut s, "forward").await?;
            return Ok(port.trim().parse().ok());
        }
        Ok(None)
    }

    pub async fn forward_remove(&self, serial: &str, local: &str) -> Result<()> {
        let mut s = self.connect().await?;
        self.request(&mut s, &format!("host-serial:{serial}:killforward:{local}")).await?;
        self.status(&mut s, "forward --remove").await
    }

    /// Every forward on the server, one per line: `<serial> <local> <remote>`.
    pub async fn forward_list(&self) -> Result<String> {
        let mut s = self.connect().await?;
        self.request(&mut s, "host:list-forward").await?;
        self.read_hex_string(&mut s, "forward --list").await
    }
}

/// Quotes `s` for the device's `sh` (single quotes; a single quote becomes `'\''`).
pub(crate) fn sh_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_=./:,@%+".contains(c)) {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(sh_quote("max_size=1920"), "max_size=1920");
        assert_eq!(sh_quote("a b"), "'a b'");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
        assert_eq!(sh_quote(""), "''");
        assert_eq!(sh_quote("x;rm -rf /"), "'x;rm -rf /'");
    }

    #[test]
    fn transport_errors_are_device_errors() {
        assert!(matches!(transport_error("S", "device 'S' not found"), Error::DeviceNotFound(_)));
        assert!(matches!(transport_error("S", "device unauthorized.\nThis adb server's $ADB_VENDOR_KEYS is not set"), Error::DeviceNotReady { .. }));
        assert!(matches!(transport_error("S", "device offline"), Error::DeviceNotReady { .. }));
        assert!(matches!(transport_error("S", "something else"), Error::Adb(_)));
    }
}
