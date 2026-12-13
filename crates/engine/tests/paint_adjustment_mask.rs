//! The paint tools on an adjustment layer paint its mask, as in Photoshop: the layer has no pixels
//! of its own, so the brush, pencil, eraser, paint bucket and gradient edit the mask without it
//! being targeted, and give the layer a mask if it has none.

use prism_doc::{Layer, LayerId};
use prism_engine::Session;
use serde_json::{Value, json};

/// A white document with black as the foreground and white as the background colour.
fn session(depth: u32) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 64, "height": 64, "depth": depth, "background": "white"})).unwrap();
    s.execute("tools.setColors", json!({"foreground": "#000000", "background": "#ffffff"})).unwrap();
    s
}

/// An Invert adjustment layer, with a white mask when `masked`.
fn adjustment(s: &mut Session, masked: bool) -> LayerId {
    let id = LayerId(s.execute("layer.newAdjustmentLayer.invert", json!({})).unwrap()["layer"].as_u64().unwrap());
    if masked {
        s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    }
    id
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

fn stroke() -> Value {
    json!({"points": [[10, 20], [30, 20]], "brush": {"size": 9, "hardness": 100}})
}

/// Each tool, with no `"target"`, and a point it paints black and one it leaves white.
fn tools() -> Vec<(&'static str, Value, [i32; 2], [i32; 2])> {
    vec![
        ("paint.stroke", stroke(), [20, 20], [50, 50]),
        ("paint.pencil", stroke(), [20, 20], [50, 50]),
        ("paint.gradient", json!({"from": [0, 0], "to": [63, 0]}), [0, 30], [63, 30]),
        ("paint.bucket", json!({"x": 5, "y": 5}), [40, 40], [100, 100]),
    ]
}

#[test]
fn the_paint_tools_paint_an_adjustment_layers_mask() {
    for depth in [8, 16, 32] {
        for (cmd, p, black, white) in tools() {
            let mut s = session(depth);
            let id = adjustment(&mut s, true);
            assert!(s.is_enabled(cmd), "{cmd}");
            let n = steps(&s);
            s.execute(cmd, p).unwrap();
            assert!(mask(&s, id, black[0], black[1]) < 0.05, "{cmd} at {depth} bits");
            // Outside the canvas a mask keeps its default (white).
            assert!(mask(&s, id, white[0], white[1]) > 0.95, "{cmd} at {depth} bits");
            assert_eq!(steps(&s), n + 1, "{cmd}");
            s.execute("edit.undo", json!({})).unwrap();
            assert!(mask(&s, id, black[0], black[1]) > 0.95, "{cmd} undone");
        }
    }
}

/// The eraser paints a mask with the background colour.
#[test]
fn the_eraser_paints_the_mask_with_the_background_colour() {
    let mut s = session(8);
    s.execute("tools.setColors", json!({"foreground": "#ffffff", "background": "#000000"})).unwrap();
    let id = adjustment(&mut s, true);
    let mut p = stroke();
    p["erase"] = json!(true);
    s.execute("paint.stroke", p).unwrap();
    assert!(mask(&s, id, 20, 20) < 0.05);
    assert!(mask(&s, id, 50, 50) > 0.95);
}

/// Photoshop makes every adjustment layer with a mask; one without gets one with the first stroke,
/// in the same history step.
#[test]
fn an_adjustment_layer_without_a_mask_gets_one() {
    for (cmd, p, black, _) in tools() {
        let mut s = session(8);
        let id = adjustment(&mut s, false);
        assert!(s.is_enabled(cmd), "{cmd}");
        let n = steps(&s);
        s.execute(cmd, p).unwrap();
        assert!(mask(&s, id, black[0], black[1]) < 0.05, "{cmd}");
        assert_eq!(steps(&s), n + 1, "{cmd}");
        s.execute("edit.undo", json!({})).unwrap();
        assert!(layer(&s, id).mask.is_none(), "{cmd}");
        s.execute("edit.redo", json!({})).unwrap();
        assert!(mask(&s, id, black[0], black[1]) < 0.05, "{cmd}");
    }
}

/// The canvas paints through a live stroke, which starts on a mask-less adjustment layer too.
#[test]
fn a_live_stroke_starts_on_an_adjustment_layer() {
    let mut s = session(8);
    adjustment(&mut s, false);
    let mut p = stroke();
    p["target"] = json!("mask");
    assert!(prism_engine::brush_cmds::LiveStroke::begin_with(&s, "paint.stroke", &p).is_ok());
}

/// A selection limits the paint, as on any mask.
#[test]
fn a_selection_limits_the_paint() {
    for (cmd, p) in [("paint.gradient", json!({"from": [0, 0], "to": [10, 0], "reverse": true})), ("paint.bucket", json!({"x": 20, "y": 20}))] {
        let mut s = session(8);
        let id = adjustment(&mut s, true);
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 32, "height": 64})).unwrap();
        s.execute(cmd, p).unwrap();
        assert!(mask(&s, id, 20, 20) < 0.05, "{cmd} inside the selection");
        assert!(mask(&s, id, 50, 20) > 0.95, "{cmd} outside the selection");
    }
}

#[test]
fn a_hidden_adjustment_layer_is_refused() {
    let mut s = session(8);
    let id = adjustment(&mut s, true);
    s.execute("layer.setProps", json!({"visible": false})).unwrap();
    let n = steps(&s);
    for (cmd, p, action) in
        [("paint.stroke", stroke(), "use the brush tool"), ("paint.gradient", json!({"from": [0, 0], "to": [63, 0]}), "use the gradient tool")]
    {
        let e = s.execute(cmd, p).unwrap_err().to_string();
        assert_eq!(e, format!("Could not {action} because the target layer is hidden."));
    }
    assert!(mask(&s, id, 20, 20) > 0.95);
    assert_eq!(steps(&s), n);
}

/// Asking for the layer's pixels is still refused: an adjustment layer has none.
#[test]
fn the_pixels_of_an_adjustment_layer_cannot_be_painted() {
    let mut s = session(8);
    let id = adjustment(&mut s, true);
    let mut p = stroke();
    p["target"] = json!("pixels");
    let e = s.execute("paint.stroke", p).unwrap_err().to_string();
    assert_eq!(e, "Could not use the brush tool because the content of the layer is not directly editable.");
    assert!(mask(&s, id, 20, 20) > 0.95);
}

/// The paint tools on other layers are unchanged: a pixel layer gets the paint, its mask doesn't.
#[test]
fn a_pixel_layer_is_painted_as_before() {
    let mut s = session(8);
    let id = LayerId(s.execute("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap());
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    s.execute("paint.stroke", stroke()).unwrap();
    assert!(mask(&s, id, 20, 20) > 0.95);
    assert!(!layer(&s, id).surface().unwrap().content_bounds().is_empty());
}

/// The retouching brushes work on the mask the same way: blurring an edge softens it.
#[test]
fn a_retouching_brush_edits_the_mask() {
    let mut s = session(8);
    let id = adjustment(&mut s, false);
    s.execute("paint.gradient", json!({"from": [31, 0], "to": [32, 0]})).unwrap();
    let edge = mask(&s, id, 30, 20);
    for _ in 0..4 {
        s.execute("paint.blur", json!({"points": [[31, 5], [31, 40]], "size": 15, "strength": 100})).unwrap();
    }
    assert!((mask(&s, id, 30, 20) - edge).abs() > 0.02, "{edge} → {}", mask(&s, id, 30, 20));
}

/// The paint bucket fills the mask by the mask's own values: it stops at an edge, follows the
/// tolerance, and fills with a pattern's grey. Sample All Layers doesn't change what it fills.
#[test]
fn the_paint_bucket_fills_the_masks_own_region() {
    // Black left of x = 32, white to the right.
    let split = |s: &mut Session| {
        let id = adjustment(s, false);
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 32, "height": 64})).unwrap();
        s.execute("edit.fill", json!({"contents": "black"})).unwrap();
        s.execute("select.deselect", json!({})).unwrap();
        id
    };
    for all in [false, true] {
        let mut s = session(8);
        let id = split(&mut s);
        s.execute("paint.bucket", json!({"x": 50, "y": 20, "color": "#808080", "sampleAllLayers": all})).unwrap();
        assert!((mask(&s, id, 50, 20) - 128.0 / 255.0).abs() < 0.02, "the white part turns grey (all {all})");
        assert!(mask(&s, id, 10, 20) < 0.02, "the black part stays (all {all})");
    }
    // A tolerance wide enough takes both sides.
    let mut s = session(8);
    let id = split(&mut s);
    s.execute("paint.bucket", json!({"x": 50, "y": 20, "color": "#808080", "tolerance": 255})).unwrap();
    assert!((mask(&s, id, 10, 20) - 128.0 / 255.0).abs() < 0.02);
    // A pattern fills with its grey: not all one value.
    let mut s = session(8);
    let id = split(&mut s);
    s.execute("paint.bucket", json!({"x": 50, "y": 20, "contents": "pattern", "pattern": "Diagonal Lines", "antiAlias": false, "tolerance": 0})).unwrap();
    let values: Vec<f32> = (32..64).map(|x| mask(&s, id, x, 20)).collect();
    assert!(values.iter().any(|v| *v < 0.9), "{values:?}");
    assert!(mask(&s, id, 10, 20) < 0.02);
}

/// Lock All keeps a layer's mask from being painted, directly or through its group, as in
/// Photoshop; locked pixels alone don't.
#[test]
fn a_fully_locked_layers_mask_is_not_painted() {
    let tools = [
        ("paint.stroke", stroke(), "use the brush tool"),
        ("paint.stroke", json!({"points": [[10, 20], [30, 20]], "erase": true}), "use the eraser"),
        ("paint.pencil", stroke(), "use the pencil"),
        ("paint.bucket", json!({"x": 20, "y": 20}), "use the paint bucket"),
        ("paint.gradient", json!({"from": [0, 0], "to": [63, 0]}), "use the gradient tool"),
        ("paint.blur", json!({"points": [[10, 20], [30, 20]]}), "use the blur tool"),
    ];
    for make in ["layer.newAdjustmentLayer.invert", "layer.new.layer"] {
        for through_group in [false, true] {
            let mut s = session(8);
            let id = LayerId(s.execute(make, json!({})).unwrap()["layer"].as_u64().unwrap());
            s.execute("layer.layerMask.revealAll", json!({})).unwrap();
            if through_group {
                let group = s.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap();
                s.execute("layer.setProps", json!({"layer": group, "locks": {"all": true}})).unwrap();
                s.execute("layer.select", json!({"layer": id.0})).unwrap();
            } else {
                s.execute("layer.setProps", json!({"locks": {"all": true}})).unwrap();
            }
            let n = steps(&s);
            for (cmd, mut p, action) in tools.clone() {
                p["target"] = json!("mask");
                let e = s.execute(cmd, p).unwrap_err().to_string();
                assert_eq!(e, format!("Could not {action} because the layer is locked."), "{make} group {through_group}");
            }
            assert!(mask(&s, id, 20, 20) > 0.95);
            assert_eq!(steps(&s), n);
        }
    }
    // Pixels locked: the mask is still painted.
    let mut s = session(8);
    let id = LayerId(s.execute("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap());
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    s.execute("layer.setProps", json!({"locks": {"pixels": true}})).unwrap();
    let mut p = stroke();
    p["target"] = json!("mask");
    s.execute("paint.stroke", p).unwrap();
    assert!(mask(&s, id, 20, 20) < 0.05);
}
