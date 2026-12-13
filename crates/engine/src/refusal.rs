//! Photoshop's refusals: "Could not {action} because {reason}."
//!
//! Photoshop answers an edit the target layer can't take with an alert naming what was tried and
//! what stands in the way ("Could not use the ellipse tool because the content of the layer is
//! not directly editable."). This module decides, before a command runs, whether its target layer
//! takes the edit, and words the answer the same way. The wording was read off Photoshop's own
//! alerts (`docs/refusal-messages.md`); the shell shows them in a dialog (`alert_ui`), automation
//! gets them as the command's error.
//!
//! An alpha channel or Quick Mask target has no layer, so it is never refused; a layer mask needs
//! its layer to be visible (#571) and, to be painted, not fully locked.

use prism_doc::{Document, Layer, LayerContent, LayerId, LiveShape};
use serde_json::Value;

use crate::Session;

/// The layer, or a group around it, is hidden.
pub const HIDDEN: &str = "the target layer is hidden";
/// The pixels (or everything) of the layer are locked, directly or through a group.
pub const LOCKED: &str = "the layer is locked";
pub const NO_LAYER: &str = "no layers are selected";
pub const SEVERAL: &str = "more than one layer is selected";
pub const GROUP: &str = "the pixels in a group cannot be edited without merging the group";
/// Tools that only read the layer, or replace its colours, name the group this way.
pub const GROUP_TARGET: &str = "the target is a group";
pub const TYPE: &str = "the pixels in a type layer cannot be edited without first rasterizing the layer";
pub const SMART: &str = "the smart object is not directly editable";
pub const NOT_EDITABLE: &str = "the content of the layer is not directly editable";
const TYPE_MODIFIED: &str = "the pixels in a type layer cannot be modified without first rasterizing the layer";
const FILL_MODIFIED: &str = "the pixels in a fill layer cannot be modified without first rasterizing the layer";
pub const EMPTY_AREA: &str = "the selected area is empty";
pub const EMPTY_LAYER: &str = "the active layer is empty";
pub const EMPTY_BOUNDS: &str = "the initial bounding rectangle is empty";

/// What a command without a name of its own was doing.
pub const COMMAND: &str = "complete the command";

/// "Could not {action} because {reason}."
pub fn text(action: &str, reason: &str) -> String {
    format!("Could not {action} because {reason}.")
}

/// The action and the reason of a message worded by [`text`].
pub fn split(message: &str) -> Option<(&str, &str)> {
    message.strip_prefix("Could not ")?.strip_suffix('.')?.split_once(" because ")
}

/// [`LOCKED`], by name: for commands that take several layers, where "the layer" says too little.
pub(crate) fn locked_by_name(name: &str) -> String {
    format!("the layer \"{name}\" is locked")
}

pub(crate) fn error(action: &str, reason: &str) -> crate::EngineError {
    crate::EngineError::Other(text(action, reason))
}

/// Commands that paint the target layer, and what Photoshop calls using them.
const PAINTING: &[(&str, &str)] = &[
    ("paint.stroke", "use the brush tool"),
    ("paint.pencil", "use the pencil"),
    ("paint.mixerBrush", "use the Mixer Brush tool"),
    ("paint.colorReplacement", "use the Color Replacement tool"),
    ("paint.bucket", "use the paint bucket"),
    ("paint.gradient", "use the gradient tool"),
    ("paint.magicEraser", "use the magic eraser"),
    ("paint.backgroundEraser", "use the background eraser"),
    ("paint.cloneStamp", "use the clone stamp tool"),
    ("paint.patternStamp", "use the pattern stamp"),
    ("paint.healingBrush", "use the healing brush"),
    ("paint.spotHealing", "use the spot healing brush"),
    ("paint.patch", "use the patch tool"),
    ("paint.contentAwareMove", "use the Content-Aware Move tool"),
    ("paint.redEye", "use the red eye removal tool"),
    ("paint.dodge", "use the dodge tool"),
    ("paint.burn", "use the burn tool"),
    ("paint.sponge", "use the sponge tool"),
    ("paint.blur", "use the blur tool"),
    ("paint.sharpen", "use the sharpen tool"),
    ("paint.smudge", "use the smudge tool"),
    ("paint.historyBrush", "use the history brush"),
];

/// What `id` was trying to do to the pixels of the target layer.
fn painting(id: &str, params: &Value) -> Option<&'static str> {
    if id == "paint.stroke" && params.get("erase").and_then(Value::as_bool) == Some(true) {
        return Some("use the eraser");
    }
    PAINTING.iter().find(|(cmd, _)| *cmd == id).map(|(_, action)| *action)
}

/// Is the layer shown: it and every group around it visible.
fn shown(doc: &Document, id: LayerId) -> bool {
    doc.path_of(id).is_some_and(|path| (1..=path.len()).all(|n| path.get(..n).and_then(|p| doc.layer_at(p)).is_some_and(|l| l.visible)))
}

fn pixels_locked(doc: &Document, id: LayerId) -> bool {
    let locks = doc.effective_locks(id);
    locks.pixels || locks.all
}

/// Why the pixels of a layer of this kind can't be edited.
fn content(l: &Layer) -> Option<&'static str> {
    match &l.content {
        LayerContent::Raster(_) => None,
        LayerContent::Group(_) => Some(GROUP),
        LayerContent::Text(_) => Some(TYPE),
        LayerContent::Smart(_) => Some(SMART),
        LayerContent::Shape(_) | LayerContent::Fill(_) | LayerContent::Adjustment(_) => Some(NOT_EDITABLE),
    }
}

/// Clearing a type or shape layer is refused in the name of the tool that edits it.
fn clearing(l: &Layer) -> &'static str {
    match &l.content {
        LayerContent::Text(_) => "use the type tool",
        LayerContent::Shape(s) => match &s.live {
            Some(LiveShape::Rect { .. }) => "use the rectangle tool",
            Some(LiveShape::Ellipse { .. }) => "use the ellipse tool",
            Some(LiveShape::Polygon { .. }) => "use the polygon tool",
            Some(LiveShape::Line { .. } | LiveShape::Arrow { .. }) => "use the line tool",
            None => "clear",
        },
        _ => "clear",
    }
}

/// Why command `id` with `params` must not run on its target layer, worded as Photoshop does.
/// `None` for other commands, channel targets, and layers that take the edit.
pub fn refusal(s: &Session, id: &str, params: &Value) -> Option<String> {
    let action = painting(id, params);
    let fills = crate::channel_cmds::fills(id);
    if action.is_none() && !fills && !matches!(id, "layer.translate" | "edit.clear" | "edit.cut" | "layer.new.layerViaCut") {
        return None;
    }
    let st = s.active()?;
    let params = crate::channel_cmds::inject_target(s, id, params.clone());
    if crate::channel_cmds::is_channel_target(&params) || (fills && !crate::commands::is_mask_target(&params)) {
        return None;
    }
    let layer = params.get("layer").and_then(Value::as_u64).map(LayerId);
    let Some(target) = layer.or(st.active_layer) else {
        return Some(text(action.unwrap_or(if id == "layer.translate" { "use the move tool" } else { COMMAND }), NO_LAYER));
    };
    // A layer that doesn't exist is the command's to report.
    let l = st.doc.layer(target)?;
    let hidden = || (!shown(&st.doc, target)).then_some(HIDDEN);
    let locked = || pixels_locked(&st.doc, target).then_some(LOCKED);
    // Lock All keeps the mask too; locked pixels alone don't.
    let all_locked = || st.doc.effective_locks(target).all.then_some(LOCKED);
    if let Some(action) = action {
        let reason = if crate::commands::is_mask_target(&params) {
            hidden().or_else(all_locked)
        } else {
            let group = matches!(l.content, LayerContent::Group(_)).then_some(if id == "paint.colorReplacement" { GROUP_TARGET } else { GROUP });
            group.or_else(hidden).or_else(locked).or_else(|| content(l))
        };
        return reason.map(|why| text(action, why));
    }
    match id {
        // A mask is cleared like pixels, but Photoshop keeps that of a locked layer.
        "edit.clear" if crate::commands::is_mask_target(&params) => hidden().or_else(locked).map(|why| text("clear", why)),
        "edit.cut" if crate::commands::is_mask_target(&params) => hidden().or_else(locked).map(|why| text(COMMAND, why)),
        // Unlike Clear, Fill takes the mask of a layer whose pixels alone are locked.
        _ if fills => hidden().or_else(all_locked).map(|why| text(COMMAND, why)),
        // Position locks are checked for every layer the move takes along (`layer_multi_cmds`).
        "layer.translate" => hidden().map(|why| text("use the move tool", why)),
        "edit.clear" => content(l).map(|why| text(clearing(l), why)).or_else(|| hidden().or_else(locked).map(|why| text("clear", why))),
        "edit.cut" => content(l).or_else(hidden).or_else(locked).map(|why| text(COMMAND, why)),
        // Hidden pixels may be cut to a new layer.
        _ => match &l.content {
            LayerContent::Text(_) => Some(TYPE_MODIFIED),
            LayerContent::Shape(_) | LayerContent::Fill(_) => Some(FILL_MODIFIED),
            _ => content(l).or_else(locked),
        }
        .map(|why| text(COMMAND, why)),
    }
}

/// Why a press with the tool behind command `id` must not start: [`refusal`], plus what only the
/// Layers panel selection tells (a command works on the active layer of a multi-selection, a tool
/// needs exactly one layer). A layer that would have to be rasterized first passes: the shell asks.
pub fn press_refusal(s: &Session, id: &str, params: &Value) -> Option<String> {
    let reads = match id {
        "select.magicWand" => Some("use the magic wand"),
        "select.quick" => Some("use the Quick Selection"),
        _ => None,
    };
    if reads.is_some() && params.get("sampleAllLayers").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if let Some(action) = reads.or_else(|| painting(id, params)) {
        let st = s.active()?;
        let routed = crate::channel_cmds::inject_target(s, id, params.clone());
        let channel = crate::channel_cmds::is_channel_target(&routed) || (reads.is_some() && crate::channel_cmds::edits_channel(s));
        if channel {
            return None;
        }
        let layer = st.active_layer.and_then(|id| st.doc.layer(id));
        let count = match st.selected_layers.as_slice() {
            _ if layer.is_none() => Some(NO_LAYER),
            [_, _, ..] if st.selected_layers().len() > 1 => Some(SEVERAL),
            _ => None,
        };
        if let Some(why) = count {
            return Some(text(action, why));
        }
        if reads.is_some() {
            return layer.filter(|l| matches!(l.content, LayerContent::Group(_))).map(|_| text(action, GROUP_TARGET));
        }
    }
    refusal(s, id, params).filter(|m| !split(m).is_some_and(|(_, why)| matches!(why, TYPE | SMART | NOT_EDITABLE)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Session;

    fn session() -> (Session, u64) {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 64, "height": 64, "background": "white"})).unwrap();
        let id = s.execute("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap();
        (s, id)
    }

    fn pixel(s: &mut Session) -> serde_json::Value {
        s.execute("document.pixel", json!({"x": 10, "y": 10})).unwrap()
    }

    #[test]
    fn painting_or_moving_a_hidden_layer_is_refused() {
        let (mut s, id) = session();
        s.execute("layer.setProps", json!({"layer": id, "visible": false})).unwrap();
        let steps = s.active().unwrap().history.entries().len();
        for (cmd, p) in [
            ("paint.stroke", json!({"points": [[10, 10], [20, 20]], "color": "#ff0000"})),
            ("paint.bucket", json!({"x": 10, "y": 10})),
            ("paint.gradient", json!({"from": [0, 0], "to": [60, 60]})),
            ("layer.translate", json!({"dx": 5, "dy": 0})),
        ] {
            let e = s.execute(cmd, p).unwrap_err().to_string();
            assert!(e.contains(HIDDEN), "{cmd}: {e}");
        }
        assert_eq!(s.active().unwrap().history.entries().len(), steps, "nothing changed");
        // Shown again, it paints.
        s.execute("layer.setProps", json!({"layer": id, "visible": true})).unwrap();
        s.execute("paint.stroke", json!({"points": [[10, 10], [12, 12]], "color": "#ff0000", "size": 9})).unwrap();
        assert_ne!(pixel(&mut s), json!([1.0, 1.0, 1.0, 1.0]));
    }

    #[test]
    fn a_layer_in_a_hidden_group_is_hidden() {
        let (mut s, id) = session();
        s.execute("layer.groupLayers", json!({})).unwrap();
        let g = s.active().unwrap().active_layer.unwrap().0;
        assert_ne!(g, id, "the new group is active");
        s.execute("layer.setProps", json!({"layer": g, "visible": false})).unwrap();
        s.execute("layer.select", json!({"layer": id})).unwrap();
        assert!(s.execute("paint.stroke", json!({"points": [[10, 10]]})).unwrap_err().to_string().contains(HIDDEN));
    }

    #[test]
    fn alpha_channels_of_a_hidden_layer_still_paint() {
        let (mut s, id) = session();
        s.execute("layer.setProps", json!({"layer": id, "visible": false})).unwrap();
        s.execute("channel.new", json!({})).unwrap();
        s.execute("paint.stroke", json!({"points": [[10, 10], [20, 20]], "target": {"channel": 0}})).unwrap();
    }

    /// A document whose active layer is made by `cmd`.
    fn with_layer(cmd: &str, p: Value) -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 64, "height": 64, "background": "white"})).unwrap();
        s.execute(cmd, p).unwrap();
        s.execute("select.rect", json!({"x": 10, "y": 10, "width": 20, "height": 20})).unwrap();
        s
    }

    fn refused(s: &mut Session, cmd: &str, p: Value) -> String {
        let steps = s.active().unwrap().history.entries().len();
        let e = s.execute(cmd, p).unwrap_err().to_string();
        assert_eq!(s.active().unwrap().history.entries().len(), steps, "{cmd}: nothing changed");
        e
    }

    const STROKE: &str = "paint.stroke";

    fn stroke() -> Value {
        json!({"points": [[12, 12], [20, 20]]})
    }

    #[test]
    fn clearing_part_of_a_vector_layer_names_its_tool() {
        let rect = |kind: &str| json!({"kind": kind, "rect": [8, 8, 40, 40]});
        for (cmd, p, want) in [
            ("shape.create", rect("ellipse"), "Could not use the ellipse tool because the content of the layer is not directly editable."),
            ("shape.create", rect("rect"), "Could not use the rectangle tool because the content of the layer is not directly editable."),
            (
                "type.create",
                json!({"x": 8, "y": 30, "text": "Hi", "size": 20}),
                "Could not use the type tool because the pixels in a type layer cannot be edited without first rasterizing the layer.",
            ),
            ("layer.newFillLayer.solidColor", json!({"color": "#ff0000"}), "Could not clear because the content of the layer is not directly editable."),
            ("layer.new.group", json!({}), "Could not clear because the pixels in a group cannot be edited without merging the group."),
        ] {
            let mut s = with_layer(cmd, p);
            assert_eq!(refused(&mut s, "edit.clear", json!({})), want, "{cmd}");
        }
        let mut s = with_layer("layer.new.layer", json!({}));
        s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
        s.execute("edit.clear", json!({})).unwrap();
        s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
        s.execute("select.deselect", json!({})).unwrap();
        s.execute("layer.smartObjects.convertToSmartObject", json!({})).unwrap();
        assert_eq!(refused(&mut s, "edit.clear", json!({})), "Could not clear because the smart object is not directly editable.");
    }

    #[test]
    fn locked_and_hidden_layers_keep_their_pixels() {
        let mut s = with_layer("layer.new.layer", json!({}));
        s.execute("edit.fill", json!({"color": "#00ff00"})).unwrap();
        s.execute("layer.setProps", json!({"locks": {"pixels": true}})).unwrap();
        for (cmd, p, want) in [
            (STROKE, stroke(), "Could not use the brush tool because the layer is locked."),
            (STROKE, json!({"points": [[12, 12]], "erase": true}), "Could not use the eraser because the layer is locked."),
            ("paint.pencil", stroke(), "Could not use the pencil because the layer is locked."),
            ("edit.clear", json!({}), "Could not clear because the layer is locked."),
            ("edit.cut", json!({}), "Could not complete the command because the layer is locked."),
            ("layer.new.layerViaCut", json!({}), "Could not complete the command because the layer is locked."),
        ] {
            assert_eq!(refused(&mut s, cmd, p), want);
        }
        s.execute("layer.setProps", json!({"locks": {"pixels": false}, "visible": false})).unwrap();
        assert_eq!(refused(&mut s, "edit.clear", json!({})), "Could not clear because the target layer is hidden.");
        s.execute("layer.setProps", json!({"visible": true, "locks": {"position": true}})).unwrap();
        assert_eq!(refused(&mut s, "layer.translate", json!({"dx": 1})), "Could not use the move tool because the layer is locked.");
    }

    #[test]
    fn painting_a_layer_without_pixels_says_why() {
        let mut s = with_layer("layer.new.group", json!({}));
        assert_eq!(refused(&mut s, STROKE, stroke()), "Could not use the brush tool because the pixels in a group cannot be edited without merging the group.");
        let mut s = with_layer("shape.create", json!({"kind": "rect", "rect": [8, 8, 40, 40]}));
        assert_eq!(refused(&mut s, STROKE, stroke()), "Could not use the brush tool because the content of the layer is not directly editable.");
        assert_eq!(press_refusal(&s, STROKE, &json!({})), None, "the shell offers to rasterize it");
        assert_eq!(
            refused(&mut s, "layer.new.layerViaCut", json!({})),
            "Could not complete the command because the pixels in a fill layer cannot be modified without first rasterizing the layer."
        );
    }

    #[test]
    fn a_tool_needs_exactly_one_layer() {
        let (mut s, id) = session();
        let other = s.execute("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap();
        assert_eq!(press_refusal(&s, STROKE, &json!({})), None);
        s.execute("layer.select", json!({"layer": id, "mode": "add"})).unwrap();
        assert_ne!(id, other);
        assert_eq!(press_refusal(&s, STROKE, &json!({})).unwrap(), "Could not use the brush tool because more than one layer is selected.");
        assert_eq!(press_refusal(&s, "select.magicWand", &json!({})).unwrap(), "Could not use the magic wand because more than one layer is selected.");
        assert_eq!(press_refusal(&s, "select.magicWand", &json!({"sampleAllLayers": true})), None);
        assert_eq!(press_refusal(&s, "layer.translate", &json!({})), None, "several layers move together");
        s.execute("select.deselectLayers", json!({})).unwrap();
        assert_eq!(press_refusal(&s, "select.quick", &json!({})).unwrap(), "Could not use the Quick Selection because no layers are selected.");
        assert_eq!(refused(&mut s, STROKE, stroke()), "Could not use the brush tool because no layers are selected.");
    }

    #[test]
    fn nothing_to_take_is_refused() {
        let (mut s, _) = session();
        for cmd in ["edit.copy", "edit.cut", "layer.new.layerViaCut"] {
            assert_eq!(refused(&mut s, cmd, json!({})), text(COMMAND, EMPTY_AREA), "{cmd}");
        }
    }

    #[test]
    fn messages_split_into_action_and_reason() {
        assert_eq!(split(&text("use the pencil", LOCKED)), Some(("use the pencil", LOCKED)));
        for m in ["", "Could not ", "Could not save", "Could not open a.psd: bad because.", "no selection", "Could not 가 because 나"] {
            assert_eq!(split(m), None, "{m}");
        }
    }

    /// Any params, with or without a document: an answer, never a panic.
    #[test]
    fn odd_params_are_answered() {
        let mut s = Session::new();
        for _ in 0..2 {
            for (id, _) in PAINTING.iter().chain(&[("layer.translate", ""), ("edit.clear", ""), ("select.magicWand", "")]) {
                for p in [Value::Null, json!([1]), json!("x"), json!({"layer": -1}), json!({"layer": u64::MAX, "erase": 3, "target": {"channel": 99}})] {
                    let _ = (refusal(&s, id, &p), press_refusal(&s, id, &p));
                }
            }
            s.execute("file.new", json!({"width": 8, "height": 8})).unwrap();
        }
    }
}
