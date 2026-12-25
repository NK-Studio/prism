//! Move tool hover: the layer a press would select is boxed on the canvas and lit in the Layers
//! panel, and nothing is selected or changed.

use egui::{Rect, pos2, vec2};
use egui_kittest::Harness;
use prism_doc::LayerId;
use serde_json::json;

use crate::PrismApp;
use crate::canvas::ViewXform;
use crate::state::Tool;
use crate::theme::{ThemeKind, Tokens};

/// A document with a type layer "I I" and the Background selected, the Move tool on.
fn harness<'a>() -> (Harness<'a, PrismApp>, LayerId) {
    let mut session = prism_engine::Session::new();
    session.execute("prefs.set", json!({"values":{"interface.theme":ThemeKind::Pro.id()}})).unwrap();
    session.execute("file.new", json!({"width": 400, "height": 200})).unwrap();
    let background = session.active().unwrap().active_layer.unwrap().0;
    let id = session.execute("type.create", json!({"x": 100, "y": 120, "text": "I I", "size": 60})).unwrap()["layer"].as_u64().unwrap();
    session.execute("layer.select", json!({"layer": background})).unwrap();
    let builder = Harness::builder().with_size(vec2(1440.0, 1000.0)).with_max_steps(64);
    let builder = if std::env::var_os("PRISM_WINDOW_SNAPSHOTS").is_some() { builder.wgpu() } else { builder };
    let mut h = builder.build_eframe(move |cc| {
        PrismApp::setup_context(&cc.egui_ctx, ThemeKind::Pro);
        let mut app = PrismApp::new(session, crate::Services::default());
        app.ui.theme = ThemeKind::Pro;
        app.ui.tool = Tool::Move;
        app
    });
    h.run_steps(8);
    (h, LayerId(id))
}

/// The text's box on screen.
fn text_box(h: &Harness<'_, PrismApp>, id: LayerId) -> Rect {
    let b = prism_engine::pick_cmds::outline(&h.state().session.active().unwrap().doc, id).unwrap();
    let xf = ViewXform::active(h.state()).unwrap();
    Rect::from_two_pos(xf.to_screen(b.x0 as f32, b.y0 as f32), xf.to_screen(b.x1 as f32, b.y1 as f32))
}

fn boxed(h: &Harness<'_, PrismApp>, at: Rect) -> bool {
    let accent = Tokens::for_kind(ThemeKind::Pro).accent;
    h.output()
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.color == accent && r.rect.min.distance(at.min) < 1.0 && r.rect.max.distance(at.max) < 1.0))
}

fn lit(h: &Harness<'_, PrismApp>, id: LayerId) -> bool {
    let row = crate::layer_row_ui::recorded(&h.ctx).into_iter().find(|r| r.layer == id.0).unwrap().row;
    let fill = Tokens::for_kind(ThemeKind::Pro).layer_hover;
    h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == fill && r.rect.contains(row.center())))
}

#[test]
fn hovering_text_boxes_it_and_lights_its_row() {
    let (mut h, id) = harness();
    let at = text_box(&h, id);
    let state = |h: &Harness<'_, PrismApp>| {
        let st = h.state().session.active().unwrap();
        (st.active_layer, st.revision, st.history.past_len())
    };
    let before = state(&h);
    assert!(!boxed(&h, at) && !lit(&h, id));
    // The middle is the gap between the letters.
    h.hover_at(at.center());
    h.run_steps(4);
    assert!(boxed(&h, at) && lit(&h, id));
    if let Some(dir) = std::env::var_os("PRISM_WINDOW_SNAPSHOTS") {
        std::fs::create_dir_all(&dir).unwrap();
        h.render().unwrap().save(std::path::PathBuf::from(dir).join("move-hover.png")).unwrap();
    }
    assert_eq!(state(&h), before, "a hover selects and changes nothing");
    // Bare canvas is the Background, which never lights.
    h.hover_at(at.right_bottom() + vec2(12.0, 12.0));
    h.run_steps(4);
    assert!(!boxed(&h, at) && !lit(&h, id) && h.state().move_hover.is_none());
    // Off the canvas.
    h.hover_at(at.center());
    h.run_steps(4);
    h.hover_at(pos2(700.0, 4.0));
    h.run_steps(4);
    assert!(!boxed(&h, at) && !lit(&h, id));
}

#[test]
fn only_a_press_that_would_select_is_announced() {
    let (mut h, id) = harness();
    let at = text_box(&h, id);
    let shows = |h: &mut Harness<'_, PrismApp>, set: &dyn Fn(&mut PrismApp)| {
        set(h.state_mut());
        h.hover_at(at.center());
        h.run_steps(4);
        boxed(h, at)
    };
    assert!(shows(&mut h, &|_| {}));
    assert!(!shows(&mut h, &|a| a.ui.tool = Tool::RectMarquee), "another tool");
    assert!(!shows(&mut h, &|a| {
        a.ui.tool = Tool::Move;
        a.ui.tool_options.move_auto_select = false;
    }));
    assert!(shows(&mut h, &|a| a.ui.tool_options.move_auto_select = true));
    assert!(!shows(&mut h, &|a| drop(a.session.execute("layer.setProps", json!({"layer": id.0, "locks": {"all": true}})).unwrap())), "locked");
    assert!(shows(&mut h, &|a| drop(a.session.execute("layer.setProps", json!({"layer": id.0, "locks": {"all": false}})).unwrap())));
    assert!(!shows(&mut h, &|a| drop(a.session.execute("layer.setProps", json!({"layer": id.0, "visible": false})).unwrap())), "hidden");
}

#[test]
fn a_press_selects_what_was_lit_and_the_box_hides_while_dragging() {
    let (mut h, id) = harness();
    let at = text_box(&h, id);
    h.hover_at(at.center());
    h.run_steps(4);
    assert!(boxed(&h, at));
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(button(at.center(), true));
    h.run_steps(2);
    let to = at.center() + vec2(30.0, 20.0);
    h.hover_at(to);
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().active_layer, Some(id));
    assert!(h.state().move_hover.is_none(), "no box while the layer moves");
    h.event(button(to, false));
    h.run_steps(4);
    let moved = text_box(&h, id);
    assert!(moved.min.distance(at.min) > 10.0);
    assert!(boxed(&h, moved), "back once it is dropped");
}
