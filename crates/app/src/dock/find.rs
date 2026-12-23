//! The Start menu's own search: the programs and the user's files by name, as each letter is
//! typed. Nothing is asked of the web.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arke_ui::text_input::{InputEvent, TextInput};
use arke_ui::theme::bar as look;
use gpui::{AnyElement, AppContext as _, Context, Div, Entity, Focusable as _, KeyDownEvent};
use gpui::{RenderImage, SharedString, Window, div, prelude::*, px};
use rust_i18n::t;

use super::{Bar, Card, Frame, after, file_icon, picture};
use crate::platform::sys::bar_files::{self, Program};
use crate::platform::sys::dock;

const ROW: f32 = 28.;
const PICTURE: f32 = 18.;
const PROGRAMS: usize = 4;
const RESULTS: usize = 7;
/// How long the lists of programs and files serve before they are read anew.
const FRESH: Duration = Duration::from_secs(90);

/// One line of the results.
#[derive(Clone)]
pub(super) struct Hit {
    name: SharedString,
    /// The folder a file is in; empty for a program.
    folder: SharedString,
    path: PathBuf,
}

#[derive(Default)]
pub(super) struct State {
    input: Option<Entity<TextInput>>,
    /// The field still has to be given the keyboard.
    wants_keys: bool,
    /// The window in front before the menu took the keyboard.
    before: isize,
    programs: Arc<[Program]>,
    files: Arc<[PathBuf]>,
    read: Option<Instant>,
    hits: Vec<Hit>,
    chosen: usize,
    pictures: HashMap<PathBuf, Option<Arc<RenderImage>>>,
}

/// `text` in the form names are compared in: lower case, without accents.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// How well `name` answers `wanted`: less is better, `None` not at all.
fn rank(name: &str, wanted: &str) -> Option<u8> {
    let name = plain(name);
    if name.starts_with(wanted) {
        Some(0)
    } else if name
        .split([' ', '-', '_', '.'])
        .any(|w| w.starts_with(wanted))
    {
        Some(1)
    } else {
        name.contains(wanted).then_some(2)
    }
}

/// The programs and then the files that answer `query`. Background thread.
fn search(query: &str, programs: &[Program], files: &[PathBuf]) -> Vec<Hit> {
    let wanted = plain(query.trim());
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, &Program)> = programs
        .iter()
        .filter_map(|p| Some((rank(&p.name, &wanted)?, p)))
        .collect();
    found.sort_by_key(|(rank, p)| (*rank, p.name.len()));
    let mut hits: Vec<Hit> = found
        .into_iter()
        .take(PROGRAMS)
        .map(|(_, p)| Hit {
            name: p.name.clone().into(),
            folder: SharedString::default(),
            path: p.path.clone(),
        })
        .collect();
    let text = |path: Option<&std::ffi::OsStr>| -> String {
        path.map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    };
    let mut found: Vec<(u8, usize, &PathBuf)> = files
        .iter()
        .filter_map(|path| {
            let name = text(path.file_name());
            Some((rank(&name, &wanted)?, name.len(), path))
        })
        .collect();
    found.sort_by_key(|(rank, length, _)| (*rank, *length));
    hits.extend(
        found
            .into_iter()
            .take(RESULTS - hits.len())
            .map(|(_, _, path)| Hit {
                name: text(path.file_name()).into(),
                folder: text(path.parent().and_then(Path::file_name)).into(),
                path: path.clone(),
            }),
    );
    hits
}

impl State {
    /// Whether something is typed and the results take the menu's middle.
    pub(super) fn searching(&self, cx: &gpui::App) -> bool {
        self.input
            .as_ref()
            .is_some_and(|input| !input.read(cx).text().trim().is_empty())
    }
}

impl Bar {
    /// Makes the field as the Start menu opens, takes the keyboard and reads what is searched.
    pub(super) fn open_search(&mut self, cx: &mut Context<Self>) {
        let input = cx.new(|cx| TextInput::new(t!("bar.search").into_owned(), cx));
        cx.subscribe(&input, |bar, input, event: &InputEvent, cx| match event {
            InputEvent::Changed => bar.look_for(input.read(cx).text().to_owned(), cx),
            InputEvent::Confirm => bar.open_hit(bar.find.chosen, cx),
            InputEvent::Cancel => {
                let before = bar.find.before;
                bar.close(cx);
                after(cx, move || dock::switch_to(before));
            }
        })
        .detach();
        self.find.input = Some(input);
        self.find.wants_keys = true;
        self.find.hits.clear();
        self.find.chosen = 0;
        self.find.before = self.opened_over;
        // The keyboard comes to the bar: its window is in front from here on, which is no
        // reason to close the menu.
        let handle = self.handle;
        self.opened_over = handle.raw();
        after(cx, move || dock::take_keys(handle));
        if self.find.read.is_some_and(|at| at.elapsed() < FRESH) {
            return;
        }
        self.find.read = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            let programs = cx
                .background_executor()
                .spawn(async { bar_files::programs() })
                .await;
            let _ = this.update(cx, |bar, cx| {
                bar.find.programs = programs.into();
                cx.notify();
            });
            let files = cx
                .background_executor()
                .spawn(async { bar_files::files() })
                .await;
            let _ = this.update(cx, |bar, cx| {
                bar.find.files = files.into();
                cx.notify();
            });
        })
        .detach();
    }

    /// Gives the field the keyboard once it is on screen.
    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open != Some(Card::Start) || !self.find.wants_keys {
            return;
        }
        let Some(input) = &self.find.input else {
            return;
        };
        self.find.wants_keys = false;
        let focus = input.focus_handle(cx);
        window.focus(&focus, cx);
    }

    fn look_for(&mut self, query: String, cx: &mut Context<Self>) {
        let programs = Arc::clone(&self.find.programs);
        let files = Arc::clone(&self.find.files);
        let side = (PICTURE * self.scale).round() as u32;
        cx.spawn(async move |this, cx| {
            let asked = query.clone();
            let hits = cx
                .background_executor()
                .spawn(async move { search(&asked, &programs, &files) })
                .await;
            let paths: Vec<PathBuf> = hits.iter().map(|hit| hit.path.clone()).collect();
            let Ok(missing) = this.update(cx, |bar, cx| {
                let now = bar
                    .find
                    .input
                    .as_ref()
                    .map(|i| i.read(cx).text().to_owned());
                // A later letter's results are on their way.
                if now.as_deref() != Some(query.as_str()) {
                    return Vec::new();
                }
                bar.find.hits = hits;
                bar.find.chosen = 0;
                cx.notify();
                paths
                    .into_iter()
                    .filter(|p| !bar.find.pictures.contains_key(p))
                    .collect()
            }) else {
                return;
            };
            for path in missing {
                let asked = path.clone();
                let icon = cx
                    .background_executor()
                    .spawn(async move { file_icon(&asked, side) })
                    .await;
                let _ = this.update(cx, |bar, cx| {
                    let icon = icon.and_then(crate::media::to_render_image);
                    bar.find.pictures.insert(path, icon);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn open_hit(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(hit) = self.find.hits.get(index).cloned() else {
            return;
        };
        self.close(cx);
        let own = self.own.clone();
        after(cx, move || {
            // A folder opens in Arke, not in File Explorer.
            if hit.path.is_dir() {
                dock::launch(&own, Some(&format!("\"{}\"", hit.path.display())));
            } else {
                dock::launch(&hit.path, None);
            }
        });
    }

    /// Up and down move through the results.
    pub(super) fn search_keys(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let last = self.find.hits.len().saturating_sub(1);
        match event.keystroke.key.as_str() {
            "down" => self.find.chosen = (self.find.chosen + 1).min(last),
            "up" => self.find.chosen = self.find.chosen.saturating_sub(1),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn search_field(&self, frame: &Frame) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(7.))
            .rounded(px(look::R_BUTTON))
            .bg(frame.colors.tile)
            .child(super::glyph('\u{E721}').text_color(frame.colors.dim))
            .children(self.find.input.clone())
    }

    pub(super) fn search_results(&self, frame: &Frame, cx: &mut Context<Self>) -> AnyElement {
        let colors = frame.colors;
        let rows = self.find.hits.iter().enumerate().map(|(index, hit)| {
            let found = self.find.pictures.get(&hit.path).cloned().flatten();
            div()
                .id(("hit", index))
                .role(gpui::Role::Button)
                .aria_label(hit.name.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .h(px(ROW))
                .rounded(px(look::R_BUTTON))
                .when(index == self.find.chosen, |d| d.bg(colors.tile))
                .hover(move |s| s.bg(colors.hover))
                .child(picture(found, PICTURE, colors.hover))
                .child(div().flex_1().min_w_0().truncate().child(hit.name.clone()))
                .child(
                    div()
                        .flex_none()
                        .max_w(px(130.))
                        .truncate()
                        .text_color(colors.dim)
                        .child(hit.folder.clone()),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.open_hit(index, cx)))
        });
        div()
            .flex()
            .flex_col()
            .mt(px(8.))
            .children(rows)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str) -> Program {
        Program {
            name: name.into(),
            path: PathBuf::from(name),
        }
    }

    #[test]
    fn programs_come_first_and_accents_are_ignored() {
        let programs = [program("Configurações"), program("Google Chrome")];
        let files = [
            PathBuf::from(r"C:\Docs\chrome anotações.txt"),
            PathBuf::from(r"C:\Docs\Orçamento.pdf"),
        ];
        let names = |query| -> Vec<SharedString> {
            search(query, &programs, &files)
                .into_iter()
                .map(|hit| hit.name)
                .collect()
        };
        assert_eq!(names("chr"), ["Google Chrome", "chrome anotações.txt"]);
        assert_eq!(names("configuracoes"), ["Configurações"]);
        assert_eq!(names("ORCA"), ["Orçamento.pdf"]);
        assert!(names("   ").is_empty());
        assert!(names("nada disso").is_empty());
    }
}
