//! Data streams: bulk content beside the control stream.
//!
//! The device that wants something opens a bidirectional stream and sends one framed message
//! (same envelope as the control stream) naming what it wants, then finishes its side. The other
//! device answers with a framed `stream.ok {..}` followed by the content, or `stream.error
//! {message}`, and finishes. The content is raw bytes (clipboard data, icons, files, media
//! pictures), further framed messages (history), or nothing (a request answered by the
//! `stream.ok` body alone: a source's notification apps, a mode change).
//!
//! Pulling, rather than pushing, lets the receiver choose the start offset (file resume) and
//! decline what it does not want (too large, already cached).
//!
//! Requests are accepted only on a hub session (a paired device that finished its hello), and
//! each handler checks its capability and role like a control message.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use iroh::endpoint::{RecvStream, VarInt};
use serde_json::{Value, json};

use crate::{
    conn::session::Session,
    hub::Inner,
    net::short,
    protocol::{Envelope, Reader, Writer, msg},
};

/// How long the other side may take to send the request or the answer's header.
const HEADER_TIMEOUT: Duration = Duration::from_secs(20);

/// The other device answered `stream.error`: it refuses (as opposed to a lost connection).
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct Refused(pub String);

/// An open answer: the `stream.ok` body and the stream with the content.
pub(crate) struct Fetched {
    pub head: Value,
    pub reader: Reader,
}

impl Fetched {
    pub fn recv(&mut self) -> &mut RecvStream {
        self.reader.stream()
    }

    /// Reads the raw content to the end, refusing more than `max` bytes.
    pub async fn read_all(&mut self, max: usize) -> Result<Vec<u8>> {
        let bytes = self.recv().read_to_end(max).await.context("reading the content")?;
        Ok(bytes)
    }
}

/// Opens a data stream to the device of `s` and asks for `ty` with `body`.
pub(crate) async fn fetch(s: &Session, ty: &str, body: Value) -> Result<Fetched> {
    let (send, recv) = s.conn.open_bi().await.context("opening a data stream")?;
    let mut w = Writer::new(send);
    w.send(ty, body, None).await?;
    w.finish_now();
    let mut reader = Reader::new(recv);
    let head = match tokio::time::timeout(HEADER_TIMEOUT, reader.recv()).await {
        Ok(Ok(Some(h))) => h,
        Ok(Ok(None)) => bail!("the other device closed the stream without answering"),
        Ok(Err(e)) => return Err(e),
        Err(_) => bail!("no answer within {} s", HEADER_TIMEOUT.as_secs()),
    };
    match head.ty.as_str() {
        msg::STREAM_OK => Ok(Fetched { head: head.body, reader }),
        msg::STREAM_ERROR => Err(Refused(head.str("message").to_string()).into()),
        other => bail!("unexpected answer {other}"),
    }
}

/// The answering side of one data stream, handed to a capability's handler.
pub(crate) struct Answer {
    w: Writer,
    started: bool,
}

impl Answer {
    /// Sends `stream.ok` with `body`. Call once, before any content.
    pub async fn ok(&mut self, body: Value) -> Result<()> {
        self.started = true;
        self.w.send(msg::STREAM_OK, body, None).await?;
        Ok(())
    }

    /// Raw content after `ok`.
    pub async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.w.stream().write_all(bytes).await?;
        Ok(())
    }

    /// A framed message after `ok` (history).
    pub async fn frame(&mut self, ty: &str, body: Value) -> Result<()> {
        self.w.send(ty, body, None).await?;
        Ok(())
    }

    /// Abandons the stream (cancelled transfer): the reader sees an error, not a short file.
    pub fn reset(&mut self) {
        let _ = self.w.stream().reset(VarInt::from_u32(1));
    }
}

impl Inner {
    /// Accepts data streams the device of `s` opens, for as long as the session lives.
    pub async fn accept_streams(self: Arc<Self>, s: Arc<Session>) {
        while let Ok((send, recv)) = s.conn.accept_bi().await {
            let inner = self.clone();
            let s = s.clone();
            tokio::spawn(async move {
                let mut r = Reader::new(recv);
                let req = match tokio::time::timeout(HEADER_TIMEOUT, r.recv()).await {
                    Ok(Ok(Some(m))) => m,
                    _ => return,
                };
                let mut a = Answer { w: Writer::new(send), started: false };
                let ty = req.ty.clone();
                if let Err(e) = inner.serve(&s, req, &mut a).await {
                    if a.started {
                        inner.ev.debug(format!("[{}] {ty} stream ended: {e:#}", short(&s.peer)));
                        a.reset();
                        return;
                    }
                    inner.ev.debug(format!("[{}] refused {ty}: {e:#}", short(&s.peer)));
                    let _ = a.w.send(msg::STREAM_ERROR, json!({ "message": format!("{e:#}") }), None).await;
                }
                a.w.finish_now();
            });
        }
    }

    async fn serve(self: &Arc<Self>, s: &Arc<Session>, req: Envelope, a: &mut Answer) -> Result<()> {
        if !self.is_trusted(&s.peer) {
            bail!("not paired");
        }
        match req.ty.as_str() {
            msg::CLIPBOARD_DATA => self.serve_clipboard_data(s, &req, a).await,
            msg::NOTIF_ICON => self.serve_icon(s, &req, a).await,
            msg::HISTORY_FETCH => self.serve_history(s, &req, a).await,
            msg::FILES_GET => self.serve_file(s, &req, a).await,
            msg::NOTIF_APPS => self.serve_notification_apps(s, a).await,
            msg::NOTIF_SET_MODE => self.serve_notification_set_mode(s, &req, a).await,
            msg::MEDIA_ART => self.serve_media_art(s, &req, a).await,
            msg::STORAGE_ROOTS | msg::STORAGE_LIST | msg::STORAGE_THUMB | msg::STORAGE_GET | msg::STORAGE_EXPAND => self.serve_storage(s, &req, a).await,
            msg::SCREEN_STREAM => self.serve_screen_stream(s, &req, a).await,
            other => bail!("unsupported request {other}"),
        }
    }
}
