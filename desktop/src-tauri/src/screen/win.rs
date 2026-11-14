//! The mirror window as the operating system sees it: bringing it to the front, and the screens a
//! saved placement must fall on. Windows now; elsewhere these do nothing (Linux has no window API
//! in the device-tools library either, so a placement there is whatever scrcpy chose).

/// The screens' rectangles as (left, top, right, bottom) in physical pixels. Empty when unknown,
/// which callers treat as "cannot check".
pub fn screens() -> Vec<(i32, i32, i32, i32)> {
    imp::screens()
}

/// Brings the visible window of process `pid` to the front, restoring it if minimised. Returns
/// whether a window was found.
pub fn bring_to_front(pid: u32) -> bool {
    imp::bring_to_front(pid)
}

#[cfg(windows)]
mod imp {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    unsafe extern "system" fn monitor(_m: HMONITOR, _dc: HDC, rc: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<(i32, i32, i32, i32)>) };
        if let Some(r) = unsafe { rc.as_ref() } {
            list.push((r.left, r.top, r.right, r.bottom));
        }
        BOOL(1)
    }

    pub fn screens() -> Vec<(i32, i32, i32, i32)> {
        let mut list: Vec<(i32, i32, i32, i32)> = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(monitor), LPARAM(&mut list as *mut _ as isize));
        }
        list
    }

    struct Search {
        pid: u32,
        found: Vec<HWND>,
    }

    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        let s = unsafe { &mut *(data.0 as *mut Search) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == s.pid && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            s.found.push(hwnd);
        }
        BOOL(1)
    }

    pub fn bring_to_front(pid: u32) -> bool {
        let mut s = Search { pid, found: Vec::new() };
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&mut s as *mut _ as isize));
        }
        let Some(hwnd) = s.found.first().copied() else { return false };
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            // Allowed: the request comes from a click in AxiHub, which is the foreground window.
            let _ = SetForegroundWindow(hwnd);
        }
        true
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn screens() -> Vec<(i32, i32, i32, i32)> {
        Vec::new()
    }
    pub fn bring_to_front(_pid: u32) -> bool {
        false
    }
}
