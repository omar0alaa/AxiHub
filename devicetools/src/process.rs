//! Running child processes safely: every call has a timeout, nothing waits on a pipe that a
//! grandchild might hold open, and long-lived helpers are started with no inherited handles.

use crate::error::{Error, Result};
use std::ffi::OsStr;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How long we keep reading a pipe after its process has exited. A grandchild that inherited
/// the pipe (adb's server does) would otherwise keep it open and hang us forever.
const PIPE_GRACE: Duration = Duration::from_millis(400);

/// Held while a child is being created. On Windows a child inherits every inheritable handle
/// in the parent, including the pipe ends of another thread's child that is being created at
/// that moment. Serialising creation closes that window.
pub(crate) static SPAWN_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone)]
pub(crate) struct CmdOutput {
    pub code: Option<i32>,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl CmdOutput {
    /// stdout and stderr joined, trimmed, for messages shown to the user.
    pub fn combined(&self) -> String {
        let mut s = self.stdout.trim().to_string();
        let e = self.stderr.trim();
        if !e.is_empty() {
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(e);
        }
        s
    }
}

pub(crate) fn base_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Spawn under the global lock.
pub(crate) fn spawn_locked(cmd: &mut Command) -> std::io::Result<Child> {
    let _g = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    cmd.spawn()
}

/// Run to completion with captured output, killing the process after `timeout`.
pub(crate) async fn run_capture<S: AsRef<OsStr>>(
    program: &Path,
    args: &[S],
    envs: &[(String, String)],
    timeout: Duration,
    label: &str,
) -> Result<CmdOutput> {
    let mut cmd = base_command(program);
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = spawn_locked(&mut cmd)
        .map_err(|e| Error::io(format!("could not start {}", program.display()), e))?;

    let out_buf = Arc::new(Mutex::new(Vec::new()));
    let err_buf = Arc::new(Mutex::new(Vec::new()));
    let t_out = spawn_reader(child.stdout.take(), out_buf.clone());
    let t_err = spawn_reader(child.stderr.take(), err_buf.clone());

    let status = match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            t_out.abort();
            t_err.abort();
            return Err(Error::io(format!("waiting for {label}"), e));
        }
        Err(_) => {
            let _ = child.kill().await;
            t_out.abort();
            t_err.abort();
            return Err(Error::Timeout { command: label.to_string(), secs: timeout.as_secs().max(1) });
        }
    };
    // The process is gone. Give the readers a moment to drain, then stop waiting for EOF.
    let (ah_out, ah_err) = (t_out.abort_handle(), t_err.abort_handle());
    let _ = tokio::time::timeout(PIPE_GRACE, async move {
        let _ = t_out.await;
        let _ = t_err.await;
    })
    .await;
    // A reader still waiting for EOF (a grandchild holds the pipe) is cancelled; the buffer
    // already holds everything that arrived.
    ah_out.abort();
    ah_err.abort();
    let take = |b: &Arc<Mutex<Vec<u8>>>| {
        String::from_utf8_lossy(&b.lock().unwrap_or_else(|e| e.into_inner())).into_owned()
    };
    Ok(CmdOutput { code: status.code(), success: status.success(), stdout: take(&out_buf), stderr: take(&err_buf) })
}

fn spawn_reader<R>(r: Option<R>, buf: Arc<Mutex<Vec<u8>>>) -> tokio::task::JoinHandle<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let Some(mut r) = r else { return };
        let mut chunk = [0u8; 4096];
        loop {
            match r.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&chunk[..n]),
            }
        }
    })
}
