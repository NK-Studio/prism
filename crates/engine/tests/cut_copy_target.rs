//! Edit › Cut and Copy act on what is targeted, as in Photoshop: a layer mask, alpha channel, the
//! Quick Mask or a single colour channel goes to the clipboard as a grey image, and Cut fills its
//! place with the background colour. An adjustment layer has only its mask to take
//! (`docs/refusal-messages.md`).

use prism_doc::{Layer, LayerId};
use prism_engine::Session;
use serde_json::{Value, json};

/// A white `depth`-bit document with black as the background colour.
fn session(depth: u32) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 64, "height": 64, "depth": depth, "background": "white"})).unwrap();
    s.execute("tools.setColors", json!({"background": "#000000"})).unwrap();
    s
}

fn select(s: &mut Session, x: i32, y: i32, w: i32, h: i32) {
    s.execute("select.rect", json!({"x": x, "y": y, "width": w, "height": h})).unwrap();
}

fn add(s: &mut Session, cmd: &str, p: Value) -> LayerId {
    LayerId(s.execute(cmd, p).unwrap()["layer"].as_u64().unwrap())
}

/// A green pixel layer with a mask that is 50% grey left of x = 20 and white elsewhere.
fn masked(s: &mut Session) -> LayerId {
    let id = add(s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    select(s, 0, 0, 20, 64);
    s.execute("edit.fill", json!({"color": "#808080", "target": "mask"})).unwrap();
    s.execute("select.deselect", json!({})).unwrap();
    id
}

fn layer(s: &Session, id: LayerId) -> &Layer {
    s.active().unwrap().doc.layer(id).unwrap()
}

fn mask(s: &Session, id: LayerId, x: i32, y: i32) -> f32 {
    layer(s, id).mask.as_ref().unwrap().value(x, y)
}

fn pixel(s: &Session, id: LayerId, x: i32, y: i32) -> [f32; 4] {
    layer(s, id).surface().unwrap().rgba(x, y)
}

fn clip(s: &Session, x: i32, y: i32) -> [f32; 4] {
    s.clipboard.as_ref().unwrap().surface.rgba(x, y)
}

fn selected(s: &Session) -> bool {
    s.active().unwrap().doc.selection.is_some()
}

fn steps(s: &Session) -> usize {
    s.active().unwrap().history.past_len()
}

fn near(got: [f32; 4], want: [f32; 4]) {
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.01), "{got:?} is not {want:?}");
}

const GREY: f32 = 128.0 / 255.0;
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

#[test]
fn a_targeted_mask_is_cut_instead_of_the_layer() {
    for depth in [8, 16, 32] {
        let mut s = session(depth);
        let id = masked(&mut s);
        select(&mut s, 10, 10, 20, 20);
        let n = steps(&s);
        let r = s.execute("edit.cut", json!({"target": "mask"})).unwrap();
        assert_eq!(r["bounds"], json!([10, 10, 20, 20]), "{depth}");
        near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
        near(clip(&s, 25, 15), [1.0; 4]);
        assert_eq!(clip(&s, 40, 40)[3], 0.0, "only the selected part");
        assert_eq!((mask(&s, id, 15, 15), mask(&s, id, 25, 15), mask(&s, id, 40, 40)), (0.0, 0.0, 1.0), "{depth}");
        assert_eq!(pixel(&s, id, 15, 15), GREEN, "{depth}: the pixels stay");
        assert_eq!(steps(&s), n + 1, "one history step");
        s.execute("edit.undo", json!({})).unwrap();
        near([mask(&s, id, 15, 15), mask(&s, id, 25, 15), 0.0, 0.0], [GREY, 1.0, 0.0, 0.0]);
    }
}

/// What was cut comes back when pasted into the mask, black parts included.
#[test]
fn a_cut_mask_pastes_back() {
    let mut s = session(8);
    let id = masked(&mut s);
    select(&mut s, 25, 10, 5, 20);
    s.execute("edit.fill", json!({"color": "#000000", "target": "mask"})).unwrap();
    s.execute("tools.setColors", json!({"background": "#ffffff"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.cut", json!({"target": "mask"})).unwrap();
    assert_eq!((mask(&s, id, 15, 15), mask(&s, id, 27, 15)), (1.0, 1.0));
    s.execute("edit.pasteSpecial.pasteInPlace", json!({"target": "mask"})).unwrap();
    near([mask(&s, id, 15, 15), mask(&s, id, 22, 15), mask(&s, id, 27, 15), mask(&s, id, 40, 40)], [GREY, 1.0, 0.0, 1.0]);
}

#[test]
fn pasting_a_cut_mask_makes_a_grey_layer() {
    let mut s = session(8);
    masked(&mut s);
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.cut", json!({"target": "mask"})).unwrap();
    let new = add(&mut s, "edit.pasteSpecial.pasteInPlace", json!({}));
    near(pixel(&s, new, 15, 15), [GREY, GREY, GREY, 1.0]);
    assert_eq!(pixel(&s, new, 40, 40)[3], 0.0);
}

#[test]
fn cutting_an_adjustment_layer_cuts_its_mask() {
    let mut s = session(8);
    let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    s.execute("tools.setColors", json!({"background": "#808080"})).unwrap();
    select(&mut s, 0, 0, 20, 64);
    s.execute("edit.clear", json!({})).unwrap();
    s.execute("tools.setColors", json!({"background": "#000000"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    assert!(s.is_enabled("edit.cut"));
    s.execute("edit.cut", json!({})).unwrap();
    near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
    assert_eq!((mask(&s, id, 15, 15), mask(&s, id, 40, 40)), (0.0, 1.0));
}

/// As Clear does, Cut makes the mask that Photoshop would have given the adjustment layer.
#[test]
fn an_adjustment_layer_without_a_mask_gets_one() {
    let mut s = session(8);
    let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    select(&mut s, 10, 10, 20, 20);
    let n = steps(&s);
    s.execute("edit.cut", json!({})).unwrap();
    assert_eq!(clip(&s, 15, 15), [1.0; 4]);
    assert_eq!((mask(&s, id, 15, 15), mask(&s, id, 40, 40)), (0.0, 1.0));
    assert_eq!(steps(&s), n + 1);
    s.execute("edit.undo", json!({})).unwrap();
    assert!(layer(&s, id).mask.is_none());
}

/// The mask of a layer whose own content can't be cut.
#[test]
fn the_mask_of_any_layer_can_be_cut() {
    for (cmd, p) in [
        ("layer.newFillLayer.solidColor", json!({"color": "#ff0000"})),
        ("shape.create", json!({"kind": "ellipse", "rect": [8, 8, 40, 40]})),
        ("type.create", json!({"x": 8, "y": 30, "text": "Hi", "size": 20})),
        ("layer.new.group", json!({})),
    ] {
        let mut s = session(8);
        let id = add(&mut s, cmd, p);
        s.execute("layer.layerMask.revealAll", json!({})).unwrap();
        select(&mut s, 10, 10, 20, 20);
        assert!(!s.is_enabled("edit.cut"), "{cmd}: its content can't be cut");
        assert!(s.is_enabled_with("edit.cut", &json!({"target": "mask"})), "{cmd}");
        s.execute("edit.cut", json!({"target": "mask"})).unwrap();
        assert_eq!((mask(&s, id, 20, 20), mask(&s, id, 40, 40)), (0.0, 1.0), "{cmd}");
    }
}

#[test]
fn a_soft_selection_cuts_the_mask_softly() {
    let mut s = session(8);
    let id = masked(&mut s);
    s.execute("select.rect", json!({"x": 25, "y": 10, "width": 30, "height": 30, "feather": 4})).unwrap();
    s.execute("edit.cut", json!({"target": "mask"})).unwrap();
    let (kept, taken) = (mask(&s, id, 25, 25), clip(&s, 25, 25)[3]);
    assert!(taken > 0.2 && taken < 0.8, "{taken}");
    assert!((kept + taken - 1.0).abs() < 0.02, "{kept} + {taken}");
}

#[test]
fn without_a_selection_the_whole_mask_is_cut() {
    let mut s = session(8);
    let id = masked(&mut s);
    let r = s.execute("edit.cut", json!({"target": "mask"})).unwrap();
    assert_eq!(r["bounds"], json!([0, 0, 64, 64]));
    near(clip(&s, 5, 5), [GREY, GREY, GREY, 1.0]);
    assert_eq!(clip(&s, 40, 40), [1.0; 4]);
    assert_eq!((mask(&s, id, 5, 5), mask(&s, id, 40, 40)), (0.0, 0.0));
}

#[test]
fn a_targeted_channel_or_quick_mask_is_cut_instead_of_the_layer() {
    let mut s = session(8);
    let id = masked(&mut s);
    s.execute("channel.new", json!({})).unwrap();
    s.execute("channel.target", json!({"channel": 0})).unwrap();
    s.execute("edit.fill", json!({"color": "#808080"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.cut", json!({})).unwrap();
    near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
    let ch = &s.active().unwrap().doc.channels[0].surface;
    assert_eq!(ch.sample_channel(15, 15, 0), 0.0);
    near([ch.sample_channel(40, 40, 0), 0.0, 0.0, 0.0], [GREY, 0.0, 0.0, 0.0]);
    assert_eq!(pixel(&s, id, 15, 15), GREEN);

    let mut s = session(8);
    let id = masked(&mut s);
    s.execute("select.editInQuickMaskMode", json!({})).unwrap();
    s.execute("edit.fill", json!({"color": "#808080"})).unwrap();
    s.execute("edit.cut", json!({})).unwrap();
    near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
    assert_eq!(s.active().unwrap().doc.quick_mask.as_ref().unwrap().surface.sample_channel(15, 15, 0), 0.0);
    assert_eq!(pixel(&s, id, 15, 15), GREEN);
}

/// Only the targeted colour channel is taken, as a grey image, and filled.
#[test]
fn a_targeted_colour_channel_is_cut_alone() {
    let mut s = session(8);
    let id = add(&mut s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#ff8040"})).unwrap();
    s.execute("channel.target", json!({"channel": "green"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.cut", json!({})).unwrap();
    near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
    near(pixel(&s, id, 15, 15), [1.0, 0.0, 64.0 / 255.0, 1.0]);
    near(pixel(&s, id, 40, 40), [1.0, GREY, 64.0 / 255.0, 1.0]);
}

/// A refused Cut leaves the mask, the history and the clipboard alone.
#[test]
fn a_refused_cut_changes_nothing() {
    for (props, why) in [(json!({"visible": false}), "the target layer is hidden"), (json!({"locks": {"pixels": true}}), "the layer is locked")] {
        let mut s = session(8);
        let id = masked(&mut s);
        select(&mut s, 10, 10, 20, 20);
        s.execute("layer.setProps", props).unwrap();
        let n = steps(&s);
        let e = s.execute("edit.cut", json!({"target": "mask"})).unwrap_err().to_string();
        assert_eq!(e, format!("Could not complete the command because {why}."));
        assert_eq!(mask(&s, id, 25, 15), 1.0);
        assert!(s.clipboard.is_none());
        assert_eq!(steps(&s), n);
    }
}

#[test]
fn a_position_lock_does_not_matter() {
    let mut s = session(8);
    let id = masked(&mut s);
    s.execute("layer.setProps", json!({"locks": {"position": true}})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.cut", json!({"target": "mask"})).unwrap();
    assert_eq!(mask(&s, id, 25, 15), 0.0);
}

#[test]
fn a_missing_target_is_an_error() {
    let mut s = session(8);
    add(&mut s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    let n = steps(&s);
    for target in [json!("mask"), json!({"channel": 9}), json!("quickMask")] {
        assert!(s.execute("edit.cut", json!({"target": target})).is_err(), "{target}");
    }
    assert_eq!(steps(&s), n);
    assert!(s.clipboard.is_none());
    assert!(Session::new().execute("edit.cut", json!({"target": "mask"})).is_err());
}

/// Cut drops the selection, whatever it takes; undoing it brings the selection back.
#[test]
fn cut_deselects_in_the_same_step() {
    for target in [json!("pixels"), json!("mask"), json!({"channel": 0})] {
        let mut s = session(8);
        masked(&mut s);
        s.execute("channel.new", json!({})).unwrap();
        s.execute("channel.target", json!({"channel": "composite"})).unwrap();
        s.execute("tools.setColors", json!({"background": "#808080"})).unwrap();
        select(&mut s, 10, 10, 20, 20);
        let n = steps(&s);
        s.execute("edit.cut", json!({"target": target})).unwrap();
        assert!(!selected(&s), "{target}");
        assert_eq!(steps(&s), n + 1, "{target}");
        s.execute("edit.undo", json!({})).unwrap();
        assert!(selected(&s), "{target}");
        s.execute("edit.redo", json!({})).unwrap();
        assert!(!selected(&s), "{target}");
        assert!(s.is_enabled("select.reselect"), "{target}");
    }
}

/// Clear, unlike Cut, keeps the selection.
#[test]
fn clear_keeps_the_selection() {
    let mut s = session(8);
    masked(&mut s);
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.clear", json!({"target": "mask"})).unwrap();
    s.execute("edit.clear", json!({})).unwrap();
    assert!(selected(&s));
}

/// Copying takes the mask and leaves the mask, the pixels, the history and the selection alone.
#[test]
fn a_targeted_mask_is_copied_instead_of_the_layer() {
    for depth in [8, 16, 32] {
        let mut s = session(depth);
        let id = masked(&mut s);
        select(&mut s, 10, 10, 20, 20);
        let n = steps(&s);
        let r = s.execute("edit.copy", json!({"target": "mask"})).unwrap();
        assert_eq!(r["bounds"], json!([10, 10, 20, 20]), "{depth}");
        near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
        near(clip(&s, 25, 15), [1.0; 4]);
        assert_eq!(clip(&s, 40, 40)[3], 0.0, "only the selected part");
        near([mask(&s, id, 15, 15), mask(&s, id, 25, 15), 0.0, 0.0], [GREY, 1.0, 0.0, 0.0]);
        assert_eq!((pixel(&s, id, 15, 15), steps(&s), selected(&s)), (GREEN, n, true), "{depth}");
    }
}

/// Copy only reads, so it also takes the mask of a hidden or locked layer, and of a layer whose
/// content can't be copied.
#[test]
fn the_mask_of_any_layer_can_be_copied() {
    for props in [json!({"visible": false}), json!({"locks": {"pixels": true}}), json!({"locks": {"all": true}})] {
        let mut s = session(8);
        masked(&mut s);
        s.execute("layer.setProps", props.clone()).unwrap();
        select(&mut s, 10, 10, 20, 20);
        s.execute("edit.copy", json!({"target": "mask"})).unwrap();
        near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
    }
    let mut s = session(8);
    add(&mut s, "layer.new.group", json!({}));
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    assert!(!s.is_enabled("edit.copy"), "a group has no pixels");
    assert!(s.is_enabled_with("edit.copy", &json!({"target": "mask"})));
    s.execute("edit.copy", json!({"target": "mask"})).unwrap();
    assert_eq!(clip(&s, 15, 15), [1.0; 4]);
}

/// An adjustment layer copies its mask, or white where it has none, and gets none from it.
#[test]
fn copying_an_adjustment_layer_copies_its_mask() {
    let mut s = session(8);
    let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.copy", json!({})).unwrap();
    assert_eq!(clip(&s, 15, 15), [1.0; 4]);
    assert!(layer(&s, id).mask.is_none());
    s.execute("edit.clear", json!({})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    assert_eq!(clip(&s, 15, 15), [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn a_targeted_channel_or_quick_mask_is_copied() {
    let mut s = session(8);
    masked(&mut s);
    s.execute("channel.new", json!({})).unwrap();
    s.execute("channel.target", json!({"channel": 0})).unwrap();
    s.execute("edit.fill", json!({"color": "#808080"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.copy", json!({})).unwrap();
    near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
    near([s.active().unwrap().doc.channels[0].surface.sample_channel(15, 15, 0), 0.0, 0.0, 0.0], [GREY, 0.0, 0.0, 0.0]);

    let mut s = session(8);
    masked(&mut s);
    s.execute("select.editInQuickMaskMode", json!({})).unwrap();
    s.execute("edit.fill", json!({"color": "#808080"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.copy", json!({})).unwrap();
    near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);

    let mut s = session(8);
    add(&mut s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#ff8040"})).unwrap();
    s.execute("channel.target", json!({"channel": "green"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.copy", json!({})).unwrap();
    near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
}

/// With nothing selected Photoshop copies the layer, whatever is targeted. A target named by the
/// caller still counts.
#[test]
fn copy_without_a_selection_takes_the_layer() {
    for channel in [json!(0), json!("green")] {
        let mut s = session(8);
        masked(&mut s);
        s.execute("channel.new", json!({})).unwrap();
        s.execute("channel.target", json!({"channel": channel})).unwrap();
        let r = s.execute("edit.copy", json!({})).unwrap();
        assert_eq!(r["bounds"], json!([0, 0, 64, 64]), "{channel}");
        assert_eq!(clip(&s, 40, 40), GREEN, "{channel}");
    }
    let mut s = session(8);
    masked(&mut s);
    s.execute("edit.copy", json!({"target": "mask"})).unwrap();
    near(clip(&s, 5, 5), [GREY, GREY, GREY, 1.0]);
}

#[test]
fn copying_a_missing_target_is_an_error() {
    let mut s = session(8);
    masked(&mut s);
    s.execute("layer.layerMask.delete", json!({})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    for target in [json!("mask"), json!({"channel": 9}), json!("quickMask")] {
        assert!(s.execute("edit.copy", json!({"target": target})).is_err(), "{target}");
    }
    // The green channel of an empty layer.
    add(&mut s, "layer.new.layer", json!({}));
    s.execute("channel.target", json!({"channel": "green"})).unwrap();
    for cmd in ["edit.copy", "edit.cut"] {
        let e = s.execute(cmd, json!({})).unwrap_err().to_string();
        assert_eq!(e, "Could not complete the command because the selected area is empty.", "{cmd}");
    }
    assert!(selected(&s), "a refused Cut keeps the selection");
    assert!(s.clipboard.is_none());
    assert!(Session::new().execute("edit.copy", json!({"target": "mask"})).is_err());
}

/// Orange (#c83c14) everywhere, with #ff8040 over it left of x = 20 on the active layer.
fn two_layers(s: &mut Session) {
    add(s, "layer.new.layer", json!({}));
    s.execute("edit.fill", json!({"color": "#c83c14"})).unwrap();
    add(s, "layer.new.layer", json!({}));
    select(s, 0, 0, 20, 64);
    s.execute("edit.fill", json!({"color": "#ff8040"})).unwrap();
    select(s, 10, 10, 20, 20);
}

/// With a colour channel targeted, Copy Merged takes that channel of the composite, not the layer's.
#[test]
fn copy_merged_takes_the_targeted_colour_channel() {
    for depth in [8, 16, 32] {
        let mut s = session(depth);
        two_layers(&mut s);
        s.execute("edit.copyMerged", json!({})).unwrap();
        let whole = [clip(&s, 15, 15), clip(&s, 25, 15)];
        for (k, name) in ["red", "green", "blue"].into_iter().enumerate() {
            s.execute("channel.target", json!({"channel": name})).unwrap();
            let n = steps(&s);
            let r = s.execute("edit.copyMerged", json!({})).unwrap();
            assert_eq!(r["bounds"], json!([10, 10, 20, 20]), "{depth} {name}");
            for (x, all) in [(15, whole[0]), (25, whole[1])] {
                near(clip(&s, x, 15), [all[k], all[k], all[k], 1.0]);
            }
            assert_eq!((steps(&s), selected(&s)), (n, true));
        }
        assert!(whole[0][1] - whole[1][1] > 0.1, "{depth}: the layers differ: {whole:?}");
    }
}

/// Where the composite is transparent, so is its channel.
#[test]
fn a_merged_colour_channel_keeps_the_transparency() {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 64, "height": 64, "background": "transparent"})).unwrap();
    select(&mut s, 0, 0, 20, 64);
    s.execute("edit.fill", json!({"color": "#ff8040"})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    s.execute("channel.target", json!({"channel": "green"})).unwrap();
    assert_eq!(s.execute("edit.copyMerged", json!({})).unwrap()["bounds"], json!([10, 10, 10, 20]));
    near(clip(&s, 15, 15), [GREY, GREY, GREY, 1.0]);
    assert_eq!(clip(&s, 25, 15)[3], 0.0);
}

/// A targeted mask doesn't matter: the composite is copied, masked as it shows.
#[test]
fn copy_merged_ignores_a_targeted_mask() {
    let mut s = session(8);
    let id = add(&mut s, "layer.newAdjustmentLayer.invert", json!({}));
    select(&mut s, 10, 10, 20, 20);
    s.execute("edit.copyMerged", json!({"target": "mask"})).unwrap();
    assert_eq!(clip(&s, 15, 15), [0.0, 0.0, 0.0, 1.0], "white, inverted");
    assert!(layer(&s, id).mask.is_none());
}

/// Photoshop greys Copy Merged without a selection, and on an alpha channel or the Quick Mask.
#[test]
fn copy_merged_is_unavailable_where_photoshop_greys_it() {
    let mut s = session(8);
    masked(&mut s);
    assert!(!s.is_enabled("edit.copyMerged"), "no selection");
    assert!(s.execute("edit.copyMerged", json!({})).is_err());
    select(&mut s, 10, 10, 20, 20);
    assert!(s.is_enabled("edit.copyMerged"));
    s.execute("channel.new", json!({})).unwrap();
    s.execute("channel.target", json!({"channel": 0})).unwrap();
    select(&mut s, 10, 10, 20, 20);
    assert!(!s.is_enabled("edit.copyMerged"), "an alpha channel");
    assert!(s.execute("edit.copyMerged", json!({})).is_err());
    s.execute("channel.target", json!({"channel": "composite"})).unwrap();
    assert!(s.is_enabled("edit.copyMerged"));
    s.execute("select.editInQuickMaskMode", json!({})).unwrap();
    assert!(!s.is_enabled("edit.copyMerged"), "Quick Mask");
    assert!(s.clipboard.is_none());
    assert!(Session::new().execute("edit.copyMerged", json!({})).is_err());
}
