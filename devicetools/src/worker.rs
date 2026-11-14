//! The AxiHub app's shell worker: a process started through adb (so it runs as the shell
//! user, which is allowed to read the clipboard in the background) that reports clipboard
//! changes to the app.

use crate::adb::Adb;
use crate::error::Result;
use crate::identity::APP_PACKAGE;
use crate::parse::parse_ps_pids;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The exact command that starts the worker (sent as one argument to `adb shell`).
pub const WORKER_START_COMMAND: &str = "CLASSPATH=$(pm path dev.axihub | head -n1 | cut -d: -f2) nohup app_process / --nice-name=axihub-worker dev.axihub.worker.WorkerMain >/dev/null 2>&1 &";
/// The process name the worker gives itself; status is "a process with this name is running".
pub const WORKER_PROCESS_NAME: &str = "axihub-worker";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum WorkerStatus {
    Running { pids: Vec<u32> },
    NotRunning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum WorkerStart {
    Started { pids: Vec<u32> },
    AlreadyRunning { pids: Vec<u32> },
    /// The AxiHub app is not installed, so there is nothing to start.
    AppNotInstalled { message: String },
    /// The command ran but no `axihub-worker` process stayed up. Most likely the installed
    /// app does not contain `dev.axihub.worker.WorkerMain` yet, or the worker crashed.
    DidNotStart { message: String, app_version: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum WorkerStop {
    NotRunning,
    Stopped { pids: Vec<u32> },
    StillRunning { pids: Vec<u32> },
}

impl Adb {
    /// Whether a process named `axihub-worker` is running on the device.
    pub async fn worker_status(&self, serial: &str) -> Result<WorkerStatus> {
        // `-o PID,NAME` prints the process name, which `--nice-name` sets.
        let o = self.shell_default(serial, "ps -A -o PID,NAME").await?;
        let text = if o.success && !o.stdout.trim().is_empty() {
            o.stdout
        } else {
            // Very old toybox/busybox without -A or -o.
            self.shell_default(serial, "ps").await?.stdout.lines().map(|l| {
                // Plain `ps` prints NAME last; reduce to "PID NAME".
                let mut it = l.split_whitespace();
                let pid = it.nth(1).unwrap_or("");
                format!("{pid} {}\n", l.split_whitespace().last().unwrap_or(""))
            }).collect()
        };
        let pids = parse_ps_pids(&text, WORKER_PROCESS_NAME);
        Ok(if pids.is_empty() { WorkerStatus::NotRunning } else { WorkerStatus::Running { pids } })
    }

    /// Start the worker (if it is not already running) and check that it stays up.
    pub async fn worker_start(&self, serial: &str) -> Result<WorkerStart> {
        if let WorkerStatus::Running { pids } = self.worker_status(serial).await? {
            return Ok(WorkerStart::AlreadyRunning { pids });
        }
        let pm = self.shell_default(serial, &format!("pm path {APP_PACKAGE}")).await?;
        if !pm.stdout.contains("package:") {
            return Ok(WorkerStart::AppNotInstalled {
                message: format!("The AxiHub app ({APP_PACKAGE}) is not installed on this device."),
            });
        }
        self.shell_default(serial, WORKER_START_COMMAND).await?;
        // app_process needs a moment to load; a missing class makes it exit again quickly.
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(400)).await;
            if let WorkerStatus::Running { pids } = self.worker_status(serial).await? {
                // Still there after a pause: it did not die on a missing class.
                tokio::time::sleep(Duration::from_millis(600)).await;
                if let WorkerStatus::Running { pids: again } = self.worker_status(serial).await? {
                    return Ok(WorkerStart::Started { pids: again });
                }
                let _ = pids;
                break;
            }
        }
        let app_version = self.app_version(serial).await;
        Ok(WorkerStart::DidNotStart {
            message: format!(
                "The start command ran but no '{WORKER_PROCESS_NAME}' process is running. The installed AxiHub app{} probably does not contain the worker (dev.axihub.worker.WorkerMain) yet, or it crashed on start. Install an app version that includes the worker and try again.",
                app_version.as_deref().map(|v| format!(" (version {v})")).unwrap_or_default()
            ),
            app_version,
        })
    }

    /// Stop the worker.
    pub async fn worker_stop(&self, serial: &str) -> Result<WorkerStop> {
        let WorkerStatus::Running { pids } = self.worker_status(serial).await? else {
            return Ok(WorkerStop::NotRunning);
        };
        let list = pids.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(" ");
        self.shell_default(serial, &format!("kill {list}")).await?;
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if self.worker_status(serial).await? == WorkerStatus::NotRunning {
                return Ok(WorkerStop::Stopped { pids });
            }
        }
        match self.worker_status(serial).await? {
            WorkerStatus::Running { pids } => Ok(WorkerStop::StillRunning { pids }),
            WorkerStatus::NotRunning => Ok(WorkerStop::Stopped { pids }),
        }
    }

    pub(crate) async fn app_version(&self, serial: &str) -> Option<String> {
        let o = self.shell_default(serial, &format!("dumpsys package {APP_PACKAGE} | grep -m1 versionName")).await.ok()?;
        o.stdout.trim().strip_prefix("versionName=").map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }
}
