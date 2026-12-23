//! The window laid out as Windows' File Explorer: the address row, the command bar and the
//! status bar run across the whole window, outside the pane. The workspace draws them from the
//! active pane (`workspace/render.rs`). A split tab keeps the pane's own rows.

use arke_core::format::{format_count, format_size};
use gpui::{
    AnyElement, App, ClickEvent, Context, FocusHandle, MouseButton, MouseDownEvent, SharedString,
    Window, anchored, deferred, div, point, prelude::*, px,
};
use rust_i18n::t;

use super::toolbar::ToolbarStop as _;
use super::{
    CopyFiles, CutFiles, Explorer, ExplorerEvent, GoBack, GoForward, GoUp, InvertSelection,
    NewFolder, PasteFiles, Refresh, RenameFile, SelectAll, ShowProperties, ViewDetails, ViewMode,
};
use crate::a11y::A11yExt as _;
use crate::settings::SettingsStore;
use crate::shell_icons::glyph;
use crate::theme;
use crate::workspace::TooltipBelowExt as _;

/// Home's part of the address row: its focus handle and its search box.
pub(crate) type HomeRow = (FocusHandle, Option<AnyElement>);

/// The command bar's own menus.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FrameMenu {
    New,
    More,
}

type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button of the address row or the command bar: a glyph, with its name beside it when given.
fn command(
    id: &'static str,
    code: &'static str,
    label: Option<SharedString>,
    menu: bool,
    enabled: bool,
    tip: impl Into<SharedString>,
    press: Press,
) -> AnyElement {
    let tip: SharedString = tip.into();
    let named = label.is_some();
    let color = if enabled {
        theme::text()
    } else {
        theme::text_disabled()
    };
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .a11y_button(tip.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(theme::s_8())
        .h(theme::s_32())
        .min_w(theme::s_32())
        .px(theme::s_8())
        .rounded(theme::s_4())
        .text_color(color)
        .child(glyph(code, theme::fs_15(), color))
        .children(label)
        .when(menu, |d| {
            d.child(glyph("\u{E70D}", theme::scaled_px(8.), color))
        })
        .when(enabled, |d| {
            d.hover(|s| s.bg(theme::wash_strong()))
                .toolbar_button(id, press)
        })
        .when(!named, |d| d.tooltip_below(tip))
        .into_any_element()
}

fn separator() -> AnyElement {
    div()
        .flex_none()
        .w(px(1.))
        .h(theme::s_24())
        .mx(theme::s_6())
        .bg(theme::line())
        .into_any_element()
}

impl Explorer {
    /// Whether the window draws this pane's rows itself, across its whole width.
    pub(crate) fn framed(&self, cx: &App) -> bool {
        theme::explorer_look()
            && !self.pane.split
            && crate::explorer::tabs_in_title_bar(cx)
            && !crate::layout::marks::on()
    }

    /// Esc: closes the command bar's menu; returns whether one was open.
    pub(crate) fn close_frame_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.frame_menu.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    /// The address row and the command bar. `home`: Home covers the pane, which then draws
    /// nothing itself, and there are no files to act on.
    pub(crate) fn render_frame_top(
        &mut self,
        home: Option<HomeRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let at_home = home.is_some();
        let (focus, home_search) = match home {
            Some((focus, search)) => (Some(focus), search),
            None => (None, None),
        };
        self.path_bar.home = focus;
        // The search has a box of its own here, not the path box.
        self.display.search_in_path = false;
        self.note_path_mode(None);

        let address = self.render_frame_address(at_home, home_search, window, cx);
        let commands = self.render_frame_commands(at_home, window, cx);
        let top = div()
            .id("frame-top")
            .flex()
            .flex_col()
            .flex_none()
            .child(address)
            .child(commands);
        if at_home {
            top.into_any_element()
        } else {
            top.key_context("Explorer")
                .map(|d| Self::root_actions(d, cx))
                .into_any_element()
        }
    }

    #[expect(clippy::too_many_lines, reason = "one view, built top to bottom")]
    fn render_frame_address(
        &mut self,
        at_home: bool,
        home_search: Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (can_back, can_forward, can_refresh) = self.nav_state();
        let can_up = !at_home && self.can_go_up(cx);
        let back = div()
            .on_mouse_down(MouseButton::Right, Self::history_on_right_click(true, cx))
            .child(command(
                "back",
                "\u{E72B}",
                None,
                false,
                can_back,
                t!("nav.back").into_owned(),
                Box::new(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.go_back(&GoBack, window, cx);
                })),
            ));
        let forward = div()
            .on_mouse_down(MouseButton::Right, Self::history_on_right_click(false, cx))
            .child(command(
                "forward",
                "\u{E72A}",
                None,
                false,
                can_forward,
                t!("nav.forward").into_owned(),
                Box::new(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.go_forward(&GoForward, window, cx);
                })),
            ));
        let up = command(
            "up",
            "\u{E74A}",
            None,
            false,
            can_up,
            t!("nav.up").into_owned(),
            Box::new(cx.listener(|this, _: &ClickEvent, window, cx| this.go_up(&GoUp, window, cx))),
        );
        let refresh = command(
            "refresh",
            "\u{E72C}",
            None,
            false,
            can_refresh,
            t!("nav.refresh").into_owned(),
            Box::new(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.refresh(&Refresh, window, cx);
            })),
        );
        let path = self.render_path_slot(false, false, window, cx);
        // Without the pane under it, its menus and suggestions are drawn from here.
        let overlays = if at_home {
            self.render_path_overlays(window, cx)
        } else {
            None
        };
        // Home's box also carries its "This PC" tag, so it takes more room.
        let (share, most) = if at_home { (0.34, 460.) } else { (0.26, 380.) };
        let width = (window.viewport_size().width * share).min(theme::scaled_px(most));
        let search = if at_home {
            home_search.map(|search| div().w(width).flex_none().child(search).into_any_element())
        } else {
            let state = self.search_box_state(window, cx);
            self.sync_search_placeholder(width, window, cx);
            Some(
                div()
                    .flex_none()
                    .child(self.render_filter_box(state, width, false, window, cx))
                    .into_any_element(),
            )
        };
        div()
            .id("frame-address")
            .debug_selector(|| "frame-address".to_owned())
            .a11y(gpui::Role::Toolbar, t!("a11y.address"))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(theme::scaled_px(48.))
            .px(theme::s_8())
            .bg(theme::explorer_top())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(theme::s_16())
                    .child(back)
                    .child(forward)
                    .child(up)
                    .child(refresh),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .mx(theme::s_8())
                    // The path box keeps its own menus.
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .child(path),
            )
            .children(search)
            .children(overlays)
            .into_any_element()
    }

    /// A command bar button that opens one of its menus, and the menu while it is open.
    #[expect(clippy::too_many_lines, reason = "one view, built top to bottom")]
    fn frame_menu(&mut self, menu: FrameMenu, enabled: bool, cx: &mut Context<Self>) -> AnyElement {
        let open = self.frame_menu == Some(menu);
        let press: Press = Box::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.frame_menu = (this.frame_menu != Some(menu)).then_some(menu);
            cx.notify();
        }));
        let button = match menu {
            FrameMenu::New => command(
                "cmd-new",
                "\u{ECC8}",
                Some(t!("menu.new").into_owned().into()),
                true,
                enabled,
                t!("menu.new").into_owned(),
                press,
            ),
            FrameMenu::More => command(
                "cmd-more",
                "\u{E712}",
                None,
                false,
                enabled,
                t!("explorer.more").into_owned(),
                press,
            ),
        };
        let root = div().relative().flex_none().child(button);
        if !open {
            return root.into_any_element();
        }
        let viewport = gpui::size(px(10_000.), px(10_000.));
        let scrim = deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("frame-menu-scrim")
                    .w(viewport.width)
                    .h(viewport.height)
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.frame_menu = None;
                            cx.notify();
                        }),
                    ),
            ),
        )
        .with_priority(1);
        let rows = match menu {
            FrameMenu::New => vec![
                Self::frame_menu_row(
                    "new-folder",
                    "\u{E8B7}",
                    t!("menu.new_sub_folder"),
                    cx,
                    |this, w, cx| {
                        this.new_folder(&NewFolder, w, cx);
                    },
                ),
                Self::frame_menu_row(
                    "new-text",
                    "\u{E7C3}",
                    t!("explorer.text_document"),
                    cx,
                    |this, _, cx| this.create_new(super::ops::NewItem::TextFile, None, cx),
                ),
            ],
            FrameMenu::More => vec![
                Self::frame_menu_row(
                    "more-all",
                    "\u{E8B3}",
                    t!("menu.select_all"),
                    cx,
                    |this, w, cx| {
                        this.select_all(&SelectAll, w, cx);
                    },
                ),
                Self::frame_menu_row(
                    "more-invert",
                    "\u{E8AB}",
                    t!("cmd.invert_selection"),
                    cx,
                    |this, w, cx| this.invert_selection(&InvertSelection, w, cx),
                ),
                Self::frame_menu_row(
                    "more-properties",
                    "\u{E946}",
                    t!("menu.properties"),
                    cx,
                    |this, w, cx| this.show_properties(&ShowProperties, w, cx),
                ),
                Self::frame_menu_row(
                    "more-bar",
                    // Ticked while the bar is there.
                    if crate::follow_settings::bar_running() {
                        "\u{E73E}"
                    } else {
                        "\u{E90E}"
                    },
                    t!("bar.toggle"),
                    cx,
                    |_, _, cx| crate::follow_settings::toggle_bar(cx),
                ),
                Self::frame_menu_row(
                    "more-options",
                    "\u{E713}",
                    t!("cmd.open_settings"),
                    cx,
                    |_, w, cx| {
                        w.dispatch_action(Box::new(crate::workspace::OpenSettings), cx);
                    },
                ),
            ],
        };
        let panel = div()
            .flex()
            .flex_col()
            .occlude()
            .w(theme::scaled_px(240.))
            .p(theme::s_4())
            .rounded(theme::r_8())
            .border_1()
            .border_color(theme::line())
            .bg(theme::overlay())
            .shadow(theme::elev_float())
            .children(rows)
            .into_any_element();
        root.child(scrim)
            .child(
                div()
                    .absolute()
                    .top(theme::s_32() + theme::s_4())
                    .left_0()
                    .child(
                        deferred(
                            anchored()
                                .snap_to_window_with_margin(theme::s_8())
                                .child(panel),
                        )
                        .with_priority(2),
                    ),
            )
            .into_any_element()
    }

    fn frame_menu_row(
        id: &'static str,
        code: &'static str,
        label: std::borrow::Cow<'static, str>,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .a11y_button(label.clone().into_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_12())
            .h(theme::s_32())
            .px(theme::s_12())
            .rounded(theme::s_4())
            .hover(|s| s.bg(theme::wash_strong()))
            .child(glyph(code, theme::fs_14(), theme::text()))
            .child(label.into_owned())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.frame_menu = None;
                run(this, window, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    #[expect(clippy::too_many_lines, reason = "one view, built top to bottom")]
    fn render_frame_commands(
        &mut self,
        at_home: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let held = !at_home && self.toolbar.focus.is_focused(window);
        if !at_home {
            self.toolbar
                .begin(held, held && window.last_input_was_keyboard());
        }
        let selected = !at_home && !self.selection.is_empty();
        let can_new = !at_home && self.folder_buttons().1;
        let can_paste = !at_home && self.can_paste_here();
        // Windows' share panel takes files, not folders.
        let can_share = selected && self.menu_targets().iter().all(|(_, is_dir)| !is_dir);
        let new = self.frame_menu(FrameMenu::New, can_new, cx);
        let cut = command(
            "cmd-cut",
            "\u{E8C6}",
            None,
            false,
            selected,
            crate::commands::with_key(t!("sel.cut"), "cut", cx),
            Box::new(cx.listener(|this, _: &ClickEvent, w, cx| this.cut_files(&CutFiles, w, cx))),
        );
        let copy = command(
            "cmd-copy",
            "\u{E8C8}",
            None,
            false,
            selected,
            crate::commands::with_key(t!("sel.copy"), "copy", cx),
            Box::new(cx.listener(|this, _: &ClickEvent, w, cx| this.copy_files(&CopyFiles, w, cx))),
        );
        let paste = command(
            "cmd-paste",
            "\u{E77F}",
            None,
            false,
            can_paste,
            crate::commands::with_key(t!("ctx.paste"), "paste", cx),
            Box::new(cx.listener(|this, _: &ClickEvent, w, cx| {
                this.paste_files(&PasteFiles, w, cx);
            })),
        );
        let rename = command(
            "cmd-rename",
            "\u{E8AC}",
            None,
            false,
            selected,
            crate::commands::with_key(t!("sel.rename"), "rename", cx),
            Box::new(cx.listener(|this, _: &ClickEvent, w, cx| {
                this.rename_file(&RenameFile, w, cx);
            })),
        );
        let share = command(
            "cmd-share",
            "\u{E72D}",
            None,
            false,
            can_share,
            t!("explorer.share").into_owned(),
            Box::new(cx.listener(|this, _: &ClickEvent, _, cx| {
                let targets = this.menu_targets();
                this.share_files(&targets, std::iter::empty(), cx);
            })),
        );
        let delete = command(
            "cmd-delete",
            "\u{E74D}",
            None,
            false,
            selected,
            crate::commands::with_key(t!("sel.delete"), "delete", cx),
            Box::new(cx.listener(Self::delete_clicked)),
        );
        let extract = if at_home {
            None
        } else {
            self.extract_button(false, cx)
        };
        let (sort, view) = if at_home || self.search.mode {
            (
                command(
                    "cmd-sort-idle",
                    "\u{E8CB}",
                    Some(t!("explorer.sort").into_owned().into()),
                    true,
                    false,
                    t!("explorer.sort").into_owned(),
                    Box::new(|_, _, _| {}),
                ),
                command(
                    "cmd-view-idle",
                    "\u{E8FD}",
                    Some(t!("explorer.view").into_owned().into()),
                    true,
                    false,
                    t!("explorer.view").into_owned(),
                    Box::new(|_, _, _| {}),
                ),
            )
        } else {
            (
                self.render_sort_options(window, cx),
                self.render_view_options(false, window, cx),
            )
        };
        let more = self.frame_menu(FrameMenu::More, !at_home, cx);
        let preview = self.display.preview_pane;
        let details = command(
            "cmd-details",
            "\u{E90D}",
            Some(t!("explorer.details").into_owned().into()),
            false,
            !at_home,
            t!("explorer.details").into_owned(),
            Box::new(cx.listener(move |_, _: &ClickEvent, _, cx| {
                SettingsStore::global(cx)
                    .update(cx, |s, cx| s.update(|st| st.preview_pane = !preview, cx));
            })),
        );
        if !at_home && self.toolbar.end() {
            window.request_animation_frame();
        }
        let this = cx.entity().downgrade();
        div()
            .id("frame-commands")
            .debug_selector(|| "frame-commands".to_owned())
            .a11y(gpui::Role::Toolbar, t!("a11y.toolbar"))
            // Only while F6 put the keyboard here, so a click leaves it where it was.
            .when(held, |d| {
                d.key_context("Toolbar")
                    .track_focus(&self.toolbar.focus)
                    .on_key_down(cx.listener(Self::toolbar_key))
                    .on_click(move |event, window, cx| {
                        Self::toolbar_press(&this, event, window, cx);
                    })
            })
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_8())
            .h(theme::scaled_px(48.))
            .px(theme::s_8())
            .bg(theme::paper())
            .border_b_1()
            .border_color(theme::line())
            .text_size(theme::fs_12())
            .child(new)
            .child(separator())
            .child(cut)
            .child(copy)
            .child(paste)
            .child(rename)
            .child(share)
            .child(delete)
            .children(extract)
            .child(separator())
            .child(sort)
            .child(view)
            .child(separator())
            .child(more)
            .child(div().flex_1().min_w(px(0.)))
            .child(details)
            .into_any_element()
    }

    /// The right click of Back and Forward: the history they step through.
    fn history_on_right_click(
        back: bool,
        cx: &Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static + use<> {
        let this = cx.entity().downgrade();
        move |e: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let position = e.position;
            let _ = this.update(cx, |_, cx| {
                cx.emit(ExplorerEvent::HistoryMenu { back, position });
            });
        }
    }

    /// The status bar along the window's bottom, worded as File Explorer words it, and the two
    /// usual views. `listing`: a folder is shown, so there is something to count.
    pub(crate) fn render_frame_status(
        &mut self,
        listing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let info = listing
            .then(|| self.status_texts(cx))
            .flatten()
            .map(|(info, _)| info);
        let count = if listing { self.selection.len() } else { 0 };
        let selection = (count > 0).then(|| {
            let mut text = if count == 1 {
                t!("explorer.selected_one").into_owned()
            } else {
                t!("explorer.selected_many", count = format_count(count)).into_owned()
            };
            if let Some(size) = self.selected_size() {
                text.push_str("  ");
                text.push_str(&format_size(size));
            }
            text
        });
        let bar = |d: gpui::Div| {
            d.w(px(1.))
                .h(theme::s_12())
                .flex_none()
                .bg(theme::line_strong())
        };
        let views = listing.then(|| {
            let icons = self.view_mode == ViewMode::Icons;
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(theme::s_2())
                .child(
                    div()
                        .rounded(theme::s_4())
                        .when(!icons, |d| d.bg(theme::wash_strong()))
                        .child(command(
                            "status-details",
                            "\u{E8FD}",
                            None,
                            false,
                            true,
                            t!("ctx.view_details").into_owned(),
                            Box::new(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.view_details(&ViewDetails, window, cx);
                            })),
                        )),
                )
                .child(
                    div()
                        .rounded(theme::s_4())
                        .when(icons, |d| d.bg(theme::wash_strong()))
                        .child(command(
                            "status-icons",
                            "\u{F0E2}",
                            None,
                            false,
                            true,
                            t!("ctx.view_icons").into_owned(),
                            Box::new(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.show_icons(cx)),
                            ),
                        )),
                )
        });
        div()
            .id("frame-status")
            .debug_selector(|| "frame-status".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_12())
            .h(theme::scaled_px(26.))
            .pl(theme::s_12())
            .pr(theme::s_4())
            .bg(theme::explorer_status())
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .overflow_hidden()
            .children(info.map(|info| {
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_12())
                    .child(info)
                    .child(div().map(bar))
            }))
            .children(selection.map(|text| {
                div()
                    .flex()
                    .items_center()
                    .gap(theme::s_12())
                    .child(text)
                    .child(div().map(bar))
            }))
            .child(div().flex_1().min_w(px(0.)))
            .children(views)
            .into_any_element()
    }
}
