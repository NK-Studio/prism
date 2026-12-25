use egui::{Pos2, Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1200.0, 800.0);
/// Width of the stand-in panel dock at the right of the test window.
const DOCK_W: f32 = 260.0;

/// The chrome around the canvas as `PrismApp::ui` lays it out: the toolbar docked left, a panel
/// dock, the toolbar docked right, the drag tracker, the canvas and the floating window.
fn harness_with(app: PrismApp) -> Harness<'static, PrismApp> {
    harness_sized(app, SIZE)
}

fn harness_sized(app: PrismApp, size: egui::Vec2) -> Harness<'static, PrismApp> {
    let mut h = Harness::builder().with_size(size).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut PrismApp| {
            let ctx = ui.ctx().clone();
            if !ctx.fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                return;
            }
            let work = ui.available_rect_before_wrap();
            if app.ui.panels.toolbar && app.ui.tools.dock == ToolsDock::Left {
                crate::panels::toolbar(app, ui);
            }
            egui::Panel::right("test-dock").exact_size(DOCK_W).show(ui, |_| {});
            let right = ui.available_rect_before_wrap().right();
            if app.ui.panels.toolbar && app.ui.tools.dock == ToolsDock::Right {
                crate::panels::toolbar(app, ui);
            }
            track_drag(app, &ctx, work, right);
            egui::CentralPanel::default().show(ui, |_| {});
            floating(app, &ctx);
        },
        app,
    );
    PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ProMedium);
    h.state_mut().ui.theme = crate::theme::ThemeKind::ProMedium;
    h.run_steps(4);
    h
}

fn harness() -> Harness<'static, PrismApp> {
    harness_with(PrismApp::new(prism_engine::Session::new(), crate::Services::default()))
}

/// Press at `from`, drag through to `to` in steps, release.
fn drag(h: &mut Harness<'static, PrismApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run();
    h.drag_at(from);
    h.run();
    for k in 1..=8 {
        h.hover_at(from + (to - from) * (k as f32 / 8.0));
        h.run();
    }
    h.drop_at(to);
    h.run_steps(3);
}

/// The floating window's rect, if it is showing.
fn floating_rect(h: &Harness<'static, PrismApp>) -> Option<Rect> {
    h.query_by_label("Tools")?;
    h.ctx.memory(|m| m.area_rect(egui::Id::new("tools-floating")))
}

/// The docked toolbar's rect (one column, Pro), found from its header chevron.
fn toolbar_panel_rect(h: &Harness<'static, PrismApp>) -> Option<Rect> {
    if h.query_by_label("Tools").is_some() {
        return None;
    }
    let chevron = h.query_by_label("Toolbar")?.rect();
    Some(Rect::from_min_size(chevron.min - vec2(5.0, 8.0), vec2(40.0, 60.0)))
}

#[test]
fn drops_dock_only_at_the_vertical_edges() {
    let work = Rect::from_min_max(pos2(0.0, 60.0), pos2(1200.0, 780.0));
    let right = 940.0;
    assert_eq!(drop_target(pos2(5.0, 400.0), work, right), Some(ToolsDock::Left));
    assert_eq!(drop_target(pos2(DOCK_ZONE, 70.0), work, right), Some(ToolsDock::Left));
    assert_eq!(drop_target(pos2(930.0, 400.0), work, right), Some(ToolsDock::Right));
    // Over the panel dock still docks right, next to it.
    assert_eq!(drop_target(pos2(1150.0, 400.0), work, right), Some(ToolsDock::Right));
    // The top and bottom edges are no dock: the panel stays floating there.
    assert_eq!(drop_target(pos2(600.0, 62.0), work, right), None);
    assert_eq!(drop_target(pos2(600.0, 778.0), work, right), None);
    assert_eq!(drop_target(pos2(600.0, 400.0), work, right), None);
    // Outside the work area (options bar, status bar) and junk input float too.
    assert_eq!(drop_target(pos2(5.0, 20.0), work, right), None);
    assert_eq!(drop_target(pos2(5.0, 790.0), work, right), None);
    assert_eq!(drop_target(pos2(f32::NAN, 400.0), work, right), None);
    assert_eq!(drop_target(pos2(1190.0, 400.0), work, f32::NAN), Some(ToolsDock::Right));
    assert_eq!(drop_target(pos2(600.0, 400.0), Rect::NAN, right), None);
}

#[test]
fn stored_positions_are_kept_on_screen() {
    let screen = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert_eq!(sane_pos([300.0, 200.0], 60.0, screen), pos2(300.0, 200.0));
    let far = sane_pos([1e9, -1e9], 60.0, screen);
    assert!(screen.contains(far) && far.x <= SIZE.x - 40.0 && far.y == 0.0, "{far:?}");
    let left = sane_pos([-5000.0, 5000.0], 60.0, screen);
    assert!(left.x + 60.0 >= 40.0 && left.y <= SIZE.y - TITLE_H, "{left:?}");
    for bad in [[f32::NAN, 0.0], [0.0, f32::INFINITY]] {
        assert!(sane_pos(bad, 60.0, screen).is_finite());
    }
    assert!(sane_pos([10.0, 10.0], f32::NAN, Rect::NAN).is_finite());
    assert!(sane_pos([10.0, 10.0], 60.0, Rect::from_min_size(Pos2::ZERO, vec2(10.0, 5.0))).is_finite());
}

#[test]
fn tear_off_float_and_dock_again_only_vertically() {
    let mut h = harness();
    assert_eq!(h.state().ui.tools.dock, ToolsDock::Left);
    let docked = toolbar_panel_rect(&h).expect("toolbar docked left");
    assert!(docked.left() < 10.0, "{docked:?}");
    assert!(floating_rect(&h).is_none());

    // Drag the header off the edge: the panel floats under the pointer.
    let grab = pos2(docked.right() - 6.0, docked.top() + 6.0);
    drag(&mut h, grab, pos2(500.0, 300.0));
    assert_eq!(h.state().ui.tools.dock, ToolsDock::Floating);
    assert!(toolbar_panel_rect(&h).is_none(), "no longer docked");
    let win = floating_rect(&h).expect("floating window");
    assert!((win.left() - (500.0 - (grab.x - docked.left()))).abs() < 3.0, "{win:?}");
    assert!((win.top() - (300.0 - (grab.y - docked.top()))).abs() < 3.0, "{win:?}");

    // Dropped at the top or bottom of the work area it stays floating (no horizontal dock).
    let title = |h: &Harness<'static, PrismApp>| {
        let r = floating_rect(h).expect("floating window");
        pos2(r.left() + 6.0, r.top() + TITLE_H / 2.0)
    };
    let from = title(&h);
    drag(&mut h, from, pos2(500.0, 3.0));
    assert_eq!(h.state().ui.tools.dock, ToolsDock::Floating);
    let from = title(&h);
    drag(&mut h, from, pos2(500.0, SIZE.y - 3.0));
    assert_eq!(h.state().ui.tools.dock, ToolsDock::Floating);

    // The right edge (the canvas side of the panel dock) docks it there.
    let from = title(&h);
    drag(&mut h, from, pos2(SIZE.x - DOCK_W - 10.0, 400.0));
    assert_eq!(h.state().ui.tools.dock, ToolsDock::Right);
    h.run_steps(2);
    let r = toolbar_panel_rect(&h).expect("toolbar docked right");
    let edge = SIZE.x - DOCK_W;
    assert!(r.left() < edge - 30.0 && r.left() > edge - 90.0, "between the canvas and the dock: {r:?}");
    assert!(floating_rect(&h).is_none());

    // Tear it off the right and drop it at the left edge.
    let grab = pos2(r.right() - 6.0, r.top() + 6.0);
    drag(&mut h, grab, pos2(4.0, 400.0));
    assert_eq!(h.state().ui.tools.dock, ToolsDock::Left);
    h.run_steps(2);
    assert!(toolbar_panel_rect(&h).is_some_and(|r| r.left() < 10.0));
}

#[test]
fn locked_workspace_keeps_the_panel_docked() {
    let mut h = harness();
    h.state_mut().session.prefs.edit(|p| p.workspace_locked = true);
    h.run_steps(2);
    let docked = toolbar_panel_rect(&h).unwrap();
    drag(&mut h, pos2(docked.right() - 6.0, docked.top() + 6.0), pos2(500.0, 300.0));
    assert_eq!(h.state().ui.tools.dock, ToolsDock::Left);
}

#[test]
fn floating_buttons_switch_columns_and_close() {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    app.ui.tools.dock = ToolsDock::Floating;
    // Tall enough for one column, so « decides.
    let mut h = harness_sized(app, vec2(1200.0, 1400.0));
    let w1 = floating_rect(&h).unwrap().width();
    h.get_by_label("Toolbar").click();
    h.run_steps(3);
    assert!(h.state().ui.panels.toolbar_double);
    let w2 = floating_rect(&h).unwrap().width();
    assert!(w2 > w1 + 20.0, "{w1} -> {w2}");
    h.get_by_label("Close").click();
    h.run_steps(3);
    assert!(!h.state().ui.panels.toolbar);
    assert!(floating_rect(&h).is_none());
}

#[test]
fn window_tools_hides_and_shows_the_panel_where_it_was() {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    app.ui.tools = ToolsLayout { dock: ToolsDock::Floating, pos: [400.0, 250.0] };
    let mut h = harness_with(app);
    let ctx = h.ctx.clone();
    let before = floating_rect(&h).unwrap();
    crate::menus::invoke(h.state_mut(), &ctx, "window.toggle.toolbar", json!({})).unwrap();
    h.run_steps(3);
    assert!(!h.state().ui.panels.toolbar);
    assert!(floating_rect(&h).is_none());
    crate::menus::invoke(h.state_mut(), &ctx, "window.toggle.toolbar", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(floating_rect(&h), Some(before));
    // Reset Workspace docks it back at the left.
    crate::menus::invoke(h.state_mut(), &ctx, "window.workspace.resetWorkspace", json!({})).unwrap();
    assert_eq!(h.state().ui.tools, ToolsLayout::default());
}

#[test]
fn placement_survives_a_restart_and_ui_set() {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    app.ui.tools = ToolsLayout { dock: ToolsDock::Floating, pos: [321.0, 222.0] };
    app.ui.panels.toolbar_double = true;
    let h = harness_with(app);
    // UI state round trip (`ui.inspect` / `ui.set`, workspaces).
    let saved = serde_json::to_value(&h.state().ui).unwrap();
    assert_eq!(saved["tools"], json!({"dock": "floating", "pos": [321.0, 222.0]}));
    let back: crate::state::UiState = serde_json::from_value(saved).unwrap();
    assert_eq!(back.tools, h.state().ui.tools);
    // Old state without the field loads docked left.
    let mut old = serde_json::to_value(&h.state().ui).unwrap();
    old.as_object_mut().unwrap().remove("tools");
    let old: crate::state::UiState = serde_json::from_value(old).unwrap();
    assert_eq!(old.tools, ToolsLayout::default());

    // Remembered in the preferences and restored at the next launch.
    let mut h = h;
    let ctx = h.ctx.clone();
    crate::dock::persist(h.state_mut(), &ctx);
    let prefs = h.state().session.prefs_to_json();
    let mut s2 = prism_engine::Session::new();
    s2.load_prefs_json(&prefs).unwrap();
    let mut app2 = PrismApp::new(s2, crate::Services::default());
    crate::dock::restore(&mut app2);
    assert_eq!(app2.ui.tools, ToolsLayout { dock: ToolsDock::Floating, pos: [321.0, 222.0] });
    assert!(app2.ui.panels.toolbar_double);
    let h2 = harness_with(app2);
    let r = floating_rect(&h2).unwrap();
    assert_eq!(r.min, pos2(321.0, 222.0));

    // Junk from `ui.set` or a saved workspace is rejected or sanitised, never a panic.
    let bad: Result<ToolsLayout, _> = serde_json::from_value(json!({"dock": "top"}));
    assert!(bad.is_err(), "there is no horizontal dock");
    let mut app3 = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    crate::dock::apply(&mut app3, &json!({"tools": {"dock": "bottom"}}));
    assert_eq!(app3.ui.tools.dock, ToolsDock::Left);
    app3.ui.tools = ToolsLayout { dock: ToolsDock::Floating, pos: [f32::NAN, 1e30] };
    let h3 = harness_with(app3);
    assert!(floating_rect(&h3).is_some_and(|r| r.is_finite()));
}

#[test]
fn drops_at_the_panel_groups_edge_dock_beside_them() {
    let work = Rect::from_min_max(pos2(0.0, 60.0), pos2(1200.0, 780.0));
    let (right, edge) = (1100.0, 1140.0);
    // Just left of the groups' edge or a little into them: beside the groups.
    assert_eq!(drop_target_at(pos2(1130.0, 400.0), work, right, Some(edge)), Some(ToolsDock::Panels));
    assert_eq!(drop_target_at(pos2(1180.0, 400.0), work, right, Some(edge)), Some(ToolsDock::Panels));
    // Nearer the canvas it is still the canvas' right; without a dock the old targets apply.
    assert_eq!(drop_target_at(pos2(1090.0, 400.0), work, right, Some(edge)), Some(ToolsDock::Right));
    assert_eq!(drop_target_at(pos2(1130.0, 400.0), work, right, None), Some(ToolsDock::Right));
    // Never above or below the work area, and bad numbers are no target.
    assert_eq!(drop_target_at(pos2(1150.0, 20.0), work, right, Some(edge)), None);
    assert_eq!(drop_target_at(pos2(f32::NAN, 400.0), work, right, Some(edge)), None);
    assert_eq!(drop_target_at(pos2(1150.0, 400.0), work, right, Some(f32::NAN)), Some(ToolsDock::Right));
    let v = serde_json::to_value(ToolsLayout { dock: ToolsDock::Panels, pos: [0.0, 0.0] }).unwrap();
    assert_eq!(v["dock"], "panels");
}

/// Default Colours puts black over white again, from any colours.
fn assert_default_button_resets(h: &mut Harness<'static, PrismApp>) {
    h.state_mut().run("tools.setColors", json!({"foreground": "#ff0000", "background": "#0000ff"})).unwrap();
    h.run_steps(3);
    h.get_by_label("Default colours (D)").click();
    h.run_steps(3);
    let tools = &h.state().session.tools;
    assert_eq!((tools.foreground, tools.background), ([0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0]));
}

/// Photoshop's two-column toolbar draws one colour field across both columns, with Swap at its
/// top right and Default Colours at its bottom left, and Quick Mask beside Screen Mode.
#[test]
fn two_column_colour_field_spans_both_columns() {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    app.ui.panels.toolbar_double = true;
    let mut h = harness_with(app);
    let rect = |h: &Harness<'static, PrismApp>, label: &str| h.get_by_label(label).rect();
    let first_column = rect(&h, "Move Tool");
    let boundary = first_column.right() + 1.0;

    let (fg, bg) = (rect(&h, "Set foreground color"), rect(&h, "Set background color"));
    let field = fg.union(bg);
    assert!((field.center().x - boundary).abs() <= 3.0, "the field {field:?} is centred on the columns' boundary {boundary}");
    assert!(fg.width() >= 24.0 && bg.size() == fg.size(), "Photoshop-sized chips: {fg:?} {bg:?}");

    let swap = rect(&h, "Swap colours (X)");
    assert!(swap.center().x > fg.right() && swap.center().y < bg.top(), "Swap at the top right: {swap:?}");
    let default = rect(&h, "Default colours (D)");
    assert!(default.center().x < bg.left() && default.center().y > fg.bottom(), "Default at the bottom left: {default:?}");

    let (mask, screen) = (rect(&h, "Edit in Quick Mask Mode  (Q)"), rect(&h, "Change Screen Mode  (F)"));
    assert_eq!(mask.center().y, screen.center().y, "Quick Mask and Screen Mode share a row");
    assert!(screen.left() >= mask.right());

    h.state_mut().run("tools.setColors", json!({"foreground": "#ff0000", "background": "#0000ff"})).unwrap();
    let before = (h.state().session.tools.foreground, h.state().session.tools.background);
    h.get_by_label("Swap colours (X)").click();
    h.run_steps(3);
    assert_eq!((h.state().session.tools.background, h.state().session.tools.foreground), before);
    assert_default_button_resets(&mut h);
}

/// In one column Photoshop puts Default Colours and Swap above smaller overlapping chips.
#[test]
fn one_column_colour_field_has_its_glyphs_above() {
    let app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    let mut h = harness_sized(app, vec2(1200.0, 1100.0));
    let rect = |label: &str| h.get_by_label(label).rect();
    let tool = rect("Move Tool");
    let (fg, bg) = (rect("Set foreground color"), rect("Set background color"));
    assert_eq!(fg.size(), vec2(20.0, 20.0));
    assert_eq!(bg.min - fg.min, vec2(10.0, 10.0));
    assert!((fg.union(bg).center().x - tool.center().x).abs() <= 1.5, "centred in the column: {fg:?} {bg:?}");
    let (default, swap) = (rect("Default colours (D)"), rect("Swap colours (X)"));
    assert!(default.center().y < fg.top() && swap.center().y < fg.top(), "glyphs above the chips: {default:?} {swap:?}");
    assert_eq!(default.center().y, swap.center().y);
    assert!(default.center().x < swap.center().x, "Default left of Swap");
    assert_default_button_resets(&mut h);
}

/// A toolbar over a document (or none), with a file dialog to ask. The harness doesn't run the
/// app's frame, so a request stays pending in `PrismApp::file_dialog`.
fn harness_with_file_dialog(document: bool) -> Harness<'static, PrismApp> {
    let services = crate::Services { file_dialog: Some(Box::new(|_, _, _| {})), ..Default::default() };
    let mut session = prism_engine::Session::new();
    if document {
        session.execute("file.new", json!({"width": 32, "height": 32})).unwrap();
    }
    harness_sized(PrismApp::new(session, services), vec2(1200.0, 1100.0))
}

fn press(h: &mut Harness<'static, PrismApp>, at: Pos2, button: egui::PointerButton, pressed: bool) {
    h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: Default::default() });
    h.run_steps(2);
}

fn right_click(h: &mut Harness<'static, PrismApp>, label: &str) {
    let at = h.get_by_label(label).rect().center();
    h.hover_at(at);
    h.run_steps(2);
    press(h, at, egui::PointerButton::Secondary, true);
    press(h, at, egui::PointerButton::Secondary, false);
}

#[test]
fn add_image_places_embedded_on_click_and_linked_from_its_flyout() {
    let mut h = harness_with_file_dialog(true);
    h.get_by_label("Add Image").click();
    h.run_steps(3);
    assert!(h.state().file_dialog.is_some(), "a click asks for the file to place");

    let mut h = harness_with_file_dialog(true);
    right_click(&mut h, "Add Image");
    assert!(h.state().file_dialog.is_none(), "the flyout opens without placing");
    h.get_by_label("Place Embedded…");
    h.get_by_label("Place Linked…").click();
    h.run_steps(3);
    assert!(h.state().file_dialog.is_some());
    assert!(h.query_by_label("Place Linked…").is_none(), "picking closes the flyout");
}

#[test]
fn add_image_is_greyed_without_a_document() {
    let mut h = harness_with_file_dialog(false);
    h.get_by_label("Add Image").click();
    h.run_steps(3);
    right_click(&mut h, "Add Image");
    assert!(h.state().file_dialog.is_none());
    assert!(h.query_by_label("Place Embedded…").is_none());
}

#[test]
fn screen_mode_button_cycles_on_click_and_lists_the_modes_on_a_long_press() {
    let mut h = harness_sized(PrismApp::new(prism_engine::Session::new(), crate::Services::default()), vec2(1200.0, 1100.0));
    h.get_by_label("Change Screen Mode  (F)").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.view.screen_mode, "fullScreenWithMenuBar");

    let at = h.get_by_label("Change Screen Mode  (F)").rect().center();
    h.hover_at(at);
    h.run_steps(2);
    press(&mut h, at, egui::PointerButton::Primary, true);
    h.run_steps(30);
    press(&mut h, at, egui::PointerButton::Primary, false);
    assert_eq!(h.state().ui.view.screen_mode, "fullScreenWithMenuBar", "releasing the long press doesn't cycle");
    h.get_by_label("Standard Screen Mode").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.view.screen_mode, "standard");
    assert!(h.query_by_label("Standard Screen Mode").is_none(), "picking closes the flyout");
}

/// Run explicitly for visual QA: the toolbar in one and two columns.
#[test]
#[ignore = "writes target/toolbar/*.png for visual inspection"]
fn write_toolbar_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/toolbar");
    std::fs::create_dir_all(&out).unwrap();
    for (double, name) in [(false, "one-column"), (true, "two-columns")] {
        let mut session = prism_engine::Session::new();
        session.execute("file.new", json!({"width": 32, "height": 32})).unwrap();
        session.execute("tools.setColors", json!({"foreground": "#f2e6da", "background": "#ffffff"})).unwrap();
        let mut app = PrismApp::new(session, crate::Services::default());
        app.ui.panels.toolbar_double = double;
        app.ui.tool = crate::state::Tool::Zoom;
        let mut h = Harness::builder().with_size(vec2(100.0, 940.0)).with_pixels_per_point(2.0).wgpu().build_ui_state(
            |ui, app: &mut PrismApp| {
                if ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                    crate::panels::toolbar(app, ui);
                }
            },
            app,
        );
        PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ProMedium);
        h.run_steps(5);
        h.render().unwrap().save(out.join(format!("{name}.png"))).unwrap();
    }
}
