//! 32 Bits/Channel like Photoshop: an RGB or Grayscale document becomes linear light (same look,
//! linear numbers, linear profile), colours picked for the screen are decoded on their way in,
//! and going back to 8 / 16 bits re-encodes, with the HDR conversion methods.
use prism_engine::Session;
use serde_json::{Value, json};

fn pixel(s: &mut Session, x: u32, y: u32) -> [f32; 4] {
    serde_json::from_value(s.execute("document.pixel", json!({"x": x, "y": y})).unwrap()).unwrap()
}

fn lin(v: f32) -> f32 {
    prism_color::convert::srgb_to_linear(v)
}

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn doc(background: &str, extra: Value) -> Session {
    let mut s = Session::new();
    let mut p = json!({"width": 16, "height": 16, "background": background});
    if let (Some(o), Some(e)) = (p.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    s.execute("file.new", p).unwrap();
    s
}

fn linear_profile(s: &Session) -> bool {
    prism_engine::depth_cmds::is_linear(&s.active().unwrap().doc)
}

#[test]
fn converting_to_32_bits_linearizes_and_back_restores_the_numbers() {
    let mut s = doc("#808080", json!({}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    let p = pixel(&mut s, 4, 4);
    assert!(close(p[0], lin(128.0 / 255.0), 1e-3), "linear value, got {p:?}");
    assert!(linear_profile(&s));
    s.execute("image.mode.bits8", json!({})).unwrap();
    let p = pixel(&mut s, 4, 4);
    assert!(close(p[0], 128.0 / 255.0, 0.5 / 255.0), "back to the 8-bit value, got {p:?}");
    assert!(!linear_profile(&s));
    s.execute("edit.undo", json!({})).unwrap();
    assert!(linear_profile(&s));
}

#[test]
fn every_8_bit_grey_survives_the_round_trip() {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 256, "height": 1, "background": "black"})).unwrap();
    for x in 0..256u32 {
        let c = format!("#{x:02x}{x:02x}{x:02x}");
        s.execute("select.rect", json!({"x": x, "y": 0, "width": 1, "height": 1})).unwrap();
        s.execute("edit.fill", json!({"contents": "color", "color": c})).unwrap();
    }
    s.execute("select.deselect", json!({})).unwrap();
    s.execute("image.mode.bits32", json!({})).unwrap();
    s.execute("image.mode.bits8", json!({})).unwrap();
    for x in 0..256u32 {
        let v = (pixel(&mut s, x, 0)[0] * 255.0).round() as u32;
        assert_eq!(v, x, "grey {x} changed");
    }
}

#[test]
fn colours_are_decoded_on_their_way_into_a_linear_document() {
    let mut s = doc("white", json!({}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    s.execute("tools.setColors", json!({"foreground": "#808080"})).unwrap();
    s.execute("edit.fill", json!({"contents": "foreground"})).unwrap();
    assert!(close(pixel(&mut s, 2, 2)[0], lin(128.0 / 255.0), 2e-3), "fill: {:?}", pixel(&mut s, 2, 2));

    s.execute("shape.create", json!({"kind": "rect", "rect": [0, 0, 8, 8], "fill": "#404040"})).unwrap();
    assert!(close(pixel(&mut s, 2, 2)[0], lin(64.0 / 255.0), 2e-3), "shape: {:?}", pixel(&mut s, 2, 2));

    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("tools.setColors", json!({"foreground": "#c0c0c0"})).unwrap();
    s.execute("paint.stroke", json!({"points": [[12, 12], [13, 12]], "size": 6, "hardness": 100})).unwrap();
    assert!(close(pixel(&mut s, 12, 12)[0], lin(192.0 / 255.0), 3e-3), "brush: {:?}", pixel(&mut s, 12, 12));
}

#[test]
fn intensity_above_one_is_kept_in_32_bits() {
    let mut s = doc("black", json!({}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    // sRGB-encoded 1.5 is about 2.5 in linear light.
    s.execute("tools.setColors", json!({"foreground": [1.5, 1.5, 1.5]})).unwrap();
    s.execute("edit.fill", json!({"contents": "foreground"})).unwrap();
    let p = pixel(&mut s, 3, 3);
    assert!(close(p[0], lin(1.5), 1e-2), "{p:?}");
    s.execute("image.mode.bits8", json!({})).unwrap();
    assert!(close(pixel(&mut s, 3, 3)[0], 1.0, 1e-4), "clipped at 8 bits");
}

#[test]
fn a_new_32_bit_document_is_linear() {
    let mut s = doc("#808080", json!({"depth": 32}));
    assert!(linear_profile(&s));
    assert!(close(pixel(&mut s, 1, 1)[0], lin(128.0 / 255.0), 2e-3), "{:?}", pixel(&mut s, 1, 1));
}

#[test]
fn hdr_methods_flatten_and_return_display_values() {
    for method in ["exposureGamma", "highlightCompression", "equalizeHistogram", "localAdaptation"] {
        let mut s = doc("#404040", json!({}));
        s.execute("image.mode.bits32", json!({})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 8, "height": 16})).unwrap();
        s.execute("edit.fill", json!({"contents": "color", "color": [2.0, 2.0, 2.0]})).unwrap();
        s.execute("select.deselect", json!({})).unwrap();
        s.execute("image.mode.bits16", json!({"method": method, "merge": true})).unwrap();
        let d = &s.active().unwrap().doc;
        assert_eq!(d.layers.len(), 1, "{method} merges");
        assert_eq!(d.depth, prism_color::SampleType::U16);
        let (hi, lo) = (pixel(&mut s, 2, 8)[0], pixel(&mut s, 12, 8)[0]);
        assert!((0.0..=1.0).contains(&hi) && (0.0..=1.0).contains(&lo), "{method}: {hi} {lo}");
        assert!(hi > lo, "{method}: the bright half stays brighter ({hi} vs {lo})");
    }
}

#[test]
fn exposure_and_gamma_apply_and_keep_layers_when_not_merging() {
    let mut s = doc("#808080", json!({}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("image.mode.bits8", json!({"method": "exposureGamma", "exposure": 1.0, "merge": false})).unwrap();
    assert_eq!(s.active().unwrap().doc.layers.len(), 2);
    let want = prism_color::convert::linear_to_srgb(lin(128.0 / 255.0) * 2.0);
    assert!(close(pixel(&mut s, 1, 1)[0], want, 1.0 / 255.0), "{:?} want {want}", pixel(&mut s, 1, 1));
}

#[test]
fn bad_conversion_parameters_are_errors() {
    let mut s = doc("white", json!({}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    assert!(s.execute("image.mode.bits8", json!({"method": "nope"})).is_err());
    assert!(s.execute("image.mode.bits8", json!({"method": "localAdaptation", "merge": false})).is_err());
    assert!(s.execute("image.mode.bits8", json!({"method": "exposureGamma", "exposure": "x"})).is_ok());
}

#[test]
fn grayscale_documents_linearize_too() {
    let mut s = doc("#808080", json!({"mode": "gray"}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    assert!(linear_profile(&s));
    assert!(close(pixel(&mut s, 1, 1)[0], lin(128.0 / 255.0), 3e-3), "{:?}", pixel(&mut s, 1, 1));
}

/// Library gradient colours are screen colours too, whichever command puts them into a linear
/// document, and the live preview's gradient layer matches the committed one.
#[test]
fn gradient_presets_are_decoded_in_a_linear_document() {
    let grey = lin(128.0 / 255.0);
    let fresh = || {
        let mut s = doc("black", json!({}));
        s.execute("image.mode.bits32", json!({})).unwrap();
        s.execute("gradient.presets.new", json!({"name": "Grey", "stops": [[0, "#808080"], [1, "#808080"]]})).unwrap();
        s
    };
    let at = json!({"from": [0, 8], "to": [15, 8]});
    for (command, key) in [("gradient.fill.create", "gradient"), ("paint.gradient", "gradient"), ("gradient.presets.apply", "preset")] {
        let mut s = fresh();
        let mut p = at.clone();
        p[key] = json!("Grey");
        s.execute(command, p).unwrap();
        let px = pixel(&mut s, 8, 8);
        assert!(close(px[0], grey, 3e-3), "{command}: {px:?}");
    }
    // Picking a preset with a gradient fill layer selected changes that layer.
    let mut s = fresh();
    s.execute("gradient.fill.create", at.clone()).unwrap();
    s.execute("gradient.presets.select", json!({"preset": "Grey"})).unwrap();
    assert!(close(pixel(&mut s, 8, 8)[0], grey, 3e-3), "select: {:?}", pixel(&mut s, 8, 8));
    // The canvas builds its preview layer outside a command.
    let mut s = fresh();
    s.execute("tools.setColors", json!({"foreground": "#808080", "background": "#808080"})).unwrap();
    let st = s.active().unwrap();
    let layer = prism_engine::gradient_fill_cmds::new_layer(&s, &st.doc, &at).unwrap();
    let prism_doc::LayerContent::Fill(prism_doc::Fill::Gradient { stops, .. }) = &layer.content else { panic!("not a gradient fill") };
    assert!(close(stops[0].1.to_rgb()[0], grey, 3e-3), "preview: {stops:?}");
}

/// A gradient painted on a mask holds coverage: it is never decoded, library preset or not.
#[test]
fn a_gradient_on_a_mask_keeps_its_coverage_in_a_linear_document() {
    let mut s = doc("black", json!({}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    s.execute("gradient.presets.new", json!({"name": "Grey", "stops": [[0, "#808080"], [1, "#808080"]]})).unwrap();
    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    s.execute("paint.gradient", json!({"from": [0, 8], "to": [15, 8], "gradient": "Grey", "target": "mask"})).unwrap();
    let d = s.active().unwrap();
    let mask = d.doc.layer(d.active_layer.unwrap()).unwrap().mask.as_ref().unwrap();
    let v = mask.surface.pixel(8, 8)[0];
    assert!(close(v, 128.0 / 255.0, 3e-3), "{v}");
}

/// The Layer Style dialog commits its colours nested under `effects[].params`; they are screen
/// colours like any other.
#[test]
fn layer_style_replace_decodes_nested_colours() {
    let mut s = doc("black", json!({}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("layer.layerStyle.replace", json!({"effects": [{"kind": "colorOverlay", "params": {"color": "#808080"}}]})).unwrap();
    let d = s.active().unwrap();
    let e = serde_json::to_value(&d.doc.layer(d.active_layer.unwrap()).unwrap().effects.items[0]).unwrap();
    let text = e.to_string();
    assert!(text.contains("0.215"), "{text}");
}

#[test]
fn display_thumbnails_of_a_linear_document_are_screen_pixels() {
    let mut s = doc("black", json!({}));
    s.execute("edit.fill", json!({"color": "#808080"})).unwrap();
    for bits in ["image.mode.bits8", "image.mode.bits32"] {
        s.execute(bits, json!({})).unwrap();
        let img = prism_engine::depth_cmds::display_thumbnail(&s.active().unwrap().doc, 16);
        assert!(img.pixels[0].abs_diff(128) <= 1, "{bits}: {}", img.pixels[0]);
    }
}

/// Float documents have no banding to hide, and one 8-bit step of noise in linear light shows as
/// grain in the shadows: gradients aren't dithered there.
#[test]
fn gradients_are_not_dithered_in_a_32_bit_document() {
    let mut s = doc("black", json!({}));
    s.execute("image.mode.bits32", json!({})).unwrap();
    let flat = json!({"from": [0, 8], "to": [15, 8], "stops": [[0, "#080808"], [1, "#080808"]], "dither": true});
    for command in ["paint.gradient", "gradient.fill.create"] {
        s.execute(command, flat.clone()).unwrap();
        let first = pixel(&mut s, 0, 0);
        for x in 1..16 {
            assert_eq!(pixel(&mut s, x, x % 3), first, "{command} at {x}");
        }
    }
}
