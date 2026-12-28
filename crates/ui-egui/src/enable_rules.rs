//! Photoshop menu enablement the engine's per-command checks don't express: the Background layer
//! (no styles, masks, clipping, arranging, transforms without a selection), layer-kind specific
//! items (Rasterize ›, Combine Shapes ›), and single-layer documents (Merge Visible, Flatten Image).
//! Applied on top of `menus::is_enabled`, so menus, shortcuts and the Layers context menu grey the
//! same items Photoshop greys.

use prism_doc::{Document, Layer, LayerContent, Locks};

/// Commands Photoshop greys while the Background layer is the active layer.
fn background_blocks(id: &str, has_selection: bool) -> bool {
    let prefixes = ["layer.layerMask.", "layer.vectorMask.", "layer.arrange.", "layer.matting."];
    if prefixes.iter().any(|p| id.starts_with(p)) {
        return true;
    }
    if id.starts_with("layer.layerStyle.") {
        // Global Light and Hide All Effects are document-wide.
        return !matches!(id, "layer.layerStyle.globalLight" | "layer.layerStyle.hideAllEffects" | "layer.layerStyle.copyLayerStyle");
    }
    // Transforms need a selection on the Background (they then move the selected pixels).
    if !has_selection && (id == "edit.freeTransform" || (id.starts_with("edit.transform.") && id != "edit.transform.again")) {
        return true;
    }
    matches!(
        id,
        "layer.createClippingMask"
            | "layer.releaseClippingMask"
            | "layer.mergeDown"
            | "layer.lockLayers"
            | "layer.maskAllObjects"
            | "edit.contentAwareScale"
            | "edit.puppetWarp"
            | "edit.perspectiveWarp"
    )
}

/// Is the Background the document's only layer?
pub fn only_background(doc: &Document) -> bool {
    doc.layers.len() == 1 && doc.layers.first().is_some_and(|b| crate::doc_props_ui::is_background(doc, b))
}

/// Is the layer under Lock All, its own or that of a group around it?
pub fn locked_all(doc: &Document, l: &Layer) -> bool {
    doc.effective_locks(l.id).all
}

/// Which of the Layers panel's lock buttons Photoshop leaves on for a layer, measured in Photoshop
/// 2026. The fields are the buttons, not the layer's locks.
pub fn live_lock_buttons(doc: &Document, l: &Layer) -> Locks {
    // The Background's locks are fixed.
    if crate::doc_props_ui::is_background(doc, l) {
        return Locks::default();
    }
    // Under its own Lock All only that button is on, to take it off; under a group's, none is.
    if l.locks.all {
        return Locks { all: true, ..Locks::default() };
    }
    if locked_all(doc, l) {
        return Locks::default();
    }
    // Only pixel layers have pixels to lock, and a group isn't locked in place by itself. Photoshop
    // never sets those locks; a layer that carries one anyway can still take it off.
    let pixels = matches!(l.content, LayerContent::Raster(_));
    let group = matches!(l.content, LayerContent::Group(_));
    Locks {
        // Locked pixels include the transparent ones.
        transparency: (pixels || l.locks.transparency) && !l.locks.pixels,
        pixels: pixels || l.locks.pixels,
        position: !group || l.locks.position,
        artboard: true,
        all: true,
    }
}

/// Does Photoshop grey this layer's blend mode, Opacity, Fill and layer style button? The Background's and those of a
/// layer under [`locked_all`]; the partial locks leave them on.
pub fn look_fixed(doc: &Document, l: &Layer) -> bool {
    crate::doc_props_ui::is_background(doc, l) || locked_all(doc, l)
}

/// Commands Photoshop greys while the active layer is under [`locked_all`]: adding or changing its
/// styles and masks. Copying a style and the document-wide style items don't touch the layer.
fn lock_blocks(id: &str) -> bool {
    if id.starts_with("layer.layerStyle.") {
        return !matches!(
            id,
            "layer.layerStyle.globalLight" | "layer.layerStyle.hideAllEffects" | "layer.layerStyle.showAllEffects" | "layer.layerStyle.copyLayerStyle"
        );
    }
    id.starts_with("layer.layerMask.") || id.starts_with("layer.vectorMask.")
}

/// Commands that only apply to some layer kinds.
fn kind_blocks(id: &str, l: &Layer) -> bool {
    let c = &l.content;
    match id {
        "layer.rasterize.type" | "layer.rasterize.rasterizeType" => !matches!(c, LayerContent::Text(_)),
        "layer.rasterize.shape" | "layer.rasterize.rasterizeShape" => !matches!(c, LayerContent::Shape(_)),
        "layer.rasterize.fillContent" => !matches!(c, LayerContent::Fill(_)),
        "layer.rasterize.smartObject" => !matches!(c, LayerContent::Smart(_)),
        "layer.rasterize.vectorMask" => l.vector_mask.is_none(),
        "layer.rasterize.layer" => {
            matches!(c, LayerContent::Raster(_) | LayerContent::Group(_) | LayerContent::Adjustment(_)) && l.vector_mask.is_none() && l.effects.items.is_empty()
        }
        "layer.layerStyle.copyLayerStyle" | "layer.layerStyle.clear" => l.effects.items.is_empty(),
        _ => id.starts_with("layer.combineShapes.") && !matches!(c, LayerContent::Shape(_)),
    }
}

/// Is `id` greyed in Photoshop for this document state, regardless of the engine's own check?
pub fn disabled_for(doc: &Document, active: Option<&Layer>, id: &str) -> bool {
    if only_background(doc) && matches!(id, "layer.mergeVisible" | "layer.flattenImage" | "layer.mergeLayers" | "layer.rasterize.allLayers") {
        return true;
    }
    if id == "layer.delete.hiddenLayers" && doc.walk().iter().all(|(_, _, l)| l.visible) {
        return true;
    }
    let Some(l) = active else { return false };
    if crate::doc_props_ui::is_background(doc, l) && background_blocks(id, doc.selection.is_some()) {
        return true;
    }
    // The id is checked first: finding the locks walks the layer tree.
    (lock_blocks(id) && locked_all(doc, l)) || kind_blocks(id, l)
}

pub fn disabled(app: &crate::PrismApp, id: &str) -> bool {
    let Some(st) = app.session.active() else { return false };
    let active = st.active_layer.and_then(|a| st.doc.layer(a));
    disabled_for(&st.doc, active, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session() -> prism_engine::Session {
        let mut s = prism_engine::Session::new();
        s.execute("file.new", json!({"width": 20, "height": 20})).unwrap();
        s
    }

    fn off(s: &prism_engine::Session, id: &str) -> bool {
        let st = s.active().unwrap();
        disabled_for(&st.doc, st.active_layer.and_then(|a| st.doc.layer(a)), id)
    }

    #[test]
    fn background_greys_styles_masks_and_transforms() {
        let mut s = session();
        for id in [
            "layer.layerStyle.dropShadow",
            "layer.layerMask.revealAll",
            "layer.arrange.bringForward",
            "layer.mergeDown",
            "edit.freeTransform",
            "edit.transform.scale",
            "layer.flattenImage",
            "layer.mergeVisible",
            "layer.createClippingMask",
            "layer.rasterize.layer",
            "layer.combineShapes.unite",
            "layer.delete.hiddenLayers",
        ] {
            assert!(off(&s, id), "{id} should be greyed on a lone Background");
        }
        assert!(!off(&s, "layer.layerStyle.globalLight"));
        // A selection makes Free Transform available on the Background.
        s.execute("select.all", json!({})).unwrap();
        assert!(!off(&s, "edit.freeTransform"));
    }

    #[test]
    fn ordinary_layers_keep_their_items() {
        let mut s = session();
        s.execute("layer.new.layer", json!({})).unwrap();
        for id in ["layer.layerStyle.dropShadow", "layer.layerMask.revealAll", "layer.mergeDown", "edit.freeTransform", "layer.flattenImage"] {
            assert!(!off(&s, id), "{id}");
        }
        assert!(off(&s, "layer.rasterize.type"));
        assert!(off(&s, "layer.layerStyle.copyLayerStyle"));
    }

    #[test]
    fn a_fully_locked_layer_greys_styles_and_masks() {
        let mut s = session();
        s.execute("layer.new.layer", json!({})).unwrap();
        s.execute("layer.setProps", json!({"locks": {"all": true}})).unwrap();
        for id in ["layer.layerStyle.dropShadow", "layer.layerStyle.blendingOptions", "layer.layerMask.revealAll", "layer.vectorMask.revealAll"] {
            assert!(off(&s, id), "{id} should be greyed on a locked layer");
        }
        for id in ["layer.layerStyle.globalLight", "layer.layerStyle.hideAllEffects", "layer.new.layer", "layer.new.group"] {
            assert!(!off(&s, id), "{id}");
        }
    }
}
