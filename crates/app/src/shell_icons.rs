//! Windows' own icons for what the window shows as File Explorer does: Home, Gallery, This PC,
//! Network, the user's folders, drives and plain folders. Read from the shell in the background and
//! kept for the life of the process.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use gpui::{
    AnyElement, App, Div, Pixels, RenderImage, Rgba, SharedString, Window, div, img, prelude::*,
};
use parking_lot::Mutex;

pub(crate) const HOME: &str = "::{f874310e-b6b7-47dc-bc84-b9e6b38f5903}";
pub(crate) const GALLERY: &str = "::{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}";
pub(crate) const THIS_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
pub(crate) const NETWORK: &str = "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";

type Cache = HashMap<(PathBuf, u32), Option<Arc<RenderImage>>>;

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);
/// The plain yellow folder, for the list's rows, which ask without a window to redraw.
static FOLDER: LazyLock<Mutex<Option<Arc<RenderImage>>>> = LazyLock::new(Mutex::default);

#[cfg(all(windows, not(test)))]
fn load(path: &Path, px: u32) -> Option<Arc<RenderImage>> {
    crate::platform::sys::shell_file_icon(path, px).and_then(crate::media::to_render_image)
}

#[cfg(not(all(windows, not(test))))]
fn load(_path: &Path, _px: u32) -> Option<Arc<RenderImage>> {
    None
}

/// The icon Windows shows for `path` at `px` physical pixels, once it has been read.
fn image(path: &Path, px: u32, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = (path.to_path_buf(), px);
    {
        let mut cache = CACHE.lock();
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
        cache.insert(key.clone(), None);
    }
    cx.spawn(async move |cx| {
        let read = key.0.clone();
        let found = cx
            .background_executor()
            .spawn(async move { load(&read, px) })
            .await;
        if found.is_some() {
            CACHE.lock().insert(key, found);
            cx.update(App::refresh_windows);
        }
    })
    .detach();
    None
}

/// Windows' icon for `path`, `size` wide; blank of the same size until it is read.
pub(crate) fn icon(path: &Path, size: Pixels, window: &Window, cx: &mut App) -> AnyElement {
    let px = (f32::from(size) * window.scale_factor()).round() as u32;
    match image(path, px, cx) {
        Some(found) => img(found).size(size).flex_none().into_any_element(),
        None => div().size(size).flex_none().into_any_element(),
    }
}

/// Reads the plain folder's icon, so the lists can use it.
pub(crate) fn load_folder(size: Pixels, window: &Window, cx: &mut App) {
    if FOLDER.lock().is_some() {
        return;
    }
    let Some(windir) = std::env::var_os("SystemRoot") else {
        return;
    };
    let px = (f32::from(size) * window.scale_factor()).round() as u32;
    if let Some(found) = image(&Path::new(&windir).join("System32"), px, cx) {
        *FOLDER.lock() = Some(found);
        cx.refresh_windows();
    }
}

/// The plain folder's icon, once [`load_folder`] has read it.
pub(crate) fn folder(size: Pixels) -> Option<AnyElement> {
    let found = FOLDER.lock().clone()?;
    Some(img(found).size(size).flex_none().into_any_element())
}

/// Windows' icon for `path` if it has been read already, else the plain folder's.
pub(crate) fn cached(path: &Path, size: Pixels) -> Option<AnyElement> {
    let found = CACHE
        .lock()
        .iter()
        .find_map(|((known, _), image)| image.clone().filter(|_| known == path));
    match found {
        Some(found) => Some(img(found).size(size).flex_none().into_any_element()),
        None => folder(size),
    }
}

/// Names Windows shows for folders (`OneDrive` is "Name – Personal" in File Explorer).
static NAMES: LazyLock<Mutex<HashMap<PathBuf, Option<SharedString>>>> =
    LazyLock::new(Mutex::default);

#[cfg(all(windows, not(test)))]
fn load_name(path: &Path) -> Option<SharedString> {
    crate::platform::sys::shell_display_name(path).map(SharedString::from)
}

#[cfg(not(all(windows, not(test))))]
fn load_name(_path: &Path) -> Option<SharedString> {
    None
}

/// The name File Explorer shows for `path`, once it has been read.
pub(crate) fn name(path: &Path, cx: &mut App) -> Option<SharedString> {
    {
        let mut names = NAMES.lock();
        if let Some(found) = names.get(path) {
            return found.clone();
        }
        names.insert(path.to_path_buf(), None);
    }
    let path = path.to_path_buf();
    cx.spawn(async move |cx| {
        let read = path.clone();
        let found = cx
            .background_executor()
            .spawn(async move { load_name(&read) })
            .await;
        if found.is_some() {
            NAMES.lock().insert(path, found);
            cx.update(App::refresh_windows);
        }
    })
    .detach();
    None
}

/// One glyph of the icon font File Explorer's own buttons are drawn with.
pub(crate) fn glyph(code: &'static str, size: Pixels, color: Rgba) -> Div {
    div()
        .flex_none()
        .font_family("Segoe Fluent Icons")
        .text_size(size)
        .line_height(size)
        .text_color(color)
        .child(code)
}
