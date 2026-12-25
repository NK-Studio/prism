//! Brush Settings and Brushes as dock panels, driven through the whole app: one tab group in the
//! Essentials icon column, F5 and the options-bar button, floating windows, merged tabs, saved
//! layouts, `ui.set`, and the narrow dock column.

use egui::{Rect, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use serde_json::json;

use crate::PrismApp;
use crate::brush_panel::SECTIONS;
use crate::dock::{DockLayout, Group, last_rects};
use crate::dock_float::{last_icons, open_flyout};
use crate::dock_model::{self, DropTarget, PanelId, Payload};

fn app() -> PrismApp {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
    app.sync_views();
    app.ui.tool = crate::state::Tool::Brush;
    app
}

/// The app as Reset Workspace (Essentials) leaves it.
fn essentials() -> PrismApp {
    let mut a = app();
    dock_model::add_icon_column(&mut a.ui);
    a
}

fn harness(app: PrismApp) -> Harness<'static, PrismApp> {
    let mut slot = Some(app);
    let mut h = Harness::builder().with_size(vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).with_max_steps(64).build_eframe(move |cc| {
        PrismApp::setup_context(&cc.egui_ctx, Default::default());
        slot.take().unwrap_or_else(self::app)
    });
    h.run_steps(8);
    h
}

fn invoke(h: &mut Harness<'static, PrismApp>, id: &str) {
    let ctx = h.ctx.clone();
    crate::menus::invoke(h.state_mut(), &ctx, id, json!({})).unwrap();
    h.run_steps(4);
}

fn showing(h: &Harness<'static, PrismApp>, panel: PanelId) -> bool {
    dock_model::panel_showing(&h.state().ui, panel, true)
}

/// The panel the open flyout shows, if one is open.
fn flyout_panel(h: &Harness<'static, PrismApp>) -> Option<PanelId> {
    let g = open_flyout(&h.ctx)?.group;
    let ui = &h.state().ui;
    ui.dock.active_panel(g, &ui.dock.tabs_of(g, true), &ui.dock_tabs, true)
}

fn drawn(h: &Harness<'static, PrismApp>, g: Group) -> Option<Rect> {
    last_rects(&h.ctx).into_iter().find(|(x, _)| *x == g).map(|(_, r)| r)
}

#[test]
fn brush_settings_and_brushes_are_one_dock_group() {
    assert_eq!(PanelId::from_key("brushSettings"), Some(PanelId::BrushSettings));
    assert_eq!(PanelId::from_key("brushes"), Some(PanelId::Brushes));
    assert_eq!(Group::from_key("brush"), Some(Group::Brush));
    assert_eq!(Group::Brush.default_panels(true), vec![PanelId::BrushSettings, PanelId::Brushes]);
    // Unlike the other Essentials groups it isn't part of the main column until dragged there.
    assert!(!DockLayout::default().order().contains(&Group::Brush));
}

#[test]
fn the_essentials_icon_column_holds_the_brush_group() {
    let a = essentials();
    assert_eq!(a.ui.dock.columns[0].groups, vec![Group::History, Group::Brush, Group::Character]);
    assert!(a.ui.panels.brush_settings);
    let h = harness(a);
    let icons: Vec<PanelId> = last_icons(&h.ctx).into_iter().filter(|(g, _, _)| *g == Group::Brush).map(|(_, p, _)| p).collect();
    assert_eq!(icons, vec![PanelId::BrushSettings, PanelId::Brushes]);
}

#[test]
fn f5_and_the_options_bar_button_toggle_the_flyout_of_the_icon_column() {
    let mut h = harness(essentials());
    h.key_press(egui::Key::F5);
    h.run_steps(4);
    assert_eq!(flyout_panel(&h), Some(PanelId::BrushSettings));
    assert!(h.query_by_label("Enable Shape Dynamics").is_some(), "the settings body is drawn in the flyout");
    // Wide enough for Photoshop's layout: the section list beside the section's controls.
    let mut heading: Vec<Rect> = h.query_all_by_label("Brush Tip Shape").map(|n| n.rect()).collect();
    heading.sort_by(|a, b| a.left().total_cmp(&b.left()));
    assert_eq!(heading.len(), 2, "{heading:?}");
    assert!(heading[1].left() > heading[0].left() + 100.0, "{heading:?}");
    h.key_press(egui::Key::F5);
    h.run_steps(4);
    assert_eq!(flyout_panel(&h), None);
    assert!(h.state().ui.panels.brush_settings, "closing the flyout keeps the icons");
    h.get_by_label("Toggle the Brush Settings panel").click();
    h.run_steps(4);
    assert_eq!(flyout_panel(&h), Some(PanelId::BrushSettings));
    h.get_by_label("Toggle the Brush Settings panel").click();
    h.run_steps(4);
    assert_eq!(flyout_panel(&h), None);
    invoke(&mut h, "window.panel.brushes");
    assert_eq!(flyout_panel(&h), Some(PanelId::Brushes));
    assert!(h.query_by_label("Grid view").is_some(), "the preset list is drawn in the flyout");
}

#[test]
fn without_an_icon_column_the_brush_group_opens_in_a_floating_window() {
    let mut h = harness(app());
    assert_eq!(drawn(&h, Group::Brush), None);
    invoke(&mut h, "window.panel.brushes");
    assert_eq!(h.state().ui.dock.floats.len(), 1, "{:?}", h.state().ui.dock);
    assert_eq!(h.state().ui.dock.floats[0].groups, vec![Group::Brush]);
    assert!(showing(&h, PanelId::Brushes));
    let r = drawn(&h, Group::Brush).expect("drawn");
    assert!(h.ctx.content_rect().contains_rect(r), "{r:?}");
    // The menu item hides it again (Photoshop), and brings it back where it was.
    invoke(&mut h, "window.panel.brushes");
    assert!(!h.state().ui.panels.brush_settings);
    assert_eq!(drawn(&h, Group::Brush), None);
    invoke(&mut h, "window.panel.brushSettings");
    assert_eq!(h.state().ui.dock.floats.len(), 1);
    assert!(showing(&h, PanelId::BrushSettings));
}

#[test]
fn a_brush_tab_moves_into_another_group_and_the_layout_survives_a_restart() {
    let mut h = harness(essentials());
    {
        let app = h.state_mut();
        let mut dt = app.ui.dock_tabs;
        let payload = Payload::Tab { group: Group::Brush, panel: PanelId::Brushes };
        assert!(app.ui.dock.apply_drop(payload, DropTarget::Tabs { group: Group::Layers, index: 3 }, &mut dt, true).unwrap());
        app.ui.dock_tabs = dt;
    }
    h.run_steps(4);
    assert!(showing(&h, PanelId::Brushes));
    assert!(drawn(&h, Group::Layers).is_some());
    assert_eq!(h.state().ui.dock.tabs_of(Group::Brush, true), vec![PanelId::BrushSettings]);
    let ctx = h.ctx.clone();
    crate::dock::persist(h.state_mut(), &ctx);
    let saved = h.state().session.prefs().panel_layout.clone();
    let mut again = app();
    again.session.prefs.edit(|p| p.panel_layout = saved);
    crate::dock::restore(&mut again);
    assert_eq!(again.ui.dock, h.state().ui.dock);
    assert_eq!(again.ui.dock_tabs, h.state().ui.dock_tabs);
    assert_eq!(again.ui.panels, h.state().ui.panels);
}

#[test]
fn a_layout_saved_with_the_brush_window_open_shows_it_floating() {
    let mut a = app();
    a.ui.panels.brush_settings = true;
    let h = harness(a);
    assert_eq!(h.state().ui.dock.floats.len(), 1, "{:?}", h.state().ui.dock);
    assert!(drawn(&h, Group::Brush).is_some());
}

#[test]
fn ui_set_brush_fields_still_drive_the_panels() {
    let mut h = harness(app());
    let ctx = h.ctx.clone();
    let set = |h: &mut Harness<'static, PrismApp>, p: serde_json::Value| {
        let (req, _rx) = crate::control::ControlRequest::new("ui.set", p);
        assert!(matches!(crate::control::handle(h.state_mut(), &ctx, &req), crate::control::Outcome::Done(_)));
        h.run_steps(4);
    };
    let mut panels = serde_json::to_value(&h.state().ui.panels).unwrap();
    panels["brush_settings"] = json!(true);
    set(&mut h, json!({"panels": panels, "brushTab": 1, "brushesView": "grid"}));
    assert!(showing(&h, PanelId::Brushes));
    assert_eq!(h.state().ui.brushes_panel.view, crate::brush_panel::BrushesView::Grid);
    set(&mut h, json!({"brushTab": 0, "brushSection": 1}));
    assert!(showing(&h, PanelId::BrushSettings));
    assert_eq!(h.state().ui.brush_section, 1);
}

#[test]
fn the_brush_panels_fit_a_narrow_dock_column() {
    let mut a = app();
    let mut dt = a.ui.dock_tabs;
    a.ui.dock.apply_drop(Payload::Group(Group::Brush), DropTarget::Stack { anchor: Group::Layers, after: false }, &mut dt, true).unwrap();
    a.ui.panels.brush_settings = true;
    a.ui.panels.color = false;
    a.ui.panels.properties = false;
    a.ui.dock.heights.insert(Group::Brush, 620.0);
    let mut h = harness(a);
    let group = drawn(&h, Group::Brush).expect("in the main column");
    assert!(group.width() < 300.0, "{group:?}");
    // The section's name is on its row and on the heading of its controls.
    let inside = |h: &Harness<'static, PrismApp>, name: &str| {
        // (The options bar above the column has a "Smoothing" of its own.)
        let rects: Vec<Rect> = h.query_all_by_label(name).map(|n| n.rect()).filter(|r| r.center().y > group.top()).collect();
        assert!(!rects.is_empty(), "{name} not drawn");
        for r in rects {
            assert!(r.left() >= group.left() - 1.0 && r.right() <= group.right() + 1.0, "{name}: {r:?} outside {group:?}");
        }
    };
    for (name, _) in SECTIONS {
        inside(&h, name);
    }
    inside(&h, "Flip Y");
    inside(&h, "Create new brush from these settings");
    invoke(&mut h, "window.panel.brushes");
    inside(&h, "Grid view");
    inside(&h, "List view");
}

#[test]
fn f5_still_shows_the_brush_panels_in_full_screen_mode() {
    let mut h = harness(essentials());
    invoke(&mut h, "view.screenMode.fullScreen");
    let (layout, flag) = (h.state().ui.dock.clone(), h.state().ui.panels.brush_settings);
    let settings = |h: &Harness<'static, PrismApp>| h.query_all_by_label(SECTIONS[0].0).next().is_some();
    assert!(!settings(&h));

    h.key_press(egui::Key::F5);
    h.run_steps(4);
    assert!(settings(&h), "F5 shows Brush Settings over the full screen canvas");
    let heading = h.query_all_by_label(SECTIONS[0].0).next().unwrap().rect();
    let footer = h.get_by_label("Create new brush from these settings").rect();
    assert!(footer.top() - heading.top() > 480.0, "the window is as tall as the flyout: {heading:?} {footer:?}");
    h.key_press(egui::Key::F5);
    h.run_steps(4);
    assert!(!settings(&h), "a second F5 closes it");

    invoke(&mut h, "window.panel.brushes");
    assert!(h.query_by_label("Grid view").is_some(), "Window › Brushes shows the Brushes tab");

    // Full screen never rearranges the saved layout, and the window goes away with the mode.
    invoke(&mut h, "view.screenMode.standard");
    assert!(h.query_by_label("Grid view").is_none());
    assert_eq!(h.state().ui.dock, layout);
    assert_eq!(h.state().ui.panels.brush_settings, flag);
}
