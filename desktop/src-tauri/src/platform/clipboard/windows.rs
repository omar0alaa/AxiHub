//! The clipboard on Windows: `AddClipboardFormatListener` on a message-only window running on its
//! own thread, and the Win32 clipboard functions for reading and writing.
//!
//! - **Own writes.** [`write`] adds the [`OWN_MARKER`] format next to the content and records the
//!   clipboard sequence number after closing the clipboard. The listener skips an update whose
//!   sequence number matches, and anything carrying the marker.
//! - **Private content.** The formats listed in [`super::sensitive`] are checked before any
//!   content is read; private content is reported without being read.
//! - **Images.** The registered `PNG` format is used when present (browsers, Snipping Tool),
//!   otherwise `CF_DIBV5` or `CF_DIB` converted to PNG. Writing puts both `PNG` and `CF_DIB`.

use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            DataExchange::{
                AddClipboardFormatListener, CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
                GetClipboardFormatNameW, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
                RegisterClipboardFormatW, RemoveClipboardFormatListener, SetClipboardData,
            },
            LibraryLoader::GetModuleHandleW,
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{CF_DIB, CF_DIBV5, CF_UNICODETEXT},
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer, PostMessageW, PostQuitMessage,
            RegisterClassW, SetTimer, HWND_MESSAGE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY,
            WM_TIMER, WNDCLASSW,
        },
    },
};

use super::{
    dib,
    sensitive::{self, FormatFlag, OWN_MARKER},
    ChangeHandler, ClipboardChange, ClipboardError, LocalContent, MAX_RAW_IMAGE_BYTES,
};

/// The sequence number right after AxiHub's last write.
static OWN_SEQUENCE: AtomicU32 = AtomicU32::new(0);

/// A copy often changes the clipboard several times in a row (a program adds its formats one by
/// one, OLE renders late). The listener waits until it has been quiet this long, then reads once,
/// so it reports one change and does not hold the clipboard while the other program still writes.
const SETTLE_MS: u32 = 150;
const SETTLE_TIMER: usize = 1;

thread_local! {
    /// The handler of the watcher running on this thread (each watcher has its own thread).
    static HANDLER: RefCell<Option<ChangeHandler>> = const { RefCell::new(None) };
}

fn err(context: &str, e: impl std::fmt::Display) -> ClipboardError {
    ClipboardError(format!("{context}: {e}"))
}

fn register_format(name: &str) -> u32 {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) }
}

// ------------------------------------------------------------------ watcher

pub struct Watcher {
    /// The message-only window, as an integer so the struct can move between threads.
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    pub fn start(handler: ChangeHandler) -> Result<Self, ClipboardError> {
        let (tx, rx) = mpsc::channel::<Result<isize, ClipboardError>>();
        let thread = thread::Builder::new()
            .name("axihub-clipboard".into())
            .spawn(move || {
                HANDLER.with(|h| *h.borrow_mut() = Some(handler));
                let hwnd = match create_listener_window() {
                    Ok(hwnd) => hwnd,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                let _ = tx.send(Ok(hwnd.0 as isize));
                unsafe {
                    let mut msg = MSG::default();
                    // 0 on WM_QUIT, -1 on error: both end the loop.
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        DispatchMessageW(&msg);
                    }
                }
                HANDLER.with(|h| *h.borrow_mut() = None);
            })
            .map_err(|e| err("could not start the clipboard watcher", e))?;
        match rx.recv() {
            Ok(Ok(hwnd)) => Ok(Self { hwnd, thread: Some(thread) }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err(ClipboardError("the clipboard watcher stopped while starting".into())),
        }
    }

    pub fn stop(mut self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn instance() -> Result<HINSTANCE, ClipboardError> {
    unsafe { GetModuleHandleW(None).map(|m| HINSTANCE(m.0)).map_err(|e| err("no module handle", e)) }
}

fn create_listener_window() -> Result<HWND, ClipboardError> {
    let hinstance = instance()?;
    let class = w!("AxiHubClipboardListener");
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(listener_proc), hInstance: hinstance, lpszClassName: class, ..Default::default() };
        // Fails harmlessly when a previous watcher already registered the class.
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("AxiHub clipboard listener"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinstance),
            None,
        )
        .map_err(|e| err("could not create the clipboard listener window", e))?;
        if let Err(e) = AddClipboardFormatListener(hwnd) {
            let _ = DestroyWindow(hwnd);
            return Err(err("could not listen to the clipboard", e));
        }
        Ok(hwnd)
    }
}

unsafe extern "system" fn listener_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            // (Re)start the settle timer; the read happens when it fires.
            SetTimer(Some(hwnd), SETTLE_TIMER, SETTLE_MS, None);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == SETTLE_TIMER => {
            let _ = KillTimer(Some(hwnd), SETTLE_TIMER);
            on_update(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = RemoveClipboardFormatListener(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn on_update(hwnd: HWND) {
    let sequence = unsafe { GetClipboardSequenceNumber() };
    if sequence != 0 && sequence == OWN_SEQUENCE.load(Ordering::SeqCst) {
        return;
    }
    // The program that just copied may still hold the clipboard open for a moment.
    let change = match read_with(Some(hwnd)) {
        Ok(change) => change,
        Err(e) => {
            eprintln!("axihub: clipboard: {e}");
            return;
        }
    };
    if change.own {
        return;
    }
    HANDLER.with(|h| {
        if let Some(handler) = h.borrow().as_ref() {
            handler(change);
        }
    });
}

// ------------------------------------------------------------------ open / close

/// The clipboard, open; closed when dropped.
struct Open;

impl Open {
    fn new(owner: Option<HWND>) -> Result<Self, ClipboardError> {
        let mut last = None;
        for attempt in 0..10 {
            match unsafe { OpenClipboard(owner) } {
                Ok(()) => return Ok(Open),
                Err(e) => last = Some(e),
            }
            thread::sleep(Duration::from_millis(10 + attempt * 10));
        }
        Err(err("the clipboard is in use by another program", last.map(|e| e.to_string()).unwrap_or_default()))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

// ------------------------------------------------------------------ read

pub fn read() -> Result<ClipboardChange, ClipboardError> {
    read_with(None)
}

fn format_name(format: u32) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClipboardFormatNameW(format, &mut buf) };
    if n > 0 {
        return String::from_utf16_lossy(&buf[..n as usize]);
    }
    match format {
        1 => "CF_TEXT".into(),
        2 => "CF_BITMAP".into(),
        7 => "CF_OEMTEXT".into(),
        8 => "CF_DIB".into(),
        13 => "CF_UNICODETEXT".into(),
        15 => "CF_HDROP".into(),
        16 => "CF_LOCALE".into(),
        17 => "CF_DIBV5".into(),
        other => format!("CF_{other}"),
    }
}

/// The bytes of one clipboard format. The clipboard must be open.
fn data_of(format: u32, max: usize) -> Option<Result<Vec<u8>, String>> {
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let global = HGLOBAL(handle.0);
        let size = GlobalSize(global);
        if size > max {
            return Some(Err(format!("{size} bytes, over the {max}-byte limit")));
        }
        let ptr = GlobalLock(global) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(global);
        Some(Ok(bytes))
    }
}

fn read_with(owner: Option<HWND>) -> Result<ClipboardChange, ClipboardError> {
    let _open = Open::new(owner)?;
    let sequence = unsafe { GetClipboardSequenceNumber() };

    let mut names = Vec::new();
    let mut flags = Vec::new();
    let mut format = 0u32;
    loop {
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            break;
        }
        let name = format_name(format);
        if sensitive::FLAG_FORMATS_WITH_DATA.contains(&name.as_str()) {
            let data = data_of(format, 64).and_then(|r| r.ok());
            flags.push(FormatFlag { name: name.clone(), data });
        } else {
            flags.push(FormatFlag::present(&name));
        }
        names.push(name);
    }
    let class = sensitive::classify(&flags);
    let mut change = ClipboardChange {
        content: None,
        sensitive: class.sensitive,
        own: class.own,
        skipped: None,
        formats: names,
        sequence,
    };
    if class.sensitive || class.own {
        return Ok(change);
    }

    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok() {
            if let Some(Ok(bytes)) = data_of(CF_UNICODETEXT.0 as u32, 64 * 1024 * 1024) {
                let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
                change.content = Some(LocalContent::Text(String::from_utf16_lossy(&units)));
                return Ok(change);
            }
        }
        let png_format = register_format("PNG");
        if IsClipboardFormatAvailable(png_format).is_ok() {
            match data_of(png_format, MAX_RAW_IMAGE_BYTES) {
                Some(Ok(png)) => {
                    if let Some((width, height)) = dib::png_dimensions(&png) {
                        change.content = Some(LocalContent::Image { png, width, height });
                        return Ok(change);
                    }
                }
                Some(Err(why)) => {
                    change.skipped = Some(format!("image too large ({why})"));
                    return Ok(change);
                }
                None => {}
            }
        }
        for f in [CF_DIBV5.0 as u32, CF_DIB.0 as u32] {
            if IsClipboardFormatAvailable(f).is_err() {
                continue;
            }
            match data_of(f, MAX_RAW_IMAGE_BYTES) {
                Some(Ok(bytes)) => match dib::dib_to_rgba(&bytes).and_then(|img| dib::encode_png(&img).map(|png| (png, img.width, img.height))) {
                    Ok((png, width, height)) => {
                        change.content = Some(LocalContent::Image { png, width, height });
                        return Ok(change);
                    }
                    Err(why) => {
                        change.skipped = Some(format!("image not readable: {why}"));
                    }
                },
                Some(Err(why)) => {
                    change.skipped = Some(format!("image too large ({why})"));
                    return Ok(change);
                }
                None => {}
            }
        }
    }
    Ok(change)
}

// ------------------------------------------------------------------ write

/// A temporary message-only window: `SetClipboardData` fails when the clipboard has no owner.
struct OwnerWindow(HWND);

impl OwnerWindow {
    fn new() -> Result<Self, ClipboardError> {
        let hinstance = instance()?;
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("AxiHub clipboard writer"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(hinstance),
                None,
            )
        }
        .map_err(|e| err("could not create a window for the clipboard", e))?;
        Ok(Self(hwnd))
    }
}

impl Drop for OwnerWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn set_bytes(format: u32, bytes: &[u8]) -> Result<(), ClipboardError> {
    unsafe {
        let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).map_err(|e| err("out of memory for the clipboard", e))?;
        let ptr = GlobalLock(global) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(global));
            return Err(ClipboardError("could not lock clipboard memory".into()));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(global);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(global.0))) {
            // Still ours when the clipboard did not take it.
            let _ = GlobalFree(Some(global));
            return Err(err("could not put data on the clipboard", e));
        }
        Ok(())
    }
}

pub fn write(content: &LocalContent) -> Result<(), ClipboardError> {
    // Prepare everything before taking the clipboard, so it is held as briefly as possible.
    let payload: Vec<(u32, Vec<u8>)> = match content {
        LocalContent::Text(text) => {
            let mut units: Vec<u8> = text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            units.extend_from_slice(&[0, 0]);
            vec![(CF_UNICODETEXT.0 as u32, units)]
        }
        LocalContent::Image { png, .. } => {
            let rgba = dib::decode_png(png).map_err(ClipboardError)?;
            vec![(register_format("PNG"), png.clone()), (CF_DIB.0 as u32, dib::rgba_to_dib(&rgba))]
        }
    };
    let marker = register_format(OWN_MARKER);

    let owner = OwnerWindow::new()?;
    {
        let _open = Open::new(Some(owner.0))?;
        unsafe { EmptyClipboard() }.map_err(|e| err("could not empty the clipboard", e))?;
        for (format, bytes) in &payload {
            set_bytes(*format, bytes)?;
        }
        set_bytes(marker, &[1])?;
    }
    OWN_SEQUENCE.store(unsafe { GetClipboardSequenceNumber() }, Ordering::SeqCst);
    Ok(())
}
