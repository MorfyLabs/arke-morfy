//! The window laid out as File Explorer (`explorer/win_frame.rs`): the address row, the command
//! bar, the status bar and the navigation pane. The look is a process-wide switch, so these tests
//! need a process each, which is how nextest runs them.

use gpui::{Modifiers, px, size};

use super::*;
use crate::explorer::ViewMode;
use crate::settings::{TabLayout, TabStripPlace};

const HERE: &str = r"C:\work";

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    settle(cx);
    let at = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} should be drawn"))
        .center();
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
}

fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn tabs(cx: &mut VisualTestContext, layout: TabLayout) {
    cx.update(|_, cx| {
        crate::settings::SettingsStore::global(cx).update(cx, |s, cx| {
            s.update(
                |st| {
                    st.tab_layout = layout;
                    st.tab_strip_place = TabStripPlace::TitleBar;
                },
                cx,
            );
        });
    });
    settle(cx);
}

/// A window with the File Explorer look, on a folder with two files and a folder.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, Entity<Explorer>, &mut VisualTestContext) {
    crate::theme::set_explorer_look();
    let fs = FakeFs::new();
    fs.insert_dir(
        HERE,
        vec![dir("inside"), file("a.txt", 3), file("b.txt", 5)],
    );
    fs.insert_dir(r"C:\work\inside", vec![]);
    // The folder and the file the menu makes show up as Windows would make them.
    let shell = std::sync::Arc::new(FakeShell::default());
    apply_to_fake_fs(&fs, &shell);
    let (ws, cx) = setup_workspace_with(cx, fs, shell, HERE);
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(HERE));
    cx.simulate_resize(size(px(1280.), px(720.)));
    tabs(cx, TabLayout::Horizontal);
    (ws, view, cx)
}

#[gpui::test]
fn the_window_has_file_explorers_rows(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    for selector in [
        "frame-address",
        "frame-commands",
        "frame-status",
        "cmd-new",
        "cmd-cut",
        "cmd-copy",
        "cmd-paste",
        "cmd-rename",
        "cmd-share",
        "cmd-delete",
        "cmd-more",
        "cmd-details",
        "status-details",
        "status-icons",
    ] {
        assert!(drawn(cx, selector), "{selector}");
    }
}

#[gpui::test]
fn the_tabs_in_the_sidebar_keep_arkes_own_window(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    tabs(cx, TabLayout::Vertical);
    assert!(!drawn(cx, "frame-commands"));
    assert!(!drawn(cx, "frame-status"));
    assert!(!drawn(cx, "explorer:This PC"), "the sidebar holds the tabs");
}

#[gpui::test]
fn the_new_menu_makes_a_folder_and_starts_naming_it(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    click(cx, "cmd-new");
    assert!(drawn(cx, "new-folder") && drawn(cx, "new-text"));
    click(cx, "new-folder");
    assert!(!drawn(cx, "new-folder"), "the menu closes");
    wait_until(cx, &view, "renaming the new folder", |v| {
        v.renaming.is_some()
    });
}

#[gpui::test]
fn escape_and_a_click_outside_close_the_command_menu(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    cx.update(|window, cx| {
        let focus = gpui::Focusable::focus_handle(view.read(cx), cx);
        window.focus(&focus, cx);
    });
    click(cx, "cmd-more");
    assert!(drawn(cx, "more-all"));
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(!drawn(cx, "more-all"), "Esc closes the menu");

    click(cx, "cmd-more");
    assert!(drawn(cx, "more-all"));
    click(cx, "frame-status");
    assert!(!drawn(cx, "more-all"), "a click outside closes the menu");

    click(cx, "cmd-more");
    click(cx, "more-all");
    assert_eq!(view.update(cx, |v, _| v.selection.len()), 3);
}

#[gpui::test]
fn the_command_bar_acts_on_the_selected_file(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    // Nothing selected: the buttons do nothing.
    click(cx, "cmd-rename");
    assert!(view.update(cx, |v, _| v.renaming.is_none()));
    click(cx, "name:a.txt");
    assert_eq!(view.update(cx, |v, _| selected_names(v)), ["a.txt"]);
    click(cx, "cmd-rename");
    wait_until(cx, &view, "renaming", |v| v.renaming.is_some());
}

#[gpui::test]
fn the_typed_name_is_what_the_new_folder_gets(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    click(cx, "cmd-new");
    click(cx, "new-folder");
    wait_until(cx, &view, "renaming the new folder", |v| {
        v.renaming.is_some()
    });
    settle(cx);
    cx.simulate_input("projects");
    cx.simulate_keystrokes("enter");
    wait_until(cx, &view, "the named folder", |v| {
        v.renaming.is_none() && names(v).iter().any(|n| n == "projects")
    });
}

#[gpui::test]
fn the_address_bar_goes_to_a_typed_path(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    cx.update(|window, cx| {
        let focus = gpui::Focusable::focus_handle(view.read(cx), cx);
        window.focus(&focus, cx);
    });
    settle(cx);
    cx.simulate_keystrokes("ctrl-l");
    settle(cx);
    cx.simulate_input(r"C:\work\inside");
    cx.simulate_keystrokes("enter");
    wait_until(cx, &view, "the typed folder", loaded(r"C:\work\inside"));
}

#[gpui::test]
fn the_search_box_narrows_the_folder(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    assert!(drawn(cx, "name:b.txt"));
    click(cx, "filter-box");
    cx.simulate_input("a.t");
    settle(cx);
    assert_eq!(view.update(cx, |v, _| v.query.clone()), "a.t");
    assert!(drawn(cx, "name:a.txt"));
    assert!(!drawn(cx, "name:b.txt"));
}

#[gpui::test]
fn the_status_bar_switches_the_view(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    click(cx, "status-icons");
    assert!(view.update(cx, |v, _| v.view_mode == ViewMode::Icons));
    click(cx, "status-details");
    assert!(view.update(cx, |v, _| v.view_mode == ViewMode::Details));
}

#[gpui::test]
fn the_navigation_pane_folds_this_pc(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    assert!(drawn(cx, "explorer:Home"));
    assert!(drawn(cx, "explorer:This PC"));
    assert!(drawn(cx, "explorer:Network"));
    click(cx, "explorer:This PC");
    click(cx, "explorer:This PC");
    assert!(drawn(cx, "explorer:Network"));
}

/// Settings saved by the original Arke take the File Explorer look once; a choice made after
/// that stays.
#[test]
fn original_arkes_settings_take_the_look_once() {
    crate::theme::set_explorer_look();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(
        &path,
        r#"{"version":4,"tab_strip_place":"own_row","accent":"arke","material":"mica"}"#,
    )
    .unwrap();
    let loaded = crate::settings::load(&path).unwrap();
    assert_eq!(loaded.tab_strip_place, TabStripPlace::TitleBar);
    assert!(loaded.morfy_look);

    std::fs::write(
        &path,
        r#"{"version":4,"morfy_look":true,"tab_strip_place":"own_row"}"#,
    )
    .unwrap();
    let loaded = crate::settings::load(&path).unwrap();
    assert_eq!(loaded.tab_strip_place, TabStripPlace::OwnRow);
}
