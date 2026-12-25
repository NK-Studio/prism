//! Warp Text: live preview, one history step for OK, nothing left behind by Cancel.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use prism_doc::LayerId;
use serde_json::json;

use super::*;

fn harness() -> (Harness<'static, PrismApp>, u64) {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 600, "height": 400})).unwrap();
    app.sync_views();
    let layer = app.run("type.create", json!({"text": "Sample", "size": 60, "x": 50, "y": 200})).unwrap()["layer"].as_u64().unwrap();
    let mut h = Harness::builder().with_size(vec2(900.0, 700.0)).build_ui_state(
        |ui, app: &mut PrismApp| {
            if ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                crate::dialogs::show(app, ui.ctx());
            }
        },
        app,
    );
    PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::Pro);
    h.run_steps(3);
    (h, layer)
}

fn warp(h: &Harness<'static, PrismApp>, id: u64) -> Option<(String, f32)> {
    match &h.state().session.active().unwrap().doc.layer(LayerId(id)).unwrap().content {
        prism_doc::LayerContent::Text(t) => t.warp.as_ref().map(|w| (w.style.clone(), w.value)),
        _ => None,
    }
}

fn steps(h: &Harness<'static, PrismApp>) -> usize {
    h.state().session.active().unwrap().history.entries().len()
}

fn set(h: &mut Harness<'static, PrismApp>, d: u64, key: &str, v: Value) {
    h.state_mut().ui.dialog_mut(d).unwrap().fields.insert(key.into(), v);
    h.run_steps(3);
}

#[test]
fn preview_then_ok_is_one_step() {
    let (mut h, id) = harness();
    let before = steps(&h);
    let d = open(h.state_mut()).unwrap();
    h.run_steps(3);
    assert_eq!((warp(&h, id), steps(&h)), (None, before), "opening changes nothing");
    set(&mut h, d, "style", json!("flag"));
    for bend in [20.0, 40.0] {
        set(&mut h, d, "bend", json!(bend));
        assert_eq!(warp(&h, id), Some(("warpFlag".into(), bend)), "live");
    }
    h.get_by_label("OK").click();
    h.run_steps(3);
    assert!(h.state().ui.dialogs.is_empty());
    assert_eq!((warp(&h, id), steps(&h)), (Some(("warpFlag".into(), 40.0)), before + 1));
}

#[test]
fn cancel_restores_the_layer() {
    let (mut h, id) = harness();
    h.state_mut().run(COMMAND, json!({"layer": id, "style": "arc", "bend": 30})).unwrap();
    let original = warp(&h, id);
    let d = open(h.state_mut()).unwrap();
    assert_eq!(h.state_mut().ui.dialog_mut(d).unwrap().fields["style"], "arc", "opens on the layer's warp");
    h.run_steps(3);
    set(&mut h, d, "style", json!("wave"));
    set(&mut h, d, "bend", json!(-60));
    assert_ne!(warp(&h, id), original);
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(h.state().ui.dialogs.is_empty());
    assert_eq!(warp(&h, id), original);
}

#[test]
fn cancel_while_editing_keeps_the_typing() {
    let (mut h, _) = harness();
    let app = h.state_mut();
    app.ui.tool = crate::state::Tool::Type;
    crate::type_tool::pointer_up(app, [50.0, 350.0], [50.0, 350.0]);
    crate::type_tool::insert(app, "Typed");
    let id = app.ui.text_edit.as_ref().unwrap().layer;
    let d = open(app).unwrap();
    h.run_steps(3);
    set(&mut h, d, "style", json!("arch"));
    set(&mut h, d, "bend", json!(50));
    assert!(warp(&h, id).is_some());
    let ctx = h.ctx.clone();
    crate::native_dialogs::cancel(h.state_mut(), &ctx, d).unwrap();
    assert_eq!(warp(&h, id), None);
    let doc = &h.state().session.active().unwrap().doc;
    assert!(matches!(&doc.layer(LayerId(id)).unwrap().content, prism_doc::LayerContent::Text(t) if t.text == "Typed"));
}

#[test]
fn needs_a_type_layer() {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    assert!(open(&mut app).is_err());
    app.run("file.new", json!({"width": 60, "height": 40})).unwrap();
    assert!(open(&mut app).is_err());
}
