//! The Layers panel under Lock All, as in Photoshop: of the footer only the buttons that add a layer
//! stay on, and the blend mode, Opacity and Fill are greyed.

use crate::{PrismApp, theme::ThemeKind};
use egui::{accesskit::Role, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use serde_json::{Value, json};

const FX: &str = "Add a layer style";
const MASK: &str = "Add a mask";
const TRASH: &str = "Delete layer";

fn harness() -> Harness<'static, PrismApp> {
    let mut s = prism_engine::Session::new();
    s.execute("file.new", json!({"width": 64, "height": 48})).unwrap();
    s.execute("layer.new.layer", json!({})).unwrap();
    let mut h = Harness::builder().with_size(vec2(1000.0, 720.0)).with_max_steps(64).build_eframe(move |cc| {
        PrismApp::setup_context(&cc.egui_ctx, ThemeKind::ProMedium);
        PrismApp::new(s, Default::default())
    });
    let ctx = h.ctx.clone();
    let (req, _rx) = crate::control::ControlRequest::new("ui.set", json!({"dock": {"collapsed": ["color", "properties", "history", "navigator"]}}));
    crate::control::handle(h.state_mut(), &ctx, &req);
    h.run_steps(8);
    h
}

fn run(h: &mut Harness<'_, PrismApp>, id: &str, params: Value) {
    h.state_mut().run(id, params).unwrap();
    h.run_steps(3);
}

fn on(h: &Harness<'_, PrismApp>, label: &str) -> bool {
    !h.get_by_label_contains(label).accesskit_node().is_disabled()
}

#[test]
fn a_fully_locked_layer_leaves_only_the_new_layer_buttons_on() {
    let mut h = harness();
    assert!(on(&h, FX) && on(&h, MASK) && on(&h, TRASH));
    run(&mut h, "layer.setProps", json!({"locks": {"all": true}}));
    for label in [FX, MASK, TRASH] {
        assert!(!on(&h, label), "{label} should be greyed");
    }
    for label in ["Create new fill or adjustment layer", "Create a new group", "Create a new layer"] {
        assert!(on(&h, label), "{label} should stay on");
    }
    run(&mut h, "layer.setProps", json!({"locks": {"all": false}}));
    assert!(on(&h, FX) && on(&h, MASK) && on(&h, TRASH));
}

#[test]
fn clicking_the_greyed_mask_button_adds_no_mask() {
    let mut h = harness();
    run(&mut h, "layer.setProps", json!({"locks": {"all": true}}));
    let steps = h.state().session.active().unwrap().history.past_len();
    h.get_by_label_contains(MASK).click();
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().history.past_len(), steps);
}

#[test]
fn a_layer_in_a_locked_group_is_locked_too() {
    let mut h = harness();
    let child = h.state().session.active().unwrap().active_layer.unwrap().0;
    run(&mut h, "layer.groupLayers", json!({}));
    run(&mut h, "layer.setProps", json!({"locks": {"all": true}}));
    run(&mut h, "layer.select", json!({"layer": child}));
    assert!(!on(&h, FX) && !on(&h, MASK));
}

#[test]
fn partial_locks_keep_styles_and_masks() {
    let mut h = harness();
    run(&mut h, "layer.setProps", json!({"locks": {"transparency": true, "pixels": true, "position": true}}));
    assert!(on(&h, FX) && on(&h, MASK));
}

/// Is the Layers panel's node with this role and name live? It is the lowest one: the options bar
/// above has an Opacity field of its own.
fn row_on(h: &Harness<'_, PrismApp>, role: Role, name: &str) -> bool {
    let named = h.query_all_by_role(role).filter(|n| {
        let a = n.accesskit_node();
        a.label().as_deref() == Some(name) || a.value().as_deref() == Some(name)
    });
    let lowest = named.max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    !lowest.unwrap_or_else(|| panic!("no {name}")).accesskit_node().is_disabled()
}

const LOOK: [(Role, &str); 3] = [(Role::ComboBox, "Normal"), (Role::Button, "Opacity"), (Role::Button, "Fill")];

#[test]
fn only_lock_all_greys_blend_mode_opacity_and_fill() {
    let mut h = harness();
    for (locks, live) in [(json!({"all": true}), false), (json!({"all": false}), true), (json!({"transparency": true, "pixels": true, "position": true}), true)]
    {
        run(&mut h, "layer.setProps", json!({"locks": locks}));
        for (role, name) in LOOK {
            assert_eq!(row_on(&h, role, name), live, "{name} with {locks}");
        }
    }
}

#[test]
fn number_keys_leave_a_fully_locked_layer_alone() {
    let mut h = harness();
    h.state_mut().ui.tool = crate::state::Tool::Move;
    let look = |h: &Harness<'_, PrismApp>| {
        let st = h.state().session.active().unwrap();
        let l = st.doc.layer(st.active_layer.unwrap()).unwrap();
        (l.opacity, l.fill_opacity)
    };
    run(&mut h, "layer.setProps", json!({"locks": {"all": true}}));
    crate::opacity_keys::press(h.state_mut(), 5, false, 0.0);
    crate::opacity_keys::press(h.state_mut(), 5, true, 5000.0);
    assert_eq!(look(&h), (1.0, 1.0));
    run(&mut h, "layer.setProps", json!({"locks": {"all": false, "pixels": true}}));
    crate::opacity_keys::press(h.state_mut(), 5, false, 10_000.0);
    assert_eq!(look(&h), (0.5, 1.0));
}
