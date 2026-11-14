//! The adb server must share no handles with the process that started it. Windows only: the
//! test makes an inheritable pipe, starts the server through the library, closes its own write
//! end and expects the read end to reach end-of-file at once. If the server (or anything
//! between it and us) had inherited the pipe, the read would block for as long as it lives.
//!
//! This test is alone in its file on purpose: it makes an inheritable handle, and any other
//! test spawning processes at the same time would leak it into its own children.
#![cfg(windows)]

mod common;

use common::*;
use serde_json::json;
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::ReadFile;
use windows_sys::Win32::System::Pipes::CreatePipe;

#[tokio::test]
async fn the_adb_server_does_not_inherit_the_hosts_handles() {
    let fake = Fake::new(json!({}));
    let adb = fake.adb();

    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
    assert_ne!(unsafe { CreatePipe(&mut read, &mut write, &sa, 0) }, 0);

    adb.ensure_server().await.unwrap();
    assert_eq!(fake.server_version(), Some(41), "the server is up and running");
    unsafe { CloseHandle(write) };

    let read = read as usize;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 16];
        let mut n = 0u32;
        // Returns (with failure: broken pipe) once every write end is closed.
        let ok = unsafe { ReadFile(read as HANDLE, buf.as_mut_ptr(), 16, &mut n, std::ptr::null_mut()) };
        let _ = tx.send((ok, n));
    });
    let got = rx.recv_timeout(Duration::from_secs(3));
    assert!(got.is_ok(), "the pipe is still held open by a process the library started");
    unsafe { CloseHandle(read as HANDLE) };
}
