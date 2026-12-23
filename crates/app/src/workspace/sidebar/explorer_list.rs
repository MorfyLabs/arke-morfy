//! The sidebar as Windows' File Explorer's navigation pane, with nothing listed twice: Home,
//! Gallery and OneDrive; the pinned folders; This PC with its drives, and Network.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, MouseUpEvent, SharedString,
    Window, div, prelude::*,
};
use rust_i18n::t;

use super::{FileDropTarget as _, Sidebar, SidebarAction, SidebarEvent};
use crate::a11y::A11yExt as _;
use crate::explorer::DropPlace;
use crate::explorer::drop_policy::Role;
use crate::settings::SettingsStore;
use crate::shell::{KnownFolder, Place, PlaceKind};
use crate::shell_icons;
use crate::theme;

/// The user's folders, pinned in this order as File Explorer pins them.
const FOLDERS: [KnownFolder; 6] = [
    KnownFolder::Desktop,
    KnownFolder::Downloads,
    KnownFolder::Documents,
    KnownFolder::Pictures,
    KnownFolder::Music,
    KnownFolder::Videos,
];

/// What a click on a row does.
enum Go {
    Home,
    Folder(PathBuf),
    Drives,
    Network,
}

/// One row of the pane.
struct Row {
    name: SharedString,
    /// What Windows' icon is read from.
    icon: PathBuf,
    on: bool,
    pinned: bool,
    indented: bool,
    /// Its fold mark: `Some(open)`.
    fold: Option<bool>,
    go: Go,
}

impl Row {
    fn new(name: impl Into<SharedString>, icon: impl Into<PathBuf>, go: Go) -> Self {
        Self {
            name: name.into(),
            icon: icon.into(),
            on: false,
            pinned: false,
            indented: false,
            fold: None,
            go,
        }
    }
}

impl Sidebar {
    #[expect(clippy::too_many_lines, reason = "one view, built top to bottom")]
    pub(super) fn render_explorer_list(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (places, current): (Arc<[Place]>, Option<PathBuf>) = match &self.props.view {
            Some(view) => {
                let view = view.read(cx);
                (
                    Arc::clone(&view.places),
                    view.current_path().map(Path::to_path_buf),
                )
            }
            None => (Arc::from([]), None),
        };
        shell_icons::load_folder(theme::icon(), window, cx);
        // A page over the tab: the folder under it isn't where the user is.
        let page = self.props.page_shown();
        let here = |path: &Path| !page && current.as_deref() == Some(path);
        let folder_row = |name: SharedString, path: PathBuf| {
            let on = here(&path);
            let mut row = Row::new(name, path.clone(), Go::Folder(path));
            row.on = on;
            row
        };

        let mut top = vec![
            {
                let mut home = Row::new(t!("home.title"), shell_icons::HOME, Go::Home);
                home.on = self.props.home_open;
                home
            },
            {
                let pictures = places
                    .iter()
                    .find(|p| p.kind == PlaceKind::Folder(KnownFolder::Pictures));
                let mut gallery = Row::new(
                    t!("explorer.gallery"),
                    shell_icons::GALLERY,
                    match pictures {
                        Some(place) => Go::Folder(place.path.clone()),
                        None => Go::Home,
                    },
                );
                gallery.on = false;
                gallery
            },
        ];
        if let Some(cloud) = std::env::var_os("OneDrive").map(PathBuf::from) {
            let name = shell_icons::name(&cloud, cx).unwrap_or_else(|| "OneDrive".into());
            top.push(folder_row(name, cloud));
        }

        // The pinned folders, each name once.
        let mut pinned: Vec<Row> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for kind in FOLDERS {
            if let Some(place) = places.iter().find(|p| p.kind == PlaceKind::Folder(kind)) {
                seen.push(place.label.to_lowercase());
                pinned.push(folder_row(place.label.clone().into(), place.path.clone()));
            }
        }
        for row in &mut pinned {
            row.pinned = true;
        }
        let favorites = {
            let settings = &SettingsStore::global(cx).read(cx).settings;
            let mut all = settings.home_favorites(&places);
            all.extend(settings.pinned.iter().cloned());
            all
        };
        for path in favorites {
            if places
                .iter()
                .any(|p| arke_core::path::key(&p.path) == arke_core::path::key(&path))
            {
                continue;
            }
            let name = shell_icons::name(&path, cx)
                .unwrap_or_else(|| crate::place_names::folder_name(&path).into());
            let lower = name.to_lowercase();
            if seen.contains(&lower) {
                continue;
            }
            seen.push(lower);
            pinned.push(folder_row(name, path));
        }

        let open = !self.drives_closed;
        let mut computer = vec![{
            let mut pc = Row::new(t!("scope.computer"), shell_icons::THIS_PC, Go::Drives);
            pc.fold = Some(open);
            pc
        }];
        let drives = |remote_ones: bool| {
            places.iter().filter(move |p| match p.kind {
                PlaceKind::Drive { remote, .. } => remote == remote_ones,
                PlaceKind::Phone => !remote_ones,
                _ => false,
            })
        };
        if open {
            for place in drives(false) {
                let mut row = folder_row(place.label.clone().into(), place.path.clone());
                row.indented = true;
                computer.push(row);
            }
        }
        computer.push(Row::new(
            t!("explorer.network"),
            shell_icons::NETWORK,
            Go::Network,
        ));
        for place in drives(true) {
            let mut row = folder_row(place.label.clone().into(), place.path.clone());
            row.indented = true;
            computer.push(row);
        }

        let mut ix = 0;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (group, list) in [top, pinned, computer].into_iter().enumerate() {
            if group > 0 {
                rows.push(Self::list_rule());
            }
            for row in list {
                rows.push(self.list_row(ix, row, window, cx));
                ix += 1;
            }
        }
        div()
            .id("explorer-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py(theme::s_4())
            .gap(theme::s_2())
            .text_size(theme::fs_12())
            .children(rows)
            .into_any_element()
    }

    fn list_rule() -> AnyElement {
        div()
            .flex_none()
            .h(gpui::px(1.))
            .mx(theme::s_8())
            .my(theme::s_8())
            .bg(theme::line())
            .into_any_element()
    }

    #[expect(clippy::too_many_lines, reason = "one view, built top to bottom")]
    fn list_row(&self, ix: usize, row: Row, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let icon = shell_icons::icon(&row.icon, theme::icon(), window, cx);
        let fold = row.fold.map(|open| {
            shell_icons::glyph(
                if open { "\u{E70D}" } else { "\u{E76C}" },
                theme::scaled_px(9.),
                theme::text_muted(),
            )
        });
        let path = match &row.go {
            Go::Folder(path) => Some(path.clone()),
            _ => None,
        };
        let go = Arc::new(row.go);
        let element = div()
            .id(("explorer-row", ix))
            .debug_selector({
                let name = row.name.clone();
                move || format!("explorer:{name}")
            })
            .a11y_button(row.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .h(theme::scaled_px(30.))
            .ml(theme::s_4())
            .mr(theme::s_8())
            .pl(if row.indented {
                theme::s_20()
            } else {
                theme::s_8()
            })
            .rounded(theme::s_4())
            .when(row.on, |d| d.bg(theme::nav_selected()))
            .when(!row.on, |d| d.hover(|s| s.bg(theme::wash())))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .w(theme::s_16())
                    .children(fold),
            )
            .child(div().flex_none().ml(theme::s_6()).child(icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(theme::s_4())
                    .truncate()
                    .child(row.name),
            )
            .when(row.pinned, |d| {
                d.child(div().flex_none().mr(theme::s_8()).child(shell_icons::glyph(
                    "\u{E840}",
                    theme::fs_12(),
                    theme::text_subtle(),
                )))
            })
            .on_click(
                cx.listener(move |this, e: &ClickEvent, window, cx| match go.as_ref() {
                    Go::Home => window.dispatch_action(Box::new(crate::workspace::GoHome), cx),
                    Go::Folder(path) => cx.emit(SidebarEvent::Open {
                        path: path.clone(),
                        modifiers: e.modifiers(),
                    }),
                    Go::Drives => {
                        this.drives_closed = !this.drives_closed;
                        cx.notify();
                    }
                    Go::Network => cx.emit(SidebarEvent::Action(SidebarAction::MapDrive)),
                }),
            );
        let Some(path) = path else {
            return element.into_any_element();
        };
        // A folder or a drive: it takes dropped files, opens its menu on a right click and a new
        // tab on a middle click, as in File Explorer.
        let place = DropPlace::folder(
            Rc::<Path>::from(path.as_path()),
            Role::Tree { children: false },
            crate::spring::Target::Workspace(self.workspace.clone()),
        );
        let menu = path.clone();
        element
            .with_file_drop(place, cx)
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |_, e: &MouseUpEvent, _, cx| {
                    cx.emit(SidebarEvent::OpenMiddle {
                        path: path.clone(),
                        modifiers: e.modifiers,
                    });
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(SidebarEvent::FolderMenu {
                        path: menu.clone(),
                        depth: 0,
                        favorite: false,
                        position: e.position,
                    });
                }),
            )
            .into_any_element()
    }
}
