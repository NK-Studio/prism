//! A dropdown in a dialog window opens the platform's menu, which floats past the window's edges
//! (the window keeps its size). Here the menu is a stand-in that records what it was asked.

use std::sync::{Arc, Mutex};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use crate::native_list::{self, PopupListFn, Request};

fn options() -> Vec<(usize, &'static str)> {
    vec![(0, "Normal"), (1, "Dissolve"), (2, "Darken")]
}

struct Dialog {
    selected: usize,
    native: bool,
    changes: usize,
}

/// A small dialog window with one dropdown; `native`: the window may use the platform's menu.
fn dialog(native: bool) -> Harness<'static, Dialog> {
    let options = options();
    Harness::builder().with_size(egui::vec2(300.0, 120.0)).with_max_steps(64).build_ui_state(
        move |ui, d: &mut Dialog| {
            native_list::allow(ui.ctx(), d.native);
            if crate::widgets::dropdown(ui, "mode", &mut d.selected, &options, 170.0) {
                d.changes += 1;
            }
        },
        Dialog { selected: 0, native, changes: 0 },
    )
}

/// A menu that records its request and picks `answer`.
fn menu(answer: Option<usize>) -> (PopupListFn, Arc<Mutex<Vec<Request>>>) {
    let asked: Arc<Mutex<Vec<Request>>> = Arc::default();
    let log = asked.clone();
    let show: PopupListFn = Box::new(move |req, reply| {
        log.lock().unwrap().push(req);
        reply(answer);
    });
    (show, asked)
}

fn click_and_show(h: &mut Harness<'_, Dialog>, show: &mut PopupListFn) {
    h.run_steps(2);
    h.get_by_role(Role::ComboBox).click();
    h.run_steps(2);
    native_list::perform(Some(show), &h.ctx);
    h.run_steps(2);
}

#[test]
fn a_dialog_dropdown_opens_the_platform_menu_and_takes_its_choice() {
    let mut h = dialog(true);
    let (mut show, asked) = menu(Some(2));
    click_and_show(&mut h, &mut show);
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].items, ["Normal", "Dissolve", "Darken"]);
    assert_eq!(asked[0].selected, Some(0));
    assert!(asked[0].at.width() >= 170.0 && asked[0].at.height() > 0.0, "{:?}", asked[0].at);
    assert!(!egui::Popup::is_any_open(&h.ctx), "no list inside the window");
    assert_eq!((h.state().selected, h.state().changes), (2, 1));
    let shown = h.get_by_role(Role::ComboBox).accesskit_node().value();
    assert_eq!(shown.as_deref(), Some("Darken"));
}

#[test]
fn a_menu_closed_without_a_choice_changes_nothing() {
    let mut h = dialog(true);
    let (mut show, asked) = menu(None);
    click_and_show(&mut h, &mut show);
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!((h.state().selected, h.state().changes), (0, 0));
    // And it opens again.
    click_and_show(&mut h, &mut show);
    assert_eq!(asked.lock().unwrap().len(), 2);
}

#[test]
fn elsewhere_the_list_stays_in_the_window_with_its_arrow_keys() {
    let mut h = dialog(false);
    let (mut show, asked) = menu(Some(2));
    click_and_show(&mut h, &mut show);
    assert!(asked.lock().unwrap().is_empty());
    assert!(egui::Popup::is_any_open(&h.ctx));
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.state().selected, 1);
}
