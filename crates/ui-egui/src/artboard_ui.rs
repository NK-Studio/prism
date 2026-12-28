//! Artboards in the shell: the pasteboard between boards and the board names on the canvas,
//! View › Fit Artboard on Screen, and the Properties panel section (X/Y/W/H, preset,
//! background). Everything that changes the document is `layer.artboard.set` and friends.

use egui::{Align2, Color32, Pos2, Rect, Stroke};
use prism_doc::{ArtboardBackground, Document, Layer};
use serde_json::{Value, json};

use crate::PrismApp;
use crate::canvas::ViewXform;
use crate::theme::Tokens;
use crate::widgets::Typed;

/// Screen rects covering the document image minus every artboard (vertical slabs between the
/// boards' x edges, split around the boards they cross).
pub fn pasteboard_rects(xf: &ViewXform, doc: &Document) -> Vec<Rect> {
    let canvas = doc.bounds();
    let boards: Vec<prism_geom::Rect> = doc.artboards().iter().map(|b| b.2.rect.intersect(&canvas)).filter(|r| !r.is_empty()).collect();
    let mut xs: Vec<i32> = vec![canvas.x0, canvas.x1];
    for b in &boards {
        xs.extend([b.x0, b.x1]);
    }
    xs.sort_unstable();
    xs.dedup();
    let mut out = Vec::new();
    for w in xs.windows(2) {
        let (x0, x1) = (w[0], w[1]);
        let mut spans: Vec<(i32, i32)> = boards.iter().filter(|b| b.x0 <= x0 && b.x1 >= x1).map(|b| (b.y0, b.y1)).collect();
        spans.sort_unstable();
        let mut y = canvas.y0;
        for (a, b) in spans {
            if a > y {
                out.push(xf.doc_rect(prism_geom::Rect::new(x0, y, x1, a)));
            }
            y = y.max(b);
        }
        if y < canvas.y1 {
            out.push(xf.doc_rect(prism_geom::Rect::new(x0, y, x1, canvas.y1)));
        }
    }
    out
}

/// Board outlines and names (the active board's name is highlighted, as in Photoshop).
pub fn draw_frames(app: &PrismApp, painter: &egui::Painter, xf: &ViewXform) {
    let Some(st) = app.session.active() else { return };
    let t = Tokens::get(painter.ctx());
    let active = st.active_layer.and_then(|id| st.doc.artboard_of(id));
    for (id, name, a) in st.doc.artboards() {
        let r = xf.doc_rect(a.rect);
        let on = active == Some(id);
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, if on { t.accent } else { Color32::from_black_alpha(90) }), egui::StrokeKind::Outside);
        let pos = Pos2::new(r.left(), r.top() - 4.0);
        painter.text(pos, Align2::LEFT_BOTTOM, name, egui::FontId::proportional(11.0), if on { t.text } else { t.text_dim });
    }
}

/// View › Fit Artboard on Screen: zoom to the active artboard (or the first one).
pub fn fit_artboard(app: &mut PrismApp) -> Result<Value, String> {
    let i = app.session.active_index().ok_or("no document")?;
    let st = app.session.active().ok_or("no document")?;
    let id = st.active_layer.and_then(|l| st.doc.artboard_of(l)).or_else(|| st.doc.artboards().last().map(|b| b.0)).ok_or("the document has no artboards")?;
    let b = st.doc.layer(id).and_then(Layer::artboard).map(|a| a.rect).ok_or("no artboard")?;
    let area = app.last_canvas_rect.size();
    let area = if area.x > 50.0 { area } else { egui::vec2(1200.0, 800.0) };
    let v = app.view_mut(i).ok_or("no document view")?;
    // Leave room for the name above the board.
    v.zoom = ((area.x - 60.0) / b.width().max(1) as f32).min((area.y - 80.0) / b.height().max(1) as f32).clamp(0.01, 64.0);
    // Widen before adding: a board near ±2^30, or one whose far edge saturated at i32::MAX,
    // overflows an i32 sum (#981).
    v.center = [((f64::from(b.x0) + f64::from(b.x1)) / 2.0) as f32, ((f64::from(b.y0) + f64::from(b.y1)) / 2.0) as f32];
    v.fit_pending = false;
    Ok(json!({"zoom": v.zoom, "artboard": id.0, "bounds": [b.x0, b.y0, b.x1, b.y1]}))
}

/// Properties panel for an artboard.
pub fn properties(app: &mut PrismApp, ui: &mut egui::Ui, layer: &Layer) {
    let Some(a) = layer.artboard().cloned() else { return };
    let t = Tokens::get(ui.ctx());
    let key = |k: &str| format!("artboard-{}-{k}", layer.id.0);
    let mut edit: Option<Value> = None;
    let mut typed = None;
    ui.label(egui::RichText::new(tl!("Artboard")).font(crate::theme::semibold(12.0)).color(t.text));
    ui.add_space(4.0);
    let mut preset = a.preset.clone();
    let mut opts: Vec<(String, &str)> = vec![(String::new(), tl!("Custom"))];
    opts.extend(prism_engine::artboard_cmds::PRESETS.iter().map(|(n, _, _)| (n.to_string(), *n)));
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Size")).color(t.text_dim).size(12.0));
        if crate::widgets::dropdown(ui, &key("preset"), &mut preset, &opts, 150.0) && !preset.is_empty() {
            edit = Some(json!({"layer": layer.id.0, "preset": preset}));
        }
    });
    let mut num = |ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>| -> bool {
        ui.label(egui::RichText::new(tl!(&label)).color(t.text_dim).size(12.0));
        // Each board has fields of its own: a number typed for one is never written to another.
        let r = ui.push_id((layer.id.0, label), |ui| crate::widgets::slider_value_field(ui, v, range, "px", 64.0)).inner;
        typed = typed.or(crate::widgets::typed(&r));
        r.changed()
    };
    let r = a.rect;
    ui.horizontal(|ui| {
        let (mut w, mut h) = (r.width() as f32, r.height() as f32);
        let cw = num(ui, "W", &mut w, 1.0..=300_000.0);
        let ch = num(ui, "H", &mut h, 1.0..=300_000.0);
        if cw || ch {
            edit = Some(json!({"layer": layer.id.0, "width": w.round(), "height": h.round(), "coalesce": key("wh")}));
        }
    });
    ui.horizontal(|ui| {
        let (mut x, mut y) = (r.x0 as f32, r.y0 as f32);
        let cx = num(ui, "X", &mut x, -300_000.0..=300_000.0);
        let cy = num(ui, "Y", &mut y, -300_000.0..=300_000.0);
        if cx || cy {
            edit = Some(json!({"layer": layer.id.0, "x": x.round(), "y": y.round(), "coalesce": key("xy")}));
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!("Artboard Background Color")).color(t.text_dim).size(12.0));
    });
    ui.horizontal(|ui| {
        let mut bg = a.background.name().to_string();
        let opts = [("white".to_string(), tl!("White")), ("black".to_string(), tl!("Black")), ("transparent".to_string(), tl!("Transparent")), ("custom".to_string(), tl!("Other…"))];
        if crate::widgets::dropdown(ui, &key("bg"), &mut bg, &opts, 120.0) {
            let mut params = json!({"layer": layer.id.0, "background": bg});
            if bg == "custom" {
                let hex = match a.background {
                    ArtboardBackground::Custom(c) => {
                        let [r8, g8, b8, _] = c.to_rgba8();
                        format!("#{:02x}{:02x}{:02x}", r8, g8, b8)
                    }
                    _ => "#ffffff".to_string(),
                };
                params["color"] = json!(hex);
            }
            edit = Some(params);
        }
        if let ArtboardBackground::Custom(c) = a.background {
            let [r8, g8, b8, _] = c.to_rgba8();
            let mut rgb = [r8, g8, b8];
            if crate::widgets::color_edit_button_srgb(ui, &mut rgb).changed() {
                edit = Some(json!({"layer": layer.id.0, "background": "custom", "color": format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]), "coalesce": key("color")}));
            }
        }
    });
    let typed_key = |n: u64| crate::typed_edit::key(&key("rect"), n);
    let done = match (typed, edit) {
        (Some(Typed::Restored(n)), _) => crate::typed_edit::end(app, ui.ctx(), n, &typed_key(n)),
        (Some(Typed::Changed(n)), Some(p)) => {
            let restore = json!({"layer": layer.id.0, "x": r.x0, "y": r.y0, "width": r.width(), "height": r.height()});
            crate::typed_edit::keep(app, ui.ctx(), n, &typed_key(n), "layer.artboard.set", p, restore).map(|_| ())
        }
        (_, Some(p)) => app.run("layer.artboard.set", p).map(|_| ()),
        (_, None) => Ok(()),
    };
    if let Err(e) = done {
        app.ui.status = e;
        app.ui.status_error = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::{invoke as menu, is_live, menu_items};

    fn app() -> (PrismApp, egui::Context) {
        let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        app.run("file.new", json!({"width": 100, "height": 50})).unwrap();
        app.sync_views();
        (app, egui::Context::default())
    }

    #[test]
    fn pasteboard_is_the_canvas_minus_the_boards() {
        let (mut app, _) = app();
        app.run("layer.new.artboard", json!({"rect": [0, 0, 40, 50]})).unwrap();
        app.run("layer.new.artboard", json!({"rect": [60, 10, 40, 30]})).unwrap();
        let doc = app.session.active().unwrap().doc.clone();
        let xf = ViewXform { rect: Rect::from_min_size(Pos2::ZERO, egui::vec2(100.0, 50.0)), zoom: 1.0, center: [50.0, 25.0], flip: false, rotation: 0.0 };
        let rects = pasteboard_rects(&xf, &doc);
        let area: f32 = rects.iter().map(|r| r.area()).sum();
        // 100×50 canvas − 40×50 − 40×30 boards.
        assert!((area - (5000.0 - 2000.0 - 1200.0)).abs() < 0.5, "{rects:?}");
        assert!(rects.iter().all(|r| !r.intersects(Rect::from_min_max(Pos2::new(0.5, 0.5), Pos2::new(39.5, 49.5)))));
    }

    #[test]
    fn fit_artboard_and_menu_items() {
        let (mut app, ctx) = app();
        for id in [
            "view.fitArtboardOnScreen",
            "window.panel.layerComps",
            "layer.new.artboard",
            "file.export.artboardsToFiles",
            "file.export.artboardsToPdf",
            "file.export.layerCompsToFiles",
            "view.clearSelectedArtboardGuides",
        ] {
            assert!(is_live(id), "{id}");
        }
        let enabled = |app: &PrismApp, id: &str| menu_items(app).into_iter().find(|i| i.id == id).is_some_and(|i| i.enabled);
        assert!(!enabled(&app, "view.fitArtboardOnScreen"));
        // Menu clicks without params open dialogs for the parameterised commands.
        let r = menu(&mut app, &ctx, "layer.new.artboard", json!({})).unwrap();
        assert!(r.get("dialog").is_some());
        app.run("layer.new.artboard", json!({"rect": [200, 0, 50, 20]})).unwrap();
        assert!(enabled(&app, "view.fitArtboardOnScreen"));
        let r = menu(&mut app, &ctx, "view.fitArtboardOnScreen", json!({})).unwrap();
        assert_eq!(r["bounds"], json!([200, 0, 250, 20]));
        let i = app.session.active_index().unwrap();
        assert_eq!(app.ui.views[i].center, [225.0, 10.0]);
        assert!(menu(&mut app, &ctx, "file.export.artboardsToFiles", json!({})).unwrap().get("dialog").is_some());
        // Window › Layer Comps shows the third History tab.
        menu(&mut app, &ctx, "window.panel.layerComps", json!({})).unwrap();
        assert!(app.ui.panels.history);
        assert_eq!(app.ui.dock_tabs.history, 2);
    }

    #[test]
    fn fit_artboard_centres_a_board_with_large_coordinates() {
        // #981: `(b.x0 + b.x1) as f32` overflowed i32 for boards near ±2^30 or the i32 edges,
        // panicking outside any dispatch guard.
        for (params, want) in [
            (json!({"x": 2147483000, "y": 0, "width": 600, "height": 1000}), [(2147483000.0 + 2147483600.0) / 2.0, 500.0]),
            (json!({"x": 1073741824, "width": 50, "height": 20}), [1073741849.0, 10.0]),
            (json!({"y": -1073741840, "width": 50, "height": 20}), [25.0, -1073741830.0]),
        ] {
            let (mut app, ctx) = app();
            let i = app.session.active_index().unwrap();
            app.run("layer.new.artboard", params.clone()).unwrap();
            app.sync_views();
            menu(&mut app, &ctx, "view.fitArtboardOnScreen", json!({})).unwrap();
            // The view centre is f32, so compare against the true midpoint rounded to f32.
            let c = app.ui.views[i].center;
            assert_eq!(c, [want[0] as f32, want[1] as f32], "{params}");
        }
    }

    fn drag(app: &mut PrismApp, from: [f64; 2], by: [f64; 2], mods: egui::Modifiers) {
        use crate::canvas::{ToolEvent, tool_event};
        tool_event(app, ToolEvent::Down { x: from[0], y: from[1], pressure: 1.0 }, mods);
        for t in [0.5, 1.0] {
            tool_event(app, ToolEvent::Move { x: from[0] + by[0] * t, y: from[1] + by[1] * t, pressure: 1.0 }, mods);
        }
        tool_event(app, ToolEvent::Up { x: from[0] + by[0], y: from[1] + by[1] }, mods);
    }

    fn boards(app: &PrismApp) -> Vec<prism_geom::Rect> {
        app.session.active().unwrap().doc.artboards().iter().map(|b| b.2.rect).collect()
    }

    /// The Properties section for the active board, in a panel of its own, with a second board
    /// (`[id, id]`, the first one active).
    fn panel() -> (egui_kittest::Harness<'static, PrismApp>, [u64; 2]) {
        let (mut app, _) = app();
        let mut board = |x: i32| app.run("layer.new.artboard", json!({"rect": [x, 5, 40, 30]})).unwrap()["layer"].as_u64().unwrap();
        let ids = [board(10), board(60)];
        app.run("layer.select", json!({"layer": ids[0]})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(320.0, 400.0)).build_ui_state(
            |ui, app: &mut PrismApp| {
                if !ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                    return;
                }
                if let Some(layer) = app.session.active().and_then(|st| st.doc.layer(st.active_layer?).cloned()) {
                    properties(app, ui, &layer);
                }
            },
            app,
        );
        PrismApp::setup_context(&h.ctx, Default::default());
        h.run_steps(4);
        (h, ids)
    }

    /// Type `text` into field `i` (0 = W, 1 = H, 2 = X, 3 = Y), one key at a time.
    fn type_into(h: &mut egui_kittest::Harness<'_, PrismApp>, i: usize, text: &str) {
        use egui_kittest::kittest::Queryable;
        let mut fields: Vec<Rect> = h.query_all_by_role(egui::accesskit::Role::SpinButton).map(|n| n.rect()).collect();
        fields.sort_by(|a, b| a.top().total_cmp(&b.top()).then(a.left().total_cmp(&b.left())));
        let at = fields[i].center();
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        for c in text.chars() {
            h.event(egui::Event::Text(c.to_string()));
            h.run_steps(2);
        }
    }

    /// The board's [w, h, x, y], and the history's length.
    fn board_box(h: &egui_kittest::Harness<'_, PrismApp>, id: u64) -> ([i32; 4], usize) {
        let st = h.state().session.active().unwrap();
        let r = st.doc.layer(prism_doc::LayerId(id)).unwrap().artboard().unwrap().rect;
        ([r.x1 - r.x0, r.y1 - r.y0, r.x0, r.y0], st.history.past_len())
    }

    #[test]
    fn each_number_typed_for_an_artboard_is_one_step() {
        for i in 0..4 {
            let (mut h, [id, _]) = panel();
            let (mut want, steps) = board_box(&h, id);
            for (n, text) in ["36", "48"].into_iter().enumerate() {
                type_into(&mut h, i, text);
                h.key_press(egui::Key::Enter);
                h.run_steps(4);
                want[i] = text.parse().unwrap();
                assert_eq!(board_box(&h, id), (want, steps + n + 1), "field {i} `{text}`");
            }
        }
    }

    #[test]
    fn escape_or_the_old_number_leaves_the_artboard_alone() {
        for i in 0..4 {
            for old in [false, true] {
                let (mut h, [id, _]) = panel();
                let before = board_box(&h, id);
                type_into(&mut h, i, &if old { before.0[i].to_string() } else { "36".to_string() });
                h.key_press(if old { egui::Key::Enter } else { egui::Key::Escape });
                h.run_steps(4);
                assert_eq!(board_box(&h, id), before, "field {i}, old number {old}");
                assert!(!h.state().session.active().unwrap().history.can_redo(), "field {i}: nothing to redo");
            }
        }
    }

    /// Esc after another board is shown doesn't write the first board's number to it.
    #[test]
    fn a_number_typed_for_an_artboard_stays_with_it() {
        let (mut h, [first, second]) = panel();
        let other = board_box(&h, second).0;
        type_into(&mut h, 2, "36");
        h.state_mut().run("layer.select", json!({"layer": second})).unwrap();
        h.run_steps(2);
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        assert_eq!((board_box(&h, first).0[2], board_box(&h, second).0), (36, other));
    }

    /// #1531: the Move tool drags a board by an empty spot on it (Auto-Select picks the board, not
    /// the Background under it), and ⌥-drag drags a copy off the original.
    #[test]
    fn move_tool_drags_an_artboard_by_its_empty_area() {
        let (mut app, _) = app();
        app.run("layer.new.artboard", json!({"rect": [0, 0, 40, 40]})).unwrap();
        let bg = app.session.active().unwrap().doc.layers[0].id.0;
        app.run("layer.select", json!({"layer": bg})).unwrap();
        app.ui.tool = crate::state::Tool::Move;
        app.ui.extras.snap = false;
        app.ui.view.show.smart_guides = false;
        drag(&mut app, [20.0, 20.0], [10.0, 5.0], egui::Modifiers::NONE);
        assert_eq!(boards(&app), vec![prism_geom::Rect::new(10, 5, 50, 45)]);
        let st = app.session.active().unwrap();
        assert_eq!(st.active_layer, Some(st.doc.artboards()[0].0));
        // ⌥-drag: the copy follows the pointer, the original stays.
        drag(&mut app, [20.0, 20.0], [50.0, 0.0], egui::Modifiers::ALT);
        let mut got = boards(&app);
        got.sort_by_key(|r| r.x0);
        assert_eq!(got, vec![prism_geom::Rect::new(10, 5, 50, 45), prism_geom::Rect::new(60, 5, 100, 45)]);
        // One undo step takes the copy back.
        app.run("edit.undo", json!({})).unwrap();
        assert_eq!(boards(&app).len(), 1);
    }

    #[test]
    fn comp_target_follows_selection_then_last_applied() {
        let (mut app, _) = app();
        assert_eq!(crate::comps_ui::target(&app), None);
        let a = app.run("layerComp.new", json!({})).unwrap()["comp"].as_u64().unwrap() as u32;
        let b = app.run("layerComp.new", json!({})).unwrap()["comp"].as_u64().unwrap() as u32;
        assert_eq!(crate::comps_ui::target(&app), Some(b));
        app.ui.layer_comp_selected = Some(a);
        assert_eq!(crate::comps_ui::target(&app), Some(a));
        app.ui.layer_comp_selected = Some(999);
        assert_eq!(crate::comps_ui::target(&app), Some(b));
    }
}
