//! Starting a process that must outlive the call and share nothing with us (the adb server's
//! launcher).
//!
//! * Windows: `CreateProcessW` with `bInheritHandles = FALSE`, no console (`DETACHED_PROCESS`)
//!   and its own process group. Rust's `Command` cannot do this: it always lets the child
//!   inherit every inheritable handle of ours (including, for example, the pipe a parent
//!   launcher is reading our output through), which is how the spike's launcher hung.
//! * Unix: stdio is null and the child gets its own process group (Rust marks all its own
//!   descriptors close-on-exec). Unverified: not run on Linux in this project.

use crate::process::SPAWN_LOCK;
use std::path::Path;

/// A process started with [`spawn_detached`]. Dropping it does not stop the process.
pub(crate) struct Detached {
    #[cfg(windows)]
    process: usize,
    #[cfg(unix)]
    child: tokio::process::Child,
}

pub(crate) fn spawn_detached(
    program: &Path,
    args: &[&str],
    envs: &[(String, String)],
) -> std::io::Result<Detached> {
    #[cfg(windows)]
    {
        windows_detached(program, args, envs)
    }
    #[cfg(unix)]
    {
        use std::process::Stdio;
        let mut cmd = tokio::process::Command::new(program);
        cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(false);
        for (k, v) in envs {
            cmd.env(k, v);
        }
        cmd.process_group(0);
        let _g = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Detached { child: cmd.spawn()? })
    }
}

impl Detached {
    /// The exit code if the process has exited.
    pub fn exit_code(&mut self) -> Option<i32> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::STILL_ACTIVE;
            use windows_sys::Win32::System::Threading::GetExitCodeProcess;
            let mut code = 0u32;
            let ok = unsafe { GetExitCodeProcess(self.process as _, &mut code) };
            if ok != 0 && code != STILL_ACTIVE as u32 { Some(code as i32) } else { None }
        }
        #[cfg(unix)]
        {
            self.child.try_wait().ok().flatten().map(|s| s.code().unwrap_or(-1))
        }
    }

    pub fn kill(&mut self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Threading::TerminateProcess(self.process as _, 1);
        }
        #[cfg(unix)]
        {
            let _ = self.child.start_kill();
        }
    }
}

#[cfg(windows)]
impl Drop for Detached {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.process as _);
        }
    }
}

/// Quote one argument the way `CommandLineToArgvW` expects.
#[cfg(any(windows, test))]
pub(crate) fn quote_arg(a: &str, out: &mut String) {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        out.push_str(a);
        return;
    }
    out.push('"');
    let mut backslashes = 0usize;
    for c in a.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            c => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
}

#[cfg(windows)]
fn windows_detached(program: &Path, args: &[&str], envs: &[(String, String)]) -> std::io::Result<Detached> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS,
        PROCESS_INFORMATION, STARTUPINFOW,
    };

    let mut cmdline = String::new();
    quote_arg(&program.to_string_lossy(), &mut cmdline);
    for a in args {
        cmdline.push(' ');
        quote_arg(a, &mut cmdline);
    }
    let mut wcmd: Vec<u16> = cmdline.encode_utf16().chain(std::iter::once(0)).collect();
    let wprog: Vec<u16> = program.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    // Environment block: ours plus the overrides, sorted as Windows expects.
    let mut vars: Vec<(String, String)> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
        .filter(|(k, _)| !envs.iter().any(|(ek, _)| ek.eq_ignore_ascii_case(k)))
        .collect();
    vars.extend(envs.iter().cloned());
    vars.sort_by_key(|(k, _)| k.to_uppercase());
    let mut block: Vec<u16> = Vec::new();
    for (k, v) in &vars {
        block.extend(format!("{k}={v}").encode_utf16());
        block.push(0);
    }
    block.push(0);

    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let _g = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ok = unsafe {
        CreateProcessW(
            wprog.as_ptr(),
            wcmd.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0, // bInheritHandles = FALSE: the child shares none of our handles
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT,
            block.as_ptr() as *const _,
            std::ptr::null(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    unsafe { windows_sys::Win32::Foundation::CloseHandle(pi.hThread) };
    Ok(Detached { process: pi.hProcess as usize })
}

#[cfg(test)]
mod tests {
    use super::quote_arg;

    fn q(a: &str) -> String {
        let mut s = String::new();
        quote_arg(a, &mut s);
        s
    }

    #[test]
    fn quoting() {
        assert_eq!(q("start-server"), "start-server");
        assert_eq!(q("C:\\Program Files\\adb.exe"), "\"C:\\Program Files\\adb.exe\"");
        assert_eq!(q("a\"b"), "\"a\\\"b\"");
        assert_eq!(q("trailing\\ "), "\"trailing\\ \"");
        assert_eq!(q("dir with space\\"), "\"dir with space\\\\\"");
        assert_eq!(q(""), "\"\"");
    }
}
