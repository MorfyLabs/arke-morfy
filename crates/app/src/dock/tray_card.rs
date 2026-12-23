//! The icons programs put by the clock, in a small card above the bar, as Windows' own hidden
//! icons are.

use std::collections::HashMap;
use std::sync::Arc;

use arke_ui::theme::bar as look;
use gpui::{
    AnyElement, ClickEvent, Context, Div, MouseButton, RenderImage, SharedString, Stateful,
};
use gpui::{div, img, prelude::*, px};

use super::{Bar, Frame};
use crate::platform::sys::bar_tray::{self, Key, Press, TrayIcon};

const CELL: f32 = 40.;
const PICTURE: f32 = 16.;
const PAD: f32 = 8.;
const COLUMNS: usize = 5;
/// The line that names the icon under the pointer.
const NAME: f32 = 20.;

#[derive(Default)]
pub(super) struct State {
    icons: Vec<TrayIcon>,
    /// Each icon's picture as drawn, with what it was made from.
    pictures: HashMap<Key, (u64, Arc<RenderImage>)>,
    /// The count of changes the icons were last read at.
    seen: u64,
    /// The name of the icon under the pointer.
    named: SharedString,
}

impl State {
    pub(super) fn is_empty(&self) -> bool {
        self.icons.is_empty()
    }

    /// The card's width and height.
    pub(super) fn size(&self) -> Option<(f32, f32)> {
        if self.icons.is_empty() {
            return None;
        }
        let rows = self.icons.len().div_ceil(COLUMNS);
        Some((
            COLUMNS as f32 * CELL + 2. * PAD + 2.,
            rows as f32 * CELL + NAME + 2. * PAD + 2.,
        ))
    }
}

impl Bar {
    /// Reads the icons again when they changed, or when `anyway`: a program may have ended.
    pub(super) fn read_icons(&mut self, anyway: bool, cx: &mut Context<Self>) {
        let changes = bar_tray::changes();
        if changes == self.icons_by_clock.seen && !anyway {
            return;
        }
        let icons = bar_tray::icons();
        let state = &mut self.icons_by_clock;
        let same = changes == state.seen && icons.len() == state.icons.len();
        state.seen = changes;
        if same {
            return;
        }
        let side = (PICTURE * self.scale).round() as u32;
        for icon in &icons {
            if state
                .pictures
                .get(&icon.key)
                .is_some_and(|p| p.0 == icon.print)
            {
                continue;
            }
            let Some(picture) = crate::media::fit_icon((*icon.picture).clone(), side)
                .and_then(crate::media::to_render_image)
            else {
                continue;
            };
            if let Some((_, old)) = state.pictures.insert(icon.key, (icon.print, picture)) {
                cx.drop_image(old, None);
            }
        }
        state.pictures.retain(|key, (_, picture)| {
            let stays = icons.iter().any(|i| i.key == *key);
            if !stays {
                cx.drop_image(Arc::clone(picture), None);
            }
            stays
        });
        state.icons = icons;
        cx.notify();
    }

    pub(super) fn clock_icons(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = frame.colors.hover;
        let state = &self.icons_by_clock;
        let cells = state.icons.iter().enumerate().map(|(index, icon)| {
            let key = icon.key;
            let name: SharedString = icon.tip.clone().into();
            let said = name.clone();
            let picture = state.pictures.get(&key).map(|p| {
                img(Arc::clone(&p.1))
                    .size(px(PICTURE))
                    .flex_none()
                    .into_any_element()
            });
            div()
                .id(("clock-icon", index))
                .role(gpui::Role::Button)
                .aria_label(name)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(CELL))
                .rounded(px(look::R_BUTTON))
                .hover(move |s| s.bg(hover))
                .children(picture)
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    if *inside {
                        this.icons_by_clock.named = said.clone();
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |_, event: &ClickEvent, _, _| {
                    let press = if event.click_count() > 1 {
                        Press::Double
                    } else {
                        Press::Left
                    };
                    bar_tray::press(key, press);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.close(cx);
                        bar_tray::press(key, Press::Right);
                    }),
                )
        });
        base.p(px(PAD))
            .child(div().flex().flex_wrap().children(cells))
            .child(
                div()
                    .h(px(NAME))
                    .pt(px(4.))
                    .px(px(4.))
                    .truncate()
                    .text_size(look::fs_small())
                    .text_color(frame.colors.dim)
                    .child(state.named.clone()),
            )
            .into_any_element()
    }
}
