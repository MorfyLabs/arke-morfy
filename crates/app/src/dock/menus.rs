//! What opens above an icon of the bar: its menu at a right click, the pictures of its windows
//! while the pointer rests on it, and the bar's own menu at a right click on an empty part.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use arke_ui::theme::bar as look;
use gpui::{AnyElement, Context, Div, ObjectFit, RenderImage, SharedString, Stateful, div, img};
use gpui::{prelude::*, px};
use rust_i18n::t;

use super::{Bar, Card, Frame, Item, after, glyph, is_frame_host, picture, prefs::Added};
use crate::platform::sys::dock::{self, Shortcut};
use crate::platform::sys::{bar_apps, quick};

const ROW: f32 = 32.;
const PAD: f32 = 6.;
const WIDE: f32 = 248.;
/// A window's picture in the previews, and the room around it.
const SHOT_WIDE: f32 = 192.;
const SHOT_TALL: f32 = 112.;
const TILE: f32 = SHOT_WIDE + 12.;
const PREVIEW_TALL: f32 = SHOT_TALL + 28. + 2. * PAD + 2. + 6.;
/// How long the pointer rests on an icon before its windows show.
const HOVER_DELAY: Duration = Duration::from_millis(400);
/// How often the pointer is looked for while previews show, and how many looks outside close
/// them.
const LOOK: Duration = Duration::from_millis(120);
const LOOKS_OUT: u32 = 3;
const SHOOT_EVERY: Duration = Duration::from_millis(1200);

#[derive(Default)]
pub(super) struct State {
    /// The icon the menu or the previews are about.
    target: PathBuf,
    /// The point of the bar they open above, from its left.
    anchor: f32,
    /// The icon the pointer is on.
    hovering: Option<PathBuf>,
    /// The last picture of each window, with what it was made from.
    shots: HashMap<isize, (u64, Arc<RenderImage>)>,
}

/// What a click starts for a program: what it was pinned with, else its own program.
pub(super) fn start_of(item: &Item) -> Option<PathBuf> {
    if item.launch.is_some() {
        return item.launch.clone();
    }
    let window = item.windows.first()?;
    // A packaged program's file can't be started by its path.
    let packaged = is_frame_host(&window.exe)
        || window
            .exe
            .components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"));
    if packaged && !item.app.is_empty() {
        Some(PathBuf::from(format!(r"shell:AppsFolder\{}", item.app)))
    } else {
        Some(window.exe.clone())
    }
}

impl Bar {
    fn target(&self) -> Option<&Item> {
        let target = &self.menus.target;
        self.items.iter().find(|item| item.icon == *target)
    }

    fn menu_rows(&self) -> Option<(usize, usize)> {
        let item = self.target()?;
        let windows = item.windows.len().min(8);
        let pinnable = item.icon != self.own;
        let rows = windows
            + usize::from(start_of(item).is_some())
            + usize::from(pinnable)
            + usize::from(windows > 0);
        Some((rows, usize::from(windows > 0)))
    }

    /// Where a menu or the previews go: centered above their point, kept on the screen.
    pub(super) fn popup_area(&self, width: f32) -> Option<(f32, f32, f32)> {
        let (wide, tall) = match self.open? {
            Card::Menu => {
                let (rows, lines) = self.menu_rows()?;
                (WIDE, rows as f32 * ROW + lines as f32 * 9. + 2. * PAD + 2.)
            }
            Card::BarMenu => (WIDE, 3. * ROW + 2. * PAD + 2.),
            Card::Preview => {
                let windows = self.target()?.windows.len();
                let fit = ((width - 4. * PAD) / TILE).floor().max(1.) as usize;
                let shown = windows.min(fit);
                if shown == 0 {
                    return None;
                }
                (shown as f32 * TILE + 2. * PAD + 2., PREVIEW_TALL)
            }
            Card::Icons => self.icons_by_clock.size()?,
            Card::Downloads => self.downloads.size(),
            Card::Start | Card::Quick(_) | Card::Notices => return None,
        };
        let left = (self.menus.anchor - wide / 2.)
            .min(width - wide - PAD)
            .max(PAD);
        Some((left, wide, tall))
    }

    /// Has the next popup open above `x`, from the bar's left.
    pub(super) fn point_at(&mut self, x: f32) {
        self.menus.anchor = x;
    }

    /// The middle of the place of the icon `index`, from the bar's left.
    pub(super) fn center_of(&self, index: usize) -> f32 {
        let row = super::row(self.items.len(), self.width, self.scale);
        row.left + (index as f32 + 1.) * (row.slot + super::GAP) + row.slot / 2.
    }

    /// Opens the menu of the icon at `index`, or closes it when it is the one open.
    pub(super) fn open_menu(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(icon) = self.items.get(index).map(|item| item.icon.clone()) else {
            return;
        };
        let same = self.open == Some(Card::Menu) && self.menus.target == icon;
        self.close(cx);
        self.menus.hovering = None;
        if !same {
            self.menus.anchor = self.center_of(index);
            self.menus.target = icon;
            self.toggle(Card::Menu, cx);
        }
    }

    /// The bar's own menu, at `x` from its left.
    pub(super) fn open_bar_menu(&mut self, x: f32, cx: &mut Context<Self>) {
        let same = self.open == Some(Card::BarMenu);
        self.close(cx);
        if !same {
            self.menus.anchor = x;
            self.toggle(Card::BarMenu, cx);
        }
    }

    /// The pointer came to the icon `icon` or left it: resting there shows its windows.
    pub(super) fn hover_icon(&mut self, icon: &Path, inside: bool, cx: &mut Context<Self>) {
        if !inside {
            if self.menus.hovering.as_deref() == Some(icon) {
                self.menus.hovering = None;
            }
            return;
        }
        let icon = icon.to_path_buf();
        self.menus.hovering = Some(icon.clone());
        // From one icon's previews to the next there is nothing to wait for.
        let wait = if self.open == Some(Card::Preview) {
            Duration::from_millis(80)
        } else {
            HOVER_DELAY
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |bar, cx| bar.show_previews(&icon, cx));
        })
        .detach();
    }

    /// Forgets that the pointer rests on an icon, so that a click there isn't followed by its
    /// previews.
    pub(super) fn stop_hover(&mut self) {
        self.menus.hovering = None;
    }

    fn show_previews(&mut self, icon: &Path, cx: &mut Context<Self>) {
        let free = matches!(self.open, None | Some(Card::Preview));
        if self.menus.hovering.as_deref() != Some(icon) || !free || self.drag.is_some() {
            return;
        }
        if self.open == Some(Card::Preview) && self.menus.target == icon {
            return;
        }
        let Some(index) = self.items.iter().position(|item| item.icon == icon) else {
            return;
        };
        if self.items[index].windows.is_empty() {
            self.close(cx);
            return;
        }
        self.close(cx);
        self.menus.anchor = self.center_of(index);
        self.menus.target = icon.to_path_buf();
        self.toggle(Card::Preview, cx);
        self.shoot(cx);
        self.watch_previews(cx);
    }

    /// Keeps the pictures of the windows shown up to date.
    fn shoot(&self, cx: &mut Context<Self>) {
        let opening = self.opening;
        let wide = (SHOT_WIDE * self.scale) as u32;
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some(windows)) = this.update(cx, |bar, _| {
                    let windows = bar.target()?.windows.iter().map(|w| w.handle);
                    (bar.opening == opening).then(|| windows.collect::<Vec<_>>())
                }) else {
                    break;
                };
                let shots = cx
                    .background_executor()
                    .spawn(async move {
                        windows
                            .into_iter()
                            .filter_map(|handle| {
                                let shot = bar_apps::snapshot(handle)?;
                                let shot = crate::media::fit_icon(shot, wide)?;
                                let print = arke_core::hash::fnv1a(&shot.rgba);
                                Some((handle, print, shot))
                            })
                            .collect::<Vec<_>>()
                    })
                    .await;
                let updated = this.update(cx, |bar, cx| {
                    for (handle, print, shot) in shots {
                        if bar.menus.shots.get(&handle).is_some_and(|s| s.0 == print) {
                            continue;
                        }
                        let Some(image) = crate::media::to_render_image(shot) else {
                            continue;
                        };
                        if let Some((_, old)) = bar.menus.shots.insert(handle, (print, image)) {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
                cx.background_executor().timer(SHOOT_EVERY).await;
            }
        })
        .detach();
    }

    /// Lets go of the pictures of windows that are gone.
    pub(super) fn forget_shots(&mut self, cx: &mut Context<Self>) {
        let open: Vec<isize> = self
            .items
            .iter()
            .flat_map(|item| item.windows.iter().map(|w| w.handle))
            .collect();
        self.menus.shots.retain(|handle, (_, image)| {
            let stays = open.contains(handle);
            if !stays {
                cx.drop_image(Arc::clone(image), None);
            }
            stays
        });
    }

    /// Closes the previews once the pointer is away from them and from their icon.
    fn watch_previews(&self, cx: &mut Context<Self>) {
        let opening = self.opening;
        let handle = self.handle;
        cx.spawn(async move |this, cx| {
            let mut out = 0;
            loop {
                cx.background_executor().timer(LOOK).await;
                let at = dock::pointer_at(handle);
                let done = this.update(cx, |bar, cx| {
                    if bar.opening != opening {
                        return true;
                    }
                    let inside = at.is_some_and(|(x, y)| bar.on_previews(x, y));
                    out = if inside { 0 } else { out + 1 };
                    if out >= LOOKS_OUT {
                        bar.close(cx);
                        return true;
                    }
                    false
                });
                if done.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Whether `x`, `y` (the window's physical pixels) is on the previews, the gap under them or
    /// the icon they are of.
    fn on_previews(&self, x: i32, y: i32) -> bool {
        let (x, y) = (x as f32 / self.scale, y as f32 / self.scale);
        let Some((left, wide, tall)) = self.popup_area(self.width) else {
            return false;
        };
        let up = super::WINDOW - y;
        let on_card = x >= left && x <= left + wide && up <= super::CARD_BOTTOM + tall && up > 0.;
        let on_icon = (x - self.menus.anchor).abs() <= super::SLOT && up <= super::CARD_BOTTOM;
        (on_card && up >= super::STRIP) || on_icon
    }

    fn entry(
        id: (&'static str, usize),
        code: char,
        name: SharedString,
        frame: &Frame,
    ) -> Stateful<Div> {
        let hover = frame.colors.hover;
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .h(px(ROW))
            .rounded(px(look::R_BUTTON))
            .hover(move |s| s.bg(hover))
            // The cross fills its square, and reads as larger than the other glyphs.
            .child(
                glyph(code)
                    .flex()
                    .justify_center()
                    .w(px(16.))
                    .text_size(if code == '\u{E8BB}' {
                        look::fs_tiny()
                    } else {
                        look::fs_glyph()
                    }),
            )
            .child(div().flex_1().min_w_0().truncate().child(name))
    }

    /// The small cross that asks a window to close.
    fn cross(index: usize, handle: isize, frame: &Frame, cx: &mut Context<Self>) -> Stateful<Div> {
        let hover = frame.colors.hover;
        let name: SharedString = t!("bar.close_window").into_owned().into();
        div()
            .id(("cross", index))
            .role(gpui::Role::Button)
            .aria_label(name)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(22.))
            .rounded(px(look::R_TIP))
            .hover(move |s| s.bg(hover))
            .child(glyph('\u{E8BB}').text_size(look::fs_tiny()))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                after(cx, move || bar_apps::close_window(handle));
            }))
    }

    /// Pins the program the menu is about, or unpins it.
    fn switch_pin(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.target().cloned() else {
            return;
        };
        self.close(cx);
        if item.launch.is_some() {
            self.prefs.unpin(&item.icon);
            self.items.retain_mut(|shown| {
                if shown.icon != item.icon {
                    return true;
                }
                shown.launch = None;
                !shown.windows.is_empty()
            });
            self.save_prefs(cx);
            return;
        }
        let Some(launch) = start_of(&item) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let exe = item.windows.first().map(|w| w.exe.clone());
            let name = match exe {
                Some(exe) if !is_frame_host(&exe) => {
                    cx.background_executor()
                        .spawn(async move { bar_apps::program_name(&exe) })
                        .await
                }
                _ => item.name.to_string(),
            };
            let _ = this.update(cx, |bar, cx| {
                bar.prefs.pin(Added {
                    name,
                    icon: item.icon.clone(),
                    launch: launch.clone(),
                    app: item.app.clone(),
                });
                for shown in &mut bar.items {
                    if shown.icon == item.icon {
                        shown.launch = Some(launch.clone());
                    }
                }
                bar.save_prefs(cx);
            });
        })
        .detach();
    }

    pub(super) fn save_prefs(&self, cx: &mut Context<Self>) {
        let prefs = self.prefs.clone();
        cx.background_executor()
            .spawn(async move { prefs.write() })
            .detach();
        cx.notify();
    }

    pub(super) fn item_menu(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(item) = self.target() else {
            return base.into_any_element();
        };
        let line = || div().my(px(4.)).h(px(1.)).flex_none().bg(frame.colors.edge);
        let windows: Vec<AnyElement> = item
            .windows
            .iter()
            .take(8)
            .enumerate()
            .map(|(index, window)| {
                let handle = window.handle;
                Self::entry(
                    ("window", index),
                    '\u{E737}',
                    window.title.clone().into(),
                    frame,
                )
                .child(Self::cross(index, handle, frame, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close(cx);
                    after(cx, move || dock::switch_to(handle));
                }))
                .into_any_element()
            })
            .collect();
        let any = !windows.is_empty();
        let open = start_of(item).map(|path| {
            let name = if any {
                t!("bar.new_window")
            } else {
                t!("bar.open")
            };
            Self::entry(("menu", 0), '\u{E8A7}', name.into_owned().into(), frame).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.close(cx);
                    let path = path.clone();
                    after(cx, move || dock::launch(&path, None));
                }),
            )
        });
        let pin = (item.icon != self.own).then(|| {
            let (code, name) = if item.launch.is_some() {
                ('\u{E77A}', t!("bar.unpin"))
            } else {
                ('\u{E718}', t!("bar.pin"))
            };
            Self::entry(("menu", 1), code, name.into_owned().into(), frame)
                .on_click(cx.listener(|this, _, _, cx| this.switch_pin(cx)))
        });
        let close = any.then(|| {
            let handles: Vec<isize> = item.windows.iter().map(|w| w.handle).collect();
            let name = if handles.len() > 1 {
                t!("bar.close_all")
            } else {
                t!("bar.close_window")
            };
            Self::entry(("menu", 2), '\u{E8BB}', name.into_owned().into(), frame).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.close(cx);
                    let handles = handles.clone();
                    after(cx, move || {
                        handles.into_iter().for_each(bar_apps::close_window);
                    });
                }),
            )
        });
        base.p(px(PAD))
            .children(windows)
            .children(any.then(line))
            .children(open)
            .children(pin)
            .children(close)
            .into_any_element()
    }

    #[expect(clippy::unused_self, reason = "drawn like the other menus")]
    pub(super) fn bar_menu(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = |key: std::borrow::Cow<'static, str>| SharedString::from(key.into_owned());
        let manager = Self::entry(("bar", 0), '\u{E9D9}', text(t!("bar.task_manager")), frame)
            .on_click(cx.listener(|this, _, _, cx| {
                this.close(cx);
                after(cx, || dock::launch(Path::new("taskmgr.exe"), None));
            }));
        let desktop = Self::entry(("bar", 1), '\u{E7F4}', text(t!("bar.show_desktop")), frame)
            .on_click(cx.listener(|this, _, _, cx| {
                this.close(cx);
                after(cx, || dock::send(Shortcut::Desktop));
            }));
        let quit = Self::entry(("bar", 2), '\u{E7E8}', text(t!("bar.close")), frame).on_click(
            |_, window, cx| {
                if quick::night_light() == Some(true) {
                    quick::set_night_light(false);
                }
                window.remove_window();
                cx.defer(|cx| cx.quit());
            },
        );
        base.p(px(PAD))
            .child(manager)
            .child(desktop)
            .child(quit)
            .into_any_element()
    }

    pub(super) fn previews(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (Some(item), Some((_, wide, _))) = (self.target(), self.popup_area(frame.width)) else {
            return base.into_any_element();
        };
        let shown = ((wide - 2. * PAD - 2.) / TILE).round() as usize;
        let hover = frame.colors.hover;
        let icon = self.icons.get(&item.icon).cloned().flatten();
        let tiles = item
            .windows
            .iter()
            .take(shown)
            .enumerate()
            .map(|(index, window)| {
                let handle = window.handle;
                let title: SharedString = window.title.clone().into();
                let shot = match self.menus.shots.get(&handle) {
                    Some((_, shot)) => img(Arc::clone(shot))
                        .w(px(SHOT_WIDE))
                        .h(px(SHOT_TALL))
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => picture(icon.clone(), 48., hover),
                };
                div()
                    .id(("preview", index))
                    .role(gpui::Role::Button)
                    .aria_label(title.clone())
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(TILE))
                    .px(px(6.))
                    .pb(px(6.))
                    .rounded(px(look::R_BUTTON))
                    .hover(move |s| s.bg(hover))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .h(px(28.))
                            .child(div().flex_1().min_w_0().truncate().child(title))
                            .child(Self::cross(index, handle, frame, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(SHOT_WIDE))
                            .h(px(SHOT_TALL))
                            .child(shot),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close(cx);
                        after(cx, move || dock::switch_to(handle));
                    }))
            });
        base.flex_row()
            .p(px(PAD))
            .children(tiles)
            .into_any_element()
    }
}
