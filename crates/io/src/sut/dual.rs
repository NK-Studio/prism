//! Dual brush (`UseDualBrush` 1910, `DualBrushCompositeMode` and `Dual*` 50000–51141) onto
//! Prism's Dual Brush. Evidence and inferences: docs/sut-analysis.md › Blending modes, colour
//! jitter and dual brush.
use super::sqlite::Value;
use super::{Row, TipKeys, enabled, material, num, pixel_unit, pressure_effector, primary_tip, reference_paths, rotation, spacing_of, spray, tip, tip_order};
use prism_paint::csp_blend::{CspDualMode, csp_dual_mode};
use prism_paint::csp_ribbon::CspRibbon;
use prism_paint::{BrushSettings, CspThickness, CspTipColor, CspTipOrder, DualBrush, MAX_BRUSH_SIZE, TipShape};

/// Pixels the dual brush's tips may hold together.
const DUAL_TIP_PIXEL_BUDGET: usize = 4_000_000;

/// The second brush's tips, with their colours (`BrushSettings::csp_tip_colors`, `csp_tip_grays`).
struct DualTips {
    tip: TipShape,
    colors: Vec<Option<CspTipColor>>,
    grays: Vec<bool>,
}

/// Map the dual brush onto `b.dual_brush` (masking modes onto `mode`, adding modes onto
/// `csp_add`). The second brush has the first's settings under `Dual*` keys, so they map onto a
/// brush of its own (`csp_brush`) through the same readers. A mode Prism can't run, or tips that
/// can't be read, leave the dual brush off with a warning; the brush itself is kept.
pub(super) fn dual_brush(
    r: &Row,
    materials: &dyn Fn() -> Result<Vec<Row>, String>,
    ctl: &prism_raster::Interrupt,
    b: &mut BrushSettings,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    if !enabled(r, "UseDualBrush") {
        return Ok(());
    }
    let code = r.get("DualBrushCompositeMode").and_then(Value::number).unwrap_or(0.0);
    let (mode, csp_add) = match csp_dual_mode(code) {
        Some((_, CspDualMode::Mask(mode))) => (mode, None),
        // The second brush adds its opacity outside the first.
        Some((_, CspDualMode::Adds(add))) => (DualBrush::default().mode, Some(add)),
        None => {
            warnings.push(format!("SUT dual brush mode {code} is not supported; the dual brush is not applied"));
            return Ok(());
        }
    };
    let mut d = DualBrush { enabled: true, mode, csp_add, ..DualBrush::default() };
    let mut second = BrushSettings {
        flow: (num(r, "DualFlow", 100.0) / 100.0).clamp(0.0, 1.0),
        pressure_size: false,
        flip_x: enabled(r, "DualPatternReverseHorizontal"),
        flip_y: enabled(r, "DualPatternReverseVertical"),
        csp_anti_alias: r.get("DualAntiAlias").and_then(Value::number).map(|level| level.clamp(0.0, f64::from(prism_paint::CSP_ANTI_ALIAS_MAX)) as u8),
        csp_flow_by_spacing: enabled(r, "DualAdjustFlowByInterval"),
        csp_darken_tips: enabled(r, "DualBlendPatternByDarken"),
        ..Default::default()
    };
    let refs = match r.get("DualPatternImageArray") {
        None | Some(Value::Null) => None,
        Some(v) => v.blob(),
    };
    // "Apply RGB value" (1913): the second brush lays the colours of its tips too. Only an adding
    // second brush has pixels of its own to colour.
    d.csp_apply_rgb = enabled(r, "ChangeRGBByDual") && csp_add.is_some();
    let mut unsupported = Vec::new();
    match refs.filter(|_| enabled(r, "DualUsePatternImage")) {
        Some(refs) => match dual_tips(refs, materials, ctl, csp_add.is_some(), d.csp_apply_rgb, warnings) {
            Ok(Some(tips)) => {
                if matches!(tips.tip, TipShape::Sequence(_)) {
                    second.csp_tip_order = tip_order(r, &["DualPatternOrderType"], warnings).filter(|o| *o != CspTipOrder::Repeat);
                }
                d.tip = tips.tip;
                if d.csp_apply_rgb {
                    (second.csp_tip_colors, second.csp_tip_grays) = (tips.colors, tips.grays);
                } else if enabled(r, "ChangeRGBByDual") && !tips.colors.is_empty() {
                    unsupported.push("apply RGB value");
                }
            }
            // Every referenced tip is missing. An adding dual brush paints its own tips in the
            // brush colour, so a round stand-in would lay solid discs of `DualSize` (D/Kaminari:
            // 746 px) over the stroke: leave it off and keep the first brush.
            Ok(None) if csp_add.is_some() => return Ok(()),
            // A masking one only shapes the first brush: a round second tip keeps its texture.
            Ok(None) => d.hardness = (num(r, "DualHardness", 100.0) / 100.0).clamp(0.0, 1.0),
            Err(e) => {
                ctl.check().map_err(|e| e.to_string())?;
                warnings.push(format!("SUT dual brush tips could not be read ({e}); the dual brush is not applied"));
                return Ok(());
            }
        },
        None => d.hardness = (num(r, "DualHardness", 100.0) / 100.0).clamp(0.0, 1.0),
    }
    d.size = num(r, "DualSize", 20.0).clamp(0.5, MAX_BRUSH_SIZE);
    // Synchronized with the brush size: the stored sizes keep their ratio when the brush is resized.
    if enabled(r, "SyncDualBrushSize") && b.size > 0.0 {
        d.csp_size_ratio = Some(d.size / b.size);
    }
    d.spacing = spacing_of(r, TipKeys::DUAL, warnings);
    let thickness = (num(r, "DualThickness", 100.0) / 100.0).clamp(0.01, 10.0);
    let vertical = enabled(r, "DualVerticalThicknes");
    second.csp_tip_scale = Some(if vertical { [1.0, thickness] } else { [thickness, 1.0] });
    d.angle = -num(r, "DualRotation", 0.0);
    if r.get("DualRotationEffector").and_then(Value::integer).unwrap_or(1) & 1 == 0 {
        d.angle = 0.0;
    }
    // Pen input and random dynamics, as the first brush's.
    if let Some(dynamic) = pressure_effector(r, "DualSizeEffector", warnings) {
        second.shape_dynamics.enabled = true;
        second.shape_dynamics.size = dynamic;
    }
    if let Some(dynamic) = pressure_effector(r, "DualFlowEffector", warnings) {
        second.transfer.enabled = true;
        second.transfer.flow = dynamic;
    }
    second.csp_spacing_dynamic = pressure_effector(r, "DualIntervalEffector", warnings);
    second.csp_thickness_dynamic = pressure_effector(r, "DualThicknessEffector", warnings).map(|dynamic| CspThickness { dynamic, vertical });
    rotation(r, "Dual", &mut second, warnings);
    // As the brush's own ribbon: only with tip images and without spraying, the rotation snapped
    // to quarter turns. Its width is `DualSize`.
    let sprays = enabled(r, "DualUseSpray");
    let ribbon = enabled(r, "DualRibbon") && !sprays && !matches!(d.tip, TipShape::Round);
    d.csp_ribbon = ribbon.then(|| CspRibbon::from_rotation(f64::from(num(r, "DualRotation", 0.0))));
    if sprays {
        // The dual size is the spray area, and what a synchronized particle size follows.
        second.csp_spray = Some(spray(r, "Dual", d.size, warnings));
    }
    if !pixel_unit(r, "DualSizeUnit") {
        unsupported.push("size units");
    }
    if !matches!(r.get("DualTextureImage"), None | Some(Value::Null)) {
        unsupported.push("texture");
    }
    if enabled(r, "DualContinuousPlot") {
        unsupported.push("continuous spraying");
    }
    if !unsupported.is_empty() {
        warnings.push(format!("SUT dual brush settings are not supported and are ignored: {}", unsupported.join(", ")));
    }
    d.csp_brush = Some(Box::new(second));
    b.dual_brush = d;
    Ok(())
}

/// The dual brush's tips in file order. With `apply_rgb` a gray tip is read as the first brush's
/// (its gray blends the colours); without, its gray is transparency.
fn dual_tips(
    refs: &[u8],
    materials: &dyn Fn() -> Result<Vec<Row>, String>,
    ctl: &prism_raster::Interrupt,
    adds: bool,
    apply_rgb: bool,
    warnings: &mut Vec<String>,
) -> Result<Option<DualTips>, String> {
    let materials = materials()?;
    let ordered = available(refs, &materials, adds, warnings)?;
    if ordered.is_empty() {
        return Ok(None);
    }
    let each = (DUAL_TIP_PIXEL_BUDGET / ordered.len().max(1)).min(material::DEFAULT_MAX_PIXELS);
    let mut tips = Vec::with_capacity(ordered.len());
    let (mut colors, mut grays) = (Vec::new(), Vec::new());
    let mut pixels = 0usize;
    for mat in ordered {
        ctl.check().map_err(|e| e.to_string())?;
        let blob = mat.get("FileData").and_then(Value::blob).ok_or("SUT dual brush tip material is missing")?;
        let (t, color, gray) = if apply_rgb { primary_tip(blob, each, warnings)? } else { tip(blob, each, warnings).map(|(t, c)| (t, c, false))? };
        pixels = pixels.checked_add(t.data.len()).filter(|n| *n <= DUAL_TIP_PIXEL_BUDGET).ok_or("SUT dual brush tips exceed pixel budget")?;
        tips.push(t);
        grays.push(gray && color.is_some());
        colors.push(color);
    }
    if colors.iter().all(Option::is_none) {
        colors.clear();
    }
    if !grays.contains(&true) {
        grays.clear();
    }
    let tip = match (tips.pop(), tips.is_empty()) {
        (Some(only), true) => TipShape::Sampled(only),
        (Some(last), false) => {
            tips.push(last);
            TipShape::Sequence(tips)
        }
        (None, _) => return Ok(None),
    };
    Ok(Some(DualTips { tip, colors, grays }))
}

/// The referenced dual tips that are present, in file order. A download cache can lack some
/// tip materials; the dual brush then runs with the tips it has (a warning names how many are
/// missing) instead of being switched off. With none present a masking dual brush uses a round
/// tip and an adding one (`adds`) is left off. Unreadable references and ambiguous paths still fail.
fn available<'a>(refs: &[u8], materials: &'a [Row], adds: bool, warnings: &mut Vec<String>) -> Result<Vec<&'a Row>, String> {
    let paths = reference_paths(refs, "dual brush tips")?;
    let mut found = Vec::with_capacity(paths.len());
    for path in &paths {
        let mut matches = materials.iter().filter(|m| m.get("OriginalPath").and_then(Value::text) == Some(path.as_str()));
        match (matches.next(), matches.next()) {
            (Some(_), Some(_)) => return Err("referenced SUT dual brush tips have ambiguous material paths".into()),
            (Some(m), None) => found.push(m),
            (None, _) => {}
        }
    }
    let missing = paths.len() - found.len();
    if missing > 0 {
        warnings.push(format!(
            "{missing} of {} referenced SUT dual brush tips are missing; {}",
            paths.len(),
            match (found.is_empty(), adds) {
                (false, _) => "the dual brush uses the remaining tips",
                (true, false) => "the dual brush uses a round tip",
                // A round stand-in would paint solid discs over the stroke.
                (true, true) => "the adding dual brush is not applied",
            }
        ));
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
