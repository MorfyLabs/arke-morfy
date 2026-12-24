//! Arke Morfy's bar (`arke.exe --bar`): one strip of glass along the screen's bottom edge, in the
//! Windows taskbar's place, with a Start menu, quick settings and notifications of its own. Its
//! middle holds Start, Arke, the pinned programs, the open ones and the Recycle Bin; its corner
//! the keyboard, the quick settings and the clock. It runs as a process of its own, so that it
//! and Arke's windows don't take each other down.
//!
//! One see-through window is drawn on: it covers the width of the screen, and its shape is cut
//! to what is showing, so that the rest of it lets clicks through.
//!
//! The Windows taskbar is only hidden, never changed: it is shown again when the bar ends, and a
//! second small process (`--bar-guard`) sees to that if the bar is killed.

mod downloads;
mod find;
mod menus;
mod notices_card;
mod prefs;
mod quick_card;
mod tray_card;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use arke_core::thumbs::Thumbnail;
use arke_ui::theme::bar as look;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Background, Bounds, ClickEvent,
    Context, Div, Entity, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, QuitMode,
    RenderImage, Rgba, ScrollDelta, ScrollEvent, SharedString, Stateful, Window, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, img,
    linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use rust_i18n::t;

use crate::platform::sys::bar_apps::{same_program, starts};
use crate::platform::sys::dock::{self, Area, Pinned, Shortcut, Status, TaskWindow};
use crate::platform::sys::quick;
use crate::platform::sys::toasts::{self, Toast};
use crate::platform::sys::{bar_files, bar_tray};
use crate::platform::sys::{shell_display_name, shell_file_icon, system_accent};
use crate::shell::WindowRef;
use prefs::Prefs;

/// The command line that starts the bar.
pub(crate) const ARG: &str = "--bar";
/// The command line of the process that brings the Windows taskbar back once the bar ends.
pub(crate) const GUARD_ARG: &str = "--bar-guard";
/// After [`ARG`]: the Windows taskbar stays on screen.
const KEEP_TASKBAR: &str = "--keep-taskbar";

/// Logical sizes. The window is as tall as the tallest card needs; the bar is as high as the
/// Windows taskbar, whose place it takes.
const WINDOW: f32 = 600.;
const STRIP: f32 = 48.;
/// How much of the window shows while the pointer is over the bar: room for a program's name.
const HOVERED: f32 = 84.;
const SLOT: f32 = 40.;
const ICON: f32 = 28.;
const GAP: f32 = 4.;
/// The line before the Recycle Bin, with its margins.
const DIVIDER: f32 = 12.;
const TRAY: f32 = 204.;
/// The strip at the screen's right end that shows the desktop, as the Windows taskbar's does.
const CORNER: f32 = 12.;
/// Where the cards and the Start menu end, above the window's foot.
const CARD_BOTTOM: f32 = STRIP + 12.;
const MENU_WIDTH: f32 = 460.;
const MENU_HEIGHT: f32 = 318.;
const MARGIN: f32 = 8.;
/// The pieces the bar's glass is painted in, to follow the picture behind it.
const PANES: u8 = 8;

const EVERY: Duration = Duration::from_millis(600);
/// The pinned programs and the desktop's picture are read again every this many turns.
const PINNED_EVERY: u32 = 30;
/// The notifications are looked at every this many turns, and counted again when Windows wrote
/// one, or anyway every [`UNREAD_ANYWAY`] turns.
const UNREAD_EVERY: u32 = 5;
const UNREAD_ANYWAY: u32 = 200;
/// How often a click outside an open card is looked for.
const WATCH_CLICKS: Duration = Duration::from_millis(30);
/// How often a dragged thing is looked for, and how long it must rest on a program to bring it
/// forward.
const DRAG_LOOK: Duration = Duration::from_millis(100);
const DWELL: Duration = Duration::from_millis(450);
/// How far the pointer goes with the button held before an icon is being dragged.
const DRAG_STARTS: f32 = 6.;
/// How far below its place a card starts to rise from.
const RISE: f32 = 10.;
/// How long an icon takes to dip and come back when clicked, and how deep it goes.
const PRESS: Duration = Duration::from_millis(220);
/// What a notch of the wheel over the bar turns the volume by, how far a touch pad goes for the
/// same, and how long the number then shows.
const VOLUME_STEP: f32 = 0.02;
const WHEEL_PIXELS: f32 = 40.;
const VOLUME_SHOWS: Duration = Duration::from_millis(1400);
const DIP: f32 = 3.;
/// How long the Windows taskbar stays when asked for.
const PEEK: Duration = Duration::from_secs(12);

/// The side asked of Windows for an icon: the largest an icon file keeps.
const SOURCE_ICON: u32 = 256;

const TRASH: &str = "shell:RecycleBinFolder";
/// Windows' own programs that fill the Start menu's row after the pinned ones.
const USUAL: [&str; 4] = [
    r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
    r"shell:AppsFolder\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
    r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
    r"shell:AppsFolder\Microsoft.Paint_8wekyb3d8bbwe!App",
];

/// Runs the bar, or does nothing if one is running.
pub(crate) fn run(args: &[String]) -> std::process::ExitCode {
    let Some(_one) = dock::only_one(crate::build_info::VERSION) else {
        return std::process::ExitCode::SUCCESS;
    };
    crate::crashlog::init();
    rust_i18n::set_locale(&crate::platform::sys::ui_locale());
    let hides = !args.iter().any(|a| a == KEEP_TASKBAR);
    let app = gpui_platform::application()
        .with_assets(crate::assets::Assets)
        .with_quit_mode(QuitMode::Explicit);
    app.run(move |cx| start(hides, cx));
    std::process::ExitCode::SUCCESS
}

/// Waits for the bar in the process named after [`GUARD_ARG`] to end, then shows the Windows
/// taskbar again, unless another bar took over.
pub(crate) fn guard(args: &[String]) -> std::process::ExitCode {
    let Some(pid) = args.get(2).and_then(|a| a.parse().ok()) else {
        return std::process::ExitCode::FAILURE;
    };
    dock::wait_for(pid);
    if !dock::is_running() {
        dock::show_taskbar(true);
        if quick::night_light() == Some(true) {
            quick::set_night_light(false);
        }
    }
    std::process::ExitCode::SUCCESS
}

/// What the bar is started with.
pub(crate) fn arguments(hides_taskbar: bool) -> String {
    if hides_taskbar {
        ARG.to_owned()
    } else {
        format!("{ARG} {KEEP_TASKBAR}")
    }
}

/// Whether a bar is running.
pub(crate) fn running() -> bool {
    dock::is_running()
}

/// Brings the running bar in line with the setting: with `restart`, one running is closed and
/// started anew. Waits for a bar to close: background thread.
pub(crate) fn apply(on: bool, hides_taskbar: bool, restart: bool) {
    // A bar of another version is one an update left running: it is replaced.
    if on && !restart && dock::is_running_version(crate::build_info::VERSION) {
        return;
    }
    dock::close_running();
    if !on {
        return;
    }
    let asked = Instant::now();
    while dock::is_running() && asked.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(50));
    }
    match std::env::current_exe() {
        Ok(exe) => dock::launch(&exe, Some(&arguments(hides_taskbar))),
        Err(err) => log::warn!("bar: this program's path is unknown: {err}"),
    }
}

/// A program on the bar.
#[derive(Clone, PartialEq)]
struct Item {
    name: SharedString,
    /// What its icon is read from and known by.
    icon: PathBuf,
    /// What a click starts when it has no window.
    launch: Option<PathBuf>,
    windows: Vec<TaskWindow>,
    /// The app it is for (its `AppUserModelID`); empty when unknown.
    app: String,
}

/// An icon of the bar held with the left button.
struct Drag {
    icon: PathBuf,
    /// Where the button went down, from the screen's left.
    from: f32,
    /// It went far enough to be dragging: letting go is no longer a click.
    moved: bool,
    /// Where the pointer is now, for the icon to follow.
    at: f32,
}

/// A place in the Start menu that opens something.
#[derive(Clone, PartialEq)]
struct Entry {
    name: SharedString,
    /// Where it is, under its name; empty for a program.
    folder: SharedString,
    path: PathBuf,
}

/// What is open above the bar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    Start,
    Quick(quick_card::Page),
    Notices,
    /// An icon's menu.
    Menu,
    /// The bar's own menu.
    BarMenu,
    /// The pictures of a program's windows.
    Preview,
    /// The icons programs put by the clock.
    Icons,
    /// The newest downloads.
    Downloads,
}

struct Bar {
    handle: WindowRef,
    scale: f32,
    /// How far above the screen's foot the window's is.
    under: f32,
    /// The window's size, as last drawn.
    width: f32,
    items: Vec<Item>,
    usual: Vec<Entry>,
    status: Status,
    icons: HashMap<PathBuf, Option<Arc<RenderImage>>>,
    backdrop: Option<Arc<Backdrop>>,
    accent: Option<u32>,
    /// The pointer is over the bar.
    over: bool,
    /// The window is off the screen: a full screen program, or the Windows taskbar's turn.
    hidden: bool,
    /// The place whose name is showing.
    named: Option<usize>,
    open: Option<Card>,
    /// The window in front when the card was opened.
    opened_over: isize,
    /// Counts the cards opened, so that what watches one stops at the next.
    opening: u32,
    recent: Vec<Entry>,
    quick: quick_card::State,
    notices: notices_card::State,
    menus: menus::State,
    /// What the user pinned, unpinned and put in order on the bar.
    prefs: Prefs,
    /// This program's file.
    own: PathBuf,
    drag: Option<Drag>,
    /// The icon clicked last, and how many clicks there were: each dips once.
    pressed: Option<(PathBuf, usize)>,
    /// Who sent each notification still in the list: the app and its name.
    unread: Vec<(String, String)>,
    icons_by_clock: tray_card::State,
    downloads: downloads::State,
    find: find::State,
    /// What a touch pad moved since the last step of the volume.
    wheel: f32,
    /// The volume just set by the wheel, in percent, and which turn of it this is.
    volume: Option<u8>,
    turned: u32,

    /// Until when the Windows taskbar shows in the bar's place.
    peek: Option<Instant>,
    hides_taskbar: bool,
    /// The shape the window was last cut to.
    shape: Vec<Area>,
    /// The parts of it that are something: a click anywhere else closes the card.
    solid: Vec<Area>,
}

/// The desktop's picture, coarse enough to read as glass: its colors in a small grid laid over
/// the screen.
struct Backdrop {
    from: (PathBuf, Option<SystemTime>),
    width: u32,
    height: u32,
    cells: Vec<[f32; 3]>,
}

impl Backdrop {
    /// Reads the picture and crops it as Windows' "Fill" does. Background thread.
    fn read(path: PathBuf, screen: (i32, i32)) -> Option<Self> {
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let width = 64u32;
        let height = (width * screen.1.max(1) as u32 / screen.0.max(1) as u32).max(1);
        let picture = image::ImageReader::open(&path)
            .ok()?
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()?
            .resize_to_fill(width, height, image::imageops::FilterType::Triangle)
            .to_rgb8();
        let cells = picture
            .pixels()
            .map(|p| p.0.map(|c| f32::from(c) / 255.))
            .collect();
        Some(Self {
            from: (path, changed),
            width,
            height,
            cells,
        })
    }

    /// The mean color behind the part of the screen from `x0` to `x1` and `y0` to `y1`, each a
    /// share of its width or height.
    fn color(&self, x0: f32, x1: f32, y0: f32, y1: f32) -> [f32; 3] {
        let span = |from: f32, to: f32, cells: u32| {
            let first = ((from * cells as f32).floor().max(0.) as u32).min(cells - 1);
            let last = ((to * cells as f32).ceil().max(0.) as u32).clamp(first + 1, cells);
            first..last
        };
        let mut sum = [0.; 3];
        let mut count = 0.;
        for y in span(y0, y1, self.height) {
            for x in span(x0, x1, self.width) {
                let cell = self.cells[(y * self.width + x) as usize];
                for (total, c) in sum.iter_mut().zip(cell) {
                    *total += c;
                }
                count += 1.;
            }
        }
        sum.map(|total| total / count)
    }
}

/// `tint` over what is behind, the colors behind made richer as frosted glass makes them.
fn frost(tint: Rgba, behind: [f32; 3]) -> Rgba {
    let gray = 0.2126 * behind[0] + 0.7152 * behind[1] + 0.0722 * behind[2];
    let [r, g, b] = behind.map(|c| (gray + (c - gray) * 1.5).clamp(0., 1.));
    let mix = |over: f32, under: f32| over * tint.a + under * (1. - tint.a);
    Rgba {
        r: mix(tint.r, r),
        g: mix(tint.g, g),
        b: mix(tint.b, b),
        a: 1.,
    }
}

/// The key of a window's icon: its program, except for the Store apps' common frame, where each
/// window has its own.
fn icon_key(window: &TaskWindow) -> PathBuf {
    if is_frame_host(&window.exe) {
        window.exe.join(&window.title)
    } else {
        window.exe.clone()
    }
}

fn is_frame_host(exe: &Path) -> bool {
    exe.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("ApplicationFrameHost.exe"))
}

/// Whether `exe` is Arke itself. An update, or a new version put in by hand, renames the file
/// under the windows still open, and they are Arke's none the less.
fn is_own(exe: &Path, own: &Path) -> bool {
    exe.parent() == own.parent()
        && exe
            .file_name()
            .is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("arke"))
}

/// Arke first, then the programs pinned on the Windows taskbar and on the bar, then the others
/// open, in the order they were opened on the bar (`before`), so that icons don't jump as windows
/// come to the front. The order the user dragged them into goes over all of it.
fn items(
    own: &Path,
    pinned: &[Pinned],
    windows: Vec<TaskWindow>,
    before: &[Item],
    prefs: &Prefs,
) -> Vec<Item> {
    let mut items = vec![Item {
        name: "Arke".into(),
        icon: own.to_path_buf(),
        launch: Some(own.to_path_buf()),
        windows: Vec::new(),
        app: String::new(),
    }];
    let same_app = |a: &str, b: &str| !a.is_empty() && a.eq_ignore_ascii_case(b);
    for p in pinned {
        // Arke stands in File Explorer's place on the bar.
        if p.app.eq_ignore_ascii_case("Microsoft.Windows.Explorer")
            || p.target
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
        {
            continue;
        }
        let icon = if p.target.as_os_str().is_empty() {
            p.link.clone()
        } else {
            p.target.clone()
        };
        if !prefs.removes(&icon) && items.iter().all(|i| !same_program(&i.icon, &icon)) {
            items.push(Item {
                name: p.name.clone().into(),
                icon,
                launch: Some(p.link.clone()),
                windows: Vec::new(),
                app: p.app.clone(),
            });
        }
    }
    for added in &prefs.added {
        if items
            .iter()
            .all(|i| !same_program(&i.icon, &added.icon) && !same_app(&i.app, &added.app))
        {
            items.push(Item {
                name: added.name.clone().into(),
                icon: added.icon.clone(),
                launch: Some(added.launch.clone()),
                windows: Vec::new(),
                app: added.app.clone(),
            });
        }
    }
    let fixed = items.len();
    for window in windows {
        let key = if is_own(&window.exe, own) {
            own.to_path_buf()
        } else {
            icon_key(&window)
        };
        // By the app first: a Store app's window is not its file's, and a web app's is the
        // browser's.
        let at = items
            .iter()
            .position(|i| same_app(&i.app, &window.app))
            .or_else(|| items.iter().position(|i| same_program(&i.icon, &key)))
            .or_else(|| items.iter().position(|i| starts(&i.icon, &i.app, &key)));
        match at {
            Some(at) => items[at].windows.push(window),
            None => items.push(Item {
                name: window.title.clone().into(),
                icon: key,
                launch: None,
                app: window.app.clone(),
                windows: vec![window],
            }),
        }
    }
    let place = |item: &Item| {
        before
            .iter()
            .position(|b| same_program(&b.icon, &item.icon))
            .unwrap_or(usize::MAX)
    };
    items[fixed..].sort_by_key(place);
    for item in &mut items {
        item.windows.sort_by_key(|w| w.handle);
    }
    prefs.arrange(&mut items);
    items
}

/// A file's icon at `px` pixels, shrunk here by area from the largest one: Windows' own shrinking
/// leaves ragged, pale edges. Background thread.
fn file_icon(path: &Path, px: u32) -> Option<Thumbnail> {
    shell_file_icon(path, SOURCE_ICON)
        .filter(fills_its_square)
        .or_else(|| shell_file_icon(path, px))
        .and_then(|icon| crate::media::fit_icon(icon, px))
}

/// A program with only small pictures gets one set in the middle of the large square asked for,
/// which would show tiny.
fn fills_its_square(icon: &Thumbnail) -> bool {
    let wide = (icon.width as usize).max(1);
    let (first, last) = icon
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel[3] > 16)
        .map(|(at, _)| at % wide)
        .fold((wide, 0), |(first, last), x| (first.min(x), last.max(x)));
    last.saturating_sub(first) > wide / 2
}

/// The icon of `item`, about `px` pixels wide. Background thread.
fn read_icon(item: &Item, px: u32) -> Option<Thumbnail> {
    let window = item.windows.first().map(|w| w.handle);
    let from_window = || window.and_then(dock::window_icon);
    // A program on the bar for good has its own picture; an open one, its window's program's.
    let file = match item.windows.first() {
        Some(window) if item.launch.is_none() => &window.exe,
        _ => &item.icon,
    };
    let from_file = || file_icon(file, px);
    let store_app = item.windows.first().is_some_and(|w| {
        is_frame_host(&w.exe)
            || w.exe
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
    });
    if store_app {
        from_window().or_else(from_file)
    } else {
        from_file().or_else(from_window)
    }
    .and_then(|icon| crate::media::fit_icon(icon, px))
}

/// What the Start menu lists as opened last. Background thread.
fn recent_entries() -> Vec<Entry> {
    let name = |path: Option<&Path>| -> SharedString {
        path.and_then(Path::file_name)
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            .into()
    };
    dock::recent(4)
        .into_iter()
        .map(|path| Entry {
            name: name(Some(&path)),
            folder: name(path.parent()),
            path,
        })
        .collect()
}

/// Windows' programs for the Start menu, those installed, with their names. Background thread.
fn usual_entries() -> Vec<Entry> {
    USUAL
        .iter()
        .filter_map(|path| {
            let path = PathBuf::from(path);
            let name = shell_display_name(&path)?.into();
            Some(Entry {
                name,
                folder: SharedString::default(),
                path,
            })
        })
        .collect()
}

/// The width of Start, `programs` places, the divider and the bin, shrunk by `k`.
fn row_width(programs: usize, k: f32) -> f32 {
    // Start, the programs, the downloads and the bin.
    let places = programs as f32 + 3.;
    // A gap between each two of them.
    places * SLOT * k + DIVIDER + places * GAP
}

/// How much the places must shrink for the row to fit beside the clock.
fn fit(programs: usize, width: f32) -> f32 {
    let room = width - TRAY - 3. * MARGIN;
    (room / row_width(programs, 1.)).min(1.)
}

/// The row's left edge: centered on the screen, or pushed left by the clock's corner.
fn row_left(programs: usize, k: f32, width: f32) -> f32 {
    let row = row_width(programs, k);
    ((width - row) / 2.)
        .min(width - TRAY - 2. * MARGIN - row)
        .max(MARGIN)
}

/// `v` logical pixels moved to a whole device pixel. A picture drawn between two pixels is
/// resampled, and its edges come out ragged.
fn snap(v: f32, scale: f32) -> f32 {
    (v * scale).round() / scale
}

/// What centers `inner` in `outer`, on a whole device pixel.
fn inset(outer: f32, inner: f32, scale: f32) -> f32 {
    ((outer - inner) * scale / 2.).floor() / scale
}

/// Where the bar's row is and how large its places are, on whole device pixels.
#[derive(Clone, Copy)]
struct Row {
    left: f32,
    slot: f32,
    icon: f32,
}

fn row(programs: usize, width: f32, scale: f32) -> Row {
    let k = fit(programs, width);
    Row {
        left: snap(row_left(programs, k, width), scale),
        slot: snap(SLOT * k, scale),
        icon: snap(ICON * k, scale),
    }
}

/// Start's mark: a dark rounded square with nine dots, the middle one orange.
fn start_mark(side: f32) -> Div {
    let unit = side / 48.;
    let (square, dot, middle) = look::start_colors();
    let at = |step: u8| 15. + 9. * f32::from(step);
    let dots = (0u8..3)
        .flat_map(|row| (0u8..3).map(move |column| (column, row)))
        .map(move |(column, row)| {
            let (x, y) = (at(column), at(row));
            let color = if (column, row) == (1, 1) { middle } else { dot };
            div()
                .absolute()
                .left(px((x - 3.6) * unit))
                .top(px((y - 3.6) * unit))
                .size(px(7.2 * unit))
                .rounded(px(look::R_ROUND))
                .bg(color)
        });
    div()
        .relative()
        .size(px(side))
        .child(
            div()
                .absolute()
                .left(px(2. * unit))
                .top(px(2. * unit))
                .size(px(44. * unit))
                .rounded(px(13. * unit))
                .bg(square),
        )
        .children(dots)
}

/// A program's picture at `side`, or a blank tile while it has none.
fn picture(found: Option<Arc<RenderImage>>, side: f32, blank: Rgba) -> AnyElement {
    match found {
        Some(found) => img(found).size(px(side)).flex_none().into_any_element(),
        None => div()
            .size(px(side))
            .flex_none()
            .rounded(px(look::R_TIP))
            .bg(blank)
            .into_any_element(),
    }
}

/// One of Windows' own glyphs.
fn glyph(code: char) -> Div {
    div()
        .flex_none()
        .font_family("Segoe Fluent Icons")
        .child(code.to_string())
}

/// What a click asks of Windows runs after the click is handled: Windows answers some of these
/// with messages to this very window.
fn after(cx: &mut Context<Bar>, act: impl FnOnce() + 'static) {
    cx.spawn(async move |_, _| act()).detach();
}

/// A click on a program: start it, bring it forward, step through its windows, or put it away.
fn press(item: &Item) {
    let Some(first) = item.windows.first() else {
        if let Some(path) = &item.launch {
            dock::launch(path, None);
        }
        return;
    };
    match item.windows.iter().position(|w| w.active) {
        Some(_) if item.windows.len() == 1 => dock::minimize(first.handle),
        Some(at) => dock::switch_to(item.windows[(at + 1) % item.windows.len()].handle),
        None => dock::switch_to(first.handle),
    }
}

/// Where the parts of the bar are and what glass they are made of, for one frame.
struct Frame {
    colors: look::Colors,
    width: f32,
    height: f32,
}

impl Bar {
    /// The glass of a part of the window from `x0` to `x1`, its foot `bottom` above the window's
    /// and `tall` high.
    fn glass(
        &self,
        tint: Rgba,
        frame: &Frame,
        x0: f32,
        x1: f32,
        bottom: f32,
        tall: f32,
    ) -> Background {
        let Some(backdrop) = &self.backdrop else {
            let mut plain = tint;
            plain.a = 0.95;
            return plain.into();
        };
        let screen_height = frame.height;
        let foot = 1. - (self.under + bottom) / screen_height;
        let top = foot - tall / screen_height;
        let third = (x1 - x0) / 3.;
        let side = |from: f32| {
            frost(
                tint,
                backdrop.color(from / frame.width, (from + third) / frame.width, top, foot),
            )
        };
        linear_gradient(
            90.,
            linear_color_stop(side(x0), 0.),
            linear_color_stop(side(x1 - third), 1.),
        )
    }

    /// Where the card that is open goes: its left edge, width and height.
    fn card_area(&self, width: f32) -> Option<(f32, f32, f32)> {
        let (wide, tall) = match self.open? {
            Card::Start => {
                return Some(((width - MENU_WIDTH) / 2., MENU_WIDTH, MENU_HEIGHT));
            }
            Card::Quick(_) => (quick_card::WIDTH, quick_card::HEIGHT),
            Card::Notices => (notices_card::WIDTH, notices_card::HEIGHT),
            Card::Menu | Card::BarMenu | Card::Preview | Card::Icons | Card::Downloads => {
                return self.popup_area(width);
            }
        };
        // In the clock's corner.
        Some(((width - wide - 12.).max(MARGIN), wide, tall))
    }

    /// Cuts the window to what is showing.
    fn shape(&mut self, width: f32, cx: &mut Context<Self>) {
        let s = self.scale;
        let to_px = |v: f32| (v * s).round() as i32;
        let area = |x0: f32, x1: f32, up: f32, down: f32| Area {
            left: to_px(x0),
            top: to_px(WINDOW - up),
            right: to_px(x1),
            bottom: to_px(WINDOW - down),
        };
        let mut parts = vec![area(0., width, if self.over { HOVERED } else { STRIP }, 0.)];
        let mut solid = vec![area(0., width, STRIP, 0.)];
        if let Some((left, wide, tall)) = self.card_area(width) {
            parts.push(area(
                left - 20.,
                left + wide + 20.,
                CARD_BOTTOM + tall + 20.,
                STRIP,
            ));
            solid.push(area(left, left + wide, CARD_BOTTOM + tall, CARD_BOTTOM));
        }
        self.solid = solid;
        if parts != self.shape {
            self.shape.clone_from(&parts);
            let handle = self.handle;
            after(cx, move || dock::set_region(handle, &parts));
        }
    }

    /// The program under `x` and `y`, the window's physical pixels.
    fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        if self.hidden || y < WINDOW - STRIP {
            return None;
        }
        let programs = self.items.len();
        let row = row(programs, self.width, self.scale);
        // Past Start, the first place.
        let first = row.left + row.slot + GAP;
        let index = ((x - first) / (row.slot + GAP)).floor();
        (index >= 0. && (index as usize) < programs).then_some(index as usize)
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.open.take().is_some() {
            self.opening = self.opening.wrapping_add(1);
            cx.notify();
        }
    }

    /// Opens `card`, or closes it when it is the one open.
    fn toggle(&mut self, card: Card, cx: &mut Context<Self>) {
        let same = matches!(
            (self.open, card),
            (Some(Card::Quick(_)), Card::Quick(_))
                | (Some(Card::Notices), Card::Notices)
                | (Some(Card::Start), Card::Start)
                | (Some(Card::Icons), Card::Icons)
                | (Some(Card::Downloads), Card::Downloads)
        );
        self.close(cx);
        if same {
            return;
        }
        self.open = Some(card);
        self.opened_over = dock::front();
        self.opening = self.opening.wrapping_add(1);
        match card {
            Card::Start => {
                self.read_recent(cx);
                self.open_search(cx);
            }
            Card::Downloads => downloads::opened(self, cx),
            Card::Quick(_) => quick_card::opened(self, cx),
            Card::Notices => notices_card::opened(self, cx),
            Card::Menu | Card::BarMenu | Card::Preview | Card::Icons => {}
        }
        self.watch_clicks(cx);
        cx.notify();
    }

    /// Closes the card at a click anywhere that isn't the bar or the card.
    fn watch_clicks(&self, cx: &mut Context<Self>) {
        let opening = self.opening;
        let handle = self.handle;
        cx.spawn(async move |this, cx| {
            // A button still down from the click that opened the card doesn't count.
            let mut was_down = true;
            loop {
                cx.background_executor().timer(WATCH_CLICKS).await;
                let at = dock::pressed_at(handle);
                let done = this.update(cx, |bar, cx| {
                    if bar.opening != opening {
                        return true;
                    }
                    if let Some((x, y)) = at
                        && !was_down
                        && !bar
                            .solid
                            .iter()
                            .any(|a| x >= a.left && x < a.right && y >= a.top && y < a.bottom)
                    {
                        bar.close(cx);
                        return true;
                    }
                    false
                });
                was_down = at.is_some();
                if done.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
    }

    #[expect(clippy::unused_self, reason = "asked of the bar like the others")]
    fn read_recent(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let recent = cx
                .background_executor()
                .spawn(async { recent_entries() })
                .await;
            let _ = this.update(cx, |bar, cx| {
                bar.recent = recent;
                cx.notify();
            });
        })
        .detach();
    }

    /// Gives the Windows taskbar the screen's foot for a while: its icons by the clock are only
    /// there.
    fn peek_taskbar(&mut self, cx: &mut Context<Self>) {
        self.close(cx);
        self.peek = Some(Instant::now() + PEEK);
        let handle = self.handle;
        after(cx, move || {
            dock::set_shown(handle, false);
            dock::show_taskbar(true);
        });
    }

    /// One place of the bar's row: a picture that lights up under the pointer and says its name.
    fn place(
        &self,
        index: usize,
        row: Row,
        name: SharedString,
        content: impl FnOnce(f32) -> AnyElement,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let hover = frame.colors.hover;
        let tip = (self.named == Some(index) && self.open.is_none()).then(|| {
            div()
                .absolute()
                .bottom(px(SLOT + 10.))
                .left(px(-130.))
                .right(px(-130.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(look::R_TIP))
                        .border_1()
                        .border_color(frame.colors.edge)
                        .bg(self.glass(
                            frame.colors.panel,
                            frame,
                            frame.width / 3.,
                            frame.width * 2. / 3.,
                            STRIP + 6.,
                            22.,
                        ))
                        .text_color(frame.colors.text)
                        .text_size(look::fs_small())
                        .max_w(px(260.))
                        .truncate()
                        .child(name.clone()),
                )
                .with_animation(
                    ("tip", index),
                    crate::motion::menu_enter(),
                    crate::motion::fade_in,
                )
        });
        div()
            .id(("place", index))
            .role(gpui::Role::Button)
            .aria_label(name)
            .relative()
            .w(px(row.slot))
            .h(px(row.slot))
            .flex_none()
            .rounded(px(look::R_BUTTON))
            .hover(move |s| s.bg(hover))
            .child(
                div()
                    .absolute()
                    .left(px(inset(row.slot, row.icon, self.scale)))
                    .top(px(inset(row.slot, row.icon, self.scale)))
                    .size(px(row.icon))
                    .child(content(row.icon)),
            )
            .children(tip)
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                if *inside {
                    this.named = Some(index);
                } else if this.named == Some(index) {
                    this.named = None;
                }
                cx.notify();
            }))
    }

    /// Start, the programs and the Recycle Bin.
    #[expect(clippy::too_many_lines, reason = "one row, left to right")]
    fn programs(&self, frame: &Frame, cx: &mut Context<Self>) -> Div {
        let colors = frame.colors;
        let programs = self.items.len();
        let row = row(programs, frame.width, self.scale);

        let start = self
            .place(
                0,
                row,
                t!("bar.start").into_owned().into(),
                |side| start_mark(side).into_any_element(),
                frame,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle(Card::Start, cx)));

        let mut places = Vec::with_capacity(programs);
        for (index, item) in self.items.iter().enumerate() {
            let active = item.windows.iter().any(|w| w.active);
            let line = match (item.windows.is_empty(), active) {
                (true, _) => None,
                (false, true) => Some((14., colors.accent)),
                (false, false) => Some((6., colors.dim)),
            };
            let found = self.icons.get(&item.icon).cloned().flatten();
            let clicked = item.clone();
            let (held, hovered) = (item.icon.clone(), item.icon.clone());
            let count = count_of(item, &self.unread);
            // The icon being dragged goes with the pointer.
            let dragged = self
                .drag
                .as_ref()
                .filter(|d| d.moved && d.icon == item.icon)
                .map(|d| d.at - self.center_of(index));
            let bounce = self
                .pressed
                .as_ref()
                .filter(|p| p.0 == item.icon)
                .map(|p| p.1);
            let pressed = item.icon.clone();
            let appearing = format!("in-{}", item.icon.to_string_lossy());
            let place = self
                .place(
                    index + 1,
                    row,
                    item.name.clone(),
                    move |side| dipping(picture(found, side, colors.hover), bounce),
                    frame,
                    cx,
                )
                .children(line.map(|(length, color)| {
                    // It grows or shrinks into its new length as the program comes or goes.
                    let from = if active { 6. } else { 14. };
                    div()
                        .absolute()
                        .bottom(px(-2.))
                        .h(px(3.))
                        .rounded(px(look::R_ROUND))
                        .bg(color)
                        .with_animation(
                            ("line", index * 2 + usize::from(active)),
                            crate::motion::enter(),
                            move |line, t| {
                                let wide = from + (length - from) * t;
                                line.w(px(wide)).left(px((row.slot - wide) / 2.))
                            },
                        )
                }))
                .children((count > 0 && !active).then(|| badge(count, &colors)))
                .when_some(dragged, |d, away| d.left(px(away)).bg(colors.hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.drag.as_ref().is_some_and(|d| d.moved) {
                        return;
                    }
                    this.stop_hover();
                    this.close(cx);
                    let clicks = this.pressed.as_ref().map_or(0, |p| p.1);
                    this.pressed = Some((pressed.clone(), clicks + 1));
                    cx.notify();
                    let clicked = clicked.clone();
                    after(cx, move || press(&clicked));
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, _| {
                        this.stop_hover();
                        let from = f32::from(event.position.x);
                        this.drag = Some(Drag {
                            icon: held.clone(),
                            from,
                            moved: false,
                            at: from,
                        });
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.open_menu(index, cx);
                    }),
                );
            // Its own element: a place already listens for the pointer, to say its name.
            let place = div()
                .id(("rest", index))
                .flex_none()
                .child(place)
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    this.hover_icon(&hovered, *inside, cx);
                }))
                .with_animation(
                    SharedString::from(appearing),
                    crate::motion::enter(),
                    gpui::Styled::opacity,
                );
            places.push(place);
        }

        let found = self.icons.get(&self.downloads.folder).cloned().flatten();
        let downloads = self
            .place(
                programs + 1,
                row,
                t!("place.downloads").into_owned().into(),
                move |side| picture(found, side, colors.hover),
                frame,
                cx,
            )
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                if this.open != Some(Card::Downloads) {
                    this.point_at(f32::from(event.position().x));
                }
                this.toggle(Card::Downloads, cx);
            }));

        let found = self.icons.get(Path::new(TRASH)).cloned().flatten();
        let trash = self
            .place(
                programs + 2,
                row,
                t!("bar.trash").into_owned().into(),
                move |side| picture(found, side, colors.hover),
                frame,
                cx,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.close(cx);
                // In Arke, not in File Explorer.
                let own = this.own.clone();
                after(cx, move || dock::launch(&own, Some(TRASH)));
            }));

        div()
            .absolute()
            .left(px(row.left))
            .top(px(inset(STRIP, row.slot, self.scale)))
            .h(px(row.slot))
            .flex()
            .items_center()
            .gap(px(GAP))
            .child(start)
            .children(places)
            .child(
                div()
                    .flex_none()
                    .mx(px((DIVIDER - 1.) / 2.))
                    .w(px(1.))
                    .h(px(24.))
                    .bg(colors.edge),
            )
            .child(downloads)
            .child(trash)
    }

    /// The corner at the right: the keyboard, the quick settings and the clock.
    fn tray(&self, frame: &Frame, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = frame.colors;
        let status = &self.status;
        let button = move |id: &'static str, label: SharedString, on: bool| {
            div()
                .id(id)
                .role(gpui::Role::Button)
                .aria_label(label)
                .flex()
                .rounded(px(look::R_BUTTON))
                .when(on, |d| d.bg(colors.hover))
                .hover(move |s| s.bg(colors.hover))
        };
        let base = div()
            .id("tray")
            .absolute()
            .right(px(CORNER + 4.))
            .top_0()
            .w(px(TRAY))
            .h(px(STRIP))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(6.))
            .text_size(look::fs_small())
            .line_height(px(14.));
        let symbol = |code: char| glyph(code).text_size(look::fs_glyph());
        let battery = status
            .battery
            .map(|percent| symbol(battery_glyph(percent, status.charging)));
        let quick_open = matches!(self.open, Some(Card::Quick(_)));
        let hidden_icons = (!self.icons_by_clock.is_empty()).then(|| {
            let open = self.open == Some(Card::Icons);
            button("icons", t!("bar.hidden_icons").into_owned().into(), open)
                .px(px(5.))
                .py(px(8.))
                .child(symbol(if open { '\u{E70D}' } else { '\u{E70E}' }))
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    if this.open != Some(Card::Icons) {
                        this.point_at(f32::from(event.position().x));
                    }
                    this.toggle(Card::Icons, cx);
                }))
        });
        let turned = self.volume.map(|percent| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{percent}%"))
        });
        base.children(turned)
            .children(hidden_icons)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_size(look::fs_tiny())
                    .line_height(px(12.))
                    .child(status.language.clone())
                    .child(status.keyboard.clone()),
            )
            .child(
                button("quick", t!("bar.quick").into_owned().into(), quick_open)
                    .items_center()
                    .gap(px(7.))
                    .px(px(8.))
                    .py(px(8.))
                    .child(symbol('\u{E701}'))
                    .child(symbol('\u{E767}'))
                    .children(battery)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle(Card::Quick(quick_card::Page::Main), cx);
                    })),
            )
            .child(
                button(
                    "clock",
                    t!("bar.clock").into_owned().into(),
                    self.open == Some(Card::Notices),
                )
                .flex_col()
                .items_end()
                .px(px(7.))
                .py(px(4.))
                .child(format!("{:02}:{:02}", status.hour, status.minute))
                .child(format!(
                    "{:02}/{:02}/{}",
                    status.day, status.month, status.year
                ))
                .on_click(cx.listener(|this, _, _, cx| this.toggle(Card::Notices, cx))),
            )
    }

    /// The end of the bar, past the clock: a click shows the desktop, another brings the
    /// windows back.
    fn desktop_corner(frame: &Frame, cx: &mut Context<Self>) -> Stateful<Div> {
        let hover = frame.colors.hover;
        div()
            .id("desktop")
            .role(gpui::Role::Button)
            .aria_label(SharedString::from(t!("bar.show_desktop").into_owned()))
            .absolute()
            .top_0()
            .right_0()
            .h(px(STRIP))
            .w(px(CORNER))
            .border_l_1()
            .border_color(frame.colors.edge)
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(|this, _, _, cx| {
                this.close(cx);
                after(cx, || dock::send(Shortcut::Desktop));
            }))
    }

    /// The bar's glass, in panes whose edges share a color so that no seam shows.
    fn panes(&self, frame: &Frame) -> Vec<Div> {
        let tint = frame.colors.glass;
        let pane = || div().absolute().top_0().bottom_0();
        let Some(backdrop) = &self.backdrop else {
            let mut plain = tint;
            plain.a = 0.95;
            return vec![pane().left_0().right_0().bg(plain)];
        };
        let foot = 1. - self.under / frame.height;
        let top = foot - STRIP / frame.height;
        let share = 1. / f32::from(PANES);
        let edge = |at: f32| {
            let behind = backdrop.color(at - share / 2., at + share / 2., top, foot);
            frost(tint, behind)
        };
        (0..PANES)
            .map(|n| {
                let from = f32::from(n) * share;
                pane()
                    .left(px(from * frame.width))
                    .w(px(share * frame.width + 1.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(edge(from), 0.),
                        linear_color_stop(edge(from + share), 1.),
                    ))
            })
            .collect()
    }

    /// The bar itself: one strip of glass from edge to edge, the programs in its middle and the
    /// clock in its corner.
    fn bar(&self, frame: &Frame, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("bar")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(STRIP))
            .text_color(frame.colors.text)
            .children(self.panes(frame))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(1.))
                    .bg(frame.colors.edge),
            )
            .child(self.programs(frame, cx))
            .child(self.tray(frame, cx))
            .child(Self::desktop_corner(frame, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.open_bar_menu(f32::from(event.position.x), cx);
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                this.turn_wheel(event.delta, cx);
            }))
            .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                this.over = *inside;
                cx.notify();
            }))
    }

    /// The wheel over the bar turns the volume, and the number shows for a moment.
    fn turn_wheel(&mut self, delta: ScrollDelta, cx: &mut Context<Self>) {
        let steps = match delta {
            ScrollDelta::Lines(lines) if lines.y == 0. => 0.,
            ScrollDelta::Lines(lines) => lines.y.signum(),
            ScrollDelta::Pixels(pixels) => {
                self.wheel += f32::from(pixels.y);
                let steps = (self.wheel / WHEEL_PIXELS).trunc();
                self.wheel -= steps * WHEEL_PIXELS;
                steps
            }
        };
        if steps == 0. {
            return;
        }
        self.turned = self.turned.wrapping_add(1);
        let turned = self.turned;
        cx.spawn(async move |this, cx| {
            let now = cx
                .background_executor()
                .spawn(async move { quick::nudge_volume(steps * VOLUME_STEP) })
                .await;
            let _ = this.update(cx, |bar, cx| {
                bar.volume = now.map(|v| (v.level * 100.).round() as u8);
                cx.notify();
            });
            cx.background_executor().timer(VOLUME_SHOWS).await;
            let _ = this.update(cx, |bar, cx| {
                if bar.turned == turned {
                    bar.volume = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The icon held follows the pointer along the row, the others making room.
    fn dragging(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.dropped(cx);
            return;
        }
        let x = f32::from(event.position.x);
        if !drag.moved && (x - drag.from).abs() < DRAG_STARTS {
            return;
        }
        drag.moved = true;
        drag.at = x;
        let icon = drag.icon.clone();
        self.close(cx);
        let Some(from) = self.items.iter().position(|i| i.icon == icon) else {
            return;
        };
        let row = row(self.items.len(), self.width, self.scale);
        let first = row.left + row.slot + GAP;
        let last = self.items.len() - 1;
        let to = (((x - first) / (row.slot + GAP)).floor().max(0.) as usize).min(last);
        if from != to {
            let item = self.items.remove(from);
            self.items.insert(to, item);
            let shown = self.items.iter().map(|i| i.icon.clone()).collect();
            self.prefs.remember(shown);
        }
        cx.notify();
    }

    /// The button let go: an order dragged into is kept.
    fn dropped(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some_and(|d| d.moved) {
            self.save_prefs(cx);
        }
    }

    /// The frame every card shares: its place, its glass and its text.
    fn card(&self, frame: &Frame, width: f32) -> Option<Stateful<Div>> {
        let (left, wide, tall) = self.card_area(width)?;
        let colors = frame.colors;
        Some(
            div()
                .id("card")
                .occlude()
                .absolute()
                .left(px(left))
                .bottom(px(CARD_BOTTOM))
                .w(px(wide))
                .h(px(tall))
                .flex()
                .flex_col()
                .overflow_hidden()
                .border_1()
                .border_color(colors.edge)
                .rounded(px(look::R_CARD))
                .bg(self.glass(colors.panel, frame, left, left + wide, CARD_BOTTOM, tall))
                .shadow(look::shadow())
                .text_color(colors.text)
                .text_size(look::fs_text())
                .line_height(px(16.)),
        )
    }

    #[expect(clippy::too_many_lines, reason = "one tree of elements")]
    fn start_menu(&self, base: Stateful<Div>, frame: &Frame, cx: &mut Context<Self>) -> AnyElement {
        let colors = frame.colors;
        let heading = |text: std::borrow::Cow<'static, str>| {
            div()
                .mt(px(12.))
                .mb(px(6.))
                .px(px(4.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text.into_owned())
        };

        // Arke and the pinned programs, then Windows' own, one row of six.
        let mut apps: Vec<(SharedString, PathBuf, PathBuf)> = self
            .items
            .iter()
            .filter_map(|i| Some((i.name.clone(), i.icon.clone(), i.launch.clone()?)))
            .collect();
        apps.extend(
            self.usual
                .iter()
                .map(|e| (e.name.clone(), e.path.clone(), e.path.clone())),
        );
        let mut seen = HashSet::new();
        apps.retain(|(name, _, _)| seen.insert(name.clone()));
        apps.truncate(6);
        let column = (MENU_WIDTH - 28. - 2. - 5. * GAP) / 6.;
        let grid = div()
            .flex()
            .gap(px(GAP))
            .children(
                apps.into_iter()
                    .enumerate()
                    .map(|(index, (name, icon, launch))| {
                        let found = self.icons.get(&icon).cloned().flatten();
                        div()
                            .id(("app", index))
                            .role(gpui::Role::Button)
                            .aria_label(name.clone())
                            .w(px(column))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(5.))
                            .py(px(8.))
                            .px(px(2.))
                            .rounded(px(look::R_BUTTON))
                            .hover(move |s| s.bg(colors.hover))
                            .text_size(look::fs_small())
                            .child(picture(found, ICON, colors.hover))
                            .child(div().w_full().text_center().truncate().child(name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.close(cx);
                                let launch = launch.clone();
                                after(cx, move || dock::launch(&launch, None));
                            }))
                    }),
            );

        let half = (MENU_WIDTH - 28. - 2. - GAP) / 2.;
        let recent =
            div()
                .flex()
                .flex_wrap()
                .gap(px(GAP))
                .children(self.recent.iter().enumerate().map(|(index, entry)| {
                    let path = entry.path.clone();
                    div()
                        .id(("recent", index))
                        .role(gpui::Role::Button)
                        .aria_label(entry.name.clone())
                        .w(px(half))
                        .flex()
                        .flex_col()
                        .px(px(8.))
                        .py(px(5.))
                        .rounded(px(look::R_BUTTON))
                        .hover(move |s| s.bg(colors.hover))
                        .child(div().truncate().child(entry.name.clone()))
                        .child(
                            div()
                                .truncate()
                                .text_color(colors.dim)
                                .child(entry.folder.clone()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.close(cx);
                            let path = path.clone();
                            after(cx, move || dock::launch(&path, None));
                        }))
                }));

        let mut user = std::env::var("USERNAME").unwrap_or_default();
        if let Some(first) = user.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        let power: SharedString = t!("bar.power").into_owned().into();

        let middle = if self.find.searching(cx) {
            self.search_results(frame, cx)
        } else {
            div()
                .flex()
                .flex_col()
                .child(heading(t!("bar.pinned")))
                .child(grid)
                .child(heading(t!("bar.recent")))
                .child(recent)
                .into_any_element()
        };
        base.p(px(14.))
            .capture_key_down(cx.listener(|this, event, _, cx| this.search_keys(event, cx)))
            .child(self.search_field(frame))
            .child(middle)
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(colors.edge)
                    .text_color(colors.dim)
                    .child(user)
                    .child(
                        div()
                            .id("power")
                            .role(gpui::Role::Button)
                            .aria_label(power.clone())
                            .flex()
                            .gap(px(6.))
                            .px(px(8.))
                            .rounded(px(look::R_TIP))
                            .hover(move |s| s.bg(colors.hover))
                            .child(glyph('\u{E7E8}'))
                            .child(power)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close(cx);
                                after(cx, dock::shut_down_box);
                            })),
                    ),
            )
            .into_any_element()
    }
}

/// Each notification's sender: its app and its name. Background thread.
fn senders() -> Vec<(String, String)> {
    toasts::list()
        .unwrap_or_default()
        .into_iter()
        .map(|toast| (toast.aumid, toast.app))
        .collect()
}

/// How many of the notifications `unread` are of the program of `item`.
fn count_of(item: &Item, unread: &[(String, String)]) -> usize {
    unread
        .iter()
        .filter(|(app, name)| {
            (!item.app.is_empty() && item.app.eq_ignore_ascii_case(app))
                || item.name.eq_ignore_ascii_case(name)
                // An open program is named by its window: its file says who it is.
                || item.icon.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(name.as_str()))
        })
        .count()
}

/// The count over a program's icon.
fn badge(count: usize, colors: &look::Colors) -> Div {
    let text = if count > 9 {
        "9+".to_owned()
    } else {
        count.to_string()
    };
    div()
        .absolute()
        .top_0()
        .right_0()
        .flex()
        .items_center()
        .justify_center()
        .h(px(15.))
        .min_w(px(15.))
        .px(px(3.))
        .rounded(px(look::R_ROUND))
        .bg(colors.accent)
        .text_color(colors.on_accent)
        .text_size(look::fs_tiny())
        .line_height(px(12.))
        .child(text)
}

/// A card coming up from the bar: it fades in as it rises, once for each time one opens.
fn rising(opening: u32, card: AnyElement) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .right_0()
        .child(card)
        .with_animation(
            ("card-in", opening as usize),
            crate::motion::enter(),
            |layer, t| {
                let below = RISE * (1. - t);
                layer.opacity(t).top(px(below)).bottom(px(-below))
            },
        )
        .into_any_element()
}

/// An icon's picture, dipping once after a click; `clicks` tells one click from the next.
fn dipping(picture: AnyElement, clicks: Option<usize>) -> AnyElement {
    let Some(clicks) = clicks else {
        return picture;
    };
    div()
        .relative()
        .child(picture)
        .with_animation(("dip", clicks), Animation::new(PRESS), |icon, t| {
            icon.top(px(DIP * (t * std::f32::consts::PI).sin()))
        })
        .into_any_element()
}

/// Windows' battery glyph for a charge: one for each tenth.
fn battery_glyph(percent: u8, charging: bool) -> char {
    let tenth = u32::from(percent / 10).min(10);
    let code = if charging {
        0xE85A + tenth.min(8)
    } else if tenth == 10 {
        0xE83F
    } else {
        0xE850 + tenth
    };
    char::from_u32(code).unwrap_or('\u{E83F}')
}

impl Render for Bar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let light = matches!(
            window.appearance(),
            WindowAppearance::Light | WindowAppearance::VibrantLight
        );
        let frame = Frame {
            colors: look::colors(light, self.accent),
            width: f32::from(window.viewport_size().width),
            height: f32::from(
                window
                    .display(cx)
                    .map_or(px(WINDOW), |d| d.bounds().size.height),
            ),
        };
        self.width = frame.width;
        // The search field draws with the app's theme.
        arke_ui::theme::set_dark(!light);
        self.focus_search(window, cx);
        self.shape(frame.width, cx);
        let bar = self.bar(&frame, cx);
        let card = self
            .card(&frame, frame.width)
            .zip(self.open)
            .map(|(base, open)| match open {
                Card::Start => self.start_menu(base, &frame, cx),
                Card::Quick(page) => self.quick_card(base, page, &frame, cx),
                Card::Notices => self.notices_card(base, &frame, cx),
                Card::Menu => self.item_menu(base, &frame, cx),
                Card::BarMenu => self.bar_menu(base, &frame, cx),
                Card::Preview => self.previews(base, &frame, cx),
                Card::Icons => self.clock_icons(base, &frame, cx),
                Card::Downloads => self.downloads_card(base, &frame, cx),
            })
            .map(|card| rising(self.opening, card));
        div()
            .id("screen")
            .size_full()
            .relative()
            .child(bar)
            .children(card)
            .on_mouse_move(cx.listener(|this, event, _, cx| this.dragging(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.dropped(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.dropped(cx)),
            )
    }
}

fn options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(800.), px(WINDOW)),
        })),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

/// Starts the process that shows the Windows taskbar again should this one be killed.
fn start_guard() {
    let started = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .args([GUARD_ARG, &std::process::id().to_string()])
            .spawn()
    });
    if let Err(err) = started {
        log::warn!("bar: the taskbar's guard did not start: {err}");
    }
}

fn start(hides_taskbar: bool, cx: &mut App) {
    // Windows' "Animation effects": off, everything is drawn where it ends.
    crate::platform::sys::sync_ui_settings(cx);
    // The keys of the Start menu's search field.
    arke_ui::text_input::bind_keys(cx);
    let mut handle: Option<WindowRef> = None;
    let mut view: Option<Entity<Bar>> = None;
    let opened = cx.open_window(options(), |window, cx| {
        handle = crate::shell::window_ref(window);
        window.set_window_title(dock::TITLE);
        window.on_window_should_close(cx, |_, cx| {
            cx.defer(|cx| cx.quit());
            true
        });
        let bar = cx.new(|_| Bar {
            handle: handle.unwrap_or_else(|| WindowRef::from_raw(0)),
            scale: 1.,
            under: 0.,
            width: 800.,
            items: Vec::new(),
            usual: Vec::new(),
            status: Status::default(),
            icons: HashMap::new(),
            backdrop: None,
            accent: None,
            over: false,
            hidden: false,
            named: None,
            open: None,
            opened_over: 0,
            opening: 0,
            recent: Vec::new(),
            quick: quick_card::State::default(),
            notices: notices_card::State::default(),
            menus: menus::State::default(),
            prefs: Prefs::default(),
            own: std::env::current_exe().unwrap_or_default(),
            drag: None,
            pressed: None,
            unread: Vec::new(),
            icons_by_clock: tray_card::State::default(),
            downloads: downloads::State::default(),
            find: find::State::default(),
            wheel: 0.,
            volume: None,
            turned: 0,
            peek: None,
            hides_taskbar,
            shape: Vec::new(),
            solid: Vec::new(),
        });
        view = Some(bar.clone());
        bar
    });
    let (Ok(_), Some(handle), Some(view)) = (opened, handle, view) else {
        log::error!("bar: its window could not be opened");
        cx.quit();
        return;
    };
    // The strip and the taskbar are given back however the program ends on its own.
    cx.on_app_quit(move |_| {
        dock::release(handle);
        dock::show_taskbar(true);
        if quick::night_light() == Some(true) {
            quick::set_night_light(false);
        }
        async {}
    })
    .detach();
    if hides_taskbar {
        start_guard();
        // With the Windows taskbar on screen, its own corner has them.
        bar_tray::start();
    }
    let dragged_over = view.clone();
    cx.spawn(async move |cx| raise_on_drag(&dragged_over, handle, cx).await)
        .detach();
    cx.spawn(async move |cx| watch(&view, handle, cx).await)
        .detach();
}

/// What one look at the system found.
struct Seen {
    /// The stamp of the notifications' store when they were counted.
    written: Option<SystemTime>,
    /// Who sent the notifications, on the turns they are counted.
    unread: Option<Vec<(String, String)>>,
    /// The choices the items were put together with.
    used: Prefs,
    pinned: Arc<[Pinned]>,
    items: Vec<Item>,
    icons: Vec<(PathBuf, Option<Thumbnail>)>,
    status: Status,
    full: bool,
    front: isize,
    backdrop: Option<Arc<Backdrop>>,
    accent: Option<u32>,
}

/// Puts the window at the foot of its screen: in the taskbar's place when the taskbar is hidden
/// and keeps room there, else on a strip of its own above whatever is at the foot.
fn put(view: &Entity<Bar>, handle: WindowRef, scale: f32, cx: &mut gpui::AsyncApp) -> bool {
    let to_px = |v: f32| (v * scale).round() as i32;
    let hides = view.update(cx, |bar, _| bar.hides_taskbar);
    dock::release(handle);
    dock::show_taskbar(!hides);
    let Some(screen) = dock::screen(handle) else {
        return false;
    };
    let foot = if hides && dock::taken_below(handle) >= to_px(STRIP) {
        screen.bottom
    } else {
        match dock::reserve(handle, to_px(STRIP)) {
            Some(strip) => strip.bottom,
            None => return false,
        }
    };
    view.update(cx, |bar, cx| {
        bar.scale = scale;
        bar.under = (screen.bottom - foot) as f32 / scale;
        bar.shape.clear();
        // Cut before it is first shown, so that the empty part never covers anything.
        bar.shape((screen.right - screen.left) as f32 / scale, cx);
        cx.notify();
    });
    dock::place(
        handle,
        Area {
            left: screen.left,
            top: foot - to_px(WINDOW),
            right: screen.right,
            bottom: foot,
        },
    );
    true
}

/// Places the bar, then keeps it up to date.
#[expect(clippy::too_many_lines, reason = "the one loop, start to end")]
async fn watch(view: &Entity<Bar>, handle: WindowRef, cx: &mut gpui::AsyncApp) {
    let own = std::env::current_exe().unwrap_or_default();
    // Outside any borrow of the app: moving a window calls back into GPUI.
    dock::dress(handle);
    let scale = dock::scale_of(handle);
    if !put(view, handle, scale, cx) {
        log::error!("bar: the screen's size is unknown");
        cx.update(|cx| cx.quit());
        return;
    }
    let hides = view.update(cx, |bar, _| bar.hides_taskbar);
    let mut whole = (dock::screen(handle), dock::taken_below(handle));

    let screen = whole
        .0
        .map_or((16, 9), |s| (s.right - s.left, s.bottom - s.top));
    let icon_px = (ICON * scale).round() as u32;
    let fixed_icons = move || {
        let usual = usual_entries();
        let icons: Vec<(PathBuf, Option<Thumbnail>)> = usual
            .iter()
            .map(|e| e.path.clone())
            .chain([PathBuf::from(TRASH)])
            .map(|path| {
                let icon = file_icon(&path, icon_px);
                (path, icon)
            })
            .collect();
        let mut icons = icons;
        let folder = bar_files::downloads().unwrap_or_default();
        icons.push((folder.clone(), file_icon(&folder, icon_px)));
        (
            usual,
            icons,
            recent_entries(),
            toasts::week(),
            Prefs::read(),
            folder,
        )
    };
    let (usual, icons, recent, week, prefs, folder) = cx
        .background_executor()
        .spawn(async move { fixed_icons() })
        .await;
    let mut known: HashSet<PathBuf> = icons.iter().map(|(path, _)| path.clone()).collect();
    view.update(cx, |bar, _| {
        bar.prefs = prefs;
        bar.downloads.folder = folder;
        bar.usual = usual;
        bar.recent = recent;
        bar.notices.week = week;
        bar.icons.extend(
            icons
                .into_iter()
                .map(|(path, icon)| (path, icon.and_then(crate::media::to_render_image))),
        );
    });

    let mut pinned: Arc<[Pinned]> = Arc::from([]);
    let mut backdrop: Option<Arc<Backdrop>> = None;
    let mut shown: Option<bool> = None;
    let mut accent: Option<u32> = None;
    let mut turn = 0u32;
    // When the notifications counted last were written.
    let mut written: Option<SystemTime> = None;
    loop {
        // Another monitor, resolution or taskbar: the strip and the window are placed anew.
        let now = (dock::screen(handle), dock::taken_below(handle));
        if now != whole && put(view, handle, scale, cx) {
            whole = (dock::screen(handle), dock::taken_below(handle));
        }
        let reread = turn.is_multiple_of(PINNED_EVERY);
        let look = turn % UNREAD_EVERY == 1;
        let anyway = turn % UNREAD_ANYWAY == 1;
        if reread {
            cx.update(crate::platform::sys::sync_ui_settings);
        }
        turn = turn.wrapping_add(1);
        let own_exe = own.clone();
        let pinned_now = Arc::clone(&pinned);
        let backdrop_now = backdrop.clone();
        let (before, prefs_now) = view.update(cx, |bar, _| (bar.items.clone(), bar.prefs.clone()));
        let seen = known.clone();
        let found = cx
            .background_executor()
            .spawn(async move {
                let (pinned, backdrop, accent) = if reread {
                    let picture = dock::wallpaper().and_then(|path| {
                        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                        match &backdrop_now {
                            Some(old) if old.from == (path.clone(), changed) => {
                                Some(Arc::clone(old))
                            }
                            _ => Backdrop::read(path, screen).map(Arc::new),
                        }
                    });
                    (dock::pinned().into(), picture, system_accent())
                } else {
                    (pinned_now, backdrop_now, accent)
                };
                let windows = dock::task_windows();
                let items = items(&own_exe, &pinned, windows, &before, &prefs_now);
                let icons = items
                    .iter()
                    .filter(|i| !seen.contains(&i.icon))
                    .map(|i| (i.icon.clone(), read_icon(i, icon_px)))
                    .collect();
                let written_now = look.then(toasts::stamp).flatten();
                let count = look && (anyway || written_now != written);
                Seen {
                    written: if count { written_now } else { written },
                    unread: count.then(senders),
                    used: prefs_now,
                    pinned,
                    items,
                    icons,
                    status: dock::status(),
                    full: dock::full_screen_in_front(),
                    front: dock::front(),
                    backdrop,
                    accent,
                }
            })
            .await;
        pinned = found.pinned;
        written = found.written;
        backdrop.clone_from(&found.backdrop);
        accent = found.accent;
        known.extend(found.icons.iter().map(|(path, _)| path.clone()));
        let peeking = view.update(cx, |bar, cx| {
            // Pinned or dragged while this was being read: the next turn has it.
            let items = if bar.prefs == found.used {
                found.items
            } else {
                bar.items.clone()
            };
            // Going to another window closes the card, as it does Windows' own.
            if bar.open.is_some() && bar.opened_over != found.front {
                bar.close(cx);
            }
            if bar.peek.is_some_and(|until| Instant::now() >= until) {
                bar.peek = None;
            }
            bar.read_icons(turn.is_multiple_of(UNREAD_EVERY), cx);
            if let Some(unread) = found.unread
                && unread != bar.unread
            {
                bar.unread = unread;
                cx.notify();
            }
            let new_picture = match (&bar.backdrop, &found.backdrop) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            };
            if new_picture
                || bar.items != items
                || bar.status != found.status
                || bar.accent != found.accent
                || !found.icons.is_empty()
            {
                bar.backdrop = found.backdrop;
                bar.items = items;
                bar.status = found.status;
                bar.accent = found.accent;
                bar.icons.extend(
                    found
                        .icons
                        .into_iter()
                        .map(|(path, icon)| (path, icon.and_then(crate::media::to_render_image))),
                );
                bar.forget_shots(cx);
                cx.notify();
            }
            bar.peek.is_some()
        });
        if hides {
            // Explorer brings the taskbar back on its own now and then.
            dock::show_taskbar(peeking);
        }
        let show = !found.full && !peeking;
        if shown != Some(show) || peeking {
            dock::set_shown(handle, show);
            shown = Some(show);
            view.update(cx, |bar, _| bar.hidden = !show);
        }
        cx.background_executor().timer(EVERY).await;
    }
}

/// Holding something dragged over a program brings it forward, or starts it, to drop it there,
/// as the Windows taskbar does. A drag that began on the bar is a click.
async fn raise_on_drag(view: &Entity<Bar>, handle: WindowRef, cx: &mut gpui::AsyncApp) {
    // Whether the button held now went down outside the bar and its cards.
    let mut carried: Option<bool> = None;
    let mut over: Option<(usize, Instant)> = None;
    let mut raised = false;
    loop {
        cx.background_executor().timer(DRAG_LOOK).await;
        let Some((x, y)) = dock::pressed_at(handle) else {
            (carried, over) = (None, None);
            continue;
        };
        let (on_bar, place) = view.update(cx, |bar, _| {
            let on_bar = !bar.hidden
                && bar
                    .solid
                    .iter()
                    .any(|a| x >= a.left && x < a.right && y >= a.top && y < a.bottom);
            (on_bar, bar.item_at(x, y))
        });
        if !*carried.get_or_insert(!on_bar) || dock::moving_a_window() {
            continue;
        }
        match place {
            None => over = None,
            Some(index) if over.is_none_or(|(at, _)| at != index) => {
                over = Some((index, Instant::now()));
                raised = false;
            }
            Some(index) if !raised && over.is_some_and(|(_, since)| since.elapsed() >= DWELL) => {
                raised = true;
                let item = view.update(cx, |bar, _| bar.items.get(index).cloned());
                if let Some(item) = item {
                    let window = item.windows.iter().find(|w| w.active);
                    match window.or_else(|| item.windows.first()) {
                        Some(window) => dock::raise(window.handle),
                        None => {
                            if let Some(path) = &item.launch {
                                dock::launch(path, None);
                            }
                        }
                    }
                }
            }
            Some(_) => {}
        }
    }
}

/// A toast's program, to open it by.
fn program_of(toast: &Toast) -> Option<PathBuf> {
    (!toast.aumid.is_empty()).then(|| PathBuf::from(format!(r"shell:AppsFolder\{}", toast.aumid)))
}

/// The card's state, read anew every so often while it is open.
fn refresh_every<T: Send + 'static>(
    every: Duration,
    read: fn() -> T,
    apply: fn(&mut Bar, T),
    opening: u32,
    cx: &mut Context<Bar>,
) {
    cx.spawn(async move |this, cx| {
        loop {
            let found = cx.background_executor().spawn(async move { read() }).await;
            let open = this.update(cx, |bar, cx| {
                if bar.opening != opening {
                    return false;
                }
                apply(bar, found);
                cx.notify();
                true
            });
            if !open.unwrap_or(false) {
                break;
            }
            cx.background_executor().timer(every).await;
        }
    })
    .detach();
}
