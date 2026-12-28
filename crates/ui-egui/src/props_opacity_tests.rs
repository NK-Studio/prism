//! The Studio themes' Properties panel: a pixel layer's Opacity and Fill sliders follow a whole
//! drag and leave one history step with the value where the pointer let go.

use egui::{Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::PrismApp;
use crate::theme::ThemeKind;

fn harness() -> Harness<'static, PrismApp> {
    let mut s = prism_engine::Session::new();
    s.execute("file.new", json!({"width": 96, "height": 64})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Paint"})).unwrap();
    let app = PrismApp::new(s, crate::Services::default());
    let mut h = Harness::builder().with_size(vec2(320.0, 600.0)).with_step_dt(0.25).build_ui_state(
        |ui, app: &mut PrismApp| {
            if !ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                return;
            }
            super::panel_body(app, ui, crate::dock_model::PanelId::Properties);
        },
        app,
    );
    PrismApp::setup_context(&h.ctx, ThemeKind::Studio);
    h.state_mut().ui.theme = ThemeKind::Studio;
    h.run_steps(4);
    h
}

fn layer(h: &Harness<'_, PrismApp>) -> prism_doc::Layer {
    let st = h.state().session.active().unwrap();
    st.doc.layer(st.active_layer.unwrap()).unwrap().clone()
}

fn drag(h: &mut Harness<'_, PrismApp>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    for i in 1..=6 {
        h.hover_at(from + (to - from) * (i as f32 / 6.0));
        h.run_steps(1);
    }
    h.drop_at(to);
    h.run_steps(3);
}

#[test]
fn opacity_and_fill_drags_are_one_step_ending_where_released() {
    for (name, value) in [("Opacity", (|l: &prism_doc::Layer| l.opacity) as fn(&prism_doc::Layer) -> f32), ("Fill", |l| l.fill_opacity)] {
        let mut h = harness();
        let label = h.query_all_by_label(name).map(|n| n.rect()).next_back().unwrap_or_else(|| panic!("{name}: no label"));
        let panel = h.ctx.content_rect();
        // The slider row under the label spans the panel; its track ends 7 pt in from each side.
        let y = label.bottom() + 14.0;
        let (left, right) = (label.left() + 7.0, panel.right() - 7.0 - 8.0);
        let before = h.state().session.active().unwrap().history.past_len();
        // From the knob at 100 % to a quarter of the track: far past egui's 6 pt drag threshold.
        drag(&mut h, Pos2::new(right, y), Pos2::new(left + (right - left) * 0.25, y));
        let v = value(&layer(&h));
        assert!((0.15..0.4).contains(&v), "{name}: released at about 25 %, got {v}");
        let history = &h.state().session.active().unwrap().history;
        assert_eq!(history.past_len(), before + 1, "{name}: one step: {:?}", history.entries());
    }
}

/// NV-1: typing in the number beside the slider is one step on Enter and none on Esc.
#[test]
fn typing_opacity_and_fill_is_one_step_or_none() {
    for (name, value) in [("Opacity", (|l: &prism_doc::Layer| l.opacity) as fn(&prism_doc::Layer) -> f32), ("Fill", |l| l.fill_opacity)] {
        for (key, want, steps) in [(egui::Key::Enter, 0.45, 1), (egui::Key::Escape, 1.0, 0)] {
            let mut h = harness();
            let label = h.query_all_by_label(name).map(|n| n.rect()).next_back().unwrap_or_else(|| panic!("{name}: no label"));
            let mut fields = h.query_all_by_role(egui::accesskit::Role::SpinButton).map(|n| n.rect());
            let field = fields.find(|r| r.y_range().contains(label.center().y)).unwrap_or_else(|| panic!("{name}: no field"));
            drop(fields);
            let before = h.state().session.active().unwrap().history.past_len();
            h.hover_at(field.center());
            h.run_steps(1);
            h.drag_at(field.center());
            h.run_steps(1);
            h.drop_at(field.center());
            h.run_steps(3);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.run_steps(1);
            for c in ["4", "5"] {
                h.event(egui::Event::Text(c.into()));
                h.run_steps(2);
            }
            assert!((value(&layer(&h)) - 0.45).abs() < 1e-4, "{name}: live, got {}", value(&layer(&h)));
            h.key_press(key);
            h.run_steps(4);
            assert!((value(&layer(&h)) - want).abs() < 1e-4, "{name} {key:?}: got {}", value(&layer(&h)));
            let history = &h.state().session.active().unwrap().history;
            assert_eq!(history.past_len(), before + steps, "{name} {key:?}: {:?}", history.entries());
        }
    }
}

#[test]
fn a_fully_locked_layers_sliders_do_not_move() {
    for name in ["Opacity", "Fill"] {
        let mut h = harness();
        h.state_mut().run("layer.setProps", json!({"locks": {"all": true}})).unwrap();
        h.run_steps(3);
        let label = h.query_all_by_label(name).map(|n| n.rect()).next_back().unwrap_or_else(|| panic!("{name}: no label"));
        let y = label.bottom() + 14.0;
        let right = h.ctx.content_rect().right() - 15.0;
        drag(&mut h, Pos2::new(right, y), Pos2::new(right * 0.25, y));
        assert_eq!((layer(&h).opacity, layer(&h).fill_opacity), (1.0, 1.0), "{name}");
    }
}
