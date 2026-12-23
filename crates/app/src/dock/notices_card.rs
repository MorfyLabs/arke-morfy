//! The bar's notifications card: what Windows is holding, over a month's calendar.

use std::time::Duration;

use arke_ui::theme::bar as look;
use gpui::{AnyElement, Context, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use rust_i18n::t;

use super::{Bar, Frame, after, glyph, program_of, refresh_every};
use crate::platform::sys::dock;
use crate::platform::sys::toasts::{self, Toast};

pub(super) const WIDTH: f32 = 328.;
pub(super) const HEIGHT: f32 = 480.;
const PAD: f32 = 12.;
const CELL: f32 = (WIDTH - 2. * PAD - 2.) / 7.;
const EVERY: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(super) struct State {
    /// `None` until read; `Some(None)` when Windows doesn't let them be read.
    #[expect(clippy::option_option, reason = "not read yet and refused differ")]
    list: Option<Option<Vec<Toast>>>,
    /// Months from the one of today.
    month: i32,
    /// The first day of the week (0 is Monday) and the days' names from Monday.
    pub(super) week: (u32, [String; 7]),
}

fn apply(bar: &mut Bar, list: Option<Vec<Toast>>) {
    bar.notices.list = Some(list);
}

pub(super) fn opened(bar: &mut Bar, cx: &mut Context<Bar>) {
    bar.notices.month = 0;
    refresh_every(EVERY, toasts::list, apply, bar.opening, cx);
}

/// Dismisses in the background, then reads the list anew.
fn act(cx: &mut Context<Bar>, work: impl FnOnce() + Send + 'static) {
    cx.spawn(async move |this, cx| {
        let list = cx
            .background_executor()
            .spawn(async move {
                work();
                toasts::list()
            })
            .await;
        let _ = this.update(cx, |bar, cx| {
            apply(bar, list);
            cx.notify();
        });
    })
    .detach();
}

fn days_in(year: i32, month: u16) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    }
}

/// The weekday of a month's first day, 0 being Monday (Sakamoto's method).
fn first_weekday(year: i32, month: u16) -> u32 {
    const SHIFT: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let shift = SHIFT[usize::from(month.clamp(1, 12)) - 1];
    let from_sunday = (y + y / 4 - y / 100 + y / 400 + shift + 1).rem_euclid(7);
    (from_sunday.unsigned_abs() + 6) % 7
}

/// The year and month `offset` months from those given.
fn month_from(year: i32, month: u16, offset: i32) -> (i32, u16) {
    let total = year * 12 + i32::from(month) - 1 + offset;
    (
        total.div_euclid(12),
        u16::try_from(total.rem_euclid(12) + 1).unwrap_or(1),
    )
}

fn small_button(id: &'static str, label: SharedString, hover: gpui::Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex()
        .items_center()
        .justify_center()
        .h(px(24.))
        .px(px(8.))
        .rounded(px(look::R_TIP))
        .hover(move |s| s.bg(hover))
}

impl Bar {
    pub(super) fn notices_card(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = frame.colors;
        let list = self.notices.list.as_ref();
        let any = matches!(list, Some(Some(list)) if !list.is_empty());
        let title: SharedString = t!("bar.notifications").into_owned().into();
        let clear: SharedString = t!("bar.clear").into_owned().into();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(PAD))
            .h(px(40.))
            .child(
                div()
                    .text_size(look::fs_title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when(any, |d| {
                d.child(
                    small_button("clear", clear.clone(), colors.hover)
                        .text_color(colors.dim)
                        .child(clear)
                        .on_click(cx.listener(|_, _, _, cx| act(cx, toasts::clear))),
                )
            });
        let quiet = |text: std::borrow::Cow<'static, str>| {
            vec![
                div()
                    .py(px(24.))
                    .text_center()
                    .text_color(colors.dim)
                    .child(text.into_owned())
                    .into_any_element(),
            ]
        };
        let rows: Vec<AnyElement> = match list {
            None => Vec::new(),
            Some(None) => quiet(t!("bar.no_access")),
            Some(Some(list)) if list.is_empty() => quiet(t!("bar.none")),
            Some(Some(list)) => list
                .iter()
                .enumerate()
                .map(|(index, toast)| self.toast(index, toast, frame, cx))
                .collect(),
        };
        base.child(header)
            .child(
                div()
                    .id("toasts")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(8.))
                    .pb(px(8.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(self.calendar(frame, cx))
            .into_any_element()
    }

    fn toast(
        &self,
        index: usize,
        toast: &Toast,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = frame.colors;
        let (hour, minute, day, month) = toast.when;
        let time = if (day, month) == (self.status.day, self.status.month) {
            format!("{hour:02}:{minute:02}")
        } else {
            format!("{day:02}/{month:02} {hour:02}:{minute:02}")
        };
        let id = toast.id;
        let program = program_of(toast);
        let label: SharedString = toast.title.clone().into();
        let dismiss: SharedString = t!("bar.dismiss").into_owned().into();
        div()
            .id(("toast", index))
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .flex()
            .flex_col()
            .px(px(10.))
            .py(px(7.))
            .rounded(px(look::R_BUTTON))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.tile)
            .hover(move |s| s.bg(colors.hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(colors.dim)
                    .text_size(look::fs_small())
                    .child(div().flex_1().min_w_0().truncate().child(toast.app.clone()))
                    .child(time)
                    .child(
                        div()
                            .id(("dismiss", index))
                            .role(gpui::Role::Button)
                            .aria_label(dismiss)
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(look::R_TIP))
                            .hover(move |s| s.bg(colors.hover))
                            .child(glyph('\u{E711}'))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                act(cx, move || toasts::dismiss(id));
                            })),
                    ),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(label),
            )
            .child(
                div()
                    .line_clamp(2)
                    .text_color(colors.dim)
                    .child(toast.body.clone()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.close(cx);
                if let Some(program) = program.clone() {
                    after(cx, move || dock::launch(&program, None));
                    cx.background_executor()
                        .spawn(async move { toasts::dismiss(id) })
                        .detach();
                }
            }))
            .into_any_element()
    }

    fn calendar(&self, frame: &Frame, cx: &mut Context<Self>) -> Div {
        let colors = frame.colors;
        let status = &self.status;
        let offset = self.notices.month;
        let (year, month) = month_from(i32::from(status.year), status.month, offset);
        let (first_day, names) = &self.notices.week;
        let lead = (first_weekday(year, month) + 7 - first_day % 7) % 7;
        let days = days_in(year, month);
        let cell = || {
            div()
                .w(px(CELL))
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
        };
        let step = |id: &'static str, code: char, by: i32, label: SharedString| {
            small_button(id, label, colors.hover)
                .child(glyph(code))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.notices.month += by;
                    cx.notify();
                }))
        };
        let head = div()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .px(px(4.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} {year}", toasts::month_name(month))),
            )
            .child(step(
                "month-before",
                '\u{E70E}',
                -1,
                t!("bar.previous_month").into_owned().into(),
            ))
            .child(step(
                "month-after",
                '\u{E70D}',
                1,
                t!("bar.next_month").into_owned().into(),
            ));
        let week = div()
            .flex()
            .text_color(colors.dim)
            .children((0..7).map(|at| {
                let day = (first_day + at) % 7;
                cell().child(names[day as usize].clone())
            }));
        let grid = div().flex().flex_wrap().children((0..42).map(|at| {
            let day = at + 1;
            let (number, this_month) = if at < lead {
                let (y, m) = month_from(year, month, -1);
                (days_in(y, m) + at + 1 - lead, false)
            } else if day - lead > days {
                (day - lead - days, false)
            } else {
                (day - lead, true)
            };
            let today = this_month && offset == 0 && number == u32::from(status.day);
            cell()
                .when(!this_month, |d| d.text_color(colors.dim).opacity(0.6))
                .child(
                    div()
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(look::R_ROUND))
                        .when(today, |d| d.bg(colors.accent).text_color(colors.on_accent))
                        .child(number.to_string()),
                )
        }));
        div()
            .flex()
            .flex_col()
            .px(px(PAD))
            .py(px(8.))
            .border_t_1()
            .border_color(colors.edge)
            .child(head)
            .child(week)
            .child(grid)
    }
}
