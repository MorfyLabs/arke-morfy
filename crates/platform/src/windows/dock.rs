//! What Arke's bar (`arke.exe --bar`) asks Windows: the open windows, the taskbar's pinned
//! programs, the strip of the screen it takes (an app bar), and the little it shows by the clock.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use arke_core::thumbs::Thumbnail;
use arke_core::wide;
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM,
};
use windows::Win32::Globalization::{
    GetLocaleInfoW, LOCALE_SABBREVLANGNAME, LOCALE_SISO639LANGNAME2,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmGetWindowAttribute,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY,
    MONITORINFO, MonitorFromWindow, RGN_OR, SetWindowRgn,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    CreateMutexW, INFINITE, OpenMutexW, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE,
    KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_CONTROL,
    VK_D, VK_K, VK_L, VK_LBUTTON, VK_LWIN, VK_OEM_PLUS, VK_RBUTTON, VK_RETURN, VK_S,
};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, IShellDispatch,
    IShellLinkW, SHAppBarMessage, Shell, ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GCLP_HICON, GUI_INMOVESIZE, GUITHREADINFO, GW_OWNER, GWL_EXSTYLE, GWL_STYLE,
    GetClassLongPtrW, GetClassNameW, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo,
    GetIconInfo, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, HICON, HWND_TOPMOST, ICON_BIG, ICONINFO, IsIconic, IsWindowVisible,
    IsZoomed, PostMessageW, SMTO_ABORTIFHUNG, SPI_GETDESKWALLPAPER, SW_HIDE, SW_MINIMIZE,
    SW_RESTORE, SW_SHOWNA, SW_SHOWNORMAL, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendMessageTimeoutW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, ShowWindowAsync, SystemParametersInfoW, WM_CLOSE,
    WM_GETICON, WS_CAPTION, WS_CLIPSIBLINGS, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, Interface as _, Owned, PCWSTR, PWSTR, w};

use crate::types::WindowRef;

/// The title of the bar's windows, by which another Arke finds them to close them.
pub const TITLE: &str = "Arke Morfy Bar";

/// The message the app bar is told about changes with; nothing here answers it.
const CALLBACK: u32 = 0x8000 + 41;

/// A window the taskbar would list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskWindow {
    /// Its `HWND`.
    pub handle: isize,
    /// Its program's file; empty when it can't be asked.
    pub exe: PathBuf,
    /// What its title bar says.
    pub title: String,
    /// Whether it is minimized.
    pub minimized: bool,
    /// Whether it is the window in front.
    pub active: bool,
    /// The app it belongs to (its `AppUserModelID`); empty when it names none.
    pub app: String,
}

/// A program pinned to the Windows taskbar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned {
    /// The shortcut.
    pub link: PathBuf,
    /// The shortcut's name.
    pub name: String,
    /// What it opens; empty for a Store app.
    pub target: PathBuf,
    /// The app it is for; empty when it names none.
    pub app: String,
}

/// What Windows does at a key combination and offers no other way to ask for.
#[derive(Clone, Copy, Debug)]
pub enum Shortcut {
    /// Windows' search (Win+S).
    Search,
    /// Live captions, on or off (Win+Ctrl+L).
    Captions,
    /// The magnifier (Win and plus).
    Magnifier,
    /// The narrator, on or off (Win+Ctrl+Enter).
    Narrator,
    /// The list of screens to cast to (Win+K).
    Cast,
    /// The desktop shown, or the windows back (Win+D).
    Desktop,
}

/// A rectangle of the screen, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Right edge.
    pub right: i32,
    /// Bottom edge.
    pub bottom: i32,
}

/// What the clock's island shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Percent; `None` without a battery.
    pub battery: Option<u8>,
    /// Plugged in.
    pub charging: bool,
    /// The language of the window in front's keyboard ("POR").
    pub language: String,
    /// Its keyboard's short name ("PTB").
    pub keyboard: String,
    /// The local time and date.
    pub hour: u16,
    /// Minute.
    pub minute: u16,
    /// Day of the month.
    pub day: u16,
    /// Month, 1 to 12.
    pub month: u16,
    /// Year.
    pub year: u16,
}

fn hwnd(window: WindowRef) -> HWND {
    HWND(window.raw() as *mut c_void)
}

fn all_windows() -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the Vec below, alive for the whole enumeration.
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        list.push(window);
        BOOL(1)
    }
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `list`, which outlives the call.
    if let Err(err) = unsafe { EnumWindows(Some(add), LPARAM(&raw mut list as isize)) } {
        log::warn!("listing the windows failed: {err}");
    }
    list
}

fn title_of(window: HWND) -> String {
    let mut text = [0u16; 512];
    // SAFETY: a valid buffer; a window that is gone gives 0.
    let len = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..usize::try_from(len).unwrap_or(0)])
}

fn class_of(window: HWND) -> String {
    let mut text = [0u16; 256];
    // SAFETY: as above.
    let len = unsafe { GetClassNameW(window, &mut text) };
    String::from_utf16_lossy(&text[..usize::try_from(len).unwrap_or(0)])
}

fn process_of(window: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: a valid out pointer.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
    pid
}

fn exe_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: asks for the least access; the handle is closed on drop.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    // SAFETY: as above.
    let process = unsafe { Owned::new(process) };
    let mut text = [0u16; 1024];
    let mut len = 1024;
    // SAFETY: the buffer holds `len` characters.
    unsafe {
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(text.as_mut_ptr()),
            &raw mut len,
        )
    }
    .ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(
        &text[..len as usize],
    )))
}

/// Whether the taskbar would list `window`: visible, on this desktop, and no tool or owned window.
fn listed(window: HWND) -> bool {
    // SAFETY: queries on any handle; a gone window answers false or 0.
    if !unsafe { IsWindowVisible(window) }.as_bool() {
        return false;
    }
    let mut cloaked = 0u32;
    // SAFETY: a valid out value of the size given.
    let asked = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
    };
    if asked.is_ok() && cloaked != 0 {
        return false;
    }
    // SAFETY: as above.
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
    if style & WS_EX_APPWINDOW.0 != 0 {
        return true;
    }
    // SAFETY: as above.
    let owned = unsafe { GetWindow(window, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid());
    !owned && style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0
}

/// The windows the taskbar would list, this process's own left out. Background thread.
pub fn task_windows() -> Vec<TaskWindow> {
    // SAFETY: no arguments.
    let front = unsafe { GetForegroundWindow() };
    let own = std::process::id();
    all_windows()
        .into_iter()
        .filter(|&window| listed(window))
        .filter_map(|window| {
            let pid = process_of(window);
            let title = title_of(window);
            if pid == own || title.is_empty() || title == TITLE {
                return None;
            }
            if matches!(class_of(window).as_str(), "Progman" | "Shell_TrayWnd") {
                return None;
            }
            Some(TaskWindow {
                handle: window.0 as isize,
                exe: exe_of(pid).unwrap_or_default(),
                title,
                // SAFETY: a query on a handle.
                minimized: unsafe { IsIconic(window) }.as_bool(),
                active: window == front,
                app: crate::windows::bar_apps::window_app(window.0 as isize, pid),
            })
        })
        .collect()
}

/// Brings the window to the front, restored if minimized. Called from a click on the bar, which
/// is what lets this process hand the foreground over.
pub fn switch_to(handle: isize) {
    let window = HWND(handle as *mut c_void);
    // SAFETY: calls on a handle; a gone window makes them do nothing.
    if unsafe { IsIconic(window) }.as_bool() {
        // SAFETY: as above.
        let _ = unsafe { ShowWindowAsync(window, SW_RESTORE) };
    }
    // SAFETY: as above.
    let _ = unsafe { SetForegroundWindow(window) };
}

/// Gives the bar's window the keyboard, for typing in its Start menu. Called from a click on it.
pub fn take_keys(window: WindowRef) {
    // SAFETY: this process's window; a refusal leaves the keyboard where it was.
    let _ = unsafe { SetForegroundWindow(hwnd(window)) };
}

/// Puts the window away.
pub fn minimize(handle: isize) {
    // SAFETY: as in `switch_to`.
    let _ = unsafe { ShowWindowAsync(HWND(handle as *mut c_void), SW_MINIMIZE) };
}

/// The icon the window itself gives, for a program whose file has none of its own (a Store app's
/// frame). Background thread: it asks the window, giving up on a hung one.
pub fn window_icon(handle: isize) -> Option<Thumbnail> {
    let window = HWND(handle as *mut c_void);
    let mut answer = 0usize;
    // SAFETY: WM_GETICON takes no pointers; a hung window is given 100 ms.
    unsafe {
        SendMessageTimeoutW(
            window,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            100,
            Some(&raw mut answer),
        )
    };
    if answer == 0 {
        // SAFETY: a query on a handle.
        answer = unsafe { GetClassLongPtrW(window, GCLP_HICON) };
    }
    if answer == 0 {
        return None;
    }
    icon_picture(HICON(answer as *mut c_void))
}

/// The pixels of an icon another program holds.
pub(crate) fn icon_picture(icon: HICON) -> Option<Thumbnail> {
    let mut parts = ICONINFO::default();
    // SAFETY: the icon stays its owner's; a stale handle fails the call.
    unsafe { GetIconInfo(icon, &raw mut parts) }.ok()?;
    // SAFETY: GetIconInfo made both bitmaps for this caller; deleted on drop.
    let color = unsafe { Owned::new(parts.hbmColor) };
    // SAFETY: as above.
    let mask = unsafe { Owned::new(parts.hbmMask) };
    crate::windows::icons::icon_pixels(*color, *mask)
}

fn link_target(link: &Path) -> windows::core::Result<PathBuf> {
    // SAFETY: COM is initialized by the caller; ShellLink is part of Windows.
    let shortcut: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }?;
    let file: IPersistFile = shortcut.cast()?;
    let path = wide(link.as_os_str());
    // SAFETY: a NUL-terminated path that outlives the call.
    unsafe { file.Load(PCWSTR(path.as_ptr()), STGM_READ) }?;
    let mut text = [0u16; 1024];
    // SAFETY: the buffer's length goes with it; no find data is asked for.
    unsafe { shortcut.GetPath(&mut text, std::ptr::null_mut(), 0) }?;
    let len = text.iter().position(|&c| c == 0).unwrap_or(0);
    Ok(PathBuf::from(String::from_utf16_lossy(&text[..len])))
}

/// The shortcuts pinned to the Windows taskbar, by name. Background thread.
pub fn pinned() -> Vec<Pinned> {
    let Some(data) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let folder =
        Path::new(&data).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let Ok(_com) = crate::windows::fileops::Com::init() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<Pinned> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        })
        .filter_map(|link| {
            let name = link.file_stem()?.to_string_lossy().into_owned();
            let target = link_target(&link).unwrap_or_default();
            let app = crate::windows::bar_apps::shortcut_app(&link);
            Some(Pinned {
                link,
                name,
                target,
                app,
            })
        })
        .collect();
    found.sort_by_key(|p| p.name.to_lowercase());
    found
}

/// Opens a program or shortcut as a double click would, with `args` when given.
pub fn launch(path: &Path, args: Option<&str>) {
    let file = wide(path.as_os_str());
    let args = args.map(wide);
    let parameters = args.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr()));
    // SAFETY: NUL-terminated strings that outlive the call.
    let answer = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            parameters,
            None,
            SW_SHOWNORMAL,
        )
    };
    if answer.0 as isize <= 32 {
        log::warn!(
            "bar: opening a pinned program failed ({})",
            answer.0 as isize
        );
    }
}

fn key(code: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

/// Presses a combination of keys for the user.
pub fn send(shortcut: Shortcut) {
    let held: &[VIRTUAL_KEY] = match shortcut {
        Shortcut::Search => &[VK_LWIN, VK_S],
        Shortcut::Captions => &[VK_LWIN, VK_CONTROL, VK_L],
        Shortcut::Magnifier => &[VK_LWIN, VK_OEM_PLUS],
        Shortcut::Narrator => &[VK_LWIN, VK_CONTROL, VK_RETURN],
        Shortcut::Cast => &[VK_LWIN, VK_K],
        Shortcut::Desktop => &[VK_LWIN, VK_D],
    };
    let down = held.iter().map(|&code| key(code, KEYBD_EVENT_FLAGS(0)));
    let up = held.iter().rev().map(|&code| key(code, KEYEVENTF_KEYUP));
    let keys: Vec<INPUT> = down.chain(up).collect();
    // SAFETY: a slice of complete INPUT values and their size.
    unsafe { SendInput(&keys, i32::try_from(size_of::<INPUT>()).unwrap_or(0)) };
}

/// Brings a window forward while something is being dragged, restored if minimized. Windows
/// lets only the process that sent the last input do that, so an input that does nothing is sent
/// first.
pub fn raise(handle: isize) {
    let nothing = [INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT::default(),
        },
    }];
    // SAFETY: a slice of complete INPUT values and their size.
    unsafe { SendInput(&nothing, i32::try_from(size_of::<INPUT>()).unwrap_or(0)) };
    switch_to(handle);
}

/// Whether a window is being moved or sized: a button held for that carries nothing to drop.
pub fn moving_a_window() -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a sized out struct; thread 0 is the one in front.
    let read = unsafe { GetGUIThreadInfo(0, &raw mut info) };
    read.is_ok() && info.flags.0 & GUI_INMOVESIZE.0 != 0
}

/// Where the pointer is, in `window`'s physical pixels, while a mouse button is down.
pub fn pressed_at(window: WindowRef) -> Option<(i32, i32)> {
    let down = [VK_LBUTTON, VK_RBUTTON].into_iter().any(|button| {
        // SAFETY: a query of a key's state.
        unsafe { GetAsyncKeyState(i32::from(button.0)) < 0 }
    });
    if !down {
        return None;
    }
    let mut pointer = POINT::default();
    // SAFETY: a valid out struct.
    unsafe { GetCursorPos(&raw mut pointer) }.ok()?;
    let mut rect = RECT::default();
    // SAFETY: a valid out struct.
    unsafe { GetWindowRect(hwnd(window), &raw mut rect) }.ok()?;
    Some((pointer.x - rect.left, pointer.y - rect.top))
}

/// Where the pointer is, in `window`'s physical pixels.
pub fn pointer_at(window: WindowRef) -> Option<(i32, i32)> {
    let mut pointer = POINT::default();
    // SAFETY: a valid out struct.
    unsafe { GetCursorPos(&raw mut pointer) }.ok()?;
    let mut rect = RECT::default();
    // SAFETY: a valid out struct.
    unsafe { GetWindowRect(hwnd(window), &raw mut rect) }.ok()?;
    Some((pointer.x - rect.left, pointer.y - rect.top))
}

/// Held by the running bar, for as long as it runs.
const MUTEX: PCWSTR = w!("ArkeMorfyBar");

/// Held by the running bar too, named after its version: an update leaves the old bar running,
/// and that is how the new Arke tells.
fn version_mutex(version: &str) -> Vec<u16> {
    format!("ArkeMorfyBar-{version}\0").encode_utf16().collect()
}

/// Claims being the one bar; `None` when another holds it. Keep what is returned alive.
pub fn only_one(version: &str) -> Option<(Owned<HANDLE>, Owned<HANDLE>)> {
    // SAFETY: a fixed name; the handle is closed on drop.
    let mutex = unsafe { CreateMutexW(None, false, MUTEX) }.ok()?;
    // SAFETY: as above.
    let mutex = unsafe { Owned::new(mutex) };
    // SAFETY: reads this thread's last error, set by the call above.
    let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if taken {
        return None;
    }
    let name = version_mutex(version);
    // SAFETY: a NUL-terminated name that outlives the call; the handle is closed on drop.
    let of_version = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.ok()?;
    // SAFETY: as above.
    Some((mutex, unsafe { Owned::new(of_version) }))
}

/// Whether the bar running is of `version`.
pub fn is_running_version(version: &str) -> bool {
    let name = version_mutex(version);
    // SAFETY: a NUL-terminated name that outlives the call; asks to wait only.
    let Ok(mutex) =
        (unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(name.as_ptr())) })
    else {
        return false;
    };
    // SAFETY: the handle is closed on drop.
    drop(unsafe { Owned::new(mutex) });
    true
}

/// The battery and the keyboard language. Cheap.
pub fn status() -> Status {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: a valid out struct.
    let read = unsafe { GetSystemPowerStatus(&raw mut power) }.is_ok();
    let battery = (read && power.BatteryFlag & 128 == 0 && power.BatteryLifePercent <= 100)
        .then_some(power.BatteryLifePercent);
    // SAFETY: no arguments.
    let front = unsafe { GetForegroundWindow() };
    // SAFETY: a query on a handle.
    let thread = unsafe { GetWindowThreadProcessId(front, None) };
    // SAFETY: a query on a thread id.
    let layout = unsafe { GetKeyboardLayout(thread) };
    // The low word of the layout is its language.
    let locale = u32::try_from(layout.0 as usize & 0xffff).unwrap_or(0);
    let language = locale_text(locale, LOCALE_SISO639LANGNAME2).to_uppercase();
    let mut keyboard = locale_text(locale, LOCALE_SABBREVLANGNAME);
    // Windows names Brazil's second layout (ABNT2) PTB2: a layout that isn't the language's
    // default has a high word starting with F.
    if locale == 0x0416 && (layout.0 as usize >> 16) & 0xf000 == 0xf000 {
        keyboard.push('2');
    }
    // SAFETY: no arguments.
    let now = unsafe { GetLocalTime() };
    Status {
        hour: now.wHour,
        minute: now.wMinute,
        day: now.wDay,
        month: now.wMonth,
        year: now.wYear,
        battery,
        charging: read && power.ACLineStatus == 1,
        language,
        keyboard,
    }
}

fn locale_text(locale: u32, what: u32) -> String {
    let mut text = [0u16; 16];
    // SAFETY: a valid buffer.
    let len = unsafe { GetLocaleInfoW(locale, what, Some(&mut text)) };
    let len = usize::try_from(len).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(&text[..len])
}

fn monitor_of(window: HWND) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a query on a handle.
    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY) };
    // SAFETY: a valid out struct with its size set.
    let got = unsafe { GetMonitorInfoW(monitor, &raw mut info) };
    got.as_bool().then_some(info)
}

/// Makes `window` the bar's: no taskbar button, never taking the focus, and no frame of Windows'
/// own around what it draws.
pub fn dress(window: WindowRef) {
    let window = hwnd(window);
    // SAFETY: this process's own live window.
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
    let ours = isize::try_from(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0).unwrap_or(0);
    // SAFETY: as above.
    unsafe { SetWindowLongPtrW(window, GWL_EXSTYLE, style | ours) };
    // A bare popup: the frame it was made with would inset what it draws, at the sides and the
    // foot, from what its shape is cut in. `place` has Windows work the frame out again.
    let bare = isize::try_from(WS_POPUP.0 | WS_CLIPSIBLINGS.0).unwrap_or(0);
    // SAFETY: as above.
    unsafe { SetWindowLongPtrW(window, GWL_STYLE, bare) };
    let square = DWMWCP_DONOTROUND;
    // SAFETY: the value and its size; Windows 10 refuses it, having no rounding to stop.
    let _ = unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const square).cast(),
            u32::try_from(size_of_val(&square)).unwrap_or(0),
        )
    };
}

/// Puts `window` at `area`, above other windows, without focusing it.
pub fn place(window: WindowRef, area: Area) {
    // SAFETY: this process's own window.
    let moved = unsafe {
        SetWindowPos(
            hwnd(window),
            Some(HWND_TOPMOST),
            area.left,
            area.top,
            area.right - area.left,
            area.bottom - area.top,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
    };
    if let Err(err) = moved {
        log::warn!("bar: placing a window failed: {err}");
    }
}

/// How many physical pixels a logical one is on `window`'s screen.
pub fn scale_of(window: WindowRef) -> f32 {
    // SAFETY: a query on a handle.
    let dpi = unsafe { GetDpiForWindow(hwnd(window)) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

fn app_bar(window: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: window,
        uCallbackMessage: CALLBACK,
        uEdge: ABE_BOTTOM,
        ..Default::default()
    }
}

/// Takes a strip `height` pixels tall at the bottom of the screen, above the Windows taskbar, so
/// that maximized windows stop short of it. Given back by [`release`].
pub fn reserve(window: WindowRef, height: i32) -> Option<Area> {
    let window = hwnd(window);
    let screen = monitor_of(window)?.rcMonitor;
    let mut data = app_bar(window);
    // SAFETY: a filled APPBARDATA of this process's own window; so for the calls below.
    unsafe { SHAppBarMessage(ABM_NEW, &raw mut data) };
    data.rc = RECT {
        left: screen.left,
        top: screen.bottom - height,
        right: screen.right,
        bottom: screen.bottom,
    };
    // SAFETY: as above. Windows moves the strip above the bars already there.
    unsafe { SHAppBarMessage(ABM_QUERYPOS, &raw mut data) };
    data.rc.top = data.rc.bottom - height;
    // SAFETY: as above.
    unsafe { SHAppBarMessage(ABM_SETPOS, &raw mut data) };
    Some(Area {
        left: data.rc.left,
        top: data.rc.top,
        right: data.rc.right,
        bottom: data.rc.bottom,
    })
}

/// Gives the strip back.
pub fn release(window: WindowRef) {
    let mut data = app_bar(hwnd(window));
    // SAFETY: as in `reserve`.
    unsafe { SHAppBarMessage(ABM_REMOVE, &raw mut data) };
}

/// Whether a program covers the whole screen (a video, a game), where the bar gets out of its way.
pub fn full_screen_in_front() -> bool {
    // SAFETY: queries only.
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() || matches!(class_of(front).as_str(), "Progman" | "WorkerW") {
        return false;
    }
    // A layer over the screen that lets clicks through or never takes the focus (a screen
    // recorder's frame, an assistant's glow) isn't a program in full screen.
    // SAFETY: a query on a handle.
    let style = unsafe { GetWindowLongPtrW(front, GWL_EXSTYLE) } as u32;
    if style & (WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0 {
        return false;
    }
    let mut rect = RECT::default();
    // SAFETY: a valid out struct.
    if unsafe { GetWindowRect(front, &raw mut rect) }.is_err() {
        return false;
    }
    // SAFETY: queries on a handle.
    let style = unsafe { GetWindowLongPtrW(front, GWL_STYLE) } as u32;
    // SAFETY: as above.
    let maximized = unsafe { IsZoomed(front) }.as_bool();
    monitor_of(front).is_some_and(|m| covers(style, maximized, rect, m.rcMonitor))
}

/// Whether a window of this `style` at `rect` covers `screen` as a video or a game does. A
/// maximized window with a title bar is no such thing, however far it reaches: some programs
/// maximize over the bar's strip.
fn covers(style: u32, maximized: bool, rect: RECT, screen: RECT) -> bool {
    let titled = style & WS_CAPTION.0 == WS_CAPTION.0;
    !(maximized && titled)
        && rect.left <= screen.left
        && rect.top <= screen.top
        && rect.right >= screen.right
        && rect.bottom >= screen.bottom
}

/// Shows or hides one of the bar's windows, without focusing it.
pub fn set_shown(window: WindowRef, shown: bool) {
    // SAFETY: this process's own window.
    let _ = unsafe { ShowWindow(hwnd(window), if shown { SW_SHOWNA } else { SW_HIDE }) };
}

/// The bar windows of another process: the running bar.
fn running() -> Vec<HWND> {
    let own = std::process::id();
    all_windows()
        .into_iter()
        .filter(|&window| title_of(window) == TITLE && process_of(window) != own)
        .collect()
}

/// Whether another process's bar is on the screen.
pub fn is_running() -> bool {
    // SAFETY: asks to wait only; the handle is closed on drop.
    let Ok(mutex) = (unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, MUTEX) }) else {
        return false;
    };
    // SAFETY: as above.
    drop(unsafe { Owned::new(mutex) });
    true
}

/// Asks the running bar to close. Whether there was one.
pub fn close_running() -> bool {
    let windows = running();
    for &window in &windows {
        // SAFETY: WM_CLOSE carries no pointers.
        if let Err(err) = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) } {
            log::warn!("bar: closing it failed: {err}");
        }
    }
    !windows.is_empty()
}

/// The whole of `window`'s screen.
pub fn screen(window: WindowRef) -> Option<Area> {
    monitor_of(hwnd(window)).map(|m| Area {
        left: m.rcMonitor.left,
        top: m.rcMonitor.top,
        right: m.rcMonitor.right,
        bottom: m.rcMonitor.bottom,
    })
}

/// Keeps only these parts of `window` (in its own physical pixels): the rest isn't drawn and
/// lets clicks through to what is behind.
pub fn set_region(window: WindowRef, parts: &[Area]) {
    // SAFETY: plain rectangles; each region made here is deleted on drop unless handed over.
    let whole = unsafe { CreateRectRgn(0, 0, 0, 0) };
    for part in parts {
        // SAFETY: as above.
        let one = unsafe { CreateRectRgn(part.left, part.top, part.right, part.bottom) };
        // SAFETY: two live regions.
        unsafe { CombineRgn(Some(whole), Some(whole), Some(one), RGN_OR) };
        // SAFETY: `one` is this function's.
        let _ = unsafe { DeleteObject(one.into()) };
    }
    // SAFETY: this process's window; the system owns `whole` from here on.
    if unsafe { SetWindowRgn(hwnd(window), Some(whole), true) } == 0 {
        // SAFETY: not taken, so still this function's.
        let _ = unsafe { DeleteObject(whole.into()) };
        log::warn!("bar: setting the window's shape failed");
    }
}

/// The window in front.
pub fn front() -> isize {
    // SAFETY: no arguments.
    unsafe { GetForegroundWindow() }.0 as isize
}

/// The picture of the desktop.
pub fn wallpaper() -> Option<PathBuf> {
    let mut text = [0u16; 1024];
    // SAFETY: the buffer's length goes with it.
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            1024,
            Some(text.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    let len = text.iter().position(|&c| c == 0)?;
    (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&text[..len])))
}

/// The `count` files and folders opened last, from Windows' Recent folder. Network places are
/// left out, for a server that doesn't answer would hold this up. Background thread.
pub fn recent(count: usize) -> Vec<PathBuf> {
    let Some(data) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let Ok(_com) = crate::windows::fileops::Com::init() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(Path::new(&data).join(r"Microsoft\Windows\Recent")) else {
        return Vec::new();
    };
    let mut links: Vec<_> = entries
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    links.sort_by_key(|link| std::cmp::Reverse(link.0));
    let mut found: Vec<PathBuf> = Vec::new();
    for (_, link) in links.into_iter().take(count * 8) {
        let Ok(target) = link_target(&link) else {
            continue;
        };
        let local = !target.as_os_str().is_empty()
            && !target.as_os_str().to_string_lossy().starts_with(r"\\");
        if local && target.exists() && !found.contains(&target) {
            found.push(target);
            if found.len() == count {
                break;
            }
        }
    }
    found
}

/// The Windows taskbar's windows: the one of the main screen and those of the others.
fn taskbars() -> Vec<HWND> {
    all_windows()
        .into_iter()
        .filter(|&window| {
            // The bar keeps a window of the same class for the icons by the clock.
            matches!(
                class_of(window).as_str(),
                "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) && exe_of(process_of(window)).is_some_and(|exe| {
                exe.file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
            })
        })
        .collect()
}

/// Shows or hides the Windows taskbar, without changing any of its settings: restarting
/// Explorer or the PC brings it back.
pub fn show_taskbar(shown: bool) {
    for window in taskbars() {
        // SAFETY: a query on a handle.
        if unsafe { IsWindowVisible(window) }.as_bool() == shown {
            continue;
        }
        // SAFETY: asks without waiting for Explorer.
        let _ = unsafe { ShowWindowAsync(window, if shown { SW_SHOWNA } else { SW_HIDE }) };
    }
}

/// How many physical pixels the bars already at the foot of `window`'s screen take.
pub fn taken_below(window: WindowRef) -> i32 {
    monitor_of(hwnd(window)).map_or(0, |m| m.rcMonitor.bottom - m.rcWork.bottom)
}

/// Waits until the process `pid` ends; returns at once when there is none.
pub fn wait_for(pid: u32) {
    // SAFETY: asks to wait only; the handle is closed on drop.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else {
        return;
    };
    // SAFETY: as above.
    let process = unsafe { Owned::new(process) };
    // SAFETY: a live handle.
    unsafe { WaitForSingleObject(*process, INFINITE) };
}

/// Windows' own "Shut down" box, where the choice is still to be made.
pub fn shut_down_box() {
    let Ok(_com) = crate::windows::fileops::Com::init() else {
        log::warn!("bar: COM is unavailable");
        return;
    };
    // SAFETY: COM is initialized; Shell is part of Windows.
    let shell: windows::core::Result<IShellDispatch> =
        unsafe { CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER) };
    // SAFETY: no arguments.
    if let Err(err) = shell.and_then(|shell| unsafe { shell.ShutdownWindows() }) {
        log::warn!("bar: the shut down box could not be shown: {err}");
    }
}

#[cfg(test)]
mod full_screen_tests {
    use super::*;

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn a_maximized_window_with_a_title_bar_is_not_full_screen() {
        // ScreenFlow maximized over the bar's strip.
        assert!(!covers(0x17CF_0000, true, SCREEN, SCREEN));
        // A game or a video: no title bar, maximized or not.
        assert!(covers(0x9400_0000, false, SCREEN, SCREEN));
        assert!(covers(0x9700_0000, true, SCREEN, SCREEN));
        // A window that stops above the bar.
        let above = RECT {
            bottom: 1032,
            ..SCREEN
        };
        assert!(!covers(0x9400_0000, false, above, SCREEN));
    }
}
