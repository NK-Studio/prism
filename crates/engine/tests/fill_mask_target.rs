//! Edit › Fill and the fill keys on a layer mask, as in Photoshop: an adjustment layer has only its
//! mask to fill, and a targeted mask can be filled on any layer (`docs/refusal-messages.md`).

use prism_doc::{Layer, LayerId};
use prism_engine::Session;
use serde_json::{Value, json};

/// A white document with #5a5a5a as the foreground and black as the background colour.
fn session(depth: u32) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 64, "height": 64, "depth": depth, "background": "white"})).unwrap();
    s.execute("tools.setColors", json!({"foreground": "#5a5a5a", "background": "#000000"})).unwrap();
    s
}

fn select(s: &mut Session) {
    s.execute("select.rect", json!({"x": 10, "y": 10, "width": 20, "height": 20})).unwrap();
}

fn add(s: &mut Session, cmd: &str, p: Value) -> LayerId {
    LayerId(s.execute(cmd, p).unwrap()["layer"].as_u64().unwrap())
}

/// An Invert adjustment layer with a white mask.
fn adjustment(s: &mut Session) -> LayerId {
    let id = add(s, "layer.newAdjustmentLayer.invert", json!({}));
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    id
}

fn layer(s: &Session, id: LayerId) -> &Layer {
    s.active().unwrap().doc.layer(id).unwrap()
}

/// The mask inside and outside the selected part.
fn mask(s: &Session, id: LayerId) -> [f32; 2] {
    let m = layer(s, id).mask.as_ref().unwrap();
    [m.value(15, 15), m.value(40, 40)]
}

fn near(got: [f32; 2], want: [f32; 2]) {
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.01), "{got:?} is not {want:?}");
}

fn steps(s: &Session) -> usize {
    s.active().unwrap().history.past_len()
}

const GREY: f32 = 90.0 / 255.0;

#[test]
fn fill_on_an_adjustment_layer_fills_its_mask() {
    for depth in [8, 16, 32] {
        let mut s = session(depth);
        let id = adjustment(&mut s);
        select(&mut s);
        assert!(s.is_enabled("edit.fill"));
        let n = steps(&s);
        s.execute("edit.fill", json!({"contents": "foreground"})).unwrap();
        near(mask(&s, id), [GREY, 1.0]);
        assert_eq!(steps(&s), n + 1);
        s.execute("edit.undo", json!({})).unwrap();
        near(mask(&s, id), [1.0, 1.0]);
        // Opacity and blend mode as everywhere else.
        s.execute("edit.fill", json!({"contents": "black", "opacity": 50})).unwrap();
        near(mask(&s, id), [0.5, 1.0]);
        s.execute("edit.fill", json!({"contents": "gray", "mode": "multiply"})).unwrap();
        near(mask(&s, id), [0.25, 1.0]);
        // Without a selection the whole mask is filled.
        s.execute("select.deselect", json!({})).unwrap();
        s.execute("edit.fill", json!({"contents": "black"})).unwrap();
        near(mask(&s, id), [0.0, 0.0]);
    }
}

#[test]
fn the_fill_keys_fill_an_adjustment_layers_mask() {
    for (cmd, want) in
        [("edit.fillForeground", GREY), ("edit.fillBackground", 0.0), ("edit.fillForegroundPreserve", GREY), ("edit.fillBackgroundPreserve", 0.0)]
    {
        let mut s = session(8);
        let id = adjustment(&mut s);
        select(&mut s);
        assert!(s.is_enabled(cmd), "{cmd}");
        s.execute(cmd, json!({})).unwrap();
        near(mask(&s, id), [want, 1.0]);
    }
}

/// As with Clear, filling makes the mask that Photoshop would have given the layer, in one step.
#[test]
fn an_adjustment_layer_without_a_mask_gets_one() {
    let mut s = session(8);
    let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    select(&mut s);
    let n = steps(&s);
    s.execute("edit.fill", json!({"contents": "black"})).unwrap();
    near(mask(&s, id), [0.0, 1.0]);
    assert_eq!(steps(&s), n + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(layer(&s, id).mask.is_none());
    s.execute("edit.redo", json!({})).unwrap();
    near(mask(&s, id), [0.0, 1.0]);
}

/// The `"layer"` param picks the layer whose mask is filled, whatever is active.
#[test]
fn the_layer_param_is_the_one_filled() {
    let mut s = session(8);
    let id = adjustment(&mut s);
    let top = add(&mut s, "layer.new.layer", json!({}));
    select(&mut s);
    s.execute("edit.fill", json!({"contents": "black", "layer": id.0})).unwrap();
    near(mask(&s, id), [0.0, 1.0]);
    assert!(layer(&s, top).surface().unwrap().content_bounds().is_empty());
}

#[test]
fn the_targeted_mask_of_any_layer_can_be_filled() {
    for (cmd, p) in [
        ("layer.new.layer", json!({})),
        ("layer.newFillLayer.solidColor", json!({"color": "#ff0000"})),
        ("shape.create", json!({"kind": "ellipse", "rect": [8, 8, 40, 40]})),
        ("type.create", json!({"x": 8, "y": 30, "text": "Hi", "size": 20})),
        ("layer.new.group", json!({})),
    ] {
        let mut s = session(8);
        let id = add(&mut s, cmd, p);
        s.execute("layer.layerMask.revealAll", json!({})).unwrap();
        select(&mut s);
        assert!(s.is_enabled_with("edit.fill", &json!({"target": "mask"})), "{cmd}");
        assert_eq!(s.is_enabled("edit.fill"), cmd == "layer.new.layer", "{cmd}: the content");
        s.execute("edit.fill", json!({"contents": "black", "target": "mask"})).unwrap();
        near(mask(&s, id), [0.0, 1.0]);
    }
}

/// Photoshop fills the mask of a layer whose pixels are locked, not of a hidden or fully locked one.
#[test]
fn a_hidden_or_fully_locked_layer_keeps_its_mask() {
    for (props, why) in [(json!({"visible": false}), "the target layer is hidden"), (json!({"locks": {"all": true}}), "the layer is locked")] {
        for make in ["layer.newAdjustmentLayer.invert", "layer.new.layer"] {
            let mut s = session(8);
            let id = add(&mut s, make, json!({}));
            s.execute("layer.layerMask.revealAll", json!({})).unwrap();
            select(&mut s);
            s.execute("layer.setProps", props.clone()).unwrap();
            let n = steps(&s);
            for cmd in ["edit.fill", "edit.fillBackground"] {
                let e = s.execute(cmd, json!({"target": "mask"})).unwrap_err().to_string();
                assert_eq!(e, format!("Could not complete the command because {why}."), "{make} {cmd}");
            }
            near(mask(&s, id), [1.0, 1.0]);
            assert_eq!(steps(&s), n);
        }
    }
    let mut s = session(8);
    let id = add(&mut s, "layer.new.layer", json!({}));
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    s.execute("layer.setProps", json!({"locks": {"pixels": true}})).unwrap();
    select(&mut s);
    s.execute("edit.fill", json!({"contents": "black", "target": "mask"})).unwrap();
    near(mask(&s, id), [0.0, 1.0]);
}

#[test]
fn fade_blends_a_filled_adjustment_mask_back() {
    // Also where the fill made the mask.
    for with_mask in [true, false] {
        let mut s = session(8);
        let id = if with_mask { adjustment(&mut s) } else { add(&mut s, "layer.newAdjustmentLayer.invert", json!({})) };
        select(&mut s);
        s.execute("edit.fill", json!({"contents": "black"})).unwrap();
        s.execute("edit.fade", json!({"opacity": 50})).unwrap();
        near(mask(&s, id), [0.5, 1.0]);
    }
}

#[test]
fn what_cannot_be_filled_is_an_error() {
    let mut s = session(8);
    let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    select(&mut s);
    let n = steps(&s);
    for p in [json!({"contents": "contentAware"}), json!({"contents": "history"}), json!({"contents": "nope"}), json!({"target": {"channel": 9}})] {
        assert!(s.execute("edit.fill", p.clone()).is_err(), "{p}");
    }
    assert!(layer(&s, id).mask.is_none());
    add(&mut s, "layer.new.layer", json!({}));
    assert!(s.execute("edit.fill", json!({"target": "mask"})).is_err(), "no mask");
    assert_eq!(steps(&s), n + 1);
    assert!(Session::new().execute("edit.fill", json!({"target": "mask"})).is_err());
}
