//! CLIP STUDIO's layer property effects as ordinary Prism layer styles: Layer Color, Tone and
//! Border Effect, plus the exact-colour selection its Select Color Gamut makes. The effects stay
//! live (editable in the Layer Style dialog, saved in `.prism` and PSD). Evidence for each
//! behaviour: docs/sut-analysis.md › Auto-action step mapping.
use prism_color::{BlendMode, Color, PixelFormat};
use prism_doc::{Document, Effect, FxCommon, FxPaint, Pattern, StrokeFx, StrokePosition, Surface};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, layer_param, parse_hex};
use crate::{EngineError, Result, Session};

const COLOR: &str = "layer.layerColor";
const TONE: &str = "layer.layerTone";
const BORDER: &str = "layer.borderEffect";
/// Names of the patterns behind the effects; they also identify the effects this module owns.
const GRAY_PATTERN: &str = "Layer Color gray";
const DOT_PATTERN: &str = "Tone dot";
/// Side of the dot tile: one halftone cell, scaled to the cell size.
const DOT_TILE: u32 = 64;
/// CLIP STUDIO's tone defaults (a layer's stored effect settings: 60 lines, 45°).
const LINES: f64 = 60.0;
const ANGLE: f64 = 45.0;
/// Layer Color without a colour set. CLIP STUDIO starts from a blue; the exact value is unknown.
const DEFAULT_COLOR: [f32; 3] = [0.0, 0.5, 1.0];

fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

fn has_layer(s: &Session) -> std::result::Result<(), String> {
    s.active().and_then(|d| d.active_layer).map(|_| ()).ok_or_else(|| "no active layer".into())
}

fn flag(cmd: &str, p: &Value, key: &str) -> Result<Option<bool>> {
    match p.get(key) {
        None => Ok(None),
        Some(v) => v.as_bool().map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a boolean"))),
    }
}

fn number(cmd: &str, p: &Value, key: &str, lo: f64, hi: f64) -> Result<Option<f64>> {
    match p.get(key) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|v| (lo..=hi).contains(v)).map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be a number from {lo} to {hi}"))),
    }
}

fn color(cmd: &str, p: &Value, key: &str) -> Result<Option<[f32; 3]>> {
    let c = match p.get(key) {
        None => return Ok(None),
        Some(Value::String(s)) => parse_hex(s).map(|c| [c[0], c[1], c[2]]),
        Some(Value::Array(a)) if a.len() == 3 || a.len() == 4 => {
            let v: Vec<f32> = a.iter().filter_map(Value::as_f64).filter(|v| v.is_finite()).map(|v| v as f32).collect();
            if v.len() == a.len() { <[f32; 3]>::try_from(v.get(..3).unwrap_or_default()).ok() } else { None }
        }
        Some(_) => None,
    };
    c.map(Some).ok_or_else(|| bad(cmd, format!("`{key}` must be \"#rrggbb\" or [r, g, b]")))
}

/// The Layer Color and Tone settings a layer's effects hold.
#[derive(Clone, Debug, Default, PartialEq)]
struct Expression {
    color: Option<(bool, Color)>,
    /// On, lines per inch, angle.
    tone: Option<(bool, f64, f64)>,
}

/// Pixels per inch, for lines per inch. A document without a usable resolution counts as 72.
fn dpi(doc: &Document) -> f64 {
    let v = f64::from(doc.resolution_dpi);
    if v.is_finite() && v > 0.0 { v } else { 72.0 }
}

fn is_layer_color(e: &Effect) -> bool {
    matches!(e, Effect::ColorOverlay { common, .. } if common.blend == BlendMode::Screen)
}
fn is_pattern(e: &Effect, want: &str) -> bool {
    matches!(e, Effect::PatternOverlay { name, .. } if name == want)
}

impl Expression {
    fn read(effects: &[Effect], dpi: f64) -> Self {
        let mut out = Self::default();
        for e in effects {
            match e {
                Effect::ColorOverlay { common, color } if is_layer_color(e) && out.color.is_none() => out.color = Some((common.enabled, *color)),
                Effect::PatternOverlay { common, scale, angle, .. } if is_pattern(e, DOT_PATTERN) && out.tone.is_none() => {
                    let cell = f64::from(*scale) * f64::from(DOT_TILE);
                    let lines = if cell > 0.0 { dpi / cell } else { LINES };
                    out.tone = Some((common.enabled, lines, f64::from(*angle)));
                }
                _ => {}
            }
        }
        out
    }

    /// Replaces this module's effects in `items`, keeping the others.
    ///
    /// A pixel is first turned gray (a gray pattern in Saturation), then thresholded by the dot
    /// (Hard Mix is black exactly where gray + dot < 1, white elsewhere), then coloured: Screen
    /// with the layer colour is the straight blend from that colour at black to white at white,
    /// which is how CLIP STUDIO shows a layer colour over its white sub colour. Overlays paint
    /// patterns before colours, and later items first.
    fn write(&self, items: &mut Vec<Effect>, dpi: f64, gray: &Pattern, dot: &Pattern) {
        items.retain(|e| !is_layer_color(e) && !is_pattern(e, GRAY_PATTERN) && !is_pattern(e, DOT_PATTERN));
        let common = |on: bool, blend: BlendMode| FxCommon { enabled: on, ..FxCommon::new(blend, 1.0) };
        let pattern = |on: bool, blend: BlendMode, p: &Pattern, scale: f32, angle: f32| Effect::PatternOverlay {
            common: common(on, blend),
            name: p.name.clone(),
            id: p.id.clone(),
            scale,
            angle,
            link: false,
            phase: (0.0, 0.0),
        };
        if let Some((on, color)) = self.color {
            items.push(Effect::ColorOverlay { common: common(on, BlendMode::Screen), color });
        }
        if let Some((on, lines, angle)) = self.tone {
            items.push(pattern(on, BlendMode::HardMix, dot, (dpi / lines / f64::from(DOT_TILE)) as f32, angle as f32));
        }
        let on = self.color.is_some_and(|c| c.0) || self.tone.is_some_and(|t| t.0);
        if self.color.is_some() || self.tone.is_some() {
            items.push(pattern(on, BlendMode::Saturation, gray, 1.0, 0.0));
        }
    }
}

fn gray_pattern() -> Pattern {
    let mut s = Surface::new(PixelFormat::RGBA8);
    s.fill_rect(prism_geom::Rect::new(0, 0, 8, 8), &[0.5, 0.5, 0.5, 1.0]);
    Pattern::new(GRAY_PATTERN, s, 8, 8)
}

/// A round halftone dot: each pixel holds the share of the cell nearer to the centre than it, so
/// gray `g` leaves the nearest `1 - g` of the cell black. `linear` stores the share for a
/// document whose values are linear light, so the same gray gets the same dot.
fn dot_pattern(linear: bool) -> Pattern {
    let n = DOT_TILE as i32;
    let distance = |x: i32, y: i32| {
        let (dx, dy) = (2 * x + 1 - n, 2 * y + 1 - n);
        dx * dx + dy * dy
    };
    let mut cells: Vec<(i32, i32, i32)> = (0..n).flat_map(|y| (0..n).map(move |x| (distance(x, y), y, x))).collect();
    cells.sort_unstable();
    let total = cells.len() as f32;
    let mut s = Surface::new(PixelFormat::RGBA8);
    for (rank, (_, y, x)) in cells.iter().enumerate() {
        let mut v = (rank as f32 + 0.5) / total;
        if linear {
            v = 1.0 - prism_color::convert::srgb_to_linear(1.0 - v);
        }
        s.write_pixel(*x, *y, &[v, v, v, 1.0]);
    }
    Pattern::new(DOT_PATTERN, s, DOT_TILE, DOT_TILE)
}

/// Changes the Layer Color / Tone settings of a layer; nothing to change is not an edit.
fn express(s: &mut Session, p: &Value, label: &str, change: impl FnOnce(&mut Expression)) -> Result<Value> {
    let id = layer_param(s, p)?;
    let linear = s.active_linear();
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let dpi = dpi(doc);
    let before = Expression::read(&layer.effects.items, dpi);
    let mut next = before.clone();
    change(&mut next);
    if next == before && layer.effects.enabled {
        return Ok(json!({"layer": id.0, "changed": false}));
    }
    let (gray, dot) = (gray_pattern(), dot_pattern(linear));
    s.edit(label, |doc, _| {
        crate::pattern_cmds::ensure_in_doc(doc, &gray);
        if next.tone.is_some() {
            crate::pattern_cmds::ensure_in_doc(doc, &dot);
        }
        let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        next.write(&mut l.effects.items, dpi, &gray, &dot);
        l.effects.enabled = true;
        Ok(())
    })?;
    Ok(json!({"layer": id.0, "changed": true}))
}

fn layer_color(s: &mut Session, p: &Value) -> Result<Value> {
    let color = color(COLOR, p, "color")?.map(|c| Color::rgb(c[0], c[1], c[2]));
    let on = flag(COLOR, p, "enabled")?;
    express(s, p, "Layer Color", |e| {
        let (was_on, was) = e.color.unwrap_or((false, Color::rgb(DEFAULT_COLOR[0], DEFAULT_COLOR[1], DEFAULT_COLOR[2])));
        // Turning off a colour that was never set changes nothing. Setting one shows it.
        if e.color.is_some() || color.is_some() || on != Some(false) {
            e.color = Some((on.unwrap_or(was_on || color.is_some()), color.unwrap_or(was)));
        }
    })
}

fn layer_tone(s: &mut Session, p: &Value) -> Result<Value> {
    let (on, lines, angle) = (flag(TONE, p, "enabled")?, number(TONE, p, "lines", 1.0, 1000.0)?, number(TONE, p, "angle", -360.0, 360.0)?);
    express(s, p, "Tone", |e| {
        let (was_on, l, a) = e.tone.unwrap_or((true, LINES, ANGLE));
        if e.tone.is_some() || lines.is_some() || angle.is_some() || on != Some(false) {
            e.tone = Some((on.unwrap_or(was_on), lines.unwrap_or(l), angle.unwrap_or(a)));
        }
    })
}

/// Border Effect › Edge: an outside stroke (white, 1 px until set).
fn border(s: &mut Session, p: &Value) -> Result<Value> {
    let color = color(BORDER, p, "color")?;
    let (on, width) = (flag(BORDER, p, "enabled")?, number(BORDER, p, "width", 0.0, 250.0)?);
    let id = layer_param(s, p)?;
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let layer = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let at = layer.effects.items.iter().position(is_border);
    if at.is_none() && on == Some(false) && color.is_none() && width.is_none() {
        return Ok(json!({"layer": id.0, "changed": false}));
    }
    s.edit("Border Effect", |doc, _| {
        let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        l.effects.enabled = true;
        if at.is_none() {
            l.effects.items.push(border_effect(1.0, [1.0; 3]));
        }
        if let Some(Effect::Stroke(st)) = l.effects.items.iter_mut().find(|e| is_border(e)) {
            if let Some(on) = on {
                st.common.enabled = on;
            }
            if let Some(w) = width {
                st.size = w as f32;
            }
            if let Some(c) = color {
                st.paint = FxPaint::Color(Color::rgb(c[0], c[1], c[2]));
            }
        }
        Ok(())
    })?;
    Ok(json!({"layer": id.0, "changed": true}))
}

fn is_border(e: &Effect) -> bool {
    matches!(e, Effect::Stroke(st) if st.position == StrokePosition::Outside && matches!(st.paint, FxPaint::Color(_)))
}

/// CLIP STUDIO's border effect as a Prism stroke.
pub(crate) fn border_effect(width: f32, color: [f32; 3]) -> Effect {
    Effect::Stroke(StrokeFx {
        common: FxCommon::new(BlendMode::Normal, 1.0),
        size: width,
        position: StrokePosition::Outside,
        paint: FxPaint::Color(Color::rgb(color[0], color[1], color[2])),
    })
}

pub fn specs() -> Vec<CommandSpec> {
    macro_rules! spec {
        ($id:expr, $label:expr, $params:expr, $run:expr) => {
            CommandSpec { id: $id, label: $label, menu: &[], shortcut: None, params: $params, enabled: has_layer, journal: true, run: $run }
        };
    }
    vec![
        spec!(
            COLOR,
            "Layer Color",
            r##"{"layer":id?,"color":"#rrggbb|[r,g,b]"?,"enabled":bool?} → {layer, changed} (CLIP STUDIO's Layer Color as a live layer style: the layer shows from `color` where it is black to white where it is white; setting a colour turns it on, enabled:false keeps the colour for later)"##,
            layer_color
        ),
        spec!(
            TONE,
            "Layer Tone",
            r##"{"layer":id?,"enabled":bool?=true,"lines":1..1000=60 (per inch),"angle":deg=45} → {layer, changed} (CLIP STUDIO's Tone effect as a live layer style: brightness becomes round halftone dots, in the Layer Color when one is on; omitted settings keep their value)"##,
            layer_tone
        ),
        spec!(
            BORDER,
            "Border Effect",
            r##"{"layer":id?,"enabled":bool?=true,"width":0..250 px=1,"color":"#rrggbb|[r,g,b]"="#ffffff"} → {layer, changed} (CLIP STUDIO's Border effect: the layer's outside Stroke style; omitted settings keep their value)"##,
            border
        ),
    ]
}

#[cfg(test)]
#[path = "csp_layer_cmds_tests.rs"]
mod tests;
