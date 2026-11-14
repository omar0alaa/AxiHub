//! Platform-specific pieces: tying child processes to our own lifetime (so a dead host cannot
//! leave an orphaned scrcpy behind) and finding, measuring and closing scrcpy's window.

use crate::session::WindowGeometry;
use tokio::process::{Child, Command};

/// Finds and closes a process's window. The default implementation uses the OS; tests
/// substitute their own.
pub trait WindowProbe: Send + Sync {
    /// Whether this probe can see windows at all. Where it cannot (Linux, unverified), the
    /// session falls back to scrcpy's log to decide the window is up.
    fn supported(&self) -> bool {
        true
    }
    /// Position and size of the process's visible main window (the drawable area, in
    /// physical pixels, the same units scrcpy's `--window-*` options take).
    fn geometry(&self, pid: u32) -> Option<WindowGeometry>;
    /// Whether the process currently has a visible window.
    fn has_visible_window(&self, pid: u32) -> bool {
        self.geometry(pid).is_some()
    }
    /// Ask the process to close politely (WM_CLOSE on Windows, SIGTERM on Unix). Returns
    /// whether the request could be delivered.
    fn request_close(&self, pid: u32) -> bool;
    /// Raise the process's window above the others, restore it if it is minimised and give it
    /// the keyboard focus. Returns whether that was achieved. The default does nothing and
    /// returns false (probes written before this method existed keep compiling).
    fn bring_to_front(&self, _pid: u32) -> bool {
        false
    }
}

pub struct SystemWindowProbe;

// ---------------------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------------------
#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
    };
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, PostMessageW, SW_RESTORE, SetForegroundWindow, ShowWindow, WM_CLOSE,
    };

    /// One job object for the whole process, created on first use and never closed: when this
    /// process ends for any reason, Windows closes the handle and kills everything in the job.
    static JOB: OnceLock<usize> = OnceLock::new();

    fn job() -> Option<HANDLE> {
        let h = *JOB.get_or_init(|| unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return 0;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                CloseHandle(job);
                return 0;
            }
            job as usize
        });
        if h == 0 { None } else { Some(h as HANDLE) }
    }

    pub fn tie_to_our_lifetime(child: &Child) -> bool {
        let Some(job) = job() else { return false };
        let Some(h) = child.raw_handle() else { return false };
        unsafe { AssignProcessToJobObject(job, h as HANDLE) != 0 }
    }

    pub fn prepare_command(_cmd: &mut Command) {}

    struct Search {
        pid: u32,
        found: Vec<HWND>,
    }

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> i32 {
        let s = unsafe { &mut *(lparam as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == s.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            s.found.push(hwnd);
        }
        1
    }

    fn windows_of(pid: u32) -> Vec<HWND> {
        let mut s = Search { pid, found: Vec::new() };
        unsafe { EnumWindows(Some(collect), &mut s as *mut _ as LPARAM) };
        s.found
    }

    pub fn geometry(pid: u32) -> Option<WindowGeometry> {
        unsafe {
            // Ask for physical pixels whatever this thread's DPI setting is.
            let prev = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mut best: Option<WindowGeometry> = None;
            for hwnd in windows_of(pid) {
                let mut rc: RECT = std::mem::zeroed();
                if GetClientRect(hwnd, &mut rc) == 0 {
                    continue;
                }
                let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
                if w <= 0 || h <= 0 {
                    continue;
                }
                let mut pt = POINT { x: 0, y: 0 };
                if ClientToScreen(hwnd, &mut pt) == 0 {
                    continue;
                }
                let g = WindowGeometry { x: pt.x, y: pt.y, width: w as u32, height: h as u32 };
                if best.as_ref().is_none_or(|b| g.width * g.height > b.width * b.height) {
                    best = Some(g);
                }
            }
            if !prev.is_null() {
                SetThreadDpiAwarenessContext(prev);
            }
            best
        }
    }

    pub fn request_close(pid: u32) -> bool {
        let wins = windows_of(pid);
        let mut any = false;
        for hwnd in wins {
            any |= unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } != 0;
        }
        any
    }

    /// Restore and raise the process's window. Windows only lets the foreground process hand
    /// the foreground to another, so when the plain call is refused the calling thread joins the
    /// input queue of the thread that has the foreground for the duration of the call (the
    /// usual way around it; it is allowed when the user has just clicked this application).
    pub fn bring_to_front(pid: u32) -> bool {
        let Some(hwnd) = windows_of(pid).into_iter().next() else { return false };
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            let mut done = SetForegroundWindow(hwnd) != 0;
            if !done {
                let fg = GetForegroundWindow();
                let fg_thread = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
                let me = GetCurrentThreadId();
                if fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, 1) != 0 {
                    BringWindowToTop(hwnd);
                    done = SetForegroundWindow(hwnd) != 0;
                    AttachThreadInput(me, fg_thread, 0);
                }
            }
            BringWindowToTop(hwnd);
            done
        }
    }
}

// ---------------------------------------------------------------------------------------
// Unix (written for Linux; not compiled or run in this project's verification)
// ---------------------------------------------------------------------------------------
#[cfg(unix)]
mod imp {
    use super::*;

    pub fn tie_to_our_lifetime(_child: &Child) -> bool {
        // Done in `prepare_command` through PR_SET_PDEATHSIG, before exec.
        cfg!(target_os = "linux")
    }

    pub fn prepare_command(cmd: &mut Command) {
        #[cfg(target_os = "linux")]
        unsafe {
            cmd.pre_exec(|| {
                // Deliver SIGKILL to the child if the thread that spawned it dies.
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = cmd;
    }

    pub fn geometry(_pid: u32) -> Option<WindowGeometry> {
        // No portable way without an X11/Wayland dependency. Unverified; callers fall back to
        // the geometry they were started with.
        None
    }

    pub fn request_close(pid: u32) -> bool {
        unsafe { libc::kill(pid as i32, libc::SIGTERM) == 0 }
    }

    pub fn bring_to_front(_pid: u32) -> bool {
        // Needs an X11/Wayland dependency; not implemented. Unverified platform.
        false
    }
}

impl WindowProbe for SystemWindowProbe {
    fn supported(&self) -> bool {
        cfg!(windows)
    }
    fn geometry(&self, pid: u32) -> Option<WindowGeometry> {
        imp::geometry(pid)
    }
    fn request_close(&self, pid: u32) -> bool {
        imp::request_close(pid)
    }
    fn bring_to_front(&self, pid: u32) -> bool {
        imp::bring_to_front(pid)
    }
}

/// Make `cmd` die with us where the OS needs to be told before the child starts.
pub(crate) fn prepare_orphan_protection(cmd: &mut Command) {
    imp::prepare_command(cmd);
}

/// Make a started child die with us. Returns whether protection is in place.
pub(crate) fn tie_to_our_lifetime(child: &Child) -> bool {
    imp::tie_to_our_lifetime(child)
}
