//! Edit › Clear acts on what is targeted, as in Photoshop: a layer mask, alpha channel or the Quick
//! Mask is filled with the background colour's grey inside the selection, never the layer's pixels.
//! An adjustment layer has only its mask to clear (`docs/refusal-messages.md`).

use prism_doc::{Layer, LayerId};
use prism_engine::Session;
use serde_json::{Value, json};

/// A white `depth`-bit document with (10,10)-(30,30) selected and `color` as the background colour.
fn session(depth: u32, color: &str) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 64, "height": 64, "depth": depth, "background": "white"})).unwrap();
    s.execute("tools.setColors", json!({"background": color})).unwrap();
    s
}

fn select(s: &mut Session) {
    s.execute("select.rect", json!({"x": 10, "y": 10, "width": 20, "height": 20})).unwrap();
}

/// Runs `cmd`, which makes a layer, and returns it.
fn add(s: &mut Session, cmd: &str, p: Value) -> LayerId {
    let id = s.execute(cmd, p).unwrap()["layer"].as_u64().unwrap();
    LayerId(id)
}

fn layer(s: &Session, id: LayerId) -> &Layer {
    s.active().unwrap().doc.layer(id).unwrap()
}

fn mask(s: &Session, id: LayerId, x: i32, y: i32) -> f32 {
    layer(s, id).mask.as_ref().unwrap().value(x, y)
}

fn steps(s: &Session) -> usize {
    s.active().unwrap().history.past_len()
}

#[test]
fn clearing_an_adjustment_layer_fills_its_mask_with_the_background_colour() {
    for depth in [8, 16, 32] {
        for (color, want) in [("#000000", 0.0), ("#808080", 128.0 / 255.0), ("#ffffff", 1.0)] {
            let mut s = session(depth, color);
            let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
            s.execute("layer.layerMask.revealAll", json!({})).unwrap();
            select(&mut s);
            let n = steps(&s);
            s.execute("edit.clear", json!({})).unwrap();
            assert!((mask(&s, id, 20, 20) - want).abs() < 0.005, "{depth}-bit {color}: {}", mask(&s, id, 20, 20));
            assert_eq!(mask(&s, id, 40, 40), 1.0, "{depth}-bit {color}: outside the selection");
            assert_eq!(steps(&s), n + 1, "one history step");
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!(mask(&s, id, 20, 20), 1.0, "{depth}-bit {color}: undone");
        }
    }
}

/// Where the adjustment was cleared from its mask, the layers below show unadjusted.
#[test]
fn the_cleared_area_loses_the_adjustment() {
    let mut s = session(8, "#000000");
    add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    select(&mut s);
    s.execute("edit.clear", json!({})).unwrap();
    let mut at = |x, y| s.execute("document.pixel", json!({"x": x, "y": y})).unwrap();
    assert_eq!(at(20, 20), json!([1.0, 1.0, 1.0, 1.0]));
    assert_eq!(at(40, 40), json!([0.0, 0.0, 0.0, 1.0]));
}

#[test]
fn a_soft_selection_clears_the_mask_softly() {
    let mut s = session(8, "#000000");
    let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    s.execute("select.rect", json!({"x": 10, "y": 10, "width": 30, "height": 30, "feather": 4})).unwrap();
    s.execute("edit.clear", json!({})).unwrap();
    let edge = mask(&s, id, 10, 25);
    assert!(edge > 0.2 && edge < 0.8, "{edge}");
    assert!(mask(&s, id, 25, 25) < 0.02);
}

#[test]
fn a_targeted_mask_is_cleared_instead_of_the_layer() {
    for (cmd, p) in [
        ("layer.new.layer", json!({})),
        ("layer.newFillLayer.solidColor", json!({"color": "#ff0000"})),
        ("shape.create", json!({"kind": "ellipse", "rect": [8, 8, 40, 40]})),
        ("type.create", json!({"x": 8, "y": 30, "text": "Hi", "size": 20})),
        ("layer.new.group", json!({})),
    ] {
        let mut s = session(8, "#000000");
        let id = add(&mut s, cmd, p);
        if cmd == "layer.new.layer" {
            s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
        }
        s.execute("layer.layerMask.revealAll", json!({})).unwrap();
        select(&mut s);
        let before = layer(&s, id).content.clone();
        s.execute("edit.clear", json!({"target": "mask"})).unwrap();
        assert_eq!((mask(&s, id, 20, 20), mask(&s, id, 40, 40)), (0.0, 1.0), "{cmd}");
        let pixels = |c: &prism_doc::LayerContent| match c {
            prism_doc::LayerContent::Raster(r) => Some(r.rgba(20, 20)),
            _ => None,
        };
        assert_eq!(pixels(&before), pixels(&layer(&s, id).content), "{cmd}: the pixels stay");
    }
}

#[test]
fn viewing_the_mask_targets_it() {
    let mut s = session(8, "#000000");
    let id = add(&mut s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    s.execute("view.layerMask", json!({"layer": id.0, "mode": "gray"})).unwrap();
    select(&mut s);
    s.execute("edit.clear", json!({})).unwrap();
    assert_eq!(mask(&s, id, 20, 20), 0.0);
    assert_eq!(layer(&s, id).surface().unwrap().rgba(20, 20), [0.0, 1.0, 0.0, 1.0]);
}

#[test]
fn a_targeted_channel_is_cleared_instead_of_the_layer() {
    let green = |s: &Session, id| layer(s, id).surface().unwrap().rgba(20, 20);
    let mut s = session(8, "#ffffff");
    let id = add(&mut s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
    s.execute("channel.new", json!({})).unwrap();
    select(&mut s);
    s.execute("edit.clear", json!({"target": {"channel": 0}})).unwrap();
    let ch = &s.active().unwrap().doc.channels[0].surface;
    assert_eq!((ch.sample_channel(20, 20, 0), ch.sample_channel(40, 40, 0)), (1.0, 0.0));
    assert_eq!(green(&s, id), [0.0, 1.0, 0.0, 1.0]);
}

#[test]
fn a_hidden_or_locked_layer_keeps_its_mask() {
    for (props, why) in [(json!({"visible": false}), "the target layer is hidden"), (json!({"locks": {"all": true}}), "the layer is locked")] {
        let mut s = session(8, "#000000");
        let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
        s.execute("layer.layerMask.revealAll", json!({})).unwrap();
        select(&mut s);
        s.execute("layer.setProps", props).unwrap();
        let e = s.execute("edit.clear", json!({})).unwrap_err().to_string();
        assert_eq!(e, format!("Could not clear because {why}."));
        assert_eq!(mask(&s, id, 20, 20), 1.0);
    }
}

/// Photoshop gives every adjustment layer a mask; one without gets it here.
#[test]
fn an_adjustment_layer_without_a_mask_gets_one() {
    let mut s = session(8, "#000000");
    let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    assert!(layer(&s, id).mask.is_none());
    select(&mut s);
    let n = steps(&s);
    s.execute("edit.clear", json!({})).unwrap();
    assert_eq!((mask(&s, id, 20, 20), mask(&s, id, 40, 40)), (0.0, 1.0));
    assert_eq!(steps(&s), n + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(layer(&s, id).mask.is_none());
}

/// The `layer` param, not the active layer, decides what is cleared.
#[test]
fn the_layer_param_is_the_one_cleared() {
    let mut s = session(8, "#000000");
    let adj = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    let top = add(&mut s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
    select(&mut s);
    s.execute("edit.clear", json!({"layer": adj.0})).unwrap();
    assert_eq!(mask(&s, adj, 20, 20), 0.0);
    assert_eq!(layer(&s, top).surface().unwrap().rgba(20, 20), [0.0, 1.0, 0.0, 1.0]);
    s.execute("layer.select", json!({"layer": adj.0})).unwrap();
    s.execute("edit.clear", json!({"layer": top.0})).unwrap();
    assert_eq!(layer(&s, top).surface().unwrap().rgba(20, 20)[3], 0.0);
}

/// A single colour channel can't turn transparent: it takes the background colour's value.
#[test]
fn a_targeted_colour_channel_is_filled() {
    let mut s = session(8, "#000000");
    let id = add(&mut s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#ffffff"})).unwrap();
    s.execute("channel.target", json!({"channel": "green"})).unwrap();
    select(&mut s);
    s.execute("edit.clear", json!({})).unwrap();
    assert_eq!(layer(&s, id).surface().unwrap().rgba(20, 20), [1.0, 0.0, 1.0, 1.0]);
    assert_eq!(layer(&s, id).surface().unwrap().rgba(40, 40), [1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn a_missing_target_is_an_error() {
    let mut s = session(8, "#000000");
    add(&mut s, "layer.new.layer", json!({}));
    select(&mut s);
    let n = steps(&s);
    for target in [json!("mask"), json!({"channel": 9}), json!("quickMask")] {
        assert!(s.execute("edit.clear", json!({"target": target})).is_err(), "{target}");
    }
    assert_eq!(steps(&s), n);
}
