//! The pile of the newest downloads, on the bar as on the Mac's Dock: a click shows them, another
//! opens one.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arke_ui::theme::bar as look;
use gpui::{AnyElement, Context, Div, RenderImage, SharedString, Stateful, div};
use gpui::{prelude::*, px};
use rust_i18n::t;

use super::{Bar, Frame, after, file_icon, glyph, picture};
use crate::platform::sys::{bar_files, dock};

const ROW: f32 = 32.;
const PAD: f32 = 6.;
const WIDE: f32 = 300.;
const PICTURE: f32 = 20.;
const SHOWN: usize = 8;

#[derive(Default)]
pub(super) struct State {
    /// The Downloads folder, its icon on the bar.
    pub(super) folder: PathBuf,
    files: Vec<PathBuf>,
    pictures: HashMap<PathBuf, Arc<RenderImage>>,
}

impl State {
    /// The card's width and height.
    pub(super) fn size(&self) -> (f32, f32) {
        // The files, a line and the way into the folder.
        let rows = self.files.len() as f32 + 1.;
        (WIDE, rows * ROW + 9. + 2. * PAD + 2.)
    }
}

/// Reads the newest downloads and their pictures, as the card opens.
pub(super) fn opened(bar: &Bar, cx: &mut Context<Bar>) {
    let folder = bar.downloads.folder.clone();
    let side = (PICTURE * bar.scale).round() as u32;
    cx.spawn(async move |this, cx| {
        let found = cx
            .background_executor()
            .spawn(async move {
                bar_files::newest(&folder, SHOWN)
                    .into_iter()
                    .map(|path| {
                        let icon = file_icon(&path, side);
                        (path, icon)
                    })
                    .collect::<Vec<_>>()
            })
            .await;
        let _ = this.update(cx, |bar, cx| {
            for (_, old) in bar.downloads.pictures.drain() {
                cx.drop_image(old, None);
            }
            bar.downloads.files = found.iter().map(|(path, _)| path.clone()).collect();
            bar.downloads.pictures = found
                .into_iter()
                .filter_map(|(path, icon)| Some((path, crate::media::to_render_image(icon?)?)))
                .collect();
            cx.notify();
        });
    })
    .detach();
}

fn name_of(path: &Path) -> SharedString {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        .into()
}

impl Bar {
    pub(super) fn downloads_card(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = frame.colors.hover;
        let row = move |id: usize, name: SharedString| {
            div()
                .id(("download", id))
                .role(gpui::Role::Button)
                .aria_label(name)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .h(px(ROW))
                .rounded(px(look::R_BUTTON))
                .hover(move |s| s.bg(hover))
        };
        let files = self
            .downloads
            .files
            .iter()
            .enumerate()
            .map(|(index, path)| {
                let name = name_of(path);
                let found = self.downloads.pictures.get(path).cloned();
                let path = path.clone();
                row(index, name.clone())
                    .child(picture(found, PICTURE, hover))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close(cx);
                        let path = path.clone();
                        after(cx, move || dock::launch(&path, None));
                    }))
            });
        let open: SharedString = t!("bar.open_folder").into_owned().into();
        let folder = self.downloads.folder.clone();
        base.p(px(PAD))
            .children(files)
            .child(div().my(px(4.)).h(px(1.)).flex_none().bg(frame.colors.edge))
            .child(
                row(SHOWN, open.clone())
                    .child(glyph('\u{E8B7}').w(px(PICTURE)).text_size(look::fs_glyph()))
                    .child(open)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close(cx);
                        // In Arke, not in File Explorer.
                        let (own, folder) = (this.own.clone(), folder.clone());
                        after(cx, move || {
                            let quoted = format!("\"{}\"", folder.display());
                            dock::launch(&own, Some(&quoted));
                        });
                    })),
            )
            .into_any_element()
    }
}
