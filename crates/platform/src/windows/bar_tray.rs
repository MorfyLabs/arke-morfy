//! The icons programs put by the clock. `Shell_NotifyIcon` hands them to the window of class
//! `Shell_TrayWnd` it finds first, so while the bar runs it keeps one of its own above Explorer's:
//! it takes note of every icon and passes every message on, so that Explorer's taskbar goes on as
//! if nothing had changed and has it all when the bar ends.

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use arke_core::thumbs::Thumbnail;
use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DispatchMessageW, FindWindowExW, GetCursorPos, GetMessageW, GetWindowRect,
    GetWindowThreadProcessId, HICON, HWND_BROADCAST, HWND_TOPMOST, IsWindow, MSG, MSGFLT_ALLOW,
    RegisterClassW, RegisterWindowMessageW, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SendMessageTimeoutW,
    SendNotifyMessageW, SetTimer, SetWindowPos, WM_COMMAND, WM_CONTEXTMENU, WM_COPYDATA,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER,
    WM_USER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

/// What starts the data of a `Shell_NotifyIcon` message.
const SIGNATURE: u32 = 0x3475_3423;
/// `COPYDATASTRUCT::dwData` of an icon's message; the others are the app bars'.
const ICON_MESSAGE: usize = 1;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 1;
/// An icon chosen, as programs of version 3 and later are told.
const NIN_SELECT: u32 = WM_USER;
/// The first of the messages programs register by name, which are broadcast to every window.
const REGISTERED: u32 = 0xC000;

/// Which icon is meant: by its GUID, else by its window and the number it gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    guid: u128,
    window: u32,
    id: u32,
}

/// One program's icon by the clock.
#[derive(Clone)]
pub struct TrayIcon {
    /// Which icon it is.
    pub key: Key,
    /// What its program says of it.
    pub tip: String,
    /// The icon, at its own size.
    pub picture: Arc<Thumbnail>,
    /// Changes when the picture does.
    pub print: u64,
}

/// How an icon was pressed.
#[derive(Clone, Copy)]
pub enum Press {
    /// A click.
    Left,
    /// The second click of a double one.
    Double,
    /// A right click.
    Right,
}

struct Entry {
    key: Key,
    window: u32,
    id: u32,
    callback: u32,
    version: u32,
    tip: String,
    picture: Option<(Arc<Thumbnail>, u64)>,
    hidden: bool,
}

static ICONS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static CHANGES: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

/// A window handle as the 32 bits programs send it in.
fn window_of(value: u32) -> HWND {
    HWND(value.cast_signed() as isize as *mut c_void)
}

fn process_of(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: a valid out pointer.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
    pid
}

/// Explorer's own taskbar window.
fn explorer_tray() -> Option<HWND> {
    // SAFETY: a plain call.
    let own = unsafe { GetCurrentProcessId() };
    let mut after = None;
    loop {
        // SAFETY: a constant class name.
        let found = unsafe { FindWindowExW(None, after, w!("Shell_TrayWnd"), None) }.ok()?;
        if process_of(found) != own {
            return Some(found);
        }
        after = Some(found);
    }
}

/// Stays first among the windows of its class, where Explorer's is, so that popups placed by the
/// taskbar's rectangle still find the screen's foot.
fn stay_first(window: HWND) {
    let mut area = RECT::default();
    if let Some(explorer) = explorer_tray() {
        // SAFETY: a valid out struct.
        let _ = unsafe { GetWindowRect(explorer, &raw mut area) };
    }
    // SAFETY: this thread's own window; it stays hidden.
    let _ = unsafe {
        SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            SWP_NOACTIVATE,
        )
    };
}

fn forward(message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(explorer) = explorer_tray() else {
        return LRESULT(0);
    };
    let mut answer = 0usize;
    // SAFETY: what came in goes on unchanged; a hung Explorer is given four seconds.
    unsafe {
        SendMessageTimeoutW(
            explorer,
            message,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG,
            4000,
            Some(&raw mut answer),
        )
    };
    LRESULT(answer.cast_signed())
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn text_at(data: &[u8], at: usize, units: usize) -> String {
    let Some(bytes) = data.get(at..) else {
        return String::new();
    };
    let text: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .take(units)
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|&c| c != 0)
        .collect();
    String::from_utf16_lossy(&text)
}

fn picture_of(icon: u32) -> Option<(Arc<Thumbnail>, u64)> {
    let icon = HICON(icon.cast_signed() as isize as *mut c_void);
    let picture = crate::windows::dock::icon_picture(icon)?;
    let print = arke_core::hash::fnv1a(&picture.rgba);
    Some((Arc::new(picture), print))
}

/// Takes note of one `Shell_NotifyIcon` message, its data as 32-bit programs lay it out
/// (`NOTIFYICONDATAW`, after a signature and the message's number). Returns the number.
fn note(data: &[u8]) -> Option<u32> {
    if u32_at(data, 0)? != SIGNATURE {
        return None;
    }
    let what = u32_at(data, 4)?;
    // The structure starts after those two.
    let data = data.get(8..)?;
    let window = u32_at(data, 4)?;
    let id = u32_at(data, 8)?;
    let flags = u32_at(data, 12)?;
    let guid = data
        .get(936..952)
        .filter(|_| flags & NIF_GUID != 0)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u128::from_le_bytes);
    let key = if guid == 0 {
        Key { guid, window, id }
    } else {
        Key {
            guid,
            window: 0,
            id: 0,
        }
    };
    let mut icons = ICONS.lock();
    let at = icons.iter().position(|e| e.key == key);
    if what == NIM_DELETE {
        if let Some(at) = at {
            icons.remove(at);
            CHANGES.fetch_add(1, Ordering::Relaxed);
        }
        return Some(what);
    }
    if what == NIM_SETVERSION {
        if let Some(at) = at {
            icons[at].version = u32_at(data, 800).unwrap_or(0);
        }
        return Some(what);
    }
    if what != NIM_ADD && what != NIM_MODIFY {
        return Some(what);
    }
    let at = at.unwrap_or_else(|| {
        icons.push(Entry {
            key,
            window,
            id,
            callback: 0,
            version: 0,
            tip: String::new(),
            picture: None,
            hidden: false,
        });
        icons.len() - 1
    });
    let entry = &mut icons[at];
    entry.window = window;
    entry.id = id;
    if flags & NIF_MESSAGE != 0 {
        entry.callback = u32_at(data, 16).unwrap_or(0);
    }
    if flags & NIF_ICON != 0 {
        entry.picture = u32_at(data, 20).and_then(picture_of);
    }
    if flags & NIF_TIP != 0 {
        entry.tip = text_at(data, 24, 128);
    }
    if flags & NIF_STATE != 0 {
        let state = u32_at(data, 280).unwrap_or(0);
        let mask = u32_at(data, 284).unwrap_or(0);
        if mask & NIS_HIDDEN != 0 {
            entry.hidden = state & NIS_HIDDEN != 0;
        }
    }
    drop(icons);
    CHANGES.fetch_add(1, Ordering::Relaxed);
    Some(what)
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TIMER => {
            stay_first(window);
            LRESULT(0)
        }
        WM_COPYDATA => {
            // SAFETY: WM_COPYDATA's parameter points to this structure for the call.
            let copied = unsafe { (lparam.0 as *const COPYDATASTRUCT).as_ref() };
            let what = copied
                .filter(|c| c.dwData == ICON_MESSAGE && !c.lpData.is_null())
                .and_then(|c| {
                    // SAFETY: the system made `cbData` bytes readable here for the call.
                    let data = unsafe {
                        std::slice::from_raw_parts(c.lpData.cast::<u8>(), c.cbData as usize)
                    };
                    note(data)
                });
            let answer = forward(message, wparam, lparam);
            // Explorer refuses to add what it already has; the program is told it has its icon.
            if what == Some(NIM_ADD) {
                LRESULT(1)
            } else {
                answer
            }
        }
        // Other requests made of the taskbar are Explorer's to answer.
        WM_COMMAND | WM_USER..REGISTERED => forward(message, wparam, lparam),
        // SAFETY: the rest is the system's.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

fn run() {
    let class = w!("Shell_TrayWnd");
    // SAFETY: this program's own module.
    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let registration = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: module.into(),
        lpszClassName: class,
        ..Default::default()
    };
    // SAFETY: a filled structure with a constant name.
    unsafe { RegisterClassW(&raw const registration) };
    // SAFETY: the class registered above; a popup that is never shown.
    let created = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )
    };
    let window = match created {
        Ok(window) => window,
        Err(err) => {
            log::warn!("bar: the icons by the clock can't be taken: {err}");
            return;
        }
    };
    // SAFETY: this thread's window; programs with less rights may tell it of their icons.
    let _ = unsafe { ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, None) };
    // SAFETY: this thread's window.
    unsafe { SetTimer(Some(window), 1, 200, None) };
    stay_first(window);
    // Programs put their icons again when told a taskbar was made.
    // SAFETY: a constant name.
    let created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    // SAFETY: the message carries nothing.
    let _ = unsafe { SendNotifyMessageW(HWND_BROADCAST, created, WPARAM(0), LPARAM(0)) };
    let mut message = MSG::default();
    // SAFETY: a valid out struct.
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: the message just read.
        unsafe { DispatchMessageW(&raw const message) };
    }
}

/// Starts taking note of the icons, for as long as this process runs.
pub fn start() {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Err(err) = std::thread::Builder::new()
        .name("bar-tray".to_owned())
        .spawn(run)
    {
        log::warn!("bar: the icons' thread did not start: {err}");
    }
}

/// Grows with every change to the icons.
#[must_use]
pub fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

/// The icons to show, in the order they came.
#[must_use]
pub fn icons() -> Vec<TrayIcon> {
    let mut icons = ICONS.lock();
    // A program that ended without taking its icon away leaves none behind.
    // SAFETY: a query on a handle.
    icons.retain(|e| unsafe { IsWindow(Some(window_of(e.window))) }.as_bool());
    icons
        .iter()
        .filter(|e| !e.hidden)
        .filter_map(|e| {
            let (picture, print) = e.picture.as_ref()?;
            Some(TrayIcon {
                key: e.key,
                tip: e.tip.clone(),
                picture: Arc::clone(picture),
                print: *print,
            })
        })
        .collect()
}

/// Tells the program of the icon `key` that it was pressed, at the pointer.
pub fn press(key: Key, press: Press) {
    let Some((window, id, callback, version)) = ICONS
        .lock()
        .iter()
        .find(|e| e.key == key)
        .map(|e| (window_of(e.window), e.id, e.callback, e.version))
    else {
        return;
    };
    if callback == 0 {
        return;
    }
    let mut pointer = POINT::default();
    // SAFETY: a valid out struct.
    let _ = unsafe { GetCursorPos(&raw mut pointer) };
    // Its menu or window may come to the front: the click was on this program, which lets it.
    // SAFETY: a process id.
    let _ = unsafe { AllowSetForegroundWindow(process_of(window)) };
    let modern = version >= 3;
    let events: &[u32] = match press {
        Press::Left if modern => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
        Press::Left => &[WM_LBUTTONDOWN, WM_LBUTTONUP],
        Press::Double => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        Press::Right if modern => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        Press::Right => &[WM_RBUTTONDOWN, WM_RBUTTONUP],
    };
    for &event in events {
        // Version 4 is told where, and which icon beside the event.
        let (wparam, lparam) = if version >= 4 {
            let x = pointer.x.cast_unsigned() & 0xFFFF;
            let y = pointer.y.cast_unsigned() & 0xFFFF;
            (x | (y << 16), event | ((id & 0xFFFF) << 16))
        } else {
            (id, event)
        };
        // SAFETY: numbers only.
        let _ = unsafe {
            SendNotifyMessageW(
                window,
                callback,
                WPARAM(wparam as usize),
                LPARAM(lparam.cast_signed() as isize),
            )
        };
    }
}
