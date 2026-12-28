//! #155: Properties sections share one header style, Quick Actions fit the layer kind, controls
//! fill the panel at every dock width, and the Layers panel's Opacity/Fill rows keep their gap.

use egui::{Rect, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use prism_doc::{Layer, LayerContent};
use serde_json::json;

use super::*;
use crate::PrismApp;

/// A document with one layer of each kind; returns the session and the ids by kind.
fn kinds() -> (prism_engine::Session, Vec<(&'static str, u64)>) {
    let mut s = prism_engine::Session::new();
    s.execute("file.new", json!({"width": 400, "height": 300})).unwrap();
    let id = |v: serde_json::Value| v["layer"].as_u64().unwrap();
    let pixel = id(s.execute("layer.new.layer", json!({"name": "Paint"})).unwrap());
    s.execute("select.rect", json!({"x": 10, "y": 10, "width": 100, "height": 60})).unwrap();
    s.execute("edit.fill", json!({"contents": "color", "color": "#336699"})).unwrap();
    s.execute("select.deselect", json!({})).unwrap();
    let shape = id(s.execute("shape.create", json!({"kind": "rect", "rect": [20, 30, 80, 40], "fill": "#ff0000"})).unwrap());
    let ty = id(s.execute("type.create", json!({"text": "Headline", "size": 48, "x": 40, "y": 200})).unwrap());
    (s, vec![("pixel", pixel), ("shape", shape), ("type", ty)])
}

fn layer_of(app: &PrismApp, id: u64) -> Layer {
    app.session.active().unwrap().doc.layer(prism_doc::LayerId(id)).unwrap().clone()
}

/// Pro theme with only the Properties group expanded (it then fills the column).
fn harness(session: prism_engine::Session, ppp: f32, dock_width: f32) -> Harness<'static, PrismApp> {
    let mut h = Harness::builder().with_size(vec2(1440.0, 1600.0)).with_pixels_per_point(ppp).with_max_steps(64).build_eframe(move |cc| {
        PrismApp::setup_context(&cc.egui_ctx, Default::default());
        PrismApp::new(session, crate::Services::default())
    });
    set(&mut h, json!({"dockWidth": dock_width, "dock": {"collapsed": ["color", "navigator", "history", "layers"]}}));
    h
}

fn set(h: &mut Harness<'static, PrismApp>, p: serde_json::Value) {
    let ctx = h.ctx.clone();
    let (req, _rx) = crate::control::ControlRequest::new("ui.set", p);
    crate::control::handle(h.state_mut(), &ctx, &req);
    h.run_steps(8);
}

fn select(h: &mut Harness<'static, PrismApp>, id: u64) {
    h.state_mut().run("layer.select", json!({"layer": id})).unwrap();
    h.run_steps(8);
}

fn headers(h: &Harness<'_, PrismApp>) -> Vec<(String, Rect)> {
    sections_drawn(&h.ctx)
}

#[test]
fn quick_actions_fit_the_layer_kind() {
    let ids = |c: &LayerContent| quick_actions(c).iter().map(|(_, id)| *id).collect::<Vec<_>>();
    let (s, layers) = kinds();
    let app = PrismApp::new(s, crate::Services::default());
    for (kind, id) in layers {
        let l = layer_of(&app, id);
        let all = ids(&l.content);
        assert!(!all.is_empty(), "{kind}");
        match kind {
            "pixel" => {
                assert!(all.contains(&"select.subject"));
                assert!(all.contains(&"layer.removeBackground"));
            }
            _ => assert!(!all.contains(&"select.subject"), "{kind}: Select Subject is for pixel layers"),
        }
        for id in &all {
            assert!(crate::menus::is_live(id), "{kind}: {id} is not a command");
        }
    }
    let ty = app.session.active().unwrap().doc.layers.iter().find(|l| matches!(l.content, LayerContent::Text(_))).unwrap().content.clone();
    assert_eq!(ids(&ty), ["type.convertToShape", "type.convertToParagraphText", "type.convertToPointText", "type.warpText", "type.rasterizeTypeLayer"]);
    assert!(ids(&LayerContent::Adjustment(prism_doc::Adjustment::Invert)).is_empty());
}

#[test]
fn type_layer_sections_share_one_header_style_and_actions_fit() {
    let (s, layers) = kinds();
    let ty = layers.iter().find(|(k, _)| *k == "type").unwrap().1;
    let mut h = harness(s, 1.0, 320.0);
    select(&mut h, ty);
    let hs = headers(&h);
    let names: Vec<&str> = hs.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["Transform", "Align and Distribute", "Character", "Paragraph", "Type Options", "Quick Actions"]);
    let first = hs[0].1;
    for (n, r) in &hs {
        assert!((r.left() - first.left()).abs() < 0.5 && (r.width() - first.width()).abs() < 0.5, "{n}: {r:?} vs {first:?}");
        assert!((r.height() - SECTION_H).abs() < 0.5, "{n}: {r:?}");
    }
    // The header names the layer.
    assert!(h.query_by_value("Headline — Type Layer").is_some());
    // Only type-relevant Quick Actions (point type: Convert to Paragraph Text, not Point Text).
    let app = h.state();
    let shown: Vec<&str> = visible_quick_actions(app, &layer_of(app, ty).content).iter().map(|(l, _)| *l).collect();
    assert_eq!(shown, ["Convert to Shape", "Convert to Paragraph Text", "Create Warped Text", "Rasterize Type"]);
    for label in &shown {
        assert!(h.query_by_label(label).is_some(), "{label} button");
    }
    assert!(h.query_by_label("Select Subject").is_none());
}

#[test]
fn pixel_layer_shows_remove_background_quick_action() {
    let (s, layers) = kinds();
    let pixel = layers.iter().find(|(k, _)| *k == "pixel").unwrap().1;
    let mut h = harness(s, 1.0, 320.0);
    select(&mut h, pixel);
    let app = h.state();
    let shown: Vec<&str> = visible_quick_actions(app, &layer_of(app, pixel).content).iter().map(|(_, id)| *id).collect();
    assert!(shown.contains(&"layer.removeBackground"), "{shown:?}");
    assert!(crate::menus::is_live("layer.removeBackground"));
    assert!(h.query_by_label("Remove Background").is_some());
}

#[test]
fn other_kinds_use_the_same_headers() {
    let (s, layers) = kinds();
    let mut h = harness(s, 1.0, 320.0);
    for (kind, id) in layers {
        select(&mut h, id);
        let hs = headers(&h);
        let names: Vec<&str> = hs.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names.first(), Some(&"Transform"), "{kind}: {names:?}");
        assert_eq!(names.last(), Some(&"Quick Actions"), "{kind}: {names:?}");
        if kind == "shape" {
            assert!(names.contains(&"Appearance") && names.contains(&"Shape"), "{names:?}");
        }
        let first = hs[0].1;
        assert!(hs.iter().all(|(_, r)| (r.left() - first.left()).abs() < 0.5 && (r.height() - SECTION_H).abs() < 0.5), "{kind}: {hs:?}");
    }
}

#[test]
fn type_controls_fill_the_panel_at_every_width_and_scale() {
    for ppp in [1.0, 2.0] {
        for dw in [250.0, 380.0, 520.0] {
            let (s, layers) = kinds();
            let ty = layers.iter().find(|(k, _)| *k == "type").unwrap().1;
            let mut h = harness(s, ppp, dw);
            select(&mut h, ty);
            let hs = headers(&h);
            let header = hs.iter().find(|(n, _)| n == "Character").unwrap().1;
            let what = format!("{ppp}x @ {dw}");
            // Font family and style dropdowns span the section.
            let combos: Vec<Rect> = h
                .query_all_by_role(egui::accesskit::Role::ComboBox)
                .map(|n| n.rect())
                .filter(|r| r.top() >= header.bottom() && r.left() >= header.left() - 1.0)
                .collect();
            assert!(combos.len() >= 2, "{what}: {combos:?}");
            for r in &combos[..2] {
                assert!((r.left() - header.left()).abs() <= 2.0 && (r.right() - header.right()).abs() <= 2.0, "{what}: {r:?} vs {header:?}");
            }
            // Number fields end at the section's right edge (the second column), never past it.
            let fields: Vec<Rect> = h
                .query_all_by_role(egui::accesskit::Role::SpinButton)
                .map(|n| n.rect())
                .filter(|r| r.top() >= header.bottom() && r.left() >= header.left() - 1.0)
                .collect();
            assert!(fields.len() >= 6, "{what}: {} fields", fields.len());
            let right = fields.iter().map(|r| r.right()).fold(f32::MIN, f32::max);
            assert!(right <= header.right() + 0.5 && right >= header.right() - 30.0, "{what}: fields end at {right}, panel {}", header.right());
            // Transform's second column ends where Character's does (one right edge for the panel).
            let transform = hs[0].1;
            let t_right = h
                .query_all_by_role(egui::accesskit::Role::SpinButton)
                .map(|n| n.rect())
                .filter(|r| r.top() >= transform.bottom() && r.bottom() <= header.top())
                .map(|r| r.right())
                .fold(f32::MIN, f32::max);
            // (Both rows have a unit suffix: compare with the size/leading row.)
            let top = fields.iter().map(|r| r.top()).fold(f32::MAX, f32::min);
            let lead = fields.iter().filter(|r| (r.top() - top).abs() < 0.5).map(|r| r.right()).fold(f32::MIN, f32::max);
            assert!((t_right - lead).abs() < 0.5, "{what}: Transform fields end at {t_right}, Character at {lead}");
            // Quick Actions buttons span the panel too.
            let qa = h.get_by_label("Rasterize Type").rect();
            assert!(qa.right() >= header.right() - 2.0 && qa.right() <= header.right() + 1.0, "{what}: {qa:?}");
        }
    }
}

#[test]
fn layers_opacity_and_fill_rows_keep_a_gap() {
    for dw in [250.0, 520.0] {
        let (s, layers) = kinds();
        let mut h = Harness::builder().with_size(vec2(1440.0, 1000.0)).with_max_steps(64).build_eframe(move |cc| {
            PrismApp::setup_context(&cc.egui_ctx, Default::default());
            PrismApp::new(s, crate::Services::default())
        });
        set(&mut h, json!({"dockWidth": dw}));
        select(&mut h, layers[0].1);
        let o = h.query_all_by_label("Opacity:").next().unwrap().rect();
        let f = h.query_all_by_label("Fill:").next().unwrap().rect();
        // Rows are 24 pt high: centres at least a row plus the gap apart.
        assert!(f.center().y - o.center().y >= 24.0 + crate::theme::ROW_GAP - 0.5, "{dw}: {o:?} {f:?}");
    }
}

#[test]
fn field_width_divides_the_row() {
    for avail in [200.0, 300.0, 500.0] {
        let w = field_width(avail, 2, LABEL_W);
        assert!((2.0 * (LABEL_W + LABEL_GAP + w) + COL_GAP - avail).abs() < 1e-3);
    }
    assert_eq!(field_width(10.0, 3, LABEL_W), 36.0);
    assert_eq!(field_width(f32::NAN, 0, LABEL_W), 36.0);
}

#[test]
fn character_and_paragraph_dock_panels_always_show_their_controls() {
    let (s, layers) = kinds();
    let (ty, px) = (layers.iter().find(|(k, _)| *k == "type").unwrap().1, layers[0].1);
    let mut h = harness(s, 1.0, 320.0);
    // Only the Window › Character group, expanded.
    set(&mut h, json!({"panels": {"character": true}, "dock": {"collapsed": ["color", "navigator", "history", "layers", "properties"]}}));
    // Without a type layer they set what new text starts with.
    for layer in [ty, px] {
        select(&mut h, layer);
        for (tab, there, not) in [(0, "Faux Bold", "Justify all"), (1, "Justify all", "Faux Bold")] {
            set(&mut h, json!({"dockTabs": {"character": tab}}));
            assert!(headers(&h).is_empty(), "no section headers: the tab names the panel");
            assert!(h.query_by_label(there).is_some(), "tab {tab}");
            assert!(h.query_by_label(not).is_none(), "tab {tab}");
        }
    }
}

/// Are the Transform section's W/H/X/Y fields live? They must all agree.
fn transform_fields_on(h: &Harness<'_, PrismApp>) -> bool {
    let hs = headers(h);
    let top = hs.iter().find(|(n, _)| n == "Transform").unwrap().1;
    let end = hs.iter().find(|(n, _)| n == "Align and Distribute").unwrap().1;
    let off: Vec<bool> = h
        .query_all_by_role(egui::accesskit::Role::SpinButton)
        .filter(|n| n.rect().top() >= top.bottom() && n.rect().bottom() <= end.top() && top.x_range().contains(n.rect().center().x))
        .map(|n| n.accesskit_node().is_disabled())
        .collect();
    assert_eq!(off.len(), 4, "W, H, X and Y");
    assert!(off.iter().all(|o| *o == off[0]), "{off:?}");
    !off[0]
}

#[test]
fn locks_that_hold_a_layer_in_place_grey_its_transform_fields() {
    let (s, layers) = kinds();
    let mut h = harness(s, 1.0, 320.0);
    for (kind, id) in layers {
        select(&mut h, id);
        assert!(transform_fields_on(&h), "{kind}");
        for (flag, on) in [("all", false), ("position", false), ("transparency", true)] {
            h.state_mut().run("layer.setProps", json!({"locks": {flag: true}})).unwrap();
            h.run_steps(3);
            assert_eq!(transform_fields_on(&h), on, "{kind}: lock {flag}");
            h.state_mut().run("layer.setProps", json!({"locks": {flag: false}})).unwrap();
            h.run_steps(3);
        }
    }
}

/// The Transform section's number field `name` (W, H, X or Y): two rows of two, in that order.
fn transform_field(h: &Harness<'_, PrismApp>, name: &str) -> Rect {
    let hs = headers(h);
    let top = hs.iter().find(|(n, _)| n == "Transform").expect("Transform").1.bottom();
    let bottom = hs.iter().find(|(n, _)| n == "Align and Distribute").expect("Align and Distribute").1.top();
    let mut fields: Vec<Rect> =
        h.query_all_by_role(egui::accesskit::Role::SpinButton).map(|n| n.rect()).filter(|r| r.top() >= top && r.bottom() <= bottom).collect();
    fields.sort_by(|a, b| a.top().total_cmp(&b.top()).then(a.left().total_cmp(&b.left())));
    assert_eq!(fields.len(), 4, "{fields:?}");
    fields[["W", "H", "X", "Y"].iter().position(|n| *n == name).unwrap()]
}

fn click(h: &mut Harness<'_, PrismApp>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(1);
    h.drag_at(at);
    h.run_steps(1);
    h.drop_at(at);
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'_, PrismApp>, name: &str, text: &str) {
    let field = transform_field(h, name);
    click(h, field.center());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    for c in text.chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.run_steps(2);
    }
}

/// The layer's content box as (W, H, X, Y), and the history's length.
fn boxed(h: &Harness<'_, PrismApp>, id: u64) -> ([i32; 4], usize) {
    let b = layer_of(h.state(), id).surface().unwrap().content_bounds();
    ([b.x1 - b.x0, b.y1 - b.y0, b.x0, b.y0], h.state().session.active().unwrap().history.past_len())
}

/// The painted 100 × 60 layer at (10, 10), selected.
fn painted() -> (Harness<'static, PrismApp>, u64) {
    let (s, layers) = kinds();
    let mut h = harness(s, 1.0, 320.0);
    select(&mut h, layers[0].1);
    assert_eq!(boxed(&h, layers[0].1).0, [100, 60, 10, 10]);
    (h, layers[0].1)
}

/// Every way to finish typing in W, H, X or Y is one history step.
#[test]
fn typing_in_a_transform_field_is_one_step() {
    for (name, text, want) in [("W", "50", [50, 30, 10, 10]), ("H", "30", [50, 30, 10, 10]), ("X", "25", [100, 60, 25, 10]), ("Y", "36", [100, 60, 10, 36])] {
        for end in ["Enter", "Tab", "click"] {
            let (mut h, id) = painted();
            let steps = boxed(&h, id).1;
            type_into(&mut h, name, text);
            match end {
                "Enter" => h.key_press(egui::Key::Enter),
                "Tab" => h.key_press(egui::Key::Tab),
                _ => click(&mut h, egui::pos2(600.0, 1590.0)),
            }
            h.run_steps(5);
            assert_eq!(boxed(&h, id), (want, steps + 1), "{name} {end}");
        }
    }
}

#[test]
fn arrow_keys_in_a_transform_field_are_one_step() {
    let (mut h, id) = painted();
    let steps = boxed(&h, id).1;
    let field = transform_field(&h, "X");
    click(&mut h, field.center());
    for _ in 0..3 {
        h.key_press(egui::Key::ArrowUp);
        h.run_steps(2);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    assert_eq!(boxed(&h, id), ([100, 60, 13, 10], steps + 1));
}

/// Esc, held arithmetic then Esc, and the old value typed again leave the layer and history alone.
#[test]
fn a_transform_field_left_as_it_was_is_no_step() {
    for (name, old) in [("W", "100"), ("H", "60"), ("X", "10"), ("Y", "10")] {
        for (text, end) in [("36", egui::Key::Escape), ("30+6", egui::Key::Escape), (old, egui::Key::Enter)] {
            let (mut h, id) = painted();
            let before = boxed(&h, id);
            type_into(&mut h, name, text);
            h.key_press(end);
            h.run_steps(5);
            assert_eq!(boxed(&h, id), before, "{name} `{text}` {end:?}");
        }
    }
}

/// A number being typed for one layer is never applied to another.
#[test]
fn a_typed_transform_stays_with_its_layer() {
    let (s, layers) = kinds();
    let (id, shape) = (layers[0].1, layers[1].1);
    let mut h = harness(s, 1.0, 320.0);
    select(&mut h, id);
    let before = (boxed(&h, id), boxed(&h, shape));
    type_into(&mut h, "X", "36");
    select(&mut h, shape);
    h.key_press(egui::Key::Enter);
    h.run_steps(5);
    assert_eq!((boxed(&h, id), boxed(&h, shape)), before);
}
