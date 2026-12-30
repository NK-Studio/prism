//! Image › Mode › 8 / 16 / 32 Bits/Channel, as Photoshop converts them.
//!
//! **32 bits is linear light.** An RGB or Grayscale document keeps its primaries and gets a
//! linear transfer curve: pixel, fill, text, shape and effect values are converted, so it looks
//! the same and the numbers are linear (mid grey `#808080` is 0.216). Going back to 8 / 16 bits
//! re-encodes them, either keeping the layers (Exposure and Gamma only) or merged through one of
//! the four HDR conversion methods of Photoshop's HDR Toning dialog.
//!
//! **Colours.** Tool colours and `"#rrggbb"` / `[r, g, b]` parameters are screen colours
//! (sRGB-encoded, above 1 for more than white). [`Session::ink`] decodes them on their way into
//! a linear document; [`screen`] encodes a value read back from one.

use prism_algo::hdr::{self, ToneMethod};
use prism_algo::tone::{self, HdrToning};
use prism_cms::{Builtin, ColorSpace, Curve, Intent, Profile};
use prism_color::convert::{linear_to_srgb, srgb_to_linear};
use prism_color::{Color, ColorMode, SampleType};
use prism_doc::{Document, Fill, Layer, LayerId};
use prism_raster::Surface;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::color_cmds::{convert_document, document_profile};
use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

fn linear_curve(c: &Curve) -> bool {
    c.is_identity()
}

/// A 32-bit document whose profile has a linear transfer curve.
pub fn is_linear(doc: &Document) -> bool {
    if doc.depth != SampleType::F32 || !matches!(doc.mode, ColorMode::Rgb | ColorMode::Grayscale) {
        return false;
    }
    let p = document_profile(doc);
    match p.color_space {
        ColorSpace::Rgb => p.trc.as_ref().is_some_and(|t| t.iter().all(linear_curve)),
        ColorSpace::Gray => p.gray_trc.as_ref().is_some_and(linear_curve),
        _ => false,
    }
}

/// An sRGB-encoded colour as linear light (alpha untouched).
pub fn decode(c: [f32; 4]) -> [f32; 4] {
    [srgb_to_linear(c[0]), srgb_to_linear(c[1]), srgb_to_linear(c[2]), c[3]]
}

/// A value of `doc` as a screen colour: encoded when the document is linear.
pub fn screen(doc: &Document, c: [f32; 4]) -> [f32; 4] {
    if is_linear(doc) { [linear_to_srgb(c[0]), linear_to_srgb(c[1]), linear_to_srgb(c[2]), c[3]] } else { c }
}

/// A colour of `doc`'s layers (a fill, text, stroke or stop colour) as a screen colour.
pub fn screen_color(doc: &Document, c: Color) -> Color {
    if !is_linear(doc) {
        return c;
    }
    let rgb = c.to_rgb();
    let [r, g, b, _] = screen(doc, [rgb[0], rgb[1], rgb[2], 1.0]);
    Color::rgba(r, g, b, c.alpha)
}

/// [`screen_color`] for a fill's solid colour or gradient stops, for showing it.
pub fn screen_fill(doc: &Document, fill: &Fill) -> Fill {
    let mut out = fill.clone();
    match &mut out {
        Fill::Solid(c) => *c = screen_color(doc, *c),
        Fill::Gradient { stops, .. } => stops.iter_mut().for_each(|(_, c)| *c = screen_color(doc, *c)),
        _ => {}
    }
    out
}

/// A copy of a layer-model value (a layer effect) with every colour in it as a screen colour,
/// for a dialog that edits it as `#rrggbb`. The value itself comes back if it can't round-trip.
pub fn screen_model<T: serde::Serialize + serde::de::DeserializeOwned + Clone>(doc: &Document, v: &T) -> T {
    fn walk(doc: &Document, v: &mut Value) {
        if v.get("mode").is_some()
            && v.get("c").is_some()
            && v.get("alpha").is_some()
            && let Ok(c) = serde_json::from_value::<Color>(v.clone())
        {
            if let Ok(x) = serde_json::to_value(screen_color(doc, c)) {
                *v = x;
            }
            return;
        }
        match v {
            Value::Array(a) => a.iter_mut().for_each(|x| walk(doc, x)),
            Value::Object(m) => m.values_mut().for_each(|x| walk(doc, x)),
            _ => {}
        }
    }
    if !is_linear(doc) {
        return v.clone();
    }
    let Ok(mut json) = serde_json::to_value(v) else { return v.clone() };
    walk(doc, &mut json);
    serde_json::from_value(json).unwrap_or_else(|_| v.clone())
}

/// Command params (screen colours) as `doc` stores them, for a preview that writes layer
/// values without going through a command.
pub fn doc_params(doc: &Document, params: &Value) -> Value {
    let mut out = params.clone();
    if is_linear(doc) {
        ink_value_object(&mut out);
    }
    out
}

fn ink_value_object(params: &mut Value) {
    if let Value::Object(m) = params {
        for (k, v) in m.iter_mut() {
            if COLOR_KEYS.contains(&k.as_str()) {
                ink_value(v);
            }
        }
    }
}

/// [`prism_compose::thumbnail`] as screen pixels: a linear document's values are encoded.
pub fn display_thumbnail(doc: &Document, max_side: u32) -> prism_raster::Rgba8Image {
    let mut buf = prism_compose::thumbnail_buffer(doc, max_side);
    if is_linear(doc) {
        for p in &mut buf.px {
            for v in &mut p[..3] {
                *v = linear_to_srgb(v.max(0.0));
            }
        }
    }
    buf.to_rgba8()
}

impl Session {
    pub(crate) fn active_linear(&self) -> bool {
        self.active().is_some_and(|d| is_linear(&d.doc))
    }

    /// Whether colours still need decoding for the active document.
    fn needs_ink(&self) -> bool {
        !self.inked && self.active_linear()
    }

    /// The screen colour `c` as the active document stores it. Inside a command that
    /// [`begin_ink`] already prepared, `c` is returned as it is.
    pub fn ink(&self, c: [f32; 4]) -> [f32; 4] {
        if self.needs_ink() { decode(c) } else { c }
    }
}

/// Commands whose colours end up in (or are matched against) the document's values.
fn takes_colors(id: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "edit.fill",
        "edit.stroke",
        "edit.clear",
        "edit.cut",
        "paint.",
        "shape.create",
        "shape.edit",
        "path.",
        "type.create",
        "type.setStyle",
        "layer.new",
        "layer.layerStyle.",
        "layer.layerColor",
        "layer.borderEffect",
        "layer.artboard.",
        "gradient.fill.",
        "select.float",
        "select.colorRange",
        "select.convertToShape",
        "image.canvasSize",
        "image.rotation.arbitrary",
        "image.crop",
        "image.adjustments.replaceColor",
        "filter.",
    ];
    // Saved defaults stay screen colours.
    id != "layer.layerStyle.makeDefault" && PREFIXES.iter().any(|p| id.starts_with(p))
}

/// Parameter keys that hold a colour, or a list or object of colours.
const COLOR_KEYS: &[&str] = &[
    "color",
    "colors",
    "from",
    "to",
    "fill",
    "stroke",
    "stops",
    "gradient",
    "highlightColor",
    "shadowColor",
    "fillColor",
    "strokeColor",
    "edgeColor",
    "effects",
    "params",
];

/// `"#rrggbb(aa)"` or a 3 / 4 number array decoded; anything else (coordinates of two numbers,
/// names) is left alone. Objects and lists are searched.
fn ink_value(v: &mut Value) {
    let linear = |x: f32| json!(srgb_to_linear(x));
    match v {
        Value::String(s) => {
            let Some(h) = s.strip_prefix('#').filter(|h| h.len() == 6 || h.len() == 8) else { return };
            let byte = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).map(|b| f32::from(b) / 255.0);
            let (Some(r), Some(g), Some(b)) = (byte(0), byte(2), byte(4)) else { return };
            let mut out = vec![linear(r), linear(g), linear(b)];
            if let Some(a) = byte(6) {
                out.push(json!(a));
            }
            *v = Value::Array(out);
        }
        Value::Array(a) if (3..=4).contains(&a.len()) && a.iter().all(Value::is_number) => {
            for x in a.iter_mut().take(3) {
                if let Some(n) = x.as_f64() {
                    *x = linear(n as f32);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(ink_value),
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if COLOR_KEYS.contains(&k.as_str()) {
                    ink_value(x);
                }
            }
        }
        _ => {}
    }
}

/// What [`end_ink`] puts back.
pub(crate) struct Ink {
    foreground: [f32; 4],
    background: [f32; 4],
}

/// Before a command that puts colours into a linear document: decode its colour parameters and,
/// for the length of the command, the tool colours.
pub(crate) fn begin_ink(s: &mut Session, id: &str, params: &mut Value) -> Option<Ink> {
    // Masks and channels hold coverage, not colour.
    if !takes_colors(id)
        || !s.needs_ink()
        || crate::channel_cmds::target_of(params) != crate::channel_cmds::Target::Pixels
        || crate::commands::is_mask_target(params)
    {
        return None;
    }
    ink_value_object(params);
    let saved = Ink { foreground: s.tools.foreground, background: s.tools.background };
    s.tools.foreground = decode(saved.foreground);
    s.tools.background = decode(saved.background);
    s.inked = true;
    Some(saved)
}

pub(crate) fn end_ink(s: &mut Session, saved: Option<Ink>) {
    if let Some(saved) = saved {
        s.tools.foreground = saved.foreground;
        s.tools.background = saved.background;
        s.inked = false;
    }
}

/// The linear-light version of an RGB or grayscale matrix/TRC profile (the built-in linear sRGB
/// for sRGB primaries and for profiles without a matrix).
fn linear_profile(p: &Profile) -> Option<Profile> {
    let mut out = p.clone();
    match p.color_space {
        ColorSpace::Rgb if p.matrix.is_some() && p.trc.is_some() => {
            if same_primaries(p, Builtin::LinearSrgb.profile()) {
                return Some(Builtin::LinearSrgb.profile().clone());
            }
            out.trc = Some([Curve::Gamma(1.0), Curve::Gamma(1.0), Curve::Gamma(1.0)]);
        }
        ColorSpace::Gray if p.gray_trc.is_some() => out.gray_trc = Some(Curve::Gamma(1.0)),
        ColorSpace::Rgb => return Some(Builtin::LinearSrgb.profile().clone()),
        _ => return None,
    }
    out.a2b = [None, None, None];
    out.b2a = [None, None, None];
    out.description = format!("{} (Linear)", p.description);
    Some(out.with_encoded_bytes())
}

fn same_primaries(a: &Profile, b: &Profile) -> bool {
    match (&a.matrix, &b.matrix) {
        (Some(a), Some(b)) => a.iter().flatten().zip(b.iter().flatten()).all(|(x, y)| (x - y).abs() < 2e-3),
        _ => false,
    }
}

/// The display-encoded profile a linear document goes back to at 8 / 16 bits: a known space with
/// the same primaries (the working space first), else the same primaries with the sRGB curve.
fn encoded_profile(s: &Session, doc: &Document) -> Arc<Profile> {
    let p = document_profile(doc);
    let working = s.color.working(doc.mode);
    if doc.mode == ColorMode::Grayscale {
        return working;
    }
    let builtins = [Builtin::Srgb, Builtin::DisplayP3, Builtin::AdobeRgbCompat, Builtin::ProPhotoCompat, Builtin::Rec2020];
    if same_primaries(&p, &working) {
        return working;
    }
    if let Some(b) = builtins.iter().find(|b| same_primaries(&p, b.profile())) {
        return Arc::new(b.profile().clone());
    }
    let mut out = (*p).clone();
    out.trc = Builtin::Srgb.profile().trc.clone();
    out.description = format!("{} (sRGB curve)", p.description.trim_end_matches(" (Linear)"));
    Arc::new(out.with_encoded_bytes())
}

/// Makes a 32-bit RGB or Grayscale document linear, keeping its look.
pub(crate) fn linearize(doc: &mut Document) -> Result<()> {
    if doc.depth != SampleType::F32 || !matches!(doc.mode, ColorMode::Rgb | ColorMode::Grayscale) || is_linear(doc) {
        return Ok(());
    }
    match linear_profile(&document_profile(doc)) {
        Some(p) => convert_document(doc, &p, Intent::RelativeColorimetric, false),
        None => Ok(()),
    }
}

/// Changes the storage depth of every surface and channel, numbers untouched.
fn set_depth(doc: &mut Document, depth: SampleType) {
    crate::image_cmds::convert_layers_depth(&mut doc.layers, depth);
    for ch in doc.channels.iter_mut().chain(doc.quick_mask.as_mut()) {
        let f = ch.surface.format().with_sample(depth);
        ch.surface = ch.surface.convert(f);
    }
    doc.depth = depth;
}

/// How a 32-bit document becomes 8 or 16 bits.
#[derive(Clone, Debug, PartialEq)]
pub enum HdrMethod {
    ExposureGamma { exposure: f32, gamma: f32 },
    HighlightCompression,
    EqualizeHistogram,
    LocalAdaptation(HdrToning),
}

fn num(p: &Value, key: &str, default: f32, lo: f32, hi: f32) -> f32 {
    p.get(key).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite()).unwrap_or(default).clamp(lo, hi)
}

/// The HDR Toning (Local Adaptation) parameters of `p`, with Photoshop's defaults.
pub fn local_adaptation(p: &Value) -> HdrToning {
    let curve = p
        .get("curve")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| Some((v.get(0)?.as_f64()? as f32 / 255.0, v.get(1)?.as_f64()? as f32 / 255.0))).collect())
        .unwrap_or_default();
    HdrToning {
        radius: num(p, "radius", 23.0, 1.0, 500.0),
        strength: num(p, "strength", 0.52, 0.1, 4.0),
        gamma: num(p, "gamma", 1.0, 0.1, 2.0),
        exposure: num(p, "exposure", 0.0, -5.0, 5.0),
        detail: num(p, "detail", 30.0, -100.0, 300.0),
        shadow: num(p, "shadow", 0.0, -100.0, 100.0),
        highlight: num(p, "highlight", 0.0, -100.0, 100.0),
        vibrance: num(p, "vibrance", 0.0, -100.0, 100.0),
        saturation: num(p, "saturation", 20.0, -100.0, 100.0),
        smooth_edges: p.get("smoothEdges").and_then(Value::as_bool).unwrap_or(false),
        curve,
    }
}

/// The conversion method and whether it merges the layers.
fn method_param(cmd: &str, p: &Value) -> Result<(HdrMethod, bool)> {
    let bad = |msg: String| EngineError::BadParams { cmd: cmd.into(), msg };
    let method = match p.get("method").and_then(Value::as_str).unwrap_or("exposureGamma") {
        "exposureGamma" => HdrMethod::ExposureGamma { exposure: num(p, "exposure", 0.0, -20.0, 20.0), gamma: num(p, "gamma", 1.0, 0.1, 10.0) },
        "highlightCompression" => HdrMethod::HighlightCompression,
        "equalizeHistogram" => HdrMethod::EqualizeHistogram,
        "localAdaptation" => HdrMethod::LocalAdaptation(local_adaptation(p)),
        other => return Err(bad(format!("unknown method `{other}` (exposureGamma|highlightCompression|equalizeHistogram|localAdaptation)"))),
    };
    let needs_merge = !matches!(method, HdrMethod::ExposureGamma { .. });
    let merge = p.get("merge").and_then(Value::as_bool).unwrap_or(needs_merge);
    if needs_merge && !merge {
        return Err(bad("only exposureGamma keeps the layers (merge: false)".into()));
    }
    Ok((method, merge))
}

/// Rolls values above white off towards it (extended Reinhard with the brightest pixel as the
/// white point), so an image that never exceeds white comes through unchanged.
fn compress_highlights(px: &mut [[f32; 4]]) {
    let luma = |q: &[f32; 4]| 0.2126 * q[0] + 0.7152 * q[1] + 0.0722 * q[2];
    let white = px.iter().filter(|q| q[3] > 0.0).map(luma).filter(|l| l.is_finite()).fold(1.0f32, f32::max);
    for q in px.iter_mut() {
        let l = luma(q).max(0.0);
        let ld = l * (1.0 + l / (white * white)) / (1.0 + l);
        let k = if white <= 1.0 {
            1.0
        } else if l > 1e-9 {
            ld / l
        } else {
            0.0
        };
        for v in q.iter_mut().take(3) {
            *v = linear_to_srgb((*v * k).clamp(0.0, 1.0));
        }
    }
}

/// Maps linear pixels to display-encoded (sRGB curve) values in `0..=1`.
pub fn convert_pixels(px: &mut [[f32; 4]], w: usize, h: usize, method: &HdrMethod) {
    match method {
        HdrMethod::ExposureGamma { exposure, gamma } => {
            hdr::tone_map(px, w, h, &ToneMethod::ExposureGamma { exposure: *exposure, gamma: *gamma });
        }
        HdrMethod::HighlightCompression => compress_highlights(px),
        HdrMethod::EqualizeHistogram => hdr::tone_map(px, w, h, &ToneMethod::EqualizeHistogram),
        HdrMethod::LocalAdaptation(p) => {
            for q in px.iter_mut() {
                for v in q.iter_mut().take(3) {
                    *v = linear_to_srgb(v.max(0.0));
                }
            }
            tone::hdr_toning(px, w, h, p);
        }
    }
}

/// Replaces the layers of a linear `doc` with the composite mapped by `method`.
fn merge_converted(doc: &mut Document, active: &mut Option<LayerId>, method: &HdrMethod) -> Result<()> {
    let buf = prism_compose::flatten(doc);
    let (w, h) = (buf.rect.width() as usize, buf.rect.height() as usize);
    let mut px = buf.px;
    convert_pixels(&mut px, w, h, method);
    let opaque = px.iter().all(|q| q[3] >= 1.0 - 1e-6);
    let fmt = doc.pixel_format();
    // Back into linear light: the profile conversion that follows encodes them.
    let data: Vec<f32> = px.iter().flat_map(|q| prism_raster::from_rgba(&fmt, decode(*q))).collect();
    let mut layer = if opaque {
        let mut bg = Layer::raster("Background", fmt);
        bg.locks.transparency = true;
        bg.locks.position = true;
        bg
    } else {
        Layer::raster("Layer 0", fmt)
    };
    crate::pixels_mut(&mut layer)?.write_region(doc.bounds(), &data);
    *active = Some(layer.id);
    doc.layers = vec![layer];
    doc.selection = None;
    Ok(())
}

/// Applies a per-channel function to every colour value of the layers' pixels.
fn map_pixels(doc: &mut Document, f: impl Fn(f32) -> f32) {
    crate::image_cmds::for_each_surface(&mut doc.layers, false, &mut |surf: &mut Surface, _| {
        let r = surf.content_bounds();
        if r.is_empty() {
            return;
        }
        let fmt = surf.format();
        let (n, colors) = (fmt.channels(), fmt.mode.color_channels());
        let mut data = surf.read_region(r);
        for q in data.chunks_exact_mut(n.max(1)) {
            for v in q.iter_mut().take(colors) {
                *v = f(*v);
            }
        }
        surf.write_region(r, &data);
    });
}

fn convert_down(s: &mut Session, depth: SampleType, cmd: &str, p: &Value) -> Result<()> {
    let (method, merge) = method_param(cmd, p)?;
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let target = encoded_profile(s, doc);
    s.edit("Bit Depth", |doc, active| {
        let mut gamma = 1.0;
        if merge {
            merge_converted(doc, active, &method)?;
        } else if let HdrMethod::ExposureGamma { exposure, gamma: g } = method {
            gamma = g;
            if exposure != 0.0 {
                let k = 2f32.powf(exposure);
                map_pixels(doc, |v| (v * k).max(0.0));
            }
        }
        convert_document(doc, &target, Intent::RelativeColorimetric, false)?;
        if gamma != 1.0 {
            map_pixels(doc, |v| v.clamp(0.0, 1.0).powf(1.0 / gamma));
        }
        set_depth(doc, depth);
        Ok(())
    })
}

fn convert_depth(s: &mut Session, depth: SampleType, cmd: &str, p: &Value) -> Result<Value> {
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let current = doc.depth;
    if current == depth {
        // History::record clears redo even when an edit closure leaves the document unchanged.
        return Ok(Value::Null);
    }
    if current == SampleType::F32 && is_linear(doc) {
        convert_down(s, depth, cmd, p)?;
    } else {
        s.edit("Bit Depth", |doc, _| {
            set_depth(doc, depth);
            linearize(doc)
        })?;
    }
    Ok(json!({ "depth": depth.bits() }))
}

fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no document open".into())
}

const DOWN_PARAMS: &str = r##"{"method":"exposureGamma|highlightCompression|equalizeHistogram|localAdaptation"="exposureGamma","merge":bool,"exposure":-20..20=0,"gamma":0.1..10=1,"radius":1..500=23,"strength":0.1..4=0.52,"smoothEdges":bool=false,"detail":-100..300=30,"shadow":-100..100=0,"highlight":-100..100=0,"vibrance":-100..100=0,"saturation":-100..100=20,"curve":json} (32-bit documents only: how to get back to 8 / 16 bits; only exposureGamma can keep the layers)"##;

macro_rules! spec {
    ($id:literal, $label:literal, $params:expr, $run:expr) => {
        CommandSpec { id: $id, label: $label, menu: &["Image", "Mode"], shortcut: None, params: $params, enabled: has_doc, run: $run, journal: true }
    };
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!("image.mode.bits8", "8 Bits/Channel", DOWN_PARAMS, |s, p| convert_depth(s, SampleType::U8, "image.mode.bits8", p)),
        spec!("image.mode.bits16", "16 Bits/Channel", DOWN_PARAMS, |s, p| convert_depth(s, SampleType::U16, "image.mode.bits16", p)),
        spec!("image.mode.bits32", "32 Bits/Channel", "{}", |s, _| convert_depth(s, SampleType::F32, "image.mode.bits32", &Value::Null)),
    ]
}
