//! The Layers panel under Lock All, as in Photoshop: of the footer only the buttons that add a layer
//! stay on, and the blend mode, Opacity and Fill are greyed.

use super::{Indicator, RowLock};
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
    assert!(on(&h, FX) && on(&h, MASK) && on(&h, TRASH));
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

const LOCKS: [&str; 5] =
    ["Lock transparent pixels", "Lock image pixels", "Lock position", "Prevent auto-nesting in and out of Artboards and Frames", "Lock all"];
const FILTERS: [&str; 5] =
    ["Filter for pixel layers", "Filter for adjustment layers", "Filter for type layers", "Filter for shape layers", "Filter for smart objects"];

fn select_background(h: &mut Harness<'_, PrismApp>) {
    let bg = h.state().session.active().unwrap().doc.layers[0].id.0;
    run(h, "layer.select", json!({"layer": bg}));
}

#[test]
fn the_background_greys_the_lock_buttons_and_styles() {
    let mut h = harness();
    for label in LOCKS {
        assert!(on(&h, label), "{label} is live on a normal layer");
    }
    select_background(&mut h);
    for label in LOCKS.into_iter().chain([FX]) {
        assert!(!on(&h, label), "{label} should be greyed on the Background");
    }
    // The mask button and, with another layer left, the trash stay on, as in Photoshop.
    for label in [MASK, TRASH, "Create new fill or adjustment layer", "Create a new group", "Create a new layer"] {
        assert!(on(&h, label), "{label} should stay on");
    }
    let steps = h.state().session.active().unwrap().history.past_len();
    h.get_by_label_contains("Lock position").click();
    h.run_steps(3);
    let st = h.state().session.active().unwrap();
    assert_eq!(st.history.past_len(), steps);
    assert!(st.doc.layers[0].locks.position);
}

#[test]
fn layer_filters_need_more_than_a_background() {
    let mut h = harness();
    select_background(&mut h);
    for label in FILTERS {
        assert!(on(&h, label), "{label} is live with several layers");
    }
    let top = h.state().session.active().unwrap().doc.layers[1].id.0;
    run(&mut h, "layer.delete", json!({"layer": top}));
    for label in FILTERS {
        assert!(!on(&h, label), "{label} should be greyed with only a Background");
    }
    // A filter left on from another document can still be turned off.
    h.state_mut().ui.layer_filter = vec!["type".into()];
    h.run_steps(3);
    assert!(on(&h, FILTERS[2]));
}

/// Which of [`LOCKS`] are live, in order.
fn locks_on(h: &Harness<'_, PrismApp>) -> [bool; 5] {
    LOCKS.map(|label| on(h, label))
}

// The states below were measured in Photoshop 2026 (27.4).

#[test]
fn lock_all_leaves_only_its_own_button_on() {
    let mut h = harness();
    run(&mut h, "layer.setProps", json!({"locks": {"all": true}}));
    assert_eq!(locks_on(&h), [false, false, false, false, true]);
    h.get_by_label_contains("Lock all").click();
    h.run_steps(3);
    assert_eq!(locks_on(&h), [true; 5], "one click unlocks");
}

#[test]
fn a_locked_group_greys_its_layers_lock_buttons() {
    let mut h = harness();
    let child = h.state().session.active().unwrap().active_layer.unwrap().0;
    let group = h.state_mut().run("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap();
    h.run_steps(3);
    // A group has no pixels of its own and is not locked in place by itself.
    assert_eq!(locks_on(&h), [false, false, false, true, true]);
    run(&mut h, "layer.setProps", json!({"locks": {"all": true}}));
    assert_eq!(locks_on(&h), [false, false, false, false, true]);
    run(&mut h, "layer.select", json!({"layer": child}));
    assert_eq!(locks_on(&h), [false; 5]);
    // Its own Lock All can still be taken off.
    run(&mut h, "layer.setProps", json!({"layer": group, "locks": {"all": false}}));
    run(&mut h, "layer.setProps", json!({"locks": {"all": true}}));
    run(&mut h, "layer.setProps", json!({"layer": group, "locks": {"all": true}}));
    assert_eq!(locks_on(&h), [false, false, false, false, true]);
}

#[test]
fn locked_pixels_grey_the_transparency_lock() {
    let mut h = harness();
    for (lock, live) in [("pixels", [false, true, true, true, true]), ("transparency", [true; 5]), ("position", [true; 5])] {
        run(&mut h, "layer.setProps", json!({"locks": {lock: true}}));
        assert_eq!(locks_on(&h), live, "{lock}");
        run(&mut h, "layer.setProps", json!({"locks": {lock: false}}));
    }
}

#[test]
fn layers_without_pixels_have_no_pixel_locks() {
    let mut h = harness();
    run(&mut h, "type.create", json!({"text": "ab", "size": 12, "x": 5, "y": 20}));
    assert_eq!(locks_on(&h), [false, false, true, true, true]);
    run(&mut h, "layer.newAdjustmentLayer.invert", json!({}));
    assert_eq!(locks_on(&h), [false, false, true, true, true]);
    // A pixel lock such a layer already carries can still be taken off.
    run(&mut h, "layer.setProps", json!({"locks": {"pixels": true}}));
    assert_eq!(locks_on(&h), [false, true, true, true, true]);
}

/// The padlock drawn on `layer`'s row.
fn padlock(h: &Harness<'_, PrismApp>, layer: u64) -> Option<RowLock> {
    let rows = crate::layer_row_ui::recorded(&h.ctx);
    let row = rows.iter().find(|r| r.layer == layer).unwrap_or_else(|| panic!("no row for {layer}"));
    row.indicators.iter().find_map(|(kind, _)| if let Indicator::Lock(lock) = kind { Some(*lock) } else { None })
}

#[test]
fn rows_show_photoshops_padlocks() {
    let mut h = harness();
    let background = h.state().session.active().unwrap().doc.layers[0].id.0;
    let layer = h.state().session.active().unwrap().active_layer.unwrap().0;
    assert_eq!((padlock(&h, background), padlock(&h, layer)), (Some(RowLock::Partial), None));
    for key in ["transparency", "pixels", "position", "artboard"] {
        run(&mut h, "layer.setProps", json!({"locks": {key: true}}));
        assert_eq!(padlock(&h, layer), Some(RowLock::Partial), "{key}");
        run(&mut h, "layer.setProps", json!({"locks": {key: false}}));
    }
    run(&mut h, "layer.setProps", json!({"locks": {"all": true}}));
    assert_eq!(padlock(&h, layer), Some(RowLock::Full));
}

#[test]
fn layers_in_a_locked_group_show_a_dimmed_padlock() {
    let mut h = harness();
    let outside = h.state().session.active().unwrap().active_layer.unwrap().0;
    let layer = h.state_mut().run("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap();
    let inner = h.state_mut().run("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap();
    let outer = h.state_mut().run("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap();
    run(&mut h, "layer.setProps", json!({"layer": outer, "locks": {"all": true}}));
    let locks = |h: &Harness<'_, PrismApp>| [outer, inner, layer, outside].map(|id| padlock(h, id));
    assert_eq!(locks(&h), [Some(RowLock::Full), Some(RowLock::Inherited), Some(RowLock::Inherited), None]);
    // A partial lock of its own doesn't change the inherited padlock; its own Lock All does.
    run(&mut h, "layer.setProps", json!({"layer": layer, "locks": {"position": true}}));
    assert_eq!(padlock(&h, layer), Some(RowLock::Inherited));
    run(&mut h, "layer.setProps", json!({"layer": layer, "locks": {"all": true}}));
    assert_eq!(padlock(&h, layer), Some(RowLock::Full));
}
