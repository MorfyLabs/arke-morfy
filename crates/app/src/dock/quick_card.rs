//! The bar's quick settings: tiles, the brightness and the volume, and the battery, as Windows
//! lays its own out: the six most used tiles first and six more a scroll away, and a page each
//! for the networks, the Bluetooth devices, accessibility and the sound outputs.

use std::path::Path;
use std::time::Duration;

use arke_ui::theme::bar as look;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent,
    ScrollEvent, SharedString, Stateful, Window, div, prelude::*, px,
};
use rust_i18n::t;

use super::{Bar, Card, Frame, after, battery_glyph, glyph, refresh_every};
use crate::platform::sys::dock::{self, Shortcut};
use crate::platform::sys::quick::{self, Network, Quick, Volume, Wireless};

pub(super) const WIDTH: f32 = 328.;
pub(super) const HEIGHT: f32 = 312.;
const PAD: f32 = 14.;
const BETWEEN_TILES: f32 = 8.;
const TILE_WIDTH: f32 = (WIDTH - 2. * PAD - 2. - 2. * BETWEEN_TILES) / 3.;
const TILE_HEIGHT: f32 = 40.;
/// Two rows of tiles with their names.
const TILES_HEIGHT: f32 = 154.;
/// The button at each end of a slider, and the space beside it.
const END: f32 = 28.;
const END_GAP: f32 = 8.;
const TRACK: f32 = WIDTH - 2. * (PAD + 1. + END + END_GAP);
const KNOB: f32 = 14.;
const EVERY: Duration = Duration::from_millis(2000);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Main,
    Wifi,
    Bluetooth,
    Access,
    Outputs,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slider {
    Brightness,
    Volume,
}

#[derive(Default)]
pub(super) struct State {
    read: Quick,
    loaded: bool,
    dragging: Option<Slider>,
    /// Asked for and not yet written.
    volume_wanted: Option<Volume>,
    brightness_wanted: Option<u8>,
    writing: bool,
    /// The second page of tiles is the one showing.
    more_tiles: bool,
    /// Which radios were on before airplane mode: Wi-Fi, Bluetooth.
    before_airplane: Option<(bool, bool)>,
}

impl State {
    /// Airplane mode here is both radios off.
    fn airplane(&self) -> bool {
        let read = &self.read;
        (read.wifi.is_some() || read.bluetooth.is_some())
            && read.wifi != Some(true)
            && read.bluetooth != Some(true)
    }
}

/// What was just read, keeping the slider that is in the user's hand.
fn apply(bar: &mut Bar, mut read: Quick) {
    let state = &mut bar.quick;
    if state.dragging == Some(Slider::Volume) || state.writing {
        read.volume = state.read.volume;
    }
    if state.dragging == Some(Slider::Brightness) || state.writing {
        read.brightness = state.read.brightness;
    }
    state.read = read;
    state.loaded = true;
}

pub(super) fn opened(bar: &mut Bar, cx: &mut Context<Bar>) {
    bar.quick.dragging = None;
    bar.quick.more_tiles = false;
    cx.background_executor()
        .spawn(async { quick::scan() })
        .detach();
    refresh_every(EVERY, quick::read, apply, bar.opening, cx);
}

/// Changes something in the background, then reads the card's state anew.
fn act(cx: &mut Context<Bar>, work: impl FnOnce() + Send + 'static) {
    cx.spawn(async move |this, cx| {
        let read = cx
            .background_executor()
            .spawn(async move {
                work();
                quick::read()
            })
            .await;
        let _ = this.update(cx, |bar, cx| {
            apply(bar, read);
            cx.notify();
        });
    })
    .detach();
}

/// Writes the newest volume and brightness asked for, one write at a time.
fn write(bar: &mut Bar, cx: &mut Context<Bar>) {
    let state = &mut bar.quick;
    if state.writing || (state.volume_wanted.is_none() && state.brightness_wanted.is_none()) {
        return;
    }
    let volume = state.volume_wanted.take();
    let brightness = state.brightness_wanted.take();
    state.writing = true;
    cx.spawn(async move |this, cx| {
        cx.background_executor()
            .spawn(async move {
                if let Some(volume) = volume {
                    quick::set_volume(volume);
                }
                if let Some(brightness) = brightness {
                    quick::set_brightness(brightness);
                }
            })
            .await;
        let _ = this.update(cx, |bar, cx| {
            bar.quick.writing = false;
            write(bar, cx);
        });
    })
    .detach();
}

/// Puts the slider being held where the pointer is, `x` from the window's left edge.
fn drag(bar: &mut Bar, x: f32, cx: &mut Context<Bar>) {
    let Some(slider) = bar.quick.dragging else {
        return;
    };
    let Some((left, _, _)) = bar.card_area(bar.width) else {
        return;
    };
    let share = ((x - left - 1. - PAD - END - END_GAP) / TRACK).clamp(0., 1.);
    match slider {
        Slider::Brightness => {
            let percent = (share * 100.).round() as u8;
            bar.quick.read.brightness = Some(percent);
            bar.quick.brightness_wanted = Some(percent);
        }
        Slider::Volume => {
            let volume = Volume {
                level: share,
                muted: false,
            };
            bar.quick.read.volume = Some(volume);
            bar.quick.volume_wanted = Some(volume);
        }
    }
    write(bar, cx);
    cx.notify();
}

/// The handler of a click that changes something of the card.
fn click(
    cx: &mut Context<Bar>,
    run: impl Fn(&mut Bar, &mut Context<Bar>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static {
    cx.listener(move |bar, _: &ClickEvent, _, cx| {
        run(bar, cx);
        cx.notify();
    })
}

fn go(page: Page) -> impl Fn(&mut Bar, &mut Context<Bar>) {
    move |bar, cx| {
        bar.open = Some(Card::Quick(page));
        if page == Page::Wifi {
            cx.background_executor()
                .spawn(async { quick::scan() })
                .detach();
        }
    }
}

fn open_uri(uri: &'static str) -> impl Fn(&mut Bar, &mut Context<Bar>) {
    move |bar, cx| {
        bar.close(cx);
        after(cx, move || dock::launch(Path::new(uri), None));
    }
}

fn button(
    id: impl Into<gpui::ElementId>,
    label: SharedString,
    look_: &look::Colors,
) -> Stateful<Div> {
    let hover = look_.hover;
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex()
        .items_center()
        .rounded(px(look::R_BUTTON))
        .hover(move |s| s.bg(hover))
}

fn text(key: std::borrow::Cow<'static, str>) -> SharedString {
    key.into_owned().into()
}

/// What a click on a tile does.
type Click = dyn Fn(&ClickEvent, &mut Window, &mut gpui::App);

/// A tile with its name under it; `more` opens its page.
fn tile(
    id: &'static str,
    code: char,
    label: SharedString,
    on: bool,
    colors: &look::Colors,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    more: Option<Box<Click>>,
) -> Div {
    let (fill, ink) = if on {
        (colors.accent, colors.on_accent)
    } else {
        (colors.tile, colors.text)
    };
    let edge = colors.edge;
    let half = move |id: (&'static str, usize), name: SharedString| {
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(name)
            .flex()
            .flex_1()
            .h_full()
            .items_center()
            .justify_center()
            .text_size(look::fs_tile())
            .hover(move |s| s.bg(edge))
    };
    let face = div()
        .flex()
        .h(px(TILE_HEIGHT))
        .overflow_hidden()
        .rounded(px(look::R_BUTTON))
        .border_1()
        .border_color(colors.edge)
        .bg(fill)
        .text_color(ink)
        .child(
            half((id, 0), label.clone())
                .child(glyph(code))
                .on_click(toggle),
        )
        .children(more.map(|more| {
            half((id, 1), label.clone())
                .border_l_1()
                .border_color(colors.edge)
                .child(glyph('\u{E76C}').text_size(look::fs_small()))
                .on_click(move |event, window, cx| more(event, window, cx))
        }));
    div()
        .w(px(TILE_WIDTH))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(face)
        .child(
            div()
                .h(px(30.))
                .w_full()
                .text_center()
                .text_size(look::fs_small())
                .line_height(px(14.))
                .line_clamp(2)
                .child(label),
        )
}

impl Bar {
    pub(super) fn quick_card(
        &self,
        base: Stateful<Div>,
        page: Page,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = base
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    drag(this, f32::from(event.position.x), cx);
                } else {
                    this.quick.dragging = None;
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.quick.dragging = None),
            );
        match page {
            Page::Main => self.quick_main(base, frame, cx),
            Page::Wifi => self.wifi_page(base, frame, cx),
            Page::Bluetooth => self.bluetooth_page(base, frame, cx),
            Page::Access => self.access_page(base, frame, cx),
            Page::Outputs => self.outputs_page(base, frame, cx),
        }
    }

    #[expect(clippy::too_many_lines, reason = "one tree of elements")]
    fn quick_main(&self, base: Stateful<Div>, frame: &Frame, cx: &mut Context<Self>) -> AnyElement {
        let colors = frame.colors;
        let read = &self.quick.read;
        let network = read.networks.iter().find(|n| n.connected);
        let wifi_on = read.wifi == Some(true);
        let bluetooth_on = read.bluetooth == Some(true);
        let airplane = self.quick.airplane();
        let row = || div().flex().gap(px(BETWEEN_TILES));

        let first = row()
            .child(tile(
                "wifi",
                '\u{E701}',
                network.map_or_else(|| "Wi-Fi".into(), |n| n.name.clone().into()),
                wifi_on,
                &colors,
                click(cx, move |bar, cx| {
                    bar.quick.read.wifi = bar.quick.read.wifi.map(|_| !wifi_on);
                    act(cx, move || quick::set_wireless(Wireless::Wifi, !wifi_on));
                }),
                Some(Box::new(click(cx, go(Page::Wifi)))),
            ))
            .child(tile(
                "bluetooth",
                '\u{E702}',
                "Bluetooth".into(),
                bluetooth_on,
                &colors,
                click(cx, move |bar, cx| {
                    bar.quick.read.bluetooth = bar.quick.read.bluetooth.map(|_| !bluetooth_on);
                    act(cx, move || {
                        quick::set_wireless(Wireless::Bluetooth, !bluetooth_on);
                    });
                }),
                Some(Box::new(click(cx, go(Page::Bluetooth)))),
            ))
            .child(tile(
                "airplane",
                '\u{E709}',
                text(t!("bar.airplane")),
                airplane,
                &colors,
                click(cx, move |bar, cx| {
                    let state = &mut bar.quick;
                    let (wifi, bluetooth) = if airplane {
                        state.before_airplane.take().unwrap_or((true, true))
                    } else {
                        state.before_airplane = Some((
                            state.read.wifi == Some(true),
                            state.read.bluetooth == Some(true),
                        ));
                        (false, false)
                    };
                    state.read.wifi = state.read.wifi.map(|_| wifi);
                    state.read.bluetooth = state.read.bluetooth.map(|_| bluetooth);
                    act(cx, move || {
                        quick::set_wireless(Wireless::Wifi, wifi);
                        quick::set_wireless(Wireless::Bluetooth, bluetooth);
                    });
                }),
                None,
            ));

        let saver = read.saver;
        let captions = read.captions;
        let second = row()
            .child(tile(
                "access",
                '\u{E776}',
                text(t!("bar.accessibility")),
                false,
                &colors,
                click(cx, go(Page::Access)),
                Some(Box::new(click(cx, go(Page::Access)))),
            ))
            .child(tile(
                "saver",
                '\u{E863}',
                text(t!("bar.saver")),
                saver,
                &colors,
                click(cx, move |bar, cx| {
                    bar.quick.read.saver = !saver;
                    act(cx, move || quick::set_saver(!saver));
                }),
                None,
            ))
            .child(tile(
                "captions",
                '\u{E7F0}',
                text(t!("bar.captions")),
                captions,
                &colors,
                click(cx, |bar, cx| {
                    bar.close(cx);
                    after(cx, || dock::send(Shortcut::Captions));
                }),
                None,
            ));

        let tiles = if self.quick.more_tiles {
            self.more_tiles(frame, cx)
        } else {
            [first, second]
        };

        let brightness = read.brightness.map(|percent| {
            self.slider(
                Slider::Brightness,
                glyph('\u{E706}')
                    .text_size(look::fs_tile())
                    .into_any_element(),
                None,
                f32::from(percent) / 100.,
                text(t!("bar.brightness")),
                frame,
                cx,
            )
        });
        let volume = read.volume.map(|volume| {
            let code = if volume.muted || volume.level == 0. {
                '\u{E74F}'
            } else {
                '\u{E767}'
            };
            let mute = button("mute", text(t!("bar.mute")), &colors)
                .size(px(END))
                .justify_center()
                .text_size(look::fs_tile())
                .child(glyph(code))
                .on_click(click(cx, move |bar, cx| {
                    let volume = Volume {
                        muted: !volume.muted,
                        ..volume
                    };
                    bar.quick.read.volume = Some(volume);
                    bar.quick.volume_wanted = Some(volume);
                    write(bar, cx);
                }))
                .into_any_element();
            let outputs = button("outputs", text(t!("bar.outputs")), &colors)
                .size(px(END))
                .justify_center()
                .child(glyph('\u{E76C}').text_size(look::fs_small()))
                .on_click(click(cx, go(Page::Outputs)))
                .into_any_element();
            self.slider(
                Slider::Volume,
                mute,
                Some(outputs),
                if volume.muted { 0. } else { volume.level },
                text(t!("bar.volume")),
                frame,
                cx,
            )
        });

        let status = &self.status;
        let battery = status.battery.map(|percent| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(glyph(battery_glyph(percent, status.charging)).text_size(look::fs_tile()))
                .child(format!("{percent}%"))
        });
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(PAD))
            .h(px(42.))
            .border_t_1()
            .border_color(colors.edge)
            .child(div().children(battery))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        button("taskbar", text(t!("bar.taskbar")), &colors)
                            .gap(px(6.))
                            .px(px(8.))
                            .h(px(END))
                            .text_color(colors.dim)
                            .child(glyph('\u{E7F4}'))
                            .child(text(t!("bar.taskbar")))
                            .on_click(click(cx, Self::peek_taskbar)),
                    )
                    .child(
                        button("settings", text(t!("bar.settings")), &colors)
                            .size(px(END))
                            .justify_center()
                            .text_size(look::fs_tile())
                            .child(glyph('\u{E713}'))
                            .on_click(click(cx, open_uri("ms-settings:"))),
                    ),
            );

        base.child(
            div()
                .flex()
                .flex_col()
                .relative()
                .gap(px(6.))
                .h(px(PAD + TILES_HEIGHT))
                .flex_none()
                .px(px(PAD))
                .pt(px(PAD))
                .children(tiles)
                .child(self.dots(frame, cx))
                .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                    // Down shows the second page, up the first, as Windows' own does.
                    let moved = event.delta.pixel_delta(window.line_height()).y;
                    if moved != px(0.) {
                        this.quick.more_tiles = moved < px(0.);
                        cx.notify();
                    }
                })),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(6.))
                .px(px(PAD))
                .border_t_1()
                .border_color(colors.edge)
                .children(brightness)
                .children(volume),
        )
        .child(footer)
        .into_any_element()
    }

    /// The two dots at the side that say which page of tiles shows, and turn to it.
    fn dots(&self, frame: &Frame, cx: &mut Context<Self>) -> Div {
        let colors = frame.colors;
        let dot = |more: bool, id: &'static str, label: SharedString| {
            let color = if self.quick.more_tiles == more {
                colors.text
            } else {
                colors.track
            };
            div()
                .id(id)
                .role(gpui::Role::Button)
                .aria_label(label)
                .flex()
                .justify_center()
                .py(px(3.))
                .w(px(PAD - 2.))
                .child(div().size(px(6.)).rounded(px(look::R_ROUND)).bg(color))
        };
        div()
            .absolute()
            .right(px(1.))
            .top(px(PAD + 26.))
            .flex()
            .flex_col()
            .child(
                dot(false, "tiles-first", text(t!("bar.back"))).on_click(click(cx, |bar, _| {
                    bar.quick.more_tiles = false;
                })),
            )
            .child(
                dot(true, "tiles-more", text(t!("bar.more_settings"))).on_click(click(
                    cx,
                    |bar, _| {
                        bar.quick.more_tiles = true;
                    },
                )),
            )
    }

    /// The second page: what is used less.
    fn more_tiles(&self, frame: &Frame, cx: &mut Context<Self>) -> [Div; 2] {
        let colors = frame.colors;
        let read = &self.quick.read;
        let row = || div().flex().gap(px(BETWEEN_TILES));
        let night = read.night_light;
        let hotspot = read.hotspot;
        let first = row()
            .child(tile(
                "night",
                '\u{F08C}',
                text(t!("bar.night_light")),
                night == Some(true),
                &colors,
                click(cx, move |bar, cx| match night {
                    Some(on) => {
                        bar.quick.read.night_light = Some(!on);
                        act(cx, move || quick::set_night_light(!on));
                    }
                    None => open_uri("ms-settings:nightlight")(bar, cx),
                }),
                None,
            ))
            .child(tile(
                "hotspot",
                '\u{E704}',
                text(t!("bar.hotspot")),
                hotspot == Some(true),
                &colors,
                click(cx, move |bar, cx| match hotspot {
                    Some(on) => {
                        bar.quick.read.hotspot = Some(!on);
                        act(cx, move || quick::set_hotspot(!on));
                    }
                    None => open_uri("ms-settings:network-mobilehotspot")(bar, cx),
                }),
                None,
            ))
            .child(tile(
                "nearby",
                '\u{E72D}',
                text(t!("bar.nearby")),
                read.nearby,
                &colors,
                click(cx, open_uri("ms-settings:crossdevice")),
                None,
            ));
        let second = row()
            .child(tile(
                "cast",
                '\u{EC15}',
                text(t!("bar.cast")),
                false,
                &colors,
                click(cx, |bar, cx| {
                    bar.close(cx);
                    after(cx, || dock::send(Shortcut::Cast));
                }),
                None,
            ))
            .child(tile(
                "project",
                '\u{EBC6}',
                text(t!("bar.project")),
                false,
                &colors,
                click(cx, open_uri("DisplaySwitch.exe")),
                None,
            ))
            .child(tile(
                "vpn",
                '\u{E705}',
                "VPN".into(),
                false,
                &colors,
                click(cx, open_uri("ms-settings:network-vpn")),
                None,
            ));
        [first, second]
    }

    /// A slider with a button or a glyph before it and, for the volume, one after.
    #[expect(clippy::unused_self, reason = "a part of the card like the others")]
    fn slider(
        &self,
        which: Slider,
        before: AnyElement,
        after_it: Option<AnyElement>,
        share: f32,
        label: SharedString,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = frame.colors;
        let at = share.clamp(0., 1.) * TRACK;
        let line = |width: f32, color| {
            div()
                .absolute()
                .left_0()
                .top(px(10.))
                .h(px(4.))
                .w(px(width))
                .rounded(px(look::R_ROUND))
                .bg(color)
        };
        let id: &'static str = match which {
            Slider::Brightness => "brightness",
            Slider::Volume => "volume",
        };
        div()
            .flex()
            .items_center()
            .gap(px(END_GAP))
            .child(
                div()
                    .size(px(END))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(before),
            )
            .child(
                div()
                    .id(id)
                    .role(gpui::Role::Slider)
                    .aria_label(label)
                    .relative()
                    .w(px(TRACK))
                    .h(px(24.))
                    .child(line(TRACK, colors.track))
                    .child(line(at, colors.accent))
                    .child(
                        div()
                            .absolute()
                            .left(px((at - KNOB / 2.).clamp(0., TRACK - KNOB)))
                            .top(px((24. - KNOB) / 2.))
                            .size(px(KNOB))
                            .rounded(px(look::R_ROUND))
                            .border_1()
                            .border_color(colors.edge)
                            .bg(colors.accent),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.quick.dragging = Some(which);
                            drag(this, f32::from(event.position.x), cx);
                        }),
                    ),
            )
            .child(div().size(px(END)).children(after_it))
    }

    /// A page: a way back, its title, a list and the way to Windows' own settings.
    #[expect(clippy::unused_self, reason = "a part of the card like the others")]
    fn page(
        &self,
        base: Stateful<Div>,
        title: SharedString,
        switch: Option<AnyElement>,
        rows: Vec<AnyElement>,
        more: &'static str,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = frame.colors;
        base.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .h(px(44.))
                .border_b_1()
                .border_color(colors.edge)
                .child(
                    button("back", text(t!("bar.back")), &colors)
                        .size(px(END))
                        .justify_center()
                        .child(glyph('\u{E72B}'))
                        .on_click(click(cx, go(Page::Main))),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(look::fs_title())
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .children(switch),
        )
        .child(
            div()
                .id("rows")
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(2.))
                .p(px(6.))
                .overflow_y_scroll()
                .children(rows),
        )
        .child(
            button("more", text(t!("bar.more_settings")), &colors)
                .mx(px(6.))
                .mb(px(6.))
                .px(px(10.))
                .h(px(30.))
                .text_color(colors.dim)
                .child(text(t!("bar.more_settings")))
                .on_click(click(cx, open_uri(more))),
        )
        .into_any_element()
    }

    /// The on and off button at the head of a radio's page.
    #[expect(clippy::unused_self, reason = "a part of the card like the others")]
    fn radio_switch(
        &self,
        wireless: Wireless,
        on: Option<bool>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let on = on?;
        let colors = frame.colors;
        let label = if on { t!("bar.on") } else { t!("bar.off") };
        Some(
            button("radio", text(label.clone()), &colors)
                .px(px(10.))
                .h(px(26.))
                .bg(if on { colors.accent } else { colors.tile })
                .text_color(if on { colors.on_accent } else { colors.text })
                .child(text(label))
                .on_click(click(cx, move |_, cx| {
                    act(cx, move || quick::set_wireless(wireless, !on));
                }))
                .into_any_element(),
        )
    }

    /// A line of a page's list.
    #[expect(clippy::unused_self, reason = "a part of the card like the others")]
    fn row(
        &self,
        index: usize,
        code: char,
        name: SharedString,
        note: Option<SharedString>,
        frame: &Frame,
    ) -> Stateful<Div> {
        let colors = frame.colors;
        button(("row", index), name.clone(), &colors)
            .flex_none()
            .gap(px(10.))
            .px(px(10.))
            .h(px(34.))
            .child(glyph(code).text_size(look::fs_tile()))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(note.map(|note| div().flex_none().text_color(colors.dim).child(note)))
    }

    fn note(text_: SharedString, frame: &Frame) -> AnyElement {
        div()
            .px(px(10.))
            .py(px(8.))
            .text_color(frame.colors.dim)
            .child(text_)
            .into_any_element()
    }

    fn wifi_page(&self, base: Stateful<Div>, frame: &Frame, cx: &mut Context<Self>) -> AnyElement {
        let read = &self.quick.read;
        let mut rows: Vec<AnyElement> = read
            .networks
            .iter()
            .enumerate()
            .map(|(index, network)| {
                let note = if network.connected {
                    Some(text(t!("bar.connected")))
                } else if network.secured && network.profile.is_empty() {
                    // Needs a password, which Windows' own list asks for.
                    Some("\u{1F512}".into())
                } else {
                    None
                };
                let Network {
                    profile, connected, ..
                } = network.clone();
                self.row(
                    index,
                    wifi_glyph(network.signal),
                    network.name.clone().into(),
                    note,
                    frame,
                )
                .on_click(click(cx, move |bar, cx| {
                    if connected {
                        return;
                    }
                    if profile.is_empty() {
                        open_uri("ms-availablenetworks:")(bar, cx);
                    } else {
                        let profile = profile.clone();
                        act(cx, move || quick::join(&profile));
                    }
                }))
                .into_any_element()
            })
            .collect();
        if read.networks_refused {
            rows.push(Self::note(text(t!("bar.location")), frame));
        } else if rows.is_empty() {
            rows.push(Self::note(text(t!("bar.no_networks")), frame));
        }
        let switch = self.radio_switch(Wireless::Wifi, read.wifi, frame, cx);
        self.page(
            base,
            "Wi-Fi".into(),
            switch,
            rows,
            "ms-settings:network-wifi",
            frame,
            cx,
        )
    }

    fn bluetooth_page(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let read = &self.quick.read;
        let mut rows: Vec<AnyElement> = read
            .devices
            .iter()
            .enumerate()
            .map(|(index, device)| {
                let note = device.connected.then(|| text(t!("bar.connected")));
                self.row(index, '\u{E702}', device.name.clone().into(), note, frame)
                    .on_click(click(cx, open_uri("ms-settings:bluetooth")))
                    .into_any_element()
            })
            .collect();
        if rows.is_empty() {
            rows.push(Self::note(text(t!("bar.no_devices")), frame));
        }
        let switch = self.radio_switch(Wireless::Bluetooth, read.bluetooth, frame, cx);
        self.page(
            base,
            "Bluetooth".into(),
            switch,
            rows,
            "ms-settings:bluetooth",
            frame,
            cx,
        )
    }

    fn access_page(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let magnifier = self
            .row(0, '\u{E71E}', text(t!("bar.magnifier")), None, frame)
            .on_click(click(cx, |bar, cx| {
                bar.close(cx);
                after(cx, || dock::send(Shortcut::Magnifier));
            }));
        let narrator = self
            .row(1, '\u{E7F6}', text(t!("bar.narrator")), None, frame)
            .on_click(click(cx, |bar, cx| {
                bar.close(cx);
                after(cx, || dock::send(Shortcut::Narrator));
            }));
        let keyboard = self
            .row(2, '\u{E765}', text(t!("bar.keyboard")), None, frame)
            .on_click(click(cx, open_uri("osk.exe")));
        let rows = vec![
            magnifier.into_any_element(),
            narrator.into_any_element(),
            keyboard.into_any_element(),
        ];
        self.page(
            base,
            text(t!("bar.accessibility")),
            None,
            rows,
            "ms-settings:easeofaccess",
            frame,
            cx,
        )
    }

    fn outputs_page(
        &self,
        base: Stateful<Div>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = self
            .quick
            .read
            .outputs
            .iter()
            .enumerate()
            .map(|(index, output)| {
                let code = if output.current {
                    '\u{E73E}'
                } else {
                    '\u{E7F5}'
                };
                let id = output.id.clone();
                self.row(index, code, output.name.clone().into(), None, frame)
                    .on_click(click(cx, move |_, cx| {
                        let id = id.clone();
                        act(cx, move || quick::set_output(&id));
                    }))
                    .into_any_element()
            })
            .collect();
        self.page(
            base,
            text(t!("bar.outputs")),
            None,
            rows,
            "ms-settings:sound",
            frame,
            cx,
        )
    }
}

/// Windows' Wi-Fi glyph for a signal, in four steps.
fn wifi_glyph(signal: u32) -> char {
    match signal {
        0..=25 => '\u{E872}',
        26..=50 => '\u{E873}',
        51..=75 => '\u{E874}',
        _ => '\u{E701}',
    }
}
