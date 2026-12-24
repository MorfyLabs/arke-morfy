//! What the bar asks about the programs on it: which app a window or a shortcut belongs to, a
//! program's name, a picture of a window, and asking one to close.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use arke_core::thumbs::Thumbnail;
use arke_core::wide;
use windows::Win32::Foundation::{HWND, LPARAM, PROPERTYKEY, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsHungAppWindow, IsIconic, PostMessageW, WM_CLOSE,
};
use windows::core::{Interface as _, Owned, PCWSTR, PWSTR};

/// Every part of a window is drawn, the parts a graphics card draws too (`PW_RENDERFULLCONTENT`).
const WHOLE_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

static APP_ID: PROPERTYKEY = PKEY_AppUserModel_ID;

fn text_of(store: &IPropertyStore) -> Option<String> {
    // SAFETY: the key outlives the call.
    let value = unsafe { store.GetValue(std::ptr::from_ref(&APP_ID)) }.ok()?;
    Some(value.to_string()).filter(|id| !id.is_empty())
}

/// The ID a packaged program's process has.
fn process_id(pid: u32) -> Option<String> {
    // SAFETY: asks for the least access; the handle is closed on drop.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    // SAFETY: as above.
    let process = unsafe { Owned::new(process) };
    let mut text = [0u16; 512];
    let mut len = 512;
    // SAFETY: the buffer holds `len` characters.
    let answer = unsafe {
        GetApplicationUserModelId(*process, &raw mut len, Some(PWSTR(text.as_mut_ptr())))
    };
    let len = (len as usize).saturating_sub(1).min(text.len());
    answer
        .is_ok()
        .then(|| String::from_utf16_lossy(&text[..len]))
        .filter(|id| !id.is_empty())
}

/// The app `window` says it belongs to, else the one its process is packaged as; empty when
/// neither. Background thread.
#[must_use]
pub fn window_app(window: isize, pid: u32) -> String {
    let window = HWND(window as *mut c_void);
    // SAFETY: a query on a handle; a gone window fails it.
    let store = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(window) };
    store
        .ok()
        .and_then(|store| text_of(&store))
        .or_else(|| process_id(pid))
        .unwrap_or_default()
}

/// The app a shortcut is for; empty when it names none. COM is initialized by the caller.
#[must_use]
pub fn shortcut_app(link: &Path) -> String {
    let read = || -> Option<String> {
        // SAFETY: COM is initialized by the caller; ShellLink is part of Windows.
        let shortcut: IShellLinkW =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let file: IPersistFile = shortcut.cast().ok()?;
        let path = wide(link.as_os_str());
        // SAFETY: a NUL-terminated path that outlives the call.
        unsafe { file.Load(PCWSTR(path.as_ptr()), STGM_READ) }.ok()?;
        text_of(&shortcut.cast().ok()?)
    };
    read().unwrap_or_default()
}

/// The name a program's file gives itself, else the file's own name. Background thread.
#[must_use]
pub fn program_name(exe: &Path) -> String {
    crate::windows::system_report::version_string(exe, "FileDescription").unwrap_or_else(|| {
        exe.file_stem()
            .map_or_default(|stem| stem.to_string_lossy().into_owned())
    })
}

/// Asks `window` to close, as its own close button does.
pub fn close_window(window: isize) {
    let window = Some(HWND(window as *mut c_void));
    // SAFETY: WM_CLOSE carries no pointers.
    if let Err(err) = unsafe { PostMessageW(window, WM_CLOSE, WPARAM(0), LPARAM(0)) } {
        log::warn!("bar: asking a window to close failed: {err}");
    }
}

/// A picture of what `window` shows, at its own size; `None` for one that is minimized or hung,
/// which draws nothing. Background thread: the window draws itself for it.
#[must_use]
pub fn snapshot(window: isize) -> Option<Thumbnail> {
    let window = HWND(window as *mut c_void);
    // SAFETY: queries on a handle.
    if unsafe { IsIconic(window) }.as_bool() || unsafe { IsHungAppWindow(window) }.as_bool() {
        return None;
    }
    let mut whole = RECT::default();
    // SAFETY: a valid out struct.
    unsafe { GetWindowRect(window, &raw mut whole) }.ok()?;
    // What shows of it: the window's rectangle also holds its unseen resizing borders.
    let mut seen = whole;
    // SAFETY: a valid out struct of the size given.
    let _ = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut seen).cast(),
            size_of::<RECT>() as u32,
        )
    };
    let (width, height) = (whole.right - whole.left, whole.bottom - whole.top);
    if width <= 0 || height <= 0 || width > 8192 || height > 8192 {
        return None;
    }
    let pixels = draw(window, width, height)?;
    let left = usize::try_from(seen.left - whole.left).ok()?;
    let top = usize::try_from(seen.top - whole.top).ok()?;
    let inner = usize::try_from(seen.right - seen.left).ok()?;
    let tall = usize::try_from(seen.bottom - seen.top).ok()?;
    let width = usize::try_from(width).ok()?;
    let mut rgba = Vec::with_capacity(inner * tall * 4);
    for row in pixels.chunks_exact(width * 4).skip(top).take(tall) {
        for pixel in row.get(left * 4..(left + inner) * 4)?.as_chunks::<4>().0 {
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    (rgba.len() == inner * tall * 4).then_some(Thumbnail {
        width: u32::try_from(inner).ok()?,
        height: u32::try_from(tall).ok()?,
        rgba,
    })
}

/// Has `window` draw itself into memory: its BGRA pixels, top row first.
fn draw(window: HWND, width: i32, height: i32) -> Option<Vec<u8>> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: no window is the whole screen.
    let screen = unsafe { GetDC(None) };
    // SAFETY: a live device context.
    let memory = unsafe { CreateCompatibleDC(Some(screen)) };
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: a filled header and a valid out pointer.
    let bitmap = unsafe {
        CreateDIBSection(
            Some(screen),
            &raw const info,
            DIB_RGB_COLORS,
            &raw mut bits,
            None,
            0,
        )
    };
    let pixels = bitmap.ok().and_then(|bitmap| {
        // SAFETY: both are live; the old object is put back below.
        let before = unsafe { SelectObject(memory, bitmap.into()) };
        // SAFETY: the window draws into the memory context.
        let drawn = unsafe { PrintWindow(window, memory, WHOLE_CONTENT) }.as_bool();
        let size = usize::try_from(width).ok()? * usize::try_from(height).ok()? * 4;
        // SAFETY: the section holds `size` bytes, alive until it is deleted below.
        let copy =
            drawn.then(|| unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), size).to_vec() });
        // SAFETY: restoring what was selected.
        unsafe { SelectObject(memory, before) };
        // SAFETY: this function made it, and it is no longer selected.
        let _ = unsafe { DeleteObject(bitmap.into()) };
        copy
    });
    // SAFETY: made above.
    let _ = unsafe { DeleteDC(memory) };
    // SAFETY: got above.
    unsafe { ReleaseDC(None, screen) };
    pixels
}

/// Whether `a` and `b` are one program's file.
#[must_use]
pub fn same_program(a: &Path, b: &Path) -> bool {
    unversioned(a)
        .as_os_str()
        .eq_ignore_ascii_case(unversioned(b).as_os_str())
}

/// A program that updates itself into `app-<version>` folders (Discord, Slack and others made with
/// Squirrel) is one program with the file of its name above them, which is what gets pinned.
fn unversioned(path: &Path) -> PathBuf {
    let versioned = |folder: &Path| {
        folder
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("app-"))
            .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()))
    };
    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) if versioned(folder) => folder
            .parent()
            .map_or_else(|| path.to_path_buf(), |root| root.join(name)),
        _ => path.to_path_buf(),
    }
}

/// Whether the pinned `icon` is Squirrel's `Update.exe` that starts `exe`: it sits above `exe`'s
/// version folder, and the pin's app ID ends in the program's name.
#[must_use]
pub fn starts(icon: &Path, app: &str, exe: &Path) -> bool {
    let exe = unversioned(exe);
    let update = icon
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Update.exe"));
    let beside = icon
        .parent()
        .zip(exe.parent())
        .is_some_and(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()));
    let named = exe
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|stem| {
            app.rsplit('.')
                .next()
                .is_some_and(|last| last.eq_ignore_ascii_case(stem))
        });
    update && beside && named
}

#[cfg(test)]
mod pin_tests {
    use super::*;

    const APP: &str = "com.squirrel.Discord.Discord";

    fn path(text: &str) -> &Path {
        Path::new(text)
    }

    #[test]
    fn a_program_in_a_version_folder_is_its_pin() {
        let open = path(r"C:\Users\u\AppData\Local\Discord\app-1.0.9275\Discord.exe");
        let stub = path(r"C:\Users\u\AppData\Local\Discord\Discord.exe");
        assert!(same_program(stub, open));
        let update = path(r"C:\Users\u\AppData\Local\Discord\Update.exe");
        assert!(starts(update, APP, open));
    }

    #[test]
    fn other_programs_stay_apart() {
        let stub = path(r"C:\Users\u\AppData\Local\Discord\Discord.exe");
        let canary = path(r"C:\Users\u\AppData\Local\DiscordCanary\app-1.0.1\Discord.exe");
        assert!(!same_program(stub, canary));
        let no_version = path(r"C:\Users\u\AppData\Local\Discord\app-data\Discord.exe");
        assert!(!same_program(stub, no_version));
        let update = path(r"C:\Users\u\AppData\Local\Discord\Update.exe");
        assert!(!starts(update, APP, canary));
    }
}
