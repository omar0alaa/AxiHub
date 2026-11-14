//! Event delivery and the log.
//!
//! Events go out on a `tokio::sync::broadcast` channel. Every event carries the full current
//! value, so a subscriber that falls behind (`RecvError::Lagged`) loses nothing it cannot get
//! back from `list_paired` / `list_nearby` / `get_self`.
//!
//! Log lines are kept in an in-memory ring (for `export_logs` and the in-app log view) and sent
//! as `HubEvent::Log` when they reach the configured level.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

use tokio::sync::broadcast;

use crate::{
    time::{format_utc, now_ms},
    types::{HubEvent, LogEntry, LogLevel},
};

const EVENT_CAPACITY: usize = 512;
const LOG_RING: usize = 5000;

pub(crate) struct Events {
    tx: broadcast::Sender<HubEvent>,
    ring: Mutex<VecDeque<LogEntry>>,
    min_level: LogLevel,
}

impl Events {
    pub fn new(min_level: LogLevel) -> Arc<Self> {
        let (tx, _) = broadcast::channel(EVENT_CAPACITY);
        Arc::new(Events { tx, ring: Mutex::new(VecDeque::with_capacity(1024)), min_level })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<HubEvent> {
        self.tx.subscribe()
    }

    pub fn emit(&self, ev: HubEvent) {
        // No subscribers is not an error.
        let _ = self.tx.send(ev);
    }

    pub fn log(&self, level: LogLevel, message: impl Into<String>) {
        if level < self.min_level {
            return;
        }
        let entry = LogEntry { time: now_ms(), level, message: message.into() };
        {
            let mut ring = self.ring.lock().unwrap();
            if ring.len() == LOG_RING {
                ring.pop_front();
            }
            ring.push_back(entry.clone());
        }
        self.emit(HubEvent::Log(entry));
    }

    pub fn debug(&self, m: impl Into<String>) {
        self.log(LogLevel::Debug, m)
    }
    pub fn info(&self, m: impl Into<String>) {
        self.log(LogLevel::Info, m)
    }
    pub fn warn(&self, m: impl Into<String>) {
        self.log(LogLevel::Warn, m)
    }
    pub fn error(&self, m: impl Into<String>) {
        self.log(LogLevel::Error, m)
    }

    pub fn recent(&self, max: usize) -> Vec<LogEntry> {
        let ring = self.ring.lock().unwrap();
        let skip = ring.len().saturating_sub(max);
        ring.iter().skip(skip).cloned().collect()
    }

    /// Writes the whole ring to `<dir>/axihub-<UTC time>.log` and returns the path.
    pub fn export(&self, dir: &Path, header: &str) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let stamp = format_utc(now_ms()).replace([':', '-'], "").replace(' ', "-");
        let path = dir.join(format!("axihub-{}.log", &stamp[..15]));
        let mut text = String::new();
        text.push_str(header);
        text.push('\n');
        for e in self.ring.lock().unwrap().iter() {
            text.push_str(&format_line(e));
            text.push('\n');
        }
        std::fs::write(&path, text)?;
        Ok(path)
    }
}

/// `2026-11-13 19:07:01.123Z warn  message`
pub fn format_line(e: &LogEntry) -> String {
    format!("{} {:5} {}", format_utc(e.time), e.level.as_str(), e.message)
}

// ---------- tracing (iroh's own warnings) ----------

static TRACING_SINK: Mutex<Option<Weak<Events>>> = Mutex::new(None);

/// Routes `tracing` output (iroh and its dependencies) into the log of the most recently started
/// hub. The subscriber is installed once per process and only if none exists yet, so a shell
/// with its own subscriber keeps it.
pub(crate) fn install_tracing(events: &Arc<Events>, filter: &str) {
    *TRACING_SINK.lock().unwrap() = Some(Arc::downgrade(events));
    static ONCE: std::sync::Once = std::sync::Once::new();
    let filter = if filter.is_empty() { "warn".to_string() } else { filter.to_string() };
    ONCE.call_once(move || {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
            .with_ansi(false)
            .without_time()
            .with_writer(|| TracingWriter(Vec::new()))
            .try_init();
    });
}

struct TracingWriter(Vec<u8>);

impl std::io::Write for TracingWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for TracingWriter {
    fn drop(&mut self) {
        let text = String::from_utf8_lossy(&self.0);
        let text = text.trim_end();
        if text.is_empty() {
            return;
        }
        let sink = TRACING_SINK.lock().unwrap().as_ref().and_then(|w| w.upgrade());
        if let Some(ev) = sink {
            let level = if text.starts_with("ERROR") {
                LogLevel::Error
            } else if text.starts_with("WARN") {
                LogLevel::Warn
            } else if text.starts_with("INFO") {
                LogLevel::Info
            } else {
                LogLevel::Debug
            };
            ev.log(level, format!("[iroh] {text}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_keeps_the_newest_and_respects_level() {
        let ev = Events::new(LogLevel::Info);
        ev.debug("hidden");
        for i in 0..(LOG_RING + 10) {
            ev.info(format!("line {i}"));
        }
        let all = ev.recent(usize::MAX);
        assert_eq!(all.len(), LOG_RING);
        assert_eq!(all.last().unwrap().message, format!("line {}", LOG_RING + 9));
        assert!(all.iter().all(|e| e.message != "hidden"));
        assert_eq!(ev.recent(2).len(), 2);
    }
}
