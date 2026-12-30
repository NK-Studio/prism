//! Brush-engine tests: tips, spacing, dynamics, masks, smoothing, determinism, formats.

#[test]
fn csp_correction_ignores_photoshop_smoothing_and_preserves_it_for_switching_back() {
    let points: Vec<_> = (0..60)
        .map(|i| StrokePoint { x: 10.0 + f64::from(i) * 2.0, y: 20.0 + (f64::from(i) * 0.7).sin() * 6.0, time: f64::from(i) * 8.0, ..Default::default() })
        .collect();
    for level in [0, 12] {
        let csp = BrushSettings {
            csp_correction: true,
            csp_stabilizer: (level > 0).then_some(crate::CspStabilizer { level, ..Default::default() }),
            size: 6.0,
            ..brush()
        };
        let reference = dabs(&Stroke { brush: csp.clone(), points: points.clone() });
        for amount in [0.0, 0.1, 1.0] {
            let photoshop = BrushSettings { smoothing: Smoothing { amount, ..Default::default() }, ..brush() };
            let selected = csp.clone().picked_over(&photoshop);
            assert_eq!(dabs(&Stroke { brush: selected.clone(), points: points.clone() }), reference);
            let mut live = StrokeRenderer::new(&selected, None, 1.0).record_dabs();
            for chunk in points.chunks(7) {
                live.push(chunk);
            }
            live.finish();
            assert_eq!(live.dabs(), reference.as_slice());
            assert_eq!(photoshop.clone().picked_over(&selected).smoothing, photoshop.smoothing);
            let restored: BrushSettings = serde_json::from_value(serde_json::to_value(&selected).unwrap()).unwrap();
            assert!(restored.csp_correction);
            assert_eq!(dabs(&Stroke { brush: restored, points: points.clone() }), reference);
        }
    }
    assert!(!serde_json::from_str::<BrushSettings>("{}").unwrap().csp_correction);
}

use prism_color::{BlendMode, ColorMode, PixelFormat, SampleType};
use prism_geom::{Point, Rect};
use prism_raster::Surface;

use crate::brush::*;
use crate::dynamics::{Smoother, smooth_points};
use crate::render::{BrushContext, StrokeRenderer, mask_combine, render_stroke};
use crate::tile::GrayTile;
use crate::{Dab, PressureCurve, Stroke, StrokePoint, dabs};

#[test]
fn live_preview_clones_share_immutable_brush_pixels() {
    use std::sync::Arc;
    let mut source = BrushSettings { tip: TipShape::Sampled(GrayTile::from_fn(128, 128, |_, _| 1.0)), ..brush() };
    let context = BrushContext::new(&source);
    let builder = crate::dynamics::DabBuilder::new(&source);
    let dual = crate::dynamics::DualBuilder::new(&source);
    assert!(Arc::ptr_eq(&context.brush, &context.clone().brush));
    assert!(Arc::ptr_eq(&builder.brush, &builder.clone().brush));
    assert!(Arc::ptr_eq(&dual.brush, &dual.clone().brush));
    // Later tool edits cannot modify the immutable snapshot used by the live stroke.
    source.size = 123.0;
    if let TipShape::Sampled(tip) = &mut source.tip {
        tip.data.fill(0);
    }
    assert_ne!(context.brush.size, source.size);
    assert_eq!(context.brush.tip, builder.brush.tip);
    assert_ne!(context.brush.tip, source.tip);
}

#[test]
fn csp_fixed_sub_color_is_seed_independent_and_survives_serialization() {
    let mut b = BrushSettings { color: [1.0, 0.0, 0.0, 1.0], background: [0.0, 0.0, 1.0, 1.0], csp_sub_color: Some(0.25), ..brush() };
    let pts = vec![StrokePoint::new(10.0, 10.0, 1.0), StrokePoint::new(60.0, 10.0, 1.0)];
    for seed in [0, 7, 99] {
        b.seed = seed;
        let restored = serde_json::from_value(serde_json::to_value(&b).unwrap()).unwrap();
        let out = dabs(&Stroke { brush: restored, points: pts.clone() });
        assert!(!out.is_empty());
        for dab in out {
            assert_eq!(dab.color, [0.75, 0.0, 0.25, 1.0]);
        }
    }
    b.csp_sub_color = None;
    assert!(dabs(&Stroke { brush: b, points: pts }).iter().all(|d| d.color == [1.0, 0.0, 0.0, 1.0]));
}

#[test]
fn csp_sub_color_follows_pen_pressure() {
    let pressure = Dynamic { minimum: 0.2, ..Dynamic::controlled(Control::PenPressure) };
    let b = BrushSettings {
        color: [1.0, 0.0, 0.0, 1.0],
        background: [0.0, 0.0, 1.0, 1.0],
        csp_sub_color: Some(0.5),
        csp_sub_color_dynamic: Some(pressure),
        ..brush()
    };
    let restored: BrushSettings = serde_json::from_value(serde_json::to_value(&b).unwrap()).unwrap();
    assert_eq!(restored, b);
    // The blend is 0.5 × (0.2 + 0.8 × pressure): 0.1 at no pressure, 0.5 at full pressure.
    for (p, t) in [(0.0, 0.1), (0.5, 0.3), (1.0, 0.5)] {
        let out = dabs_of(&restored, &[StrokePoint::new(10.0, 10.0, p), StrokePoint::new(30.0, 10.0, p)]);
        assert!(!out.is_empty());
        for dab in out {
            for (actual, expected) in dab.color.iter().zip([1.0 - t, 0.0, t, 1.0]) {
                assert!((actual - expected).abs() < 1e-5, "pressure {p}: {:?}", dab.color);
            }
        }
    }
    // A rising stroke moves from the main colour towards the sub colour.
    let out = dabs_of(&b, &[StrokePoint::new(10.0, 10.0, 0.0), StrokePoint::new(60.0, 10.0, 1.0)]);
    let blue: Vec<f32> = out.iter().map(|d| d.color[2]).collect();
    assert!(blue.windows(2).all(|w| w[1] >= w[0] - 1e-6) && blue.last() > blue.first(), "{blue:?}");
}

#[test]
fn csp_speed_scales_by_on_screen_speed() {
    use crate::brush::CspSpeed;
    let falling = PressureCurve::new(vec![[0.0, 1.0], [1.0, 0.0]]).unwrap();
    let v = CspSpeed { minimum: 0.6, curve: Some(falling) };
    let full = crate::brush::CSP_SPEED_FULL;
    for (speed, expected) in [(0.0, 1.0), (0.2 * full, 0.92), (0.5 * full, 0.8), (full, 0.6), (50.0, 0.6), (-3.0, 1.0)] {
        assert!((v.multiplier(speed) - expected).abs() < 1e-6, "{speed}: {}", v.multiplier(speed));
    }
    // Hostile values stay within 0..1.
    for speed in [f32::NAN, f32::INFINITY] {
        assert!((v.multiplier(speed) - 1.0).abs() < 1e-6);
    }
    let hostile = CspSpeed { minimum: f32::NAN, curve: None };
    assert!((0.0..=1.0).contains(&hostile.multiplier(3.0)));
    // A stroke: the dab diameter shrinks with the on-screen speed (document speed × zoom).
    let mut b = BrushSettings { size: 20.0, spacing: 0.25, ..brush() };
    b.shape_dynamics.enabled = true;
    b.shape_dynamics.size.csp_speed = Some(v);
    let diameter = |doc_px_per_ms: f64, zoom: f32| {
        let pts: Vec<_> =
            (0..40).map(|i| StrokePoint { time: f64::from(i) * 8.0, ..StrokePoint::new(10.0 + f64::from(i) * 8.0 * doc_px_per_ms, 50.0, 1.0) }).collect();
        let mut g = crate::dynamics::DabGenerator::new(&b, zoom);
        let (mut dabs, mut dual) = (Vec::new(), Vec::new());
        g.push(&pts, &mut dabs, &mut dual);
        g.finish(&mut dabs, &mut dual);
        dabs.get(dabs.len() / 2).map(|d| 2.0 * d.radius).unwrap()
    };
    assert!((diameter(0.0, 1.0) - 20.0).abs() < 0.1, "{}", diameter(0.0, 1.0));
    let half = f64::from(full) / 2.0;
    assert!((diameter(half, 1.0) - 16.0).abs() < 0.1, "{}", diameter(half, 1.0));
    assert!((diameter(half, 2.0) - 12.0).abs() < 0.1, "twice the zoom, twice the on-screen speed: {}", diameter(half, 2.0));
}

/// CLIP STUDIO's velocity input at an input point is the mean speed of the two segments before
/// it, and steps between points interpolate it (measured with 밀리펜, docs/sut-analysis.md ›
/// Effector velocity input).
#[test]
fn stabilized_velocity_holds_its_width_through_the_pen_up_catch_up() {
    // Velocity alone on the size, stabilization 15: CLIP STUDIO keeps one width from the lift
    // to the end of the line (docs/sut-analysis.md › Effector velocity input › Stabilized
    // velocity).
    let mut b = BrushSettings { size: 10.0, spacing: 0.1, csp_correction: true, ..brush() };
    b.csp_stabilizer = Some(crate::CspStabilizer { level: 15, ..Default::default() });
    b.shape_dynamics.enabled = true;
    b.shape_dynamics.size.csp_speed = Some(CspSpeed { minimum: 0.6, curve: Some(PressureCurve::new(vec![[0.0, 1.0], [1.0, 0.0]]).unwrap()) });
    let mut x = 0.0;
    let pts: Vec<_> = (0..70)
        .map(|i| {
            if i > 0 {
                x += if i <= 60 { 4.0 } else { 64.0 };
            }
            StrokePoint { time: f64::from(i) * 8.0, ..StrokePoint::new(x, 50.0, 1.0) }
        })
        .collect();
    let mut g = crate::dynamics::DabGenerator::new(&b, 1.0);
    let (mut live, mut dual) = (Vec::new(), Vec::new());
    g.push(&pts, &mut live, &mut dual);
    let lifted = live.last().unwrap().radius;
    let mut tail = Vec::new();
    g.finish(&mut tail, &mut dual);
    assert!(tail.len() > 10, "the catch-up lays dabs: {}", tail.len());
    assert!(tail.iter().all(|d| (d.radius - lifted).abs() < 0.05), "{lifted} then {:?}", tail.iter().map(|d| d.radius).collect::<Vec<_>>());
    assert!(lifted < 4.6, "thinned by the input before the lift: {lifted}");
}

#[test]
fn reads_speed_finds_a_velocity_input_on_any_dynamic() {
    let speed = Some(CspSpeed { minimum: 0.5, curve: None });
    let mut b = BrushSettings::default();
    assert!(!b.reads_speed());
    b.transfer.flow.csp_speed = speed.clone();
    assert!(b.reads_speed());
    let b = BrushSettings {
        csp_thickness_dynamic: Some(crate::CspThickness { dynamic: Dynamic { csp_speed: speed, ..Dynamic::default() }, vertical: false }),
        ..Default::default()
    };
    assert!(b.reads_speed());
}

#[test]
fn csp_speed_is_averaged_over_two_segments_and_interpolated() {
    use crate::dynamics::{PathWalker, StepInput};
    let mut walker = PathWalker::new(None).with_zoom(1.0);
    let mut seen: Vec<(f64, f32)> = Vec::new();
    let mut out = |s: StepInput| {
        seen.push((s.point.x, s.speed));
        16.0
    };
    // 0.5 px/ms for four 8 ms samples, then 8 px/ms.
    let mut x = 0.0;
    for i in 0..=4 {
        walker.push(StrokePoint { time: f64::from(i) * 8.0, ..StrokePoint::new(x, 0.0, 1.0) }, &mut out);
        x += 4.0;
    }
    x -= 4.0;
    for i in 5..=7 {
        x += 64.0;
        walker.push(StrokePoint { time: f64::from(i) * 8.0, ..StrokePoint::new(x, 0.0, 1.0) }, &mut out);
    }
    let at = |x: f64| seen.iter().find(|(px, _)| (px - x).abs() < 1e-6).map(|(_, v)| *v).unwrap();
    // Stroke start: nothing before the first segment counts as rest.
    assert!((at(0.0) - 0.0).abs() < 1e-6);
    assert!((at(16.0) - 0.5).abs() < 1e-6, "{seen:?}");
    // The first fast point averages the slow segment with the fast one; the next reaches 8.
    assert!((at(80.0) - 4.25).abs() < 1e-6, "{seen:?}");
    assert!((at(144.0) - 8.0).abs() < 1e-6, "{seen:?}");
    // Halfway along the first fast segment: halfway between the two ends.
    assert!((at(48.0) - (0.5 + 4.25) / 2.0).abs() < 1e-6, "{seen:?}");
}

#[test]
fn csp_speed_is_distance_over_time_with_an_8_ms_rest_before_the_stroke() {
    use crate::dynamics::{PathWalker, StepInput};
    // The velocity input of the step laid at `x` (steps every 4 px).
    let speed_at = |pts: &[(f64, f64)], x: f64| {
        let mut walker = PathWalker::new(None).with_zoom(1.0);
        let mut seen: Vec<(f64, f32)> = Vec::new();
        for &(px, time) in pts {
            walker.push(StrokePoint { time, ..StrokePoint::new(px, 0.0, 1.0) }, &mut |s: StepInput| {
                seen.push((s.point.x, s.speed));
                4.0
            });
        }
        seen.iter().find(|(px, _)| (*px - x).abs() < 1e-6).map(|(_, s)| *s).unwrap()
    };
    // 128 px in 16 ms from rest: 128 / (16 + 8) at the first point, then 8 px/ms.
    let fast = [(0.0, 0.0), (128.0, 16.0), (256.0, 32.0)];
    assert!((speed_at(&fast, 128.0) - 128.0 / 24.0).abs() < 1e-4);
    assert!((speed_at(&fast, 256.0) - 8.0).abs() < 1e-4);
    // A pen resting 16 ms first: its samples are segments at speed 0.
    let rested = [(0.0, 0.0), (0.0, 8.0), (0.0, 16.0), (64.0, 24.0), (128.0, 32.0)];
    assert!((speed_at(&rested, 64.0) - 4.0).abs() < 1e-4);
    assert!((speed_at(&rested, 128.0) - 8.0).abs() < 1e-4);
    // Unequal intervals: distance over time, not the mean of the two speeds (0.5 and 8 px/ms).
    let uneven = [(0.0, 0.0), (4.0, 8.0), (8.0, 16.0), (136.0, 32.0)];
    assert!((speed_at(&uneven, 136.0) - 132.0 / 24.0).abs() < 1e-4);
}

#[test]
fn csp_spacing_follows_pen_pressure() {
    // Spacing 10 % at full pressure, down to 40 % of it with no pressure (Chainmail 2-C).
    let b =
        BrushSettings { size: 20.0, spacing: 0.1, csp_spacing_dynamic: Some(Dynamic { minimum: 0.4, ..Dynamic::controlled(Control::PenPressure) }), ..brush() };
    let count = |p: f32| dabs_of(&b, &[StrokePoint::new(0.0, 10.0, p), StrokePoint::new(400.0, 10.0, p)]).len() as f32;
    let (full, light) = (count(1.0), count(0.3));
    // 400 px at 2 px a dab, and at 2 × (0.4 + 0.6 × 0.3) = 1.16 px.
    assert!((full - 201.0).abs() <= 2.0, "{full}");
    assert!((light / full - 1.0 / 0.58).abs() < 0.05, "{light} / {full}");
    // Hostile minimums and pressures keep a positive step.
    let hostile = BrushSettings { csp_spacing_dynamic: Some(Dynamic { minimum: f32::NAN, ..Dynamic::controlled(Control::PenPressure) }), ..b };
    let n = dabs_of(&hostile, &[StrokePoint::new(0.0, 10.0, f32::NAN), StrokePoint::new(40.0, 10.0, -3.0)]).len();
    assert!(n > 0 && n < 10_000, "{n}");
}

#[test]
fn csp_thickness_follows_pen_pressure_on_its_axis() {
    let solid = TipShape::Sampled(GrayTile::from_fn(40, 40, |_, _| 1.0));
    let width_height = |vertical: bool, p: f32| {
        let b = BrushSettings {
            size: 40.0,
            tip: solid.clone(),
            csp_tip_scale: Some([1.0, 1.0]),
            csp_thickness_dynamic: Some(crate::CspThickness { dynamic: Dynamic::controlled(Control::PenPressure), vertical }),
            ..brush()
        };
        let mut s = Surface::new(PixelFormat::RGBA32F);
        render_stroke(&mut s, &b, &[StrokePoint::new(50.0, 50.0, p)], None, false, 1.0);
        let inked = |x: i32, y: i32| s.rgba(x, y)[3] > 0.5;
        ((0..100).filter(|x| inked(*x, 50)).count(), (0..100).filter(|y| inked(50, *y)).count())
    };
    let (w, h) = width_height(false, 1.0);
    assert!((38..=42).contains(&w) && (38..=42).contains(&h), "{w}×{h}");
    // A quarter of the pressure: a quarter of the width, the height unchanged; and the reverse.
    let (w, h) = width_height(false, 0.25);
    assert!((9..=11).contains(&w) && (38..=42).contains(&h), "{w}×{h}");
    let (w, h) = width_height(true, 0.25);
    assert!((38..=42).contains(&w) && (9..=11).contains(&h), "{w}×{h}");
}

#[test]
fn csp_fixed_sub_color_renders_at_every_depth() {
    let b = BrushSettings { size: 10.0, color: [1.0, 0.0, 0.0, 1.0], background: [0.0, 0.0, 1.0, 1.0], csp_sub_color: Some(0.25), ..brush() };
    for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
        let mut surface = Surface::new(PixelFormat::new(ColorMode::Rgb, sample, true));
        render_stroke(&mut surface, &b, &[StrokePoint::new(20.0, 20.0, 1.0)], None, false, 1.0);
        let actual = surface.rgba(20, 20);
        for (actual, expected) in actual.iter().zip([0.75, 0.0, 0.25, 1.0]) {
            assert!((actual - expected).abs() < 0.005, "{sample:?}: {actual} vs {expected}");
        }
    }
}

fn brush() -> BrushSettings {
    BrushSettings { pressure_size: false, spacing: 0.25, ..Default::default() }
}

fn line(x0: f64, x1: f64, y: f64) -> Vec<StrokePoint> {
    vec![StrokePoint::new(x0, y, 1.0), StrokePoint::new(x1, y, 1.0)]
}

fn dabs_of(b: &BrushSettings, pts: &[StrokePoint]) -> Vec<Dab> {
    dabs(&Stroke { brush: b.clone(), points: pts.to_vec() })
}

#[test]
fn csp_emphasize_density_adds_contrast_only_at_render_time() {
    let mut t = Texture { contrast: 0.2, ..Default::default() };
    assert_eq!(t.effective_contrast(), 0.2);
    t.csp_emphasize = true;
    assert_eq!(t.effective_contrast(), 0.7);
    assert_eq!(t.contrast, 0.2, "the stored contrast stays editable");
    for c in [f32::NAN, f32::INFINITY, 5.0, -9.0] {
        t.contrast = c;
        assert!((-1.0..=2.0).contains(&t.effective_contrast()), "{c}");
    }
}

#[test]
fn csp_density_by_gap_keeps_the_stroke_density_across_spacings() {
    // The density a stroke builds up to where `1 / spacing` dabs overlap.
    let built = |spacing: f32, on: bool| {
        let b = BrushSettings { size: 20.0, flow: 0.5, spacing, pressure_size: false, csp_flow_by_spacing: on, ..brush() };
        let d = dabs_of(&b, &line(10.0, 200.0, 10.0));
        let alpha = d.first().map_or(0.0, |d| d.alpha);
        assert!(d.iter().all(|d| (d.alpha - alpha).abs() < 1e-6));
        1.0 - (1.0 - alpha).powf(1.0 / spacing)
    };
    for spacing in [0.05, 0.1, 0.25, 0.5] {
        // The brush density is quantized to 8-bit levels before it is used.
        assert!((built(spacing, true) - 0.5).abs() < 5e-3, "{spacing}: {}", built(spacing, true));
        assert!(built(spacing, false) > 0.7, "{spacing}: without the option the overlap builds up");
    }
    // A gap of the diameter or more, and hostile values, leave finite densities.
    let wide = BrushSettings { flow: 0.5, spacing: 1.5, csp_flow_by_spacing: true, ..brush() };
    assert!(dabs_of(&wide, &line(10.0, 200.0, 10.0)).iter().all(|d| (d.alpha - 0.5).abs() < 5e-3));
    for (flow, spacing) in [(f32::NAN, 0.1), (0.5, f32::NAN), (f32::INFINITY, 0.0), (-2.0, -1.0)] {
        let b = BrushSettings { flow, spacing, csp_flow_by_spacing: true, ..brush() };
        assert!(dabs_of(&b, &line(10.0, 60.0, 10.0)).iter().all(|d| d.alpha.is_finite() && (0.0..=1.0).contains(&d.alpha)), "{flow} {spacing}");
    }
}

#[test]
fn csp_darken_tips_never_lighten_the_stroke_colour() {
    use crate::render::CoverageMap;
    let rect = Rect::new(0, 0, 1, 1);
    let lay = |darken: bool, second: f32| {
        let mut m = CoverageMap::new(3);
        m.darken = darken;
        m.accumulate(rect, &[1.0], 1.0, false, Some(&[0.2, 0.8, 0.5]));
        m.accumulate(rect, &[second], 1.0, false, Some(&[0.6, 0.3, 0.5]));
        (m.get(0, 0), m.color_at(0, 0).map(<[f32]>::to_vec).unwrap())
    };
    // Normal: a full pixel keeps the first dab's colour.
    assert_eq!(lay(false, 1.0), (1.0, vec![0.2, 0.8, 0.5]));
    // Darken: each channel takes the darker value; a half dab moves half way, only downwards.
    let (c, col) = lay(true, 1.0);
    assert!(c == 1.0 && (col[0] - 0.2).abs() < 1e-6 && (col[1] - 0.3).abs() < 1e-6 && (col[2] - 0.5).abs() < 1e-6, "{col:?}");
    let (_, col) = lay(true, 0.5);
    assert!((col[0] - 0.2).abs() < 1e-6 && (col[1] - 0.55).abs() < 1e-6, "{col:?}");
    // Hostile values stay finite.
    let mut m = CoverageMap::new(3);
    m.darken = true;
    m.accumulate(rect, &[1e-30], 1.0, false, Some(&[0.5, 0.5, 0.5]));
    m.accumulate(rect, &[f32::NAN], f32::INFINITY, false, Some(&[f32::NAN, -1.0, 9.0]));
    m.accumulate(rect, &[1.0], 1.0, false, Some(&[0.1, 0.1, 0.1]));
    assert!(m.get(0, 0).is_finite());
}

#[test]
fn csp_at_least_1px_lays_sub_pixel_dabs_as_full_1px_dabs() {
    let tiny = BrushSettings { size: 0.5, ..brush() };
    let faded = dabs_of(&tiny, &line(10.0, 20.0, 10.0));
    assert!(!faded.is_empty() && faded.iter().all(|d| d.radius == 0.5 && (d.alpha - 0.25).abs() < 1e-6), "area-faded without the flag");
    let floored = dabs_of(&BrushSettings { csp_at_least_1px: true, ..tiny.clone() }, &line(10.0, 20.0, 10.0));
    assert!(floored.iter().all(|d| d.radius == 0.5 && (d.alpha - 1.0).abs() < 1e-6), "full ink with the flag");
    // Dabs never step closer than MIN_DAB_STEP (1 px), so the count is unchanged.
    assert_eq!(floored.len(), faded.len());
    // Brushes of 1 px and more are unchanged; hostile sizes stay finite.
    let big = BrushSettings { size: 8.0, ..brush() };
    assert_eq!(dabs_of(&big, &line(10.0, 20.0, 10.0)), dabs_of(&BrushSettings { csp_at_least_1px: true, ..big.clone() }, &line(10.0, 20.0, 10.0)));
    for size in [f32::NAN, f32::INFINITY, -3.0, 0.0] {
        let d = dabs_of(&BrushSettings { size, csp_at_least_1px: true, ..brush() }, &line(10.0, 20.0, 10.0));
        assert!(d.iter().all(|d| d.radius.is_finite() && d.alpha.is_finite()), "{size}");
    }
}

#[test]
fn csp_spray_separates_area_particle_size_count_and_orientation() {
    let b = BrushSettings {
        size: 30.0,
        angle: 70.0,
        csp_spray: Some(crate::CspSpray { size: 2.0, count: 8, bias: -1.0, angle: 15.0, ..Default::default() }),
        ..brush()
    };
    let points = [StrokePoint::new(40.0, 50.0, 1.0)];
    let d = dabs_of(&b, &points);
    assert_eq!(d.len(), 8);
    for dab in &d {
        assert!(((dab.center.x - 40.0).hypot(dab.center.y - 50.0) - 15.0).abs() < 1e-5);
        assert_eq!(dab.radius, 1.0);
        assert!((dab.angle.to_degrees() - 15.0).abs() < 1e-5);
    }
    let mut wider = b.clone();
    wider.size = 60.0;
    let wide = dabs_of(&wider, &points);
    for (a, b) in d.iter().zip(wide) {
        assert_eq!(a.radius, b.radius);
        assert!(((a.center.x - 40.0) * 2.0 - (b.center.x - 40.0)).abs() < 1e-5);
    }
    let encoded = serde_json::to_vec(&b).unwrap();
    assert_eq!(serde_json::from_slice::<BrushSettings>(&encoded).unwrap(), b);
    assert!(serde_json::from_str::<BrushSettings>("{}").unwrap().csp_spray.is_none());
}

#[test]
fn csp_spray_particle_angle_inputs_turn_particles_not_the_area() {
    use crate::csp_spray::CspParticleAngle as Input;
    let deg = |a: f32| a.to_degrees().rem_euclid(360.0);
    let near = |a: f32, b: f32| ((a - b).rem_euclid(360.0) + 1e-3).rem_euclid(360.0) < 2e-3;
    let with = |input: Input, jitter: f32| BrushSettings {
        size: 30.0,
        angle: 70.0,
        csp_spray: Some(crate::CspSpray { size: 2.0, count: 8, bias: -1.0, angle: 15.0, angle_input: input, angle_jitter: jitter, ..Default::default() }),
        ..brush()
    };
    let dot = [StrokePoint::new(40.0, 50.0, 1.0)];
    // Fixed keeps the base particle angle (the area's 70° doesn't leak in).
    assert!(dabs_of(&with(Input::Fixed, 0.0), &dot).iter().all(|d| near(deg(d.angle), 15.0)));
    // The whole spray's direction adds the area angle.
    assert!(dabs_of(&with(Input::Spray, 0.0), &dot).iter().all(|d| near(deg(d.angle), 85.0)));
    // Toward the centre: each particle points along its own offset (CCW degrees, y down).
    let toward = dabs_of(&with(Input::TowardCenter, 0.0), &dot);
    for d in &toward {
        let radial = (-(d.center.y - 50.0)).atan2(d.center.x - 40.0).to_degrees() as f32;
        assert!(near(deg(d.angle), (radial + 15.0).rem_euclid(360.0)), "{} vs {}", deg(d.angle), radial);
    }
    assert!(toward.iter().any(|d| !near(deg(d.angle), deg(toward[0].angle))), "particles around the circle face different ways");
    // The line direction: a vertical stroke turns particles a quarter from a horizontal one.
    let across = dabs_of(&with(Input::Direction, 0.0), &line(0.0, 40.0, 50.0));
    let down = dabs_of(&with(Input::Direction, 0.0), &[StrokePoint::new(40.0, 0.0, 1.0), StrokePoint::new(40.0, 40.0, 1.0)]);
    let (a, b) = (deg(across.last().unwrap().angle), deg(down.last().unwrap().angle));
    assert!(near((a - b).abs(), 90.0) || near((a - b).abs(), 270.0), "{a} {b}");
    // Random turn: spread within ±jitter·180°, replayable.
    let random = dabs_of(&with(Input::Fixed, 0.5), &dot);
    assert_eq!(random, dabs_of(&with(Input::Fixed, 0.5), &dot));
    for d in &random {
        let off = (deg(d.angle) - 15.0 + 180.0).rem_euclid(360.0) - 180.0;
        assert!(off.abs() <= 90.0 + 1e-3, "{off}");
    }
    assert!(random.iter().any(|d| !near(deg(d.angle), 15.0)));
    // Positions don't change with the angle input (the same random streams place particles).
    for (a, b) in dabs_of(&with(Input::Fixed, 0.0), &dot).iter().zip(&toward) {
        assert_eq!(a.center, b.center);
    }
    // Hostile jitter stays finite; JSON round-trips the input.
    let mut hostile = with(Input::TowardCenter, f32::NAN);
    assert!(dabs_of(&hostile, &dot).iter().all(|d| d.angle.is_finite()));
    hostile.csp_spray.as_mut().unwrap().angle_jitter = 0.25;
    assert_eq!(serde_json::from_value::<BrushSettings>(serde_json::to_value(&hostile).unwrap()).unwrap(), hostile);
}

#[test]
fn csp_spray_chunking_pressure_and_work_limits() {
    let curve = PressureCurve::new(vec![[0.0, 0.0], [1.0, 0.5]]).unwrap();
    let dynamic = Dynamic { control: Control::PenPressure, pressure_curve: Some(curve), ..Default::default() };
    let b = BrushSettings {
        csp_spray: Some(crate::CspSpray { count: 8, size: 4.0, size_dynamic: dynamic.clone(), count_dynamic: dynamic, ..Default::default() }),
        ..brush()
    };
    let points = line(0.0, 20.0, 10.0);
    let whole = dabs_of(&b, &points);
    let mut genr = crate::dynamics::DabGenerator::new(&b, 1.0);
    let (mut chunked, mut dual) = (Vec::new(), Vec::new());
    for point in &points {
        genr.push(&[*point], &mut chunked, &mut dual);
    }
    genr.finish(&mut chunked, &mut dual);
    assert_eq!(whole, chunked);
    assert_eq!(dabs_of(&b, &points[..1]).len(), 4);
    assert!(whole.iter().all(|dab| dab.radius == 1.0));
    let mut hostile = b;
    let spray = hostile.csp_spray.as_mut().unwrap();
    spray.count = u32::MAX;
    spray.size = f32::INFINITY;
    spray.bias = f32::NAN;
    spray.angle = f32::INFINITY;
    let d = dabs_of(&hostile, &points[..1]);
    assert!(d.len() <= crate::csp_spray::MAX_PARTICLES as usize);
    assert!(d.iter().all(|d| d.center.x.is_finite() && d.center.y.is_finite() && d.angle.is_finite()));
}

fn raster(b: &BrushSettings, d: &Dab) -> (Rect, Vec<f32>) {
    let ctx = BrushContext::new(b);
    let r = ctx.dab_rect(d, false);
    let mut v = Vec::new();
    ctx.rasterize(d, false, r, &mut v);
    (r, v)
}

/// A rasterized dab's value at a pixel; nothing outside its rectangle.
fn at(r: &(Rect, Vec<f32>), x: i32, y: i32) -> f32 {
    if !r.0.contains(x, y) {
        return 0.0;
    }
    r.1[((y - r.0.y0) * r.0.width() as i32 + (x - r.0.x0)) as usize]
}

fn paint(b: &BrushSettings, pts: &[StrokePoint], w: i32, h: i32) -> Surface {
    let mut s = Surface::new(PixelFormat::RGBA32F);
    let _ = w + h;
    render_stroke(&mut s, b, pts, None, false, 1.0);
    s
}

fn alpha_sum(s: &Surface, r: Rect) -> f32 {
    let mut t = 0.0;
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            t += s.rgba(x, y)[3];
        }
    }
    t
}

// ---------- tips ----------

#[test]
fn round_tip_roundness_and_angle() {
    let b = brush();
    let mut d = Dab::round(Point::new(50.0, 50.0), 20.0, 1.0);
    d.roundness = 0.25;
    let r = raster(&b, &d);
    // Wide along x, thin along y.
    assert!(at(&r, 50 + 15, 50) > 0.99);
    assert!(at(&r, 50, 50 + 8) < 0.01);
    assert!(at(&r, 50, 50 + 3) > 0.99);
    // Rotated 90° counter-clockwise: now tall.
    d.angle = std::f32::consts::FRAC_PI_2;
    let r = raster(&b, &d);
    assert!(at(&r, 50, 50 - 15) > 0.99);
    assert!(at(&r, 50 + 8, 50) < 0.01);
    // 45°: the long axis runs up-right (y-down image space: x+, y−).
    d.angle = std::f32::consts::FRAC_PI_4;
    let r = raster(&b, &d);
    assert!(at(&r, 60, 40) > 0.99, "{}", at(&r, 60, 40));
    assert!(at(&r, 60, 60) < 0.01);
}

#[test]
fn hardness_profile_is_monotonic() {
    for h in [0.0f32, 0.5, 1.0] {
        let b = BrushSettings { hardness: h, ..brush() };
        let r = raster(&b, &Dab::round(Point::new(50.0, 50.0), 20.0, 1.0));
        let prof: Vec<f32> = (0..36).map(|i| at(&r, 50 + i, 50)).collect();
        assert!(prof.windows(2).all(|w| w[1] <= w[0] + 1e-6), "h={h} {prof:?}");
        assert!(prof[0] > 0.99);
        // Like Photoshop's, a soft tip's tail paints past the radius (20 px), and every tip stops
        // before 1.7 radii.
        assert_eq!(prof[21] > 0.03, h < 1.0, "h={h} {prof:?}");
        assert_eq!(prof[35], 0.0);
        let mid = at(&r, 60, 50);
        if h == 1.0 {
            assert!(mid > 0.99);
        } else if h == 0.0 {
            assert!(mid > 0.2 && mid < 0.8, "{mid}");
        }
    }
}

#[test]
fn hard_edge_is_sharp() {
    // A hardness of 1 is a steep rim: fully opaque inside the nominal radius, empty just past
    // it, with only the anti-aliasing band in between.
    let b = BrushSettings { hardness: 1.0, ..brush() };
    let r = raster(&b, &Dab::round(Point::new(50.0, 50.0), 20.0, 1.0));
    let prof: Vec<f32> = (0..23).map(|i| at(&r, 50 + i, 50)).collect();
    let band = prof.iter().filter(|&&a| (0.01..0.99).contains(&a)).count();
    assert!(band <= 3, "hardness 1 rim is {band} px wide: {prof:?}");
    assert!(prof[17] > 0.99, "translucent inside the rim: {prof:?}");
    assert_eq!(*prof.last().unwrap(), 0.0);
    // A soft tip spreads the same crossing over many pixels instead.
    let soft = BrushSettings { hardness: 0.0, ..brush() };
    let rs = raster(&soft, &Dab::round(Point::new(50.0, 50.0), 20.0, 1.0));
    let profs: Vec<f32> = (0..22).map(|i| at(&rs, 50 + i, 50)).collect();
    let soft_band = profs.iter().filter(|&&a| (0.01..0.99).contains(&a)).count();
    assert!(soft_band >= 10, "soft rim is only {soft_band} px: {profs:?}");
}

#[test]
fn sampled_tip_is_scaled_and_oriented() {
    // Tip: left half painted.
    let tip = GrayTile::from_fn(16, 16, |x, _| if x < 8 { 1.0 } else { 0.0 });
    let b = BrushSettings { tip: TipShape::Sampled(tip), ..brush() };
    let d = Dab::round(Point::new(50.0, 50.0), 20.0, 1.0);
    let r = raster(&b, &d);
    assert!(at(&r, 40, 50) > 0.99 && at(&r, 60, 50) < 0.01);
    // Flip X mirrors it.
    let r = raster(&b, &Dab { flip_x: true, ..d });
    assert!(at(&r, 40, 50) < 0.01 && at(&r, 60, 50) > 0.99);
    // Rotated 90° CCW: the painted (left) half moves to the bottom.
    let r = raster(&b, &Dab { angle: std::f32::consts::FRAC_PI_2, ..d });
    assert!(at(&r, 50, 60) > 0.99 && at(&r, 50, 40) < 0.01);
    // Heavily downscaled uses mips: still sensible coverage.
    let r = raster(&b, &Dab::round(Point::new(50.0, 50.0), 2.0, 1.0));
    assert!(r.1.iter().sum::<f32>() > 1.0);
}

#[test]
fn pencil_is_aliased() {
    let b = BrushSettings { aliased: true, hardness: 0.0, size: 9.0, ..brush() };
    let s = paint(&b, &line(10.0, 50.0, 20.5), 64, 40);
    for y in 10..32 {
        for x in 0..64 {
            let a = s.rgba(x, y)[3];
            assert!(a == 0.0 || a == 1.0, "({x},{y}) = {a}");
        }
    }
    assert_eq!(s.rgba(30, 20)[3], 1.0);
    // Anti-aliased brush has partial pixels.
    let s = paint(&BrushSettings { aliased: false, ..b }, &line(10.0, 50.0, 20.3), 64, 40);
    assert!((10..32).any(|y| (0..64).any(|x| (0.01..0.99).contains(&s.rgba(x, y)[3]))));
}

#[test]
fn pencil_dabs_sit_on_the_pixel_grid() {
    use crate::render::{grid_center, grid_square};
    // Odd sizes centre on the pixel holding the point, even ones on the nearest corner.
    assert_eq!(grid_center(10.0, 5.0, 1.0), (10.5, 5.5));
    assert_eq!(grid_center(10.9, 5.2, 3.0), (10.5, 5.5));
    assert_eq!(grid_center(10.4, 5.6, 2.0), (10.0, 6.0));
    assert_eq!(grid_square(10.2, 5.7, 1.0), [10.0, 5.0, 11.0, 6.0]);
    assert_eq!(grid_square(10.2, 5.7, 4.0), [8.0, 4.0, 12.0, 8.0]);
    assert_eq!(grid_square(f64::NAN, 0.0, f32::NAN).len(), 4);
    // A 1 px pencil paints exactly the pixel under each point, even on a pixel corner, with
    // no partial alpha.
    let b = BrushSettings { aliased: true, hardness: 1.0, size: 1.0, ..brush() };
    let s = paint(&b, &[StrokePoint::new(7.0, 4.0, 1.0)], 16, 16);
    for y in 0..16 {
        for x in 0..16 {
            assert_eq!(s.rgba(x, y)[3], if (x, y) == (7, 4) { 1.0 } else { 0.0 }, "({x},{y})");
        }
    }
    // A horizontal 1 px line is one pixel thick and unbroken.
    let s = paint(&b, &line(2.0, 20.0, 9.3), 24, 16);
    for x in 2..20 {
        assert_eq!(s.rgba(x, 9)[3], 1.0, "x {x}");
        assert_eq!(s.rgba(x, 8)[3] + s.rgba(x, 10)[3], 0.0, "x {x}");
    }
    // A 4 px dab stays inside its cursor square.
    let b = BrushSettings { size: 4.0, ..b };
    let s = paint(&b, &[StrokePoint::new(10.2, 5.7, 1.0)], 24, 16);
    let [x0, y0, x1, y1] = grid_square(10.2, 5.7, 4.0);
    for y in 0..16 {
        for x in 0..24 {
            let inside = (x as f64) >= x0 && (x as f64) < x1 && (y as f64) >= y0 && (y as f64) < y1;
            assert!(inside || s.rgba(x, y)[3] == 0.0, "({x},{y}) outside the square is painted");
        }
    }
    assert_eq!(s.rgba(9, 5)[3], 1.0);
}

// ---------- spacing ----------

#[test]
fn spacing_sets_dab_count() {
    for (spacing, len, expect) in [(0.25f32, 100.0, 21usize), (1.0, 100.0, 6), (0.5, 200.0, 21)] {
        let b = BrushSettings { spacing, size: 20.0, ..brush() };
        assert_eq!(dabs_of(&b, &line(0.0, len, 0.0)).len(), expect, "spacing {spacing}");
    }
    // Spacing carries across segments: a polyline gives the same count as the straight line.
    let b = BrushSettings { spacing: 0.5, size: 20.0, ..brush() };
    let pts: Vec<StrokePoint> = (0..=20).map(|i| StrokePoint::new(i as f64 * 10.0, 0.0, 1.0)).collect();
    assert_eq!(dabs_of(&b, &pts).len(), 21);
    let d = dabs_of(&b, &pts);
    assert!(d.windows(2).all(|w| ((w[1].center.x - w[0].center.x) - 10.0).abs() < 1e-6));
}

#[test]
fn stroke_has_no_seams() {
    // Overlapping dabs must fuse into one solid band: a seam is a periodic gap or a darker
    // join, so the minimum coverage inside the stroke stays at the opacity.
    for spacing in [0.1f32, 0.25, 0.5] {
        let b = BrushSettings { spacing, size: 20.0, ..brush() };
        let s = paint(&b, &line(20.0, 180.0, 100.5), 200, 200);
        for y in 98..=102 {
            for x in 40..=160 {
                let a = s.rgba(x, y)[3];
                assert!(a > 0.99, "spacing {spacing} seam at ({x},{y}): {a}");
            }
        }
    }
}

// ---------- dynamics ----------

#[test]
fn pressure_controls_size_with_minimum() {
    let b = BrushSettings {
        size: 40.0,
        shape_dynamics: ShapeDynamics {
            enabled: true,
            size: Dynamic { control: Control::PenPressure, minimum: 0.25, ..Default::default() },
            ..Default::default()
        },
        ..brush()
    };
    let pts = vec![StrokePoint::new(0.0, 0.0, 0.0), StrokePoint::new(200.0, 0.0, 1.0)];
    let d = dabs_of(&b, &pts);
    assert!((d[0].radius - 5.0).abs() < 1e-3, "min diameter 25 % of 40 → r 5, got {}", d[0].radius);
    assert!((d.last().unwrap().radius - 20.0).abs() < 0.5);
    assert!(d.windows(2).all(|w| w[1].radius >= w[0].radius - 1e-4));
}

#[test]
fn pressure_curves_are_independent_and_apply_before_the_minimum() {
    let dynamic =
        |output| Dynamic { pressure_curve: Some(PressureCurve::new(vec![[0.0, output], [1.0, output]]).unwrap()), ..Dynamic::controlled(Control::PenPressure) };
    let b = BrushSettings {
        size: 40.0,
        flow: 0.8,
        pressure_size: true,
        shape_dynamics: ShapeDynamics { enabled: true, size: Dynamic { minimum: 0.25, ..dynamic(0.2) }, ..Default::default() },
        transfer: Transfer { enabled: true, opacity: dynamic(0.3), flow: dynamic(0.5), ..Default::default() },
        texture: Texture { enabled: true, each_tip: true, depth: 0.8, depth_jitter: dynamic(0.75), ..Default::default() },
        ..brush()
    };
    for pressure in [0.0, 0.5, 1.0] {
        let dabs = dabs_of(&b, &[StrokePoint::new(20.0, 20.0, pressure)]);
        let dab = &dabs[0];
        assert!((dab.radius - 8.0).abs() < 1e-5, "size = 40 * (0.25 + 0.75 * 0.2)");
        assert!((dab.opacity - 0.3).abs() < 1e-5);
        assert!((dab.alpha - 0.4).abs() < 1e-5);
        assert!((dab.depth - 0.6).abs() < 1e-5);
    }
    // A pressure response must not reshape other input sources.
    let mut controlled = b.clone();
    controlled.shape_dynamics.size.control = Control::Fade;
    let with_curve = dabs_of(&controlled, &line(0.0, 100.0, 20.0));
    controlled.shape_dynamics.size.pressure_curve = None;
    let without_curve = dabs_of(&controlled, &line(0.0, 100.0, 20.0));
    assert_eq!(with_curve, without_curve);
}

#[test]
fn pressure_curve_settings_round_trip_and_old_brushes_keep_linear_pressure() {
    let old: BrushSettings = serde_json::from_str(r#"{"shapeDynamics":{"enabled":true,"size":{"control":"penPressure"}}}"#).unwrap();
    assert!(old.shape_dynamics.size.pressure_curve.is_none());
    let json = serde_json::to_value(&old).unwrap();
    assert!(json["shapeDynamics"]["size"].get("pressureCurve").is_none());
    let mut changed = old.clone();
    changed.shape_dynamics.size.pressure_curve = Some(PressureCurve::new(vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]]).unwrap());
    let back: BrushSettings = serde_json::from_value(serde_json::to_value(&changed).unwrap()).unwrap();
    assert_eq!(back, changed);
    assert!(serde_json::from_str::<BrushSettings>(r#"{"shapeDynamics":{"size":{"pressureCurve":[[0,0],[0,1]]}}}"#).is_err());
    let pressure = [StrokePoint::new(20.0, 20.0, 0.5)];
    assert!((dabs_of(&old, &pressure)[0].radius - old.size * 0.25).abs() < 1e-5);
    assert!((dabs_of(&changed, &pressure)[0].radius - changed.size * 0.1875).abs() < 1e-5);
}

#[test]
fn independent_pressure_curves_render_identically_in_chunks_at_every_depth() {
    let dynamic = |points| Dynamic { pressure_curve: Some(PressureCurve::new(points).unwrap()), ..Dynamic::controlled(Control::PenPressure) };
    let b = BrushSettings {
        size: 16.0,
        shape_dynamics: ShapeDynamics { enabled: true, size: dynamic(vec![[0.0, 0.1], [0.5, 0.25], [1.0, 1.0]]), ..Default::default() },
        transfer: Transfer {
            enabled: true,
            opacity: dynamic(vec![[0.0, 0.2], [0.5, 0.75], [1.0, 1.0]]),
            flow: dynamic(vec![[0.0, 0.05], [0.5, 0.4], [1.0, 0.9]]),
            ..Default::default()
        },
        texture: Texture {
            enabled: true,
            each_tip: true,
            pattern: Pattern::Tile(GrayTile::from_fn(4, 4, |x, y| if x == y { 0.25 } else { 0.75 })),
            depth_jitter: dynamic(vec![[0.0, 1.0], [0.5, 0.25], [1.0, 0.75]]),
            ..Default::default()
        },
        ..brush()
    };
    let points: Vec<_> =
        [(10.0, 0.1), (22.0, 0.5), (34.0, 0.9), (46.0, 0.3), (58.0, 0.0)].into_iter().map(|(x, pressure)| StrokePoint::new(x, 20.0, pressure)).collect();
    for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
        let format = PixelFormat::RGBA8.with_sample(sample);
        let original = Surface::new(format);
        let mut one_shot = original.clone();
        render_stroke(&mut one_shot, &b, &points, None, false, 1.0);
        assert!(alpha_sum(&one_shot, Rect::new(0, 0, 70, 40)) > 0.0);
        for chunk in [1, 2, points.len()] {
            let mut incremental = original.clone();
            let mut renderer = StrokeRenderer::new(&b, Some(format), 1.0);
            for part in points.chunks(chunk) {
                renderer.push(part);
                renderer.composite(&original, &mut incremental, None, false, false);
            }
            renderer.finish();
            renderer.composite(&original, &mut incremental, None, false, false);
            for y in 0..40 {
                for x in 0..70 {
                    assert_eq!(one_shot.pixel(x, y), incremental.pixel(x, y), "{format:?} chunk {chunk} at ({x}, {y})");
                }
            }
        }
    }
}

#[test]
fn fade_ramps_over_steps() {
    let b = BrushSettings {
        size: 20.0,
        spacing: 0.5,
        shape_dynamics: ShapeDynamics {
            enabled: true,
            size: Dynamic { control: Control::Fade, fade_steps: 10, minimum: 0.0, ..Default::default() },
            ..Default::default()
        },
        ..brush()
    };
    let d = dabs_of(&b, &line(0.0, 300.0, 0.0));
    assert!((d[0].radius - 10.0).abs() < 1e-3);
    assert!(d[5].radius < d[0].radius * 0.6, "{}", d[5].radius);
    assert!(d.iter().skip(10).all(|x| x.radius <= 0.5 + 1e-6));
    // Fade on opacity (Transfer).
    let b = BrushSettings {
        transfer: Transfer { enabled: true, opacity: Dynamic { control: Control::Fade, fade_steps: 4, ..Default::default() }, ..Default::default() },
        ..brush()
    };
    let d = dabs_of(&b, &line(0.0, 100.0, 0.0));
    assert_eq!(d[0].opacity, 1.0);
    assert_eq!(d[4].opacity, 0.0);
}

#[test]
fn tilt_direction_and_rotation_drive_angle() {
    // A flat tip shows the turn; a fully round one is not turned at all (below).
    let mk = |c: Control| BrushSettings {
        roundness: 0.4,
        shape_dynamics: ShapeDynamics { enabled: true, angle: Dynamic::controlled(c), ..Default::default() },
        ..brush()
    };
    let mut p = StrokePoint::new(0.0, 0.0, 1.0);
    p.tilt_x = 0.0;
    p.tilt_y = -45.0; // pen leaning "up" the screen
    let pts = vec![p, StrokePoint { x: 50.0, ..p }];
    // Photoshop turns the tip's height towards the lean: its long axis lies across it (measured:
    // a pen leaning up or down leaves a 40 % round tip level, one leaning sideways stands it up).
    let d = dabs_of(&mk(Control::PenTilt), &pts);
    assert!((d[0].angle.to_degrees() - 180.0).abs() < 1e-3, "{}", d[0].angle.to_degrees());
    let side = [StrokePoint { tilt_x: 30.0, tilt_y: 0.0, ..p }];
    assert!((dabs_of(&mk(Control::PenTilt), &side)[0].angle.to_degrees() - 90.0).abs() < 1e-3);
    // The brush's own angle adds to it; the amount of lean doesn't matter.
    let turned = BrushSettings { angle: 30.0, ..mk(Control::PenTilt) };
    for tilt in [10.0, 60.0] {
        let d = dabs_of(&turned, &[StrokePoint { tilt_x: tilt, tilt_y: 0.0, ..p }]);
        assert!((d[0].angle.to_degrees() - 120.0).abs() < 1e-3, "{}", d[0].angle.to_degrees());
    }
    // An upright pen (or a mouse) doesn't turn the tip.
    assert_eq!(dabs_of(&mk(Control::PenTilt), &[StrokePoint::new(0.0, 0.0, 1.0)])[0].angle, 0.0);
    // A fully round computed tip is never turned.
    let round = BrushSettings { roundness: 1.0, ..mk(Control::PenTilt) };
    assert_eq!(dabs_of(&round, &side)[0].angle, 0.0);
    // A CLIP STUDIO brush keeps its own reading of the lean (the tip points along it).
    let csp = BrushSettings { csp_anti_alias: Some(1), ..mk(Control::PenTilt) };
    assert!((dabs_of(&csp, &pts)[0].angle.to_degrees() - 90.0).abs() < 1e-3);
    // Direction: travelling down the screen = -90° (counter-clockwise positive).
    let pts = vec![StrokePoint::new(0.0, 0.0, 1.0), StrokePoint::new(0.0, 50.0, 1.0)];
    let d = dabs_of(&mk(Control::Direction), &pts);
    assert!(d.iter().all(|x| (x.angle.to_degrees() + 90.0).abs() < 1e-3));
    // Rotation.
    let mut q = StrokePoint::new(0.0, 0.0, 1.0);
    q.rotation = 30.0;
    let d = dabs_of(&mk(Control::Rotation), &[q, StrokePoint { x: 20.0, ..q }]);
    assert!((d[0].angle.to_degrees() - 30.0).abs() < 1e-3);
    // Pen tilt on size leaves the diameter alone (Photoshop, measured at every tilt and Minimum
    // Diameter); Tilt Scale stretches the height instead (its own test).
    let b = BrushSettings {
        shape_dynamics: ShapeDynamics { enabled: true, size: Dynamic::controlled(Control::PenTilt), ..Default::default() },
        size: 20.0,
        ..brush()
    };
    let mut flat = StrokePoint::new(0.0, 0.0, 1.0);
    flat.tilt_x = 90.0;
    for minimum in [0.0, 0.25, 1.0] {
        let mut b = b.clone();
        b.shape_dynamics.size.minimum = minimum;
        let d = dabs_of(&b, &[flat]);
        assert!((d[0].radius - 10.0).abs() < 1e-6 && d[0].tall == 1.0, "{:?}", d[0]);
    }
}

#[test]
fn pen_tilt_controls_run_out_at_the_pens_full_tilt() {
    // Photoshop, measured: roundness and opacity on Pen Tilt run 1 − f, f being the tilt as a
    // fraction of the device's full tilt (60°), over both axes.
    let round = BrushSettings {
        size: 80.0,
        shape_dynamics: ShapeDynamics {
            enabled: true,
            roundness: Dynamic { control: Control::PenTilt, minimum: 0.25, ..Default::default() },
            ..Default::default()
        },
        ..brush()
    };
    for (tilt, roundness) in [(0.0, 1.0), (10.0, 0.875), (30.0, 0.625), (60.0, 0.25), (80.0, 0.25)] {
        let d = dabs_of(&round, &[pen(50.0, 50.0, tilt, 0.0, 0.0)])[0];
        assert!((d.roundness - roundness).abs() < 1e-4, "{tilt}°: {}", d.roundness);
    }
    let diagonal = 30.0 / std::f32::consts::SQRT_2;
    let d = dabs_of(&round, &[pen(50.0, 50.0, diagonal, -diagonal, 0.0)])[0];
    assert!((d.roundness - 0.625).abs() < 1e-4, "{}", d.roundness);
    let fade = BrushSettings { transfer: Transfer { enabled: true, opacity: Dynamic::controlled(Control::PenTilt), ..Default::default() }, ..brush() };
    for (tilt, opacity) in [(0.0, 1.0), (20.0, 2.0 / 3.0), (30.0, 0.5), (60.0, 0.0)] {
        let d = dabs_of(&fade, &[pen(50.0, 50.0, 0.0, tilt, 0.0)])[0];
        assert!((d.opacity - opacity).abs() < 1e-4, "{tilt}°: {}", d.opacity);
    }
    // Hostile tilt is an upright pen, not a panic or a NaN dab.
    let d = dabs_of(&round, &[pen(50.0, 50.0, f32::NAN, f32::INFINITY, 0.0)])[0];
    assert_eq!(d.roundness, 1.0);
}

#[test]
fn jitter_is_deterministic_per_seed() {
    let b = BrushSettings {
        size: 30.0,
        seed: 42,
        shape_dynamics: ShapeDynamics {
            enabled: true,
            size: Dynamic::jitter(1.0),
            angle: Dynamic::jitter(1.0),
            roundness: Dynamic { jitter: 1.0, minimum: 0.2, ..Default::default() },
            flip_x_jitter: true,
            flip_y_jitter: true,
            ..Default::default()
        },
        scattering: Scattering { enabled: true, scatter: Dynamic::jitter(2.0), both_axes: true, count: 3, count_jitter: Dynamic::jitter(1.0) },
        ..brush()
    };
    let pts = line(0.0, 300.0, 50.0);
    let a = dabs_of(&b, &pts);
    assert_eq!(a, dabs_of(&b, &pts));
    let c = dabs_of(&BrushSettings { seed: 43, ..b.clone() }, &pts);
    assert_ne!(a, c);
    // Jitter actually varies things, within their ranges.
    let radii: Vec<f32> = a.iter().map(|d| d.radius).collect();
    assert!(radii.iter().any(|&r| r < 10.0) && radii.iter().all(|&r| r <= 15.0 + 1e-4));
    assert!(a.iter().all(|d| d.roundness >= 0.2 - 1e-6 && d.roundness <= 1.0));
    assert!(a.iter().any(|d| d.flip_x) && a.iter().any(|d| !d.flip_x));
    // Chunked feeding gives identical dabs.
    let mut r = StrokeRenderer::new(&b, None, 1.0).record_dabs();
    let many: Vec<StrokePoint> = (0..=30).map(|i| StrokePoint::new(i as f64 * 10.0, 50.0, 1.0)).collect();
    for ch in many.chunks(4) {
        r.push(ch);
    }
    r.finish();
    assert_eq!(r.dabs(), dabs_of(&b, &many).as_slice());
}

#[test]
fn scattering_stays_in_bounds() {
    for both in [false, true] {
        let b = BrushSettings {
            size: 20.0,
            scattering: Scattering { enabled: true, scatter: Dynamic::jitter(2.0), both_axes: both, count: 4, ..Default::default() },
            ..brush()
        };
        let d = dabs_of(&b, &line(0.0, 400.0, 100.0));
        // count 4 per spacing step (5 px) → 81 steps.
        assert_eq!(d.len(), 81 * 4);
        let max_off = 2.0 * 10.0;
        assert!(d.iter().all(|x| (x.center.y - 100.0).abs() <= max_off + 1e-6));
        assert!(d.iter().any(|x| (x.center.y - 100.0).abs() > max_off * 0.5), "scatter too small");
        if !both {
            // Perpendicular only: x stays on the spacing grid.
            assert!(d.iter().all(|x| (x.center.x / 5.0 - (x.center.x / 5.0).round()).abs() < 1e-6));
        } else {
            assert!(d.iter().any(|x| (x.center.x / 5.0 - (x.center.x / 5.0).round()).abs() > 0.1));
        }
    }
}

#[test]
fn zero_scatter_keeps_dabs_on_the_stroke() {
    // Scatter at 0 % must not move a dab, even with the section switched on.
    let on = BrushSettings { scattering: Scattering { enabled: true, ..Default::default() }, ..brush() };
    for b in [brush(), on] {
        let d = dabs_of(&b, &line(10.0, 90.0, 40.5));
        assert!(d.len() > 4);
        assert!(
            d.iter().all(|x| (x.center.y - 40.5).abs() < 1e-9),
            "scatter moved dabs off the stroke: {:?}",
            d.iter().map(|x| x.center.y).collect::<Vec<_>>()
        );
    }
}

#[test]
fn color_dynamics_ranges() {
    let base = BrushSettings { color: [1.0, 0.0, 0.0, 1.0], background: [0.0, 0.0, 1.0, 1.0], seed: 5, ..brush() };
    // FG/BG jitter mixes between the two colours only.
    let b = BrushSettings { color_dynamics: ColorDynamics { enabled: true, fg_bg: Dynamic::jitter(1.0), ..Default::default() }, ..base.clone() };
    let d = dabs_of(&b, &line(0.0, 200.0, 0.0));
    assert!(d.iter().all(|x| x.color[1].abs() < 1e-5 && (x.color[0] + x.color[2] - 1.0).abs() < 1e-3 || x.color[0].max(x.color[2]) >= 0.999));
    assert!(d.iter().any(|x| x.color[2] > 0.5) && d.iter().any(|x| x.color[0] > 0.5));
    // Hue jitter keeps saturation/brightness of a pure colour.
    let b = BrushSettings { color_dynamics: ColorDynamics { enabled: true, hue_jitter: 1.0, ..Default::default() }, ..base.clone() };
    let d = dabs_of(&b, &line(0.0, 200.0, 0.0));
    for x in &d {
        let mx = x.color[0].max(x.color[1]).max(x.color[2]);
        let mn = x.color[0].min(x.color[1]).min(x.color[2]);
        assert!((mx - 1.0).abs() < 1e-4 && mn.abs() < 1e-4, "{:?}", x.color);
    }
    assert!(d.iter().any(|x| x.color[1] > 0.5 || x.color[2] > 0.5));
    // Purity -1 desaturates completely.
    let b = BrushSettings { color_dynamics: ColorDynamics { enabled: true, purity: -1.0, ..Default::default() }, ..base.clone() };
    let d = dabs_of(&b, &line(0.0, 20.0, 0.0));
    assert!(d.iter().all(|x| (x.color[0] - x.color[1]).abs() < 1e-5 && (x.color[1] - x.color[2]).abs() < 1e-5));
    // Per-stroke: one colour for all dabs.
    let b = BrushSettings { color_dynamics: ColorDynamics { enabled: true, per_tip: false, hue_jitter: 1.0, ..Default::default() }, ..base.clone() };
    let d = dabs_of(&b, &line(0.0, 200.0, 0.0));
    assert!(d.windows(2).all(|w| w[0].color == w[1].color));
    // Per-tip colours land in the pixels.
    let b =
        BrushSettings { size: 10.0, spacing: 3.0, color_dynamics: ColorDynamics { enabled: true, fg_bg: Dynamic::jitter(1.0), ..Default::default() }, ..base };
    let s = paint(&b, &line(10.0, 310.0, 20.0), 330, 40);
    let colours: Vec<[f32; 4]> = (0..11).map(|i| s.rgba(10 + i * 30, 20)).collect();
    assert!(colours.iter().any(|c| c[2] > 0.6) && colours.iter().any(|c| c[0] > 0.6), "{colours:?}");
}

#[test]
fn transfer_opacity_caps_and_flow_builds() {
    // Pressure on opacity caps coverage.
    let b =
        BrushSettings { transfer: Transfer { enabled: true, opacity: Dynamic::controlled(Control::PenPressure), ..Default::default() }, size: 10.0, ..brush() };
    let pts = vec![StrokePoint::new(10.0, 10.0, 0.4), StrokePoint::new(90.0, 10.0, 0.4)];
    let s = paint(&b, &pts, 100, 20);
    assert!((s.rgba(50, 10)[3] - 0.4).abs() < 0.01, "{}", s.rgba(50, 10)[3]);
    // Low flow builds up with overlap but never past the opacity.
    let b = BrushSettings { flow: 0.1, opacity: 0.8, size: 10.0, ..brush() };
    let one = paint(&b, &[StrokePoint::new(50.0, 10.0, 1.0)], 100, 20).rgba(50, 10)[3];
    let many = paint(&b, &line(40.0, 60.0, 10.0), 100, 20).rgba(50, 10)[3];
    assert!((one - 0.08).abs() < 0.01, "{one}");
    assert!(many > one * 3.0 && many <= 0.8 + 1e-4, "{many}");
    // Flow jitter varies the dab alpha deterministically.
    let b = BrushSettings { transfer: Transfer { enabled: true, flow: Dynamic::jitter(1.0), ..Default::default() }, ..brush() };
    let d = dabs_of(&b, &line(0.0, 100.0, 0.0));
    assert!(d.iter().any(|x| x.alpha < 0.5) && d.iter().all(|x| x.alpha <= 1.0));
}

#[test]
fn build_up_accumulates_over_time() {
    let b = BrushSettings { build_up: true, build_up_rate: 20.0, flow: 0.05, size: 20.0, hardness: 1.0, ..brush() };
    let hold = |ms: f64| {
        let mut a = StrokePoint::new(50.0, 50.0, 1.0);
        let mut z = a;
        a.time = 0.0;
        z.time = ms;
        let s = paint(&b, &[a, z], 100, 100);
        (dabs_of(&b, &[a, z]).len(), s.rgba(50, 50)[3])
    };
    let (n0, a0) = hold(0.0);
    let (n1, a1) = hold(500.0);
    let (n2, a2) = hold(2000.0);
    assert_eq!((n0, n1, n2), (1, 11, 41));
    assert!(a0 < a1 && a1 < a2, "{a0} {a1} {a2}");
    // Without build-up, lingering adds nothing.
    let nb = BrushSettings { build_up: false, ..b };
    let mut a = StrokePoint::new(50.0, 50.0, 1.0);
    let z = StrokePoint { time: 2000.0, ..a };
    a.time = 0.0;
    assert_eq!(dabs_of(&nb, &[a, z]).len(), 1);
}

#[test]
fn stationary_pressure_and_pose_changes_emit_without_motion() {
    let b = BrushSettings {
        size: 40.0,
        pressure_size: true,
        roundness: 0.3,
        shape_dynamics: ShapeDynamics { enabled: true, angle: Dynamic::controlled(Control::Rotation), ..Default::default() },
        ..brush()
    };
    let a = StrokePoint::new(50.0, 50.0, 0.1);
    let p = StrokePoint { pressure: 0.6, time: 10.0, ..a };
    let r = StrokePoint { rotation: 90.0, time: 20.0, ..p };
    let hold = StrokePoint { time: 5000.0, ..r };
    let d = dabs_of(&b, &[a, p, r, hold]);
    assert_eq!(d.len(), 3, "the unchanged hold must not accumulate ink");
    assert_eq!(d[0].radius, 2.0);
    assert_eq!(d[1].radius, 12.0);
    assert_eq!(d[2].radius, 12.0);
    assert!((d[2].angle - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    assert!(d.iter().all(|dab| dab.center == Point::new(50.0, 50.0)));
}

#[test]
fn stationary_pressure_growth_is_live_and_preserves_paint_at_every_depth() {
    let b = BrushSettings { size: 40.0, pressure_size: true, hardness: 1.0, flow: 0.3, ..brush() };
    let a = StrokePoint::new(50.0, 50.0, 0.1);
    for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
        for mode in [ColorMode::Rgb, ColorMode::Grayscale] {
            let fmt = PixelFormat::new(mode, sample, true);
            let pre = Surface::new(fmt);
            let mut target = pre.clone();
            let mut r = StrokeRenderer::new(&b, Some(fmt), 1.0);
            r.push(&[a, StrokePoint { time: 10.0, ..a }]);
            r.composite(&pre, &mut target, None, false, false);
            assert!(target.rgba(50, 50)[3] > 0.0);
            assert_eq!(target.rgba(60, 50)[3], 0.0);
            r.push(&[StrokePoint { pressure: 0.8, time: 20.0, ..a }]);
            r.composite(&pre, &mut target, None, false, false);
            let grown = target.rgba(60, 50)[3];
            assert!(grown > 0.0, "pressure must grow the mark before finish: {fmt:?}");
            let center = target.rgba(50, 50)[3];
            r.push(&[StrokePoint { pressure: 0.8, time: 2000.0, ..a }]);
            r.composite(&pre, &mut target, None, false, false);
            assert_eq!(target.rgba(50, 50)[3], center, "holding constant pressure must not build up");
            r.push(&[StrokePoint { pressure: 0.1, time: 2010.0, ..a }]);
            r.composite(&pre, &mut target, None, false, false);
            assert_eq!(target.rgba(60, 50)[3], grown, "releasing pressure must not erase the outer mark");
        }
    }
}

#[test]
fn zero_pressure_size_does_not_leave_a_minimum_dab() {
    let b = BrushSettings { size: 40.0, pressure_size: true, ..brush() };
    let a = StrokePoint::new(50.0, 50.0, 0.0);
    assert!(dabs_of(&b, &[a]).is_empty());
    let d = dabs_of(&b, &[a, StrokePoint { pressure: 0.2, ..a }, a]);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].radius, 4.0);
}

#[test]
fn stationary_airbrush_pressure_does_not_duplicate_time_dabs() {
    let b = BrushSettings { size: 40.0, pressure_size: true, build_up: true, build_up_rate: 20.0, ..brush() };
    let a = StrokePoint::new(50.0, 50.0, 0.1);
    let z = StrokePoint { time: 100.0, pressure: 0.5, ..a };
    let d = dabs_of(&b, &[a, z]);
    assert_eq!(d.len(), 3, "initial dab and two 50 ms airbrush ticks");
    assert_eq!(d.last().unwrap().radius, 10.0);
    let early = StrokePoint { time: 10.0, ..z };
    let d = dabs_of(&b, &[a, early]);
    assert_eq!(d.len(), 2, "pressure must respond before the next airbrush tick");
    assert_eq!(d.last().unwrap().radius, 10.0);
}

#[test]
fn huge_airbrush_time_gap_emits_bounded_catch_up() {
    let b = BrushSettings { build_up: true, build_up_rate: 1000.0, ..brush() };
    let a = StrokePoint { time: 0.0, ..StrokePoint::new(20.0, 20.0, 1.0) };
    let brief_pause = StrokePoint { time: 200.0, ..a };
    assert_eq!(dabs_of(&b, &[a, brief_pause]).len(), 201, "a 200 ms pause should retain its airbrush build-up");

    let z = StrokePoint { time: f64::MAX, ..a };
    let d = dabs_of(&b, &[a, z]);
    assert!(d.len() <= 2, "a huge pause should resume with one dab, not replay its time backlog: {}", d.len());
    assert_eq!(d.last().map(|dab| dab.center), Some(Point::new(20.0, 20.0)));

    let infinite = StrokePoint { time: f64::INFINITY, ..a };
    assert!(dabs_of(&b, &[a, infinite]).len() <= 1);
}

#[test]
fn unbounded_brush_dimensions_are_safe_in_the_public_renderer() {
    let brush = BrushSettings { size: f32::MAX, dual_brush: DualBrush { enabled: true, size: f32::INFINITY, ..Default::default() }, ..brush() };
    let ctx = BrushContext::new(&brush);
    assert_eq!(ctx.brush.size, crate::MAX_BRUSH_SIZE);
    assert_eq!(ctx.brush.dual_brush.size, 0.5);

    let d = dabs_of(&brush, &[StrokePoint::new(10.0, 10.0, 1.0)]);
    assert!(d.iter().all(|dab| dab.radius <= crate::MAX_BRUSH_SIZE / 2.0));
}

#[test]
fn texture_modulates_coverage() {
    let tile = GrayTile::from_fn(8, 8, |x, _| if x < 4 { 1.0 } else { 0.0 });
    let tex = |mode: MaskMode, depth: f32, each_tip: bool| BrushSettings {
        size: 40.0,
        texture: Texture { enabled: true, pattern: Pattern::Tile(tile.clone()), mode, depth, each_tip, ..Default::default() },
        ..brush()
    };
    for each_tip in [false, true] {
        let s = paint(&tex(MaskMode::Multiply, 1.0, each_tip), &line(20.0, 80.0, 30.0), 100, 60);
        assert!(s.rgba(46, 30)[3] < 0.1, "dark texel blocks paint");
        assert!(s.rgba(41, 30)[3] > 0.9, "light texel passes");
        let half = paint(&tex(MaskMode::Multiply, 0.5, each_tip), &line(20.0, 80.0, 30.0), 100, 60);
        let v = half.rgba(46, 30)[3];
        if each_tip {
            // Per-tip texturing builds up across overlapping dabs.
            assert!(v > 0.5 && v < 1.0, "{v}");
        } else {
            assert!((v - 0.5).abs() < 0.02, "{v}");
        }
    }
    // Brightness and invert.
    let mut b = tex(MaskMode::Multiply, 1.0, false);
    b.texture.invert = true;
    let s = paint(&b, &line(20.0, 80.0, 30.0), 100, 60);
    assert!(s.rgba(46, 30)[3] > 0.9 && s.rgba(41, 30)[3] < 0.1);
    b.texture.invert = false;
    b.texture.brightness = 1.0;
    let s = paint(&b, &line(20.0, 80.0, 30.0), 100, 60);
    assert!(s.rgba(46, 30)[3] > 0.9);
    // All modes keep zero coverage at zero and stay in range.
    for m in [
        MaskMode::Multiply,
        MaskMode::Subtract,
        MaskMode::Darken,
        MaskMode::Overlay,
        MaskMode::ColorDodge,
        MaskMode::ColorBurn,
        MaskMode::LinearBurn,
        MaskMode::HardMix,
        MaskMode::LinearHeight,
        MaskMode::Height,
    ] {
        for t in [0.0, 0.3, 1.0] {
            assert_eq!(mask_combine(m, 0.0, t, 1.0), 0.0, "{m:?}");
            let v = mask_combine(m, 0.7, t, 0.8);
            assert!((0.0..=1.0).contains(&v), "{m:?}");
        }
        // Full-white texture never reduces multiply-like masks below the brush.
        assert!(mask_combine(m, 0.6, 1.0, 1.0) >= 0.6 - 1e-5 || matches!(m, MaskMode::Overlay), "{m:?}");
    }
    // Depth jitter per tip is deterministic and within [min depth, depth].
    let mut b = tex(MaskMode::Multiply, 0.8, true);
    b.texture.depth_jitter = Dynamic { jitter: 1.0, minimum: 0.25, ..Default::default() };
    let d = dabs_of(&b, &line(0.0, 200.0, 0.0));
    assert!(d.iter().all(|x| x.depth <= 0.8 + 1e-6 && x.depth >= 0.8 * 0.25 - 1e-6));
    assert!(d.iter().any(|x| x.depth < 0.6));
}

#[test]
fn csp_texture_rendering_and_pressure_curves_are_chunk_invariant_at_all_depths() {
    let response = PressureCurve::new(vec![[0.0, 0.1], [0.5, 0.8], [1.0, 1.0]]).unwrap();
    let points = [StrokePoint::new(10.0, 20.0, 0.2), StrokePoint::new(28.0, 20.0, 0.8), StrokePoint::new(46.0, 20.0, 0.4)];
    for mode in [
        CspTextureMode::Normal,
        CspTextureMode::Multiply,
        CspTextureMode::Subtract,
        CspTextureMode::Compare,
        CspTextureMode::Outline,
        CspTextureMode::Overlay,
        CspTextureMode::ColorDodge,
        CspTextureMode::ColorBurn,
        CspTextureMode::HardMix,
        CspTextureMode::Height,
    ] {
        for each_tip in [false, true] {
            let b = BrushSettings {
                size: 14.0,
                opacity: 0.7,
                flow: 0.6,
                texture: Texture {
                    enabled: true,
                    csp_mode: Some(mode),
                    each_tip,
                    depth: 0.5,
                    pattern: Pattern::Tile(GrayTile::from_fn(4, 4, |x, y| if x == y { 0.25 } else { 0.75 })),
                    depth_jitter: Dynamic { minimum: 0.2, pressure_curve: Some(response.clone()), ..Dynamic::controlled(Control::PenPressure) },
                    ..Default::default()
                },
                ..brush()
            };
            for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
                let format = PixelFormat::RGBA8.with_sample(sample);
                let original = Surface::new(format);
                let mut full = original.clone();
                render_stroke(&mut full, &b, &points, None, false, 1.0);
                let mut incremental = original.clone();
                let mut renderer = StrokeRenderer::new(&b, Some(format), 1.0);
                for point in &points {
                    renderer.push(std::slice::from_ref(point));
                    renderer.composite(&original, &mut incremental, None, false, false);
                }
                renderer.finish();
                renderer.composite(&original, &mut incremental, None, false, false);
                assert!(alpha_sum(&full, Rect::new(0, 0, 60, 40)) > 0.0);
                for y in 0..40 {
                    for x in 0..60 {
                        assert_eq!(full.pixel(x, y), incremental.pixel(x, y), "{mode:?}, {sample:?}, per-tip {each_tip}");
                    }
                }
            }
        }
    }
}

#[test]
fn csp_texture_tone_is_applied_after_bilinear_sampling_and_old_presets_stay_legacy() {
    let old: Texture = serde_json::from_str(r#"{"mode":"multiply","depth":0.5}"#).unwrap();
    assert_eq!(old.csp_mode, None);
    assert!(serde_json::to_value(&old).unwrap().get("cspMode").is_none());
    let b = BrushSettings {
        texture: Texture {
            enabled: true,
            csp_mode: Some(CspTextureMode::Multiply),
            scale: 4.0,
            invert: true,
            contrast: 0.5,
            pattern: Pattern::Tile(GrayTile::from_fn(2, 1, |x, _| if x == 0 { 0.0 } else { 1.0 })),
            ..Default::default()
        },
        ..brush()
    };
    let ctx = BrushContext::new(&b);
    // CSP samples integer destination coordinates: x=1 / scale4 => source .25.
    // Contrasting endpoints first then interpolating would incorrectly give .25.
    assert_eq!(ctx.texture_at(1, 0), 0.0);
}

#[test]
fn csp_texture_minification_keeps_grain_and_wraps_at_integer_phase() {
    let mut b = brush();
    b.texture = Texture {
        enabled: true,
        csp_mode: Some(CspTextureMode::Multiply),
        scale: 0.5,
        invert: true,
        pattern: Pattern::Tile(GrayTile::from_fn(4, 1, |x, _| if x == 1 || x == 2 { 1.0 } else { 0.0 })),
        ..Default::default()
    };
    let ctx = BrushContext::new(&b);
    assert_eq!(ctx.texture_at(0, 0), 0.0);
    assert_eq!(ctx.texture_at(1, 0), 1.0);
    assert_eq!(ctx.texture_at(-1, 0), 1.0);
    assert_eq!(ctx.texture_at(2, 0), 0.0);
    b.texture.scale = 2.0;
    assert_eq!(BrushContext::new(&b).texture_at(1, 0), 0.5);
    b.texture.csp_mode = None;
    b.texture.invert = false;
    assert_eq!(BrushContext::new(&b).texture_at(1, 0), 0.25);
    b.texture.scale = 0.5;
    assert_eq!(BrushContext::new(&b).texture_at(1, 0), 0.5);
}

#[test]
fn csp_texture_mips_drop_odd_edges_and_stop_after_two_levels() {
    let mut b = brush();
    // 9x9 -> 4x4 -> 2x2. The right/bottom odd edge is deliberately white;
    // including it, or selecting a third level, would change these samples.
    b.texture = Texture {
        enabled: true,
        csp_mode: Some(CspTextureMode::Multiply),
        scale: 0.25,
        invert: true,
        pattern: Pattern::Tile(GrayTile::from_fn(9, 9, |x, y| if x >= 8 || y >= 8 || (4..8).contains(&x) { 1.0 } else { 0.0 })),
        ..Default::default()
    };
    let ctx = BrushContext::new(&b);
    assert_eq!(ctx.texture_at(0, 0), 0.0);
    assert_eq!(ctx.texture_at(1, 0), 1.0);
    assert_eq!(ctx.texture_at(2, 0), 0.0);
    assert_eq!(ctx.texture_at(-1, 0), 1.0);
    b.texture.scale = 0.125;
    assert_eq!(BrushContext::new(&b).texture_at(1, 0), 0.0);
}

#[test]
fn csp_native_texture_plane_is_alpha_and_mip_rounding_is_downward() {
    let mut b = brush();
    b.texture = Texture {
        enabled: true,
        csp_mode: Some(CspTextureMode::Multiply),
        scale: 0.5,
        pattern: Pattern::Tile(GrayTile::from_fn(4, 4, |x, y| 1.0 - if (x + y) % 2 == 0 { 2.0 / 255.0 } else { 3.0 / 255.0 })),
        ..Default::default()
    };
    assert!((BrushContext::new(&b).texture_at(0, 0) - 2.0 / 255.0).abs() < 1e-6);
    b.texture.invert = true;
    assert!((BrushContext::new(&b).texture_at(0, 0) - (1.0 - 2.0 / 255.0)).abs() < 1e-6);
}

#[test]
fn csp_small_sampled_particles_keep_alpha_without_pencil_thresholding() {
    let b = BrushSettings {
        size: 2.0,
        csp_anti_alias: Some(0),
        tip: TipShape::Sampled(GrayTile::from_fn(16, 16, |x, y| if (4..12).contains(&x) && (4..12).contains(&y) { 0.4 } else { 0.0 })),
        ..brush()
    };
    for depth in [SampleType::U8, SampleType::U16, SampleType::F32] {
        let mut surface = Surface::new(PixelFormat::new(ColorMode::Rgb, depth, true));
        render_stroke(&mut surface, &b, &[StrokePoint::new(20.5, 20.5, 1.0)], None, false, 1.0);
        assert!((surface.rgba(20, 20)[3] - 0.4).abs() < 0.005, "{depth:?}");
    }
    let mut pencil = b.clone();
    pencil.aliased = true;
    assert_eq!(paint(&pencil, &[StrokePoint::new(20.5, 20.5, 1.0)], 40, 40).rgba(20, 20)[3], 0.0);
    let m = crate::tile::Mips::new(&GrayTile::from_fn(2, 2, |x, y| if x == y { 0.3 } else { 0.8 }));
    assert!((m.sample_original_nearest(0.1, 0.1) - 0.3).abs() < 0.0001);
    assert_eq!(m.sample_original_nearest(-0.01, 0.2), 0.0);
    assert_eq!(m.sample_original_nearest(f32::NAN, 0.2), 0.0);
}

#[test]
fn csp_anti_alias_levels_sample_like_csp_and_parse_legacy_flags() {
    // Older presets stored a boolean; levels are 0..=3.
    let parse = |json: &str| serde_json::from_str::<BrushSettings>(json).map(|b| b.csp_anti_alias);
    assert_eq!(parse(r#"{"cspAntiAlias": false}"#).unwrap(), Some(0));
    assert_eq!(parse(r#"{"cspAntiAlias": true}"#).unwrap(), Some(1));
    assert_eq!(parse(r#"{"cspAntiAlias": 3}"#).unwrap(), Some(3));
    assert_eq!(parse(r#"{"cspAntiAlias": null}"#).unwrap(), None);
    for bad in ["4", "1.5", "-1", "\"x\"", "1e40"] {
        assert!(parse(&format!(r#"{{"cspAntiAlias": {bad}}}"#)).is_err(), "{bad}");
    }
    let b = BrushSettings { csp_anti_alias: Some(3), ..brush() };
    assert_eq!(serde_json::from_str::<BrushSettings>(&serde_json::to_string(&b).unwrap()).unwrap(), b);
    assert_eq!(BrushSettings { csp_anti_alias: Some(9), ..brush() }.bounded_for_render().csp_anti_alias, Some(3));
    // A hard round dab, 20 px across, centred on a pixel corner: level 0 is binary; the others
    // ramp inward from the outline, wider for each level.
    let edge = |level: u8| {
        let b = BrushSettings { size: 20.0, hardness: 1.0, pressure_size: false, csp_anti_alias: Some(level), ..brush() };
        let s = paint(&b, &[StrokePoint::new(30.0, 30.0, 1.0)], 60, 60);
        (0..60).map(|x| s.rgba(x, 29)[3]).collect::<Vec<_>>()
    };
    let none = edge(0);
    assert!(none.iter().all(|a| *a == 0.0 || *a == 1.0), "{none:?}");
    assert_eq!(none.iter().filter(|a| **a == 1.0).count(), 20);
    let soft = |row: &[f32]| row.iter().filter(|a| **a > 0.0 && **a < 1.0).count();
    let (weak, medium, strong) = (edge(1), edge(2), edge(3));
    assert!(soft(&strong) >= soft(&medium) && soft(&medium) >= soft(&weak) && soft(&weak) > 0, "{weak:?} {medium:?} {strong:?}");
    // The outline stays at the radius: nothing is inked outside the level-0 dab.
    for row in [&weak, &medium, &strong] {
        assert!(row.iter().zip(&none).all(|(a, n)| *n == 1.0 || *a == 0.0), "{row:?}");
    }
    // A sampled tip at strong reads a reduced level, so a one-texel checkerboard averages out.
    let checker = BrushSettings {
        size: 8.0,
        pressure_size: false,
        csp_anti_alias: Some(3),
        tip: TipShape::Sampled(GrayTile::from_fn(32, 32, |x, y| if (x + y) % 2 == 0 { 1.0 } else { 0.0 })),
        ..brush()
    };
    let s = paint(&checker, &[StrokePoint::new(20.0, 20.0, 1.0)], 40, 40);
    let a = s.rgba(20, 20)[3];
    assert!((a - 0.5).abs() < 0.05, "{a}");
}

/// Single hard round dabs measured in CLIP STUDIO PAINT 5 (G-pen, full pressure; area as an
/// equivalent diameter, docs/pen-input-validation.md › G-pen comparison): anti-aliasing ramps
/// inward from the outline, so a dab is narrower than its size by about the ramp width.
#[test]
fn csp_anti_aliased_round_dab_matches_measured_clip_studio_diameters() {
    // (level, [size 5, 10, 25, 50, 100]) as measured.
    let measured: [(u8, [f32; 5]); 4] = [
        (0, [5.05, 10.09, 25.03, 50.16, 100.12]),
        (1, [3.55, 8.58, 23.50, 48.53, 98.51]),
        (2, [2.86, 7.65, 22.54, 47.53, 97.52]),
        (3, [2.86, 6.83, 21.59, 46.55, 96.53]),
    ];
    let mut bad = Vec::new();
    for (level, row) in measured {
        for (size, want) in [5.0_f32, 10.0, 25.0, 50.0, 100.0].into_iter().zip(row) {
            // Off the pixel grid too: the diameter must not depend on the sub-pixel phase.
            for (cx, cy) in [(80.0, 80.0), (80.5, 80.0), (80.3, 80.7)] {
                let b = BrushSettings { size, hardness: 1.0, pressure_size: false, csp_anti_alias: Some(level), ..brush() };
                let s = paint(&b, &[StrokePoint::new(cx, cy, 1.0)], 160, 160);
                let area = alpha_sum(&s, Rect::new(0, 0, 160, 160));
                let got = 2.0 * (area / std::f32::consts::PI).sqrt();
                // Level 0 is a binary disc: its pixel count depends on the sub-pixel phase.
                let tolerance = if level == 0 { 0.6 } else { 0.25 };
                if (got - want).abs() >= tolerance {
                    bad.push(format!("level {level} size {size} at ({cx}, {cy}): {got:.3} px, CLIP STUDIO {want} px"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn csp_tip_expansion_rotates_without_clipping_and_round_trips() {
    let base = BrushSettings { size: 10.0, csp_anti_alias: Some(0), tip: TipShape::Sampled(GrayTile::from_fn(10, 10, |_, _| 1.0)), ..brush() };
    assert_eq!(serde_json::from_str::<BrushSettings>("{}").unwrap().csp_tip_scale, None);
    for (scale, angle, probe) in [([1.0, 2.4], 0.0, (30, 40)), ([2.4, 1.0], 0.0, (40, 30)), ([1.0, 2.4], 90.0, (40, 30))] {
        let b = BrushSettings { csp_tip_scale: Some(scale), angle, ..base.clone() };
        let restored: BrushSettings = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(restored.csp_tip_scale, Some(scale));
        for depth in [SampleType::U8, SampleType::U16, SampleType::F32] {
            let mut surface = Surface::new(PixelFormat::new(ColorMode::Rgb, depth, true));
            render_stroke(&mut surface, &restored, &[StrokePoint::new(30.5, 30.5, 1.0)], None, false, 1.0);
            assert!(surface.rgba(probe.0, probe.1)[3] > 0.99, "{scale:?} {angle} {depth:?}");
            assert_eq!(surface.rgba(45, 45)[3], 0.0);
        }
    }
    let hostile = BrushSettings { size: 5000.0, csp_tip_scale: Some([f32::NAN, 100.0]), ..base };
    assert_eq!(hostile.bounded_for_render().csp_tip_scale, Some([1.0, 1.0]));
}

#[test]
fn csp_nonlinear_texture_uses_flow_scaled_coverage_and_height_ceiling() {
    for (mode, depth) in [(CspTextureMode::Subtract, 0.5), (CspTextureMode::Height, 0.1)] {
        let b = BrushSettings {
            size: 12.0,
            flow: 0.5,
            hardness: 1.0,
            texture: Texture {
                enabled: true,
                each_tip: true,
                csp_mode: Some(mode),
                depth,
                pattern: Pattern::Tile(GrayTile::from_fn(1, 1, |_, _| 0.5)),
                ..Default::default()
            },
            ..brush()
        };
        let s = paint(&b, &[StrokePoint::new(20.5, 20.5, 1.0)], 40, 40);
        assert!((s.rgba(20, 20)[3] - 0.25).abs() < 0.005, "{mode:?}");
    }
}

#[test]
fn dual_brush_intersects() {
    // Dual tip: small dabs far apart → the stroke survives only where they land.
    let b = BrushSettings { size: 30.0, dual_brush: DualBrush { enabled: true, size: 6.0, spacing: 5.0, hardness: 1.0, ..Default::default() }, ..brush() };
    let s = paint(&b, &line(20.0, 200.0, 30.0), 220, 60);
    // Dual dabs every 30 px starting at x = 20.
    assert!(s.rgba(20, 30)[3] > 0.9 && s.rgba(50, 30)[3] > 0.9);
    assert!(s.rgba(35, 30)[3] < 0.01, "between dual dabs: {}", s.rgba(35, 30)[3]);
    // Outside the primary (y beyond its radius) nothing, even if dual covers.
    assert_eq!(s.rgba(20, 50)[3], 0.0);
    // Without dual, the stroke is continuous.
    let s = paint(&BrushSettings { dual_brush: DualBrush::default(), ..b }, &line(20.0, 200.0, 30.0), 220, 60);
    assert!(s.rgba(35, 30)[3] > 0.9);
}

#[test]
fn wet_edges_and_noise() {
    let b = BrushSettings { size: 40.0, hardness: 0.0, wet_edges: true, ..brush() };
    let s = paint(&b, &line(20.0, 120.0, 50.0), 140, 100);
    let centre = s.rgba(70, 50)[3];
    assert!(centre < 0.6, "wet interior is lighter: {centre}");
    // Overlap doesn't build up past a single dab.
    let single = paint(&b, &[StrokePoint::new(70.0, 50.0, 1.0)], 140, 100).rgba(70, 50)[3];
    assert!((centre - single).abs() < 0.05, "{centre} vs {single}");
    // Rim is darker than the interior for a hard tip.
    let hb = BrushSettings { hardness: 1.0, ..b };
    let d = paint(&hb, &[StrokePoint::new(50.0, 50.0, 1.0)], 100, 100);
    assert!(d.rgba(50 + 18, 50)[3] > d.rgba(50, 50)[3] + 0.2);
    // Noise: soft tip coverage becomes grainy (more pixels near 0/1).
    let soft = BrushSettings { size: 40.0, hardness: 0.0, ..brush() };
    let a = paint(&soft, &[StrokePoint::new(50.0, 50.0, 1.0)], 100, 100);
    let n = paint(&BrushSettings { noise: true, ..soft }, &[StrokePoint::new(50.0, 50.0, 1.0)], 100, 100);
    let extreme = |s: &Surface| {
        (30..70)
            .flat_map(|y| (30..70).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let v = s.rgba(x, y)[3];
                !(0.15..=0.85).contains(&v)
            })
            .count()
    };
    assert!(extreme(&n) > extreme(&a) + 100, "{} vs {}", extreme(&n), extreme(&a));
}

#[test]
fn smoothing_modes() {
    let zig: Vec<StrokePoint> = (0..40).map(|i| StrokePoint::new(i as f64 * 5.0, if i % 2 == 0 { 0.0 } else { 6.0 }, 1.0)).collect();
    let dev = |pts: &[StrokePoint]| pts.iter().map(|p| (p.y - 3.0).abs()).sum::<f64>() / pts.len() as f64;
    // Exponential smoothing reduces the zig-zag.
    let cfg = Smoothing { amount: 0.8, catch_up_on_end: true, ..Default::default() };
    let sm = smooth_points(&cfg, 1.0, &zig);
    assert!(dev(&sm[5..sm.len() - 1]) < dev(&zig) * 0.5);
    // Catch-up on end finishes at the last input point; without it, the stroke ends short.
    assert_eq!(sm.last().map(|p| (p.x, p.y)), zig.last().map(|p| (p.x, p.y)));
    let no = smooth_points(&Smoothing { catch_up_on_end: false, ..cfg.clone() }, 1.0, &zig);
    assert!(no.last().unwrap().x < zig.last().unwrap().x - 1.0);
    // Pulled string: jitter smaller than the string moves nothing; the brush trails by the string.
    let ps = Smoothing { amount: 0.2, pulled_string: true, catch_up_on_end: false, ..Default::default() };
    let jitter: Vec<StrokePoint> = (0..20).map(|i| StrokePoint::new(if i % 2 == 0 { 0.0 } else { 5.0 }, 0.0, 1.0)).collect();
    assert_eq!(smooth_points(&ps, 1.0, &jitter).len(), 1, "within the 20 px string: no motion");
    let far = smooth_points(&ps, 1.0, &[StrokePoint::new(0.0, 0.0, 1.0), StrokePoint::new(100.0, 0.0, 1.0)]);
    assert!((far.last().unwrap().x - 80.0).abs() < 1e-4);
    // Adjust for zoom: at 200 % zoom the string is half as long in image pixels.
    let far = smooth_points(&ps, 2.0, &[StrokePoint::new(0.0, 0.0, 1.0), StrokePoint::new(100.0, 0.0, 1.0)]);
    assert!((far.last().unwrap().x - 90.0).abs() < 1e-4);
    // Stroke catch-up: a pause (timestamps) lets the brush converge on the pointer.
    let mut a = StrokePoint::new(0.0, 0.0, 1.0);
    a.time = 0.0;
    let b = StrokePoint { x: 100.0, time: 16.0, ..a };
    let c = StrokePoint { time: 500.0, ..b };
    let mut s = Smoother::new(&Smoothing { amount: 0.8, catch_up: true, catch_up_on_end: false, ..Default::default() }, 1.0);
    let mut out = Vec::new();
    for p in [a, b, c] {
        s.push(p, &mut out);
    }
    assert!(out.last().unwrap().x > 99.0, "{}", out.last().unwrap().x);
    let mut s = Smoother::new(&Smoothing { amount: 0.8, catch_up: false, catch_up_on_end: false, ..Default::default() }, 1.0);
    let mut out = Vec::new();
    for p in [a, b, c] {
        s.push(p, &mut out);
    }
    assert!(out.last().unwrap().x < 70.0, "{}", out.last().unwrap().x);
}

#[test]
fn maximum_smoothing_default_does_not_append_a_releasing_tail() {
    let points: Vec<_> = (0..80)
        .map(|i| StrokePoint { time: i as f64 * 8.0, ..StrokePoint::new(20.0 + i as f64 * 3.0, 30.0, if i < 76 { 0.8 } else { 0.8 - (i - 75) as f32 * 0.19 }) })
        .collect();
    // A stroke with a rounded filtered end must not acquire a long, narrow tail
    // just because it ends. The optional catch-up setting remains available.
    let cfg: Smoothing = serde_json::from_value(serde_json::json!({"amount": 1.0})).unwrap();
    let mut smoother = Smoother::new(&cfg, 1.0);
    let mut sm = Vec::new();
    for p in &points {
        smoother.push(*p, &mut sm);
    }
    let live_end = *sm.last().unwrap();
    assert!(live_end.pressure > 0.6);
    let count = sm.len();
    smoother.finish(&mut sm);
    assert_eq!(sm.len(), count, "default smoothing must stop at the filtered tip instead of extending to the low-pressure raw endpoint");

    let b = BrushSettings { size: 20.0, pressure_size: true, smoothing: cfg.clone(), ..brush() };
    let rounded = dabs_of(&b, &points);
    assert!(rounded.last().unwrap().radius > 6.0);
    let explicit: Smoothing = serde_json::from_value(serde_json::json!({"amount": 1.0, "catchUpOnEnd": true})).unwrap();
    let extended = dabs_of(&BrushSettings { smoothing: explicit, ..b }, &points);
    assert!(extended.last().unwrap().center.x > rounded.last().unwrap().center.x + 40.0);
    assert!(extended.last().unwrap().radius < 1.0, "explicitly enabled catch-up still follows measured ending pressure");
    // Disabling smoothing preserves the raw pressure tail, without a minimum-width clamp.
    assert_eq!(smooth_points(&Smoothing::default(), 1.0, &points), points);
}

#[test]
fn smoothing_keeps_pressure_at_the_smoothed_position() {
    let cfg = Smoothing { amount: 0.5, catch_up: false, catch_up_on_end: false, ..Default::default() };
    let a = StrokePoint { time: 0.0, ..StrokePoint::new(0.0, 0.0, 1.0) };
    let z = StrokePoint { x: 100.0, pressure: 0.0, tilt_x: 60.0, time: 16.0, ..a };
    for pulled_string in [false, true] {
        let cfg = Smoothing { pulled_string, ..cfg.clone() };
        let sm = smooth_points(&cfg, 1.0, &[a, z]);
        let last = sm.last().unwrap();
        assert_eq!(last.x, 50.0);
        assert_eq!(last.pressure, 0.5, "latest zero pressure must not be attached halfway along the stroke");
        assert_eq!(last.tilt_x, 30.0);
        assert_eq!(last.time, 16.0, "airbrush uses the actual event clock");
    }
}

#[test]
fn smoothing_preserves_stationary_pressure_and_airbrush_time() {
    let a = StrokePoint { time: 0.0, ..StrokePoint::new(50.0, 50.0, 0.1) };
    let z = StrokePoint { pressure: 0.7, time: 10.0, ..a };
    for pulled_string in [false, true] {
        let b = BrushSettings {
            size: 40.0,
            pressure_size: true,
            smoothing: Smoothing { amount: 0.8, pulled_string, catch_up_on_end: false, ..Default::default() },
            ..brush()
        };
        let d = dabs_of(&b, &[a, z]);
        assert_eq!(d.len(), 2);
        assert_eq!(d.last().unwrap().radius, 14.0);
        let b = BrushSettings { build_up: true, build_up_rate: 20.0, ..b };
        let hold = StrokePoint { time: 100.0, ..a };
        assert_eq!(dabs_of(&b, &[a, hold]).len(), 3);
    }
}

#[test]
fn pulled_string_does_not_ink_moving_pressure_samples_at_the_frozen_anchor() {
    let b = BrushSettings {
        size: 40.0,
        pressure_size: true,
        smoothing: Smoothing { amount: 0.8, pulled_string: true, catch_up_on_end: false, ..Default::default() },
        ..brush()
    };
    // These raw samples travel inside the 80 px string. Pressure changes must not be
    // mistaken for stationary painting simply because the smoothed brush does not move.
    let points: Vec<_> = (0..10).map(|i| StrokePoint { time: i as f64 * 8.0, ..StrokePoint::new(50.0 + i as f64, 50.0, 0.1 + i as f32 * 0.1) }).collect();
    let d = dabs_of(&b, &points);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].radius, 2.0, "keep the real weak first contact instead of growing an anchored blob");
    let mut held = points;
    held.push(StrokePoint { time: 100.0, ..StrokePoint::new(59.0, 50.0, 0.8) });
    let d = dabs_of(&b, &held);
    assert_eq!(d.len(), 2, "a subsequent real stationary pressure change is still responsive");
    assert_eq!(d[1].radius, 16.0);
}

#[test]
fn pressure_strokes_match_chunking_and_tail_preview_at_every_depth() {
    let pts: Vec<_> = [(20.0, 0.1), (20.0, 0.5), (20.0, 0.5), (32.0, 0.8), (48.0, 0.6), (60.0, 0.3), (72.0, 0.0)]
        .into_iter()
        .enumerate()
        .map(|(i, (x, p))| StrokePoint { time: i as f64 * 8.0, ..StrokePoint::new(x, 30.0, p) })
        .collect();
    for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
        for pulled_string in [false, true] {
            let b = BrushSettings { size: 20.0, pressure_size: true, smoothing: Smoothing { amount: 0.2, pulled_string, ..Default::default() }, ..brush() };
            let fmt = PixelFormat::RGBA8.with_sample(sample);
            let pre = Surface::new(fmt);
            let mut one = pre.clone();
            render_stroke(&mut one, &b, &pts, None, false, 1.0);
            for chunk in [1, 2, 4, pts.len()] {
                let mut inc = pre.clone();
                let mut r = StrokeRenderer::new(&b, Some(fmt), 1.0);
                for points in pts.chunks(chunk) {
                    r.push(points);
                    r.composite(&pre, &mut inc, None, false, false);
                }
                let mut preview = inc.clone();
                if let Some(mut tail) = r.tail_preview() {
                    tail.composite(&pre, &mut preview, None, false, false);
                }
                r.finish();
                r.composite(&pre, &mut inc, None, false, false);
                for y in 15..45 {
                    for x in 5..85 {
                        assert_eq!(one.pixel(x, y), inc.pixel(x, y), "chunk={chunk} {fmt:?} ({x},{y})");
                        assert_eq!(preview.pixel(x, y), inc.pixel(x, y), "preview changed on finish: chunk={chunk} {fmt:?} ({x},{y})");
                    }
                }
            }
        }
    }
}

#[test]
fn pose_overrides_stylus_values() {
    let b = BrushSettings {
        size: 40.0,
        pose: Pose { enabled: true, pressure: 0.5, override_pressure: true, ..Default::default() },
        shape_dynamics: ShapeDynamics { enabled: true, size: Dynamic::controlled(Control::PenPressure), ..Default::default() },
        ..brush()
    };
    let d = dabs_of(&b, &line(0.0, 50.0, 0.0));
    assert!(d.iter().all(|x| (x.radius - 10.0).abs() < 1e-4));
}

#[test]
fn chunked_rendering_matches_one_shot() {
    let b = BrushSettings {
        size: 24.0,
        seed: 9,
        shape_dynamics: ShapeDynamics { enabled: true, size: Dynamic::jitter(0.5), angle: Dynamic::jitter(1.0), ..Default::default() },
        scattering: Scattering { enabled: true, scatter: Dynamic::jitter(1.0), both_axes: true, count: 2, ..Default::default() },
        texture: Texture { enabled: true, depth: 0.5, ..Default::default() },
        color_dynamics: ColorDynamics { enabled: true, hue_jitter: 0.5, ..Default::default() },
        color: [1.0, 0.0, 0.0, 1.0],
        ..brush()
    };
    let pts: Vec<StrokePoint> = (0..60).map(|i| StrokePoint::new(20.0 + i as f64 * 4.0, 60.0 + (i as f64 * 0.3).sin() * 30.0, 1.0)).collect();
    let mut one = Surface::new(PixelFormat::RGBA8);
    let d1 = render_stroke(&mut one, &b, &pts, None, false, 1.0);
    let mut inc = Surface::new(PixelFormat::RGBA8);
    let pre = inc.clone();
    let mut r = StrokeRenderer::new(&b, Some(inc.format()), 1.0);
    for ch in pts.chunks(7) {
        r.push(ch);
        r.composite(&pre, &mut inc, None, false, false);
    }
    r.finish();
    r.composite(&pre, &mut inc, None, false, false);
    assert_eq!(d1, r.bounds());
    for y in d1.y0..d1.y1 {
        for x in d1.x0..d1.x1 {
            assert_eq!(one.pixel(x, y), inc.pixel(x, y), "({x},{y})");
        }
    }
}

#[test]
fn paints_every_depth_and_model() {
    let b = BrushSettings { size: 8.0, color: [1.0, 0.0, 0.0, 1.0], ..brush() };
    for mode in [ColorMode::Rgb, ColorMode::Grayscale, ColorMode::Cmyk] {
        for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
            for alpha in [true, false] {
                let fmt = PixelFormat::new(mode, sample, alpha);
                let mut s = Surface::with_default(fmt, &prism_raster::from_rgba(&fmt, [1.0, 1.0, 1.0, 1.0]));
                let fancy = BrushSettings {
                    shape_dynamics: ShapeDynamics { enabled: true, size: Dynamic::jitter(0.3), ..Default::default() },
                    color_dynamics: ColorDynamics { enabled: true, brightness_jitter: 0.1, ..Default::default() },
                    texture: Texture { enabled: true, depth: 0.2, ..Default::default() },
                    ..b.clone()
                };
                for br in [&b, &fancy] {
                    render_stroke(&mut s, br, &line(5.0, 40.0, 5.0), None, false, 1.0);
                }
                let c = s.rgba(20, 5);
                let expect = prism_raster::to_rgba(&fmt, &prism_raster::from_rgba(&fmt, [1.0, 0.0, 0.0, 1.0]));
                assert!((c[0] - expect[0]).abs() < 0.15 && (c[1] - expect[1]).abs() < 0.12, "{fmt:?} {c:?} vs {expect:?}");
                assert_eq!(s.pixel(20, 30), s.pixel(5000, 5000), "{fmt:?} untouched");
            }
        }
    }
}

#[test]
fn blend_mode_and_dissolve() {
    let mut s = Surface::new(PixelFormat::RGBA32F);
    s.fill_rect(Rect::new(0, 0, 100, 20), &[0.5, 0.5, 0.5, 1.0]);
    let b = BrushSettings { size: 10.0, color: [0.5, 0.5, 0.5, 1.0], mode: BlendMode::Multiply, ..brush() };
    render_stroke(&mut s, &b, &line(10.0, 90.0, 10.0), None, false, 1.0);
    assert!((s.rgba(50, 10)[0] - 0.25).abs() < 1e-4);
    let mut s = Surface::new(PixelFormat::RGBA32F);
    let b = BrushSettings { size: 30.0, opacity: 0.5, mode: BlendMode::Dissolve, ..brush() };
    render_stroke(&mut s, &b, &line(20.0, 80.0, 20.0), None, false, 1.0);
    let vals: Vec<f32> = (30..70).map(|x| s.rgba(x, 20)[3]).collect();
    assert!(vals.iter().all(|&v| v == 0.0 || v == 1.0) && vals.contains(&0.0) && vals.contains(&1.0));
}

#[test]
fn presets_render_and_round_trip() {
    let presets = crate::presets::builtin();
    assert!(presets.len() >= 12);
    for p in &presets {
        let j = serde_json::to_string(p).unwrap();
        let back: BrushPreset = serde_json::from_str(&j).unwrap();
        assert_eq!(&back, p, "{}", p.name);
        let mut s = Surface::new(PixelFormat::RGBA8);
        let pts: Vec<StrokePoint> = (0..20).map(|i| StrokePoint { time: i as f64 * 16.0, ..StrokePoint::new(40.0 + i as f64 * 8.0, 60.0, 0.8) }).collect();
        let dmg = render_stroke(&mut s, &p.brush, &pts, None, false, 1.0);
        assert!(!dmg.is_empty(), "{}", p.name);
        assert!(alpha_sum(&s, dmg) > 10.0, "{} painted nothing", p.name);
    }
    // Partial JSON fills defaults.
    let b: BrushSettings = serde_json::from_str(r#"{"size": 50, "scattering": {"enabled": true, "scatter": {"jitter": 2}}, "pressure_size": false}"#).unwrap();
    assert_eq!(b.size, 50.0);
    assert!(b.scattering.enabled && b.scattering.count == 1 && !b.pressure_size);
    assert_eq!(b.hardness, 1.0);
}

#[test]
fn protect_texture_keeps_pattern() {
    let presets = crate::presets::builtin();
    let chalk = crate::presets::find(&presets, "chalk").unwrap().brush.clone();
    let canvas = crate::presets::find(&presets, "Canvas Texture").unwrap().brush.clone();
    let cur = BrushSettings { protect_texture: true, ..chalk.clone() };
    let next = canvas.clone().with_protected_texture(&cur);
    assert_eq!(next.texture.pattern, chalk.texture.pattern);
    assert_eq!(next.texture.mode, canvas.texture.mode);
    assert_eq!(canvas.clone().with_protected_texture(&chalk).texture.pattern, canvas.texture.pattern);
}

#[test]
fn tail_preview_shows_the_stroke_as_finishing_it_would() {
    // Live previews draw the smoothing catch-up tail before the stroke ends: compositing the
    // tail preview over the incremental composite gives exactly the finished stroke.
    let fmt = PixelFormat::new(ColorMode::Rgb, SampleType::U16, true);
    let b = BrushSettings { size: 9.0, smoothing: Smoothing { amount: 0.7, catch_up_on_end: true, ..Default::default() }, ..brush() };
    let pts: Vec<StrokePoint> = (0..12).map(|i| StrokePoint::new(5.0 + i as f64 * 9.0, 20.0 + (i % 3) as f64 * 7.0, 1.0)).collect();
    let pre = Surface::new(fmt);
    let mut live = pre.clone();
    let mut r = StrokeRenderer::new(&b, Some(fmt), 1.0);
    r.push(&pts);
    r.composite(&pre, &mut live, None, false, false);
    let mut tail = r.tail_preview().expect("the brush lags: there is a tail");
    tail.composite(&pre, &mut live, None, false, false);
    let mut done = pre.clone();
    render_stroke(&mut done, &b, &pts, None, false, 1.0);
    assert!((0..60).all(|y| (0..120).all(|x| live.rgba(x, y) == done.rgba(x, y))));
    // Without smoothing (and past the first dab) finishing adds nothing.
    let mut r = StrokeRenderer::new(&brush(), Some(fmt), 1.0);
    r.push(&pts);
    assert!(r.tail_preview().is_none());
}

// ---------- Tilt Scale, Brush Projection, speed spacing, locks, mixer transfer ----------

/// Coverage extent (pixels above half coverage) of a rasterised dab along x and y through its centre.
fn extents(b: &BrushSettings, d: &Dab) -> (usize, usize) {
    let r = raster(b, d);
    let (cx, cy) = (d.center.x.floor() as i32, d.center.y.floor() as i32);
    let w = (r.0.x0..r.0.x1).filter(|&x| at(&r, x, cy) > 0.5).count();
    let h = (r.0.y0..r.0.y1).filter(|&y| at(&r, cx, y) > 0.5).count();
    (w, h)
}

fn pen(x: f64, y: f64, tilt_x: f32, tilt_y: f32, rotation: f32) -> StrokePoint {
    StrokePoint { tilt_x, tilt_y, rotation, ..StrokePoint::new(x, y, 1.0) }
}

#[test]
fn tilt_scale_stretches_the_tip_height_with_pen_tilt() {
    let mk = |scale: f32| BrushSettings {
        size: 40.0,
        shape_dynamics: ShapeDynamics { enabled: true, size: Dynamic::controlled(Control::PenTilt), tilt_scale: scale, ..Default::default() },
        ..brush()
    };
    let upright = [pen(50.0, 50.0, 0.0, 0.0, 0.0)];
    let half = [pen(50.0, 50.0, 30.0, 0.0, 0.0)];
    let full = [pen(50.0, 50.0, 0.0, 60.0, 0.0)];
    // 0 % (the default) and an upright pen leave the tip alone.
    assert_eq!(dabs_of(&mk(0.0), &full)[0].tall, 1.0);
    assert_eq!(dabs_of(&mk(2.0), &upright)[0].tall, 1.0);
    // Photoshop, measured on a 60 px tip: 79.2, 98.9 … 178.1 px tall at 10°, 20° … 60° with
    // 200 % (the width stays 59.4), and 118.7 px at 60° with 100 %: height × (1 + scale × f).
    for (scale, pts, tall) in [(2.0, &half, 2.0), (2.0, &full, 3.0), (1.0, &full, 2.0), (1.0, &half, 1.5)] {
        let d = dabs_of(&mk(scale), pts)[0];
        assert!((d.tall - tall).abs() < 1e-4 && d.roundness == 1.0 && d.radius == 20.0, "{scale} {d:?}");
    }
    // The stretched tip is as wide as before and that much taller (upright: the tip isn't turned).
    let d = dabs_of(&mk(2.0), &full)[0];
    let (w, h) = extents(&mk(2.0), &d);
    assert!((w as i32 - 40).abs() <= 1 && (h as i32 - 120).abs() <= 2, "{w}×{h}");
    // On a flat tip turned by the pen's lean, the height is stretched towards the lean: twice a
    // 40 % tip's height at half tilt, and past its width at full tilt.
    let flat = |pts: &[StrokePoint]| {
        let mut b = mk(2.0);
        b.size = 50.0;
        b.roundness = 0.4;
        b.shape_dynamics.angle = Dynamic::controlled(Control::PenTilt);
        let d = dabs_of(&b, pts)[0];
        extents(&b, &d)
    };
    let (w, h) = flat(&half);
    assert!((w as i32 - 40).abs() <= 1 && (h as i32 - 50).abs() <= 1, "{w}×{h}");
    let (w, h) = flat(&[pen(50.0, 50.0, 60.0, 0.0, 0.0)]);
    assert!((w as i32 - 60).abs() <= 2 && (h as i32 - 50).abs() <= 1, "{w}×{h}");
    // Only with the size control on Pen Tilt (Photoshop greys the slider otherwise).
    let mut b = mk(2.0);
    b.shape_dynamics.size.control = Control::PenPressure;
    assert_eq!(dabs_of(&b, &full)[0].tall, 1.0);
    // A hostile scale or dab neither panics nor asks for an endless rectangle.
    let mut b = mk(f32::NAN);
    assert_eq!(dabs_of(&b, &full)[0].tall, 1.0);
    b.shape_dynamics.tilt_scale = 1e9;
    assert_eq!(dabs_of(&b, &full)[0].tall, 3.0);
    let ctx = BrushContext::new(&mk(2.0));
    for tall in [f32::NAN, f32::INFINITY, -4.0, 0.0, 1e30] {
        let d = Dab { tall, proj_scale: tall, proj_cross: tall, proj_angle: tall, ..Dab::round(Point::new(50.0, 50.0), 20.0, 1.0) };
        let r = ctx.dab_rect(&d, false);
        assert!(r.width() <= 2000 && r.height() <= 2000, "{tall}: {r:?}");
        let mut out = Vec::new();
        ctx.rasterize(&d, false, r, &mut out);
        assert!(out.iter().all(|v| v.is_finite()), "{tall}");
    }
}

#[test]
fn brush_projection_stretches_away_from_the_lean_and_turns_with_rotation() {
    let mk = |on: bool| BrushSettings { size: 60.0, shape_dynamics: ShapeDynamics { enabled: true, brush_projection: on, ..Default::default() }, ..brush() };
    // Photoshop, measured on a 60 px round tip (59.4 px by its moments), as the footprint's
    // length along the lean, width across it and the distance its centre moves away from the
    // lean: 40° → 84.8 × 60.9, 9.4 px; 60° (full tilt) → 178.4 × 68.2, 43.7 px; 60° over both
    // axes → 117.1 × 63.2, 20.0 px.
    let diagonal = 60.0 / std::f32::consts::SQRT_2;
    for (tilt_x, tilt_y, along, across, shift) in [(40.0, 0.0, 84.8, 60.9, 9.4), (60.0, 0.0, 178.4, 68.2, 43.7), (diagonal, diagonal, 117.1, 63.2, 20.0)] {
        let d = dabs_of(&mk(true), &[pen(200.0, 200.0, tilt_x, tilt_y, 0.0)])[0];
        assert!((d.proj_scale * 59.4 - along).abs() < 1.5, "{tilt_x},{tilt_y}: along {}", d.proj_scale * 59.4);
        assert!((d.proj_cross * 59.4 - across).abs() < 0.6, "{tilt_x},{tilt_y}: across {}", d.proj_cross * 59.4);
        let moved = (d.center.x - 200.0).hypot(d.center.y - 200.0);
        assert!((moved - shift).abs() < 0.8, "{tilt_x},{tilt_y}: moved {moved}");
        // Away from the lean: left for a pen leaning right, up-left for one leaning down-right.
        assert!(d.center.x < 200.0 && (tilt_y == 0.0 || d.center.y < 200.0), "{d:?}");
    }
    // Leaning right at 40°: the footprint is that much longer along x, about as tall as before.
    let d = dabs_of(&mk(true), &[pen(200.0, 200.0, 40.0, 0.0, 0.0)])[0];
    let (w, h) = extents(&mk(true), &d);
    assert!((w as i32 - 85).abs() <= 2 && (h as i32 - 61).abs() <= 2, "{w}×{h}");
    // Leaning up the screen instead: longer along y.
    let d = dabs_of(&mk(true), &[pen(200.0, 200.0, 0.0, -40.0, 0.0)])[0];
    let (w, h) = extents(&mk(true), &d);
    assert!((w as i32 - 61).abs() <= 2 && (h as i32 - 85).abs() <= 2 && d.center.y > 200.0, "{w}×{h} {d:?}");
    // Off, or an upright pen: the tilt doesn't touch the tip.
    let d = dabs_of(&mk(false), &[pen(200.0, 200.0, 40.0, 0.0, 0.0)])[0];
    assert_eq!((d.proj_scale, d.proj_cross, d.angle, d.center.x), (1.0, 1.0, 0.0, 200.0));
    assert_eq!(extents(&mk(false), &d), (60, 60));
    let d = dabs_of(&mk(true), &[pen(200.0, 200.0, 0.0, 0.0, 0.0)])[0];
    assert_eq!((d.proj_scale, d.proj_cross, d.center.x), (1.0, 1.0, 200.0));
    // Tilt past the device's range is held at full tilt (no endless footprint).
    let d = dabs_of(&mk(true), &[pen(200.0, 200.0, 90.0, 90.0, 0.0)])[0];
    assert!(d.proj_scale.is_finite() && d.proj_scale < 3.5 && d.center.x.is_finite(), "{d:?}");
    // Barrel rotation turns the tip (an elliptical one shows it).
    let mut b = mk(true);
    b.roundness = 0.5;
    let d = dabs_of(&b, &[pen(50.0, 50.0, 0.0, 0.0, 90.0)])[0];
    assert!((d.angle.to_degrees() - 90.0).abs() < 1e-3);
    let (w, h) = extents(&b, &d);
    assert!(w < h, "{w}×{h}");
    // Dual-brush dabs are never projected.
    let ctx = BrushContext::new(&mk(true));
    let dd = Dab { proj_scale: 2.0, proj_cross: 1.2, tall: 2.0, ..Dab::round(Point::new(50.0, 50.0), 20.0, 1.0) };
    let (r, mut a, mut c) = (ctx.dab_rect(&dd, true), Vec::new(), Vec::new());
    ctx.rasterize(&dd, true, r, &mut a);
    ctx.rasterize(&Dab { proj_scale: 1.0, proj_cross: 1.0, tall: 1.0, ..dd }, true, r, &mut c);
    assert_eq!(a, c);
}

#[test]
fn spacing_off_spaces_dabs_by_pointer_speed() {
    let mut b = BrushSettings { size: 20.0, spacing_enabled: false, ..brush() };
    let timed = |ms: f64| vec![StrokePoint { time: 0.0, ..StrokePoint::new(0.0, 10.0, 1.0) }, StrokePoint { time: ms, ..StrokePoint::new(100.0, 10.0, 1.0) }];
    // 100 px in 400 ms: a dab every 8 ms = every 2 px; in 40 ms: every 20 px.
    let slow = dabs_of(&b, &timed(400.0)).len();
    let fast = dabs_of(&b, &timed(40.0)).len();
    assert_eq!((slow, fast), (51, 6));
    // Never denser than half a pixel, however slow.
    assert!(dabs_of(&b, &timed(1.0e9)).len() <= 201);
    // No timestamps (a ⇧-click line): spaced by distance like Spacing on, not a dab per point.
    let pts = [StrokePoint::new(0.0, 10.0, 1.0), StrokePoint::new(90.0, 10.0, 1.0), StrokePoint::new(100.0, 10.0, 1.0)];
    let checked = BrushSettings { spacing_enabled: true, ..b.clone() };
    assert_eq!(dabs_of(&b, &pts).len(), dabs_of(&checked, &pts).len());
    assert!(dabs_of(&b, &pts).len() > 3);
    // Checked: fixed spacing (25 % of 20 px = 5 px) whatever the speed.
    b.spacing_enabled = true;
    assert_eq!(dabs_of(&b, &timed(400.0)).len(), dabs_of(&b, &timed(40.0)).len());
    // Chunked input gives the same dabs.
    b.spacing_enabled = false;
    let pts: Vec<StrokePoint> = (0..20).map(|i| StrokePoint { time: f64::from(i) * 13.0, ..StrokePoint::new(f64::from(i) * 7.0, 10.0, 1.0) }).collect();
    let one = dabs_of(&b, &pts);
    let mut g = crate::dynamics::DabGenerator::new(&b, 1.0);
    let (mut out, mut dual) = (Vec::new(), Vec::new());
    for c in pts.chunks(3) {
        g.push(c, &mut out, &mut dual);
    }
    g.finish(&mut out, &mut dual);
    assert_eq!(one, out);
}

#[test]
fn locked_sections_survive_picking_a_preset() {
    let presets = crate::presets::builtin();
    let chalk = crate::presets::find(&presets, "chalk").unwrap().brush.clone();
    let mut cur = BrushSettings {
        scattering: Scattering { enabled: true, count: 5, ..Default::default() },
        transfer: Transfer { enabled: true, wetness: Dynamic::jitter(0.4), ..Default::default() },
        noise: true,
        ..brush()
    };
    // Unlocked: the preset's sections win.
    let next = chalk.clone().picked_over(&cur);
    assert_eq!(next.scattering, chalk.scattering);
    assert_eq!(next.noise, chalk.noise);
    // Locked: the current sections stay, and so do the locks.
    cur.locks = SectionLocks { scattering: true, transfer: true, noise: true, ..Default::default() };
    let next = chalk.clone().picked_over(&cur);
    assert_eq!(next.scattering, cur.scattering);
    assert_eq!(next.transfer, cur.transfer);
    assert!(next.noise);
    assert_eq!(next.locks, cur.locks);
    // Unlocked sections still come from the preset.
    assert_eq!(next.texture, chalk.texture);
    assert_eq!(next.tip, chalk.tip);
}

#[test]
fn transfer_wetness_and_mix_vary_per_dab() {
    let b = BrushSettings {
        transfer: Transfer {
            enabled: true,
            wetness: Dynamic::controlled(Control::PenPressure),
            mix: Dynamic { jitter: 1.0, minimum: 0.25, ..Default::default() },
            ..Default::default()
        },
        ..brush()
    };
    let pts = [StrokePoint::new(0.0, 0.0, 0.3), StrokePoint::new(60.0, 0.0, 0.3)];
    let d = dabs_of(&b, &pts);
    assert!(d.iter().all(|x| (x.wet - 0.3).abs() < 1e-5));
    assert!(d.iter().all(|x| (0.25..=1.0).contains(&x.mix)) && d.iter().any(|x| x.mix < 0.9));
    // Transfer off: as set.
    let d = dabs_of(&brush(), &pts);
    assert!(d.iter().all(|x| x.wet == 1.0 && x.mix == 1.0));
    // New fields round-trip and old JSON loads with neutral values.
    let full = BrushSettings {
        spacing_enabled: false,
        shape_dynamics: ShapeDynamics { tilt_scale: 1.5, brush_projection: true, ..Default::default() },
        locks: SectionLocks { texture: true, ..Default::default() },
        mixer: crate::mixer::MixerSettings { wet: 0.9, sample_all_layers: true, ..Default::default() },
        ..b
    };
    let back: BrushSettings = serde_json::from_value(serde_json::to_value(&full).unwrap()).unwrap();
    assert_eq!(back, full);
    let old: BrushSettings = serde_json::from_str(r#"{"size": 12, "shapeDynamics": {"enabled": true}, "transfer": {"enabled": true}}"#).unwrap();
    assert!(old.spacing_enabled && !old.shape_dynamics.brush_projection && old.shape_dynamics.tilt_scale == 0.0 && old.locks == SectionLocks::default());
    assert_eq!(old.mixer, crate::mixer::MixerSettings::default());
}

/// Primary and Dual Brush dabs of a stroke (the generator, as the renderer drives it).
fn all_dabs(b: &BrushSettings, pts: &[StrokePoint]) -> (Vec<Dab>, Vec<Dab>) {
    let mut g = crate::dynamics::DabGenerator::new(b, 1.0);
    let (mut dabs, mut duals) = (Vec::new(), Vec::new());
    g.push(pts, &mut dabs, &mut duals);
    g.finish(&mut dabs, &mut duals);
    (dabs, duals)
}

/// A Scatter amount far beyond the 1000 % maximum (or non-finite), on the primary tip or the
/// Dual Brush, used to push dab centres to infinity and overflow the dab rectangle (#977). The
/// renderer caps it at the maximum, so dabs stay finite and within reach, and painting works at
/// every bit depth.
#[test]
fn huge_scatter_is_capped_and_renders_at_every_depth() {
    let pts = line(10.0, 40.0, 10.0);
    let with = |j: f32| BrushSettings {
        size: 20.0,
        scattering: Scattering { enabled: true, scatter: Dynamic::jitter(j), both_axes: true, count: 4, ..Default::default() },
        dual_brush: DualBrush { enabled: true, size: 6.0, scatter: j, both_axes: true, ..Default::default() },
        ..brush()
    };
    let capped = all_dabs(&with(MAX_SCATTER), &pts);
    // Primary reach: MAX_SCATTER radii of 10 px; dual reach: MAX_SCATTER radii of 3 px.
    let near = |ds: &[Dab], r: f64| ds.iter().all(|d| (d.center.x - 25.0).abs() <= 15.0 + r && (d.center.y - 10.0).abs() <= r);
    assert!(near(&capped.0, f64::from(MAX_SCATTER) * 10.0) && near(&capped.1, f64::from(MAX_SCATTER) * 3.0));
    for j in [MAX_SCATTER + 0.01, 1e6, 1e38, f32::MAX, f32::INFINITY] {
        let b = with(j);
        assert_eq!(all_dabs(&b, &pts), capped, "scatter {j} paints like the maximum");
        let ctx = BrushContext::new(&b);
        // Radius 10 plus the hard edge's tail, plus a pixel of slack on each side.
        let side = 2 * ((10.0 + crate::Falloff::new(1.0, 10.0).reach_past_edge()).ceil() as u32 + 1) + 1;
        for d in &capped.0 {
            let r = ctx.dab_rect(d, false);
            assert!(!r.is_empty() && r.width() <= side && r.height() <= side, "{r:?}");
        }
        for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
            let mut s = Surface::new(PixelFormat::new(ColorMode::Rgb, sample, true));
            let damage = render_stroke(&mut s, &b, &pts, None, false, 1.0);
            assert!(!damage.is_empty() && damage.x0 > -200 && damage.x1 < 250, "scatter {j} at {sample:?}: {damage:?}");
        }
    }
    // A NaN amount scatters nothing, as a zero amount does.
    let none = all_dabs(&with(0.0), &pts);
    assert_eq!(all_dabs(&with(f32::NAN), &pts), none);
    assert!(none.0.iter().all(|d| d.center.y == 10.0));
}

/// Control: an ordinary Scatter amount above 100 % still scatters, unchanged by the cap (#977).
#[test]
fn ordinary_scatter_is_unchanged_by_the_cap() {
    let b = BrushSettings {
        size: 20.0,
        scattering: Scattering { enabled: true, scatter: Dynamic::jitter(2.0), both_axes: true, count: 3, ..Default::default() },
        dual_brush: DualBrush { enabled: true, size: 6.0, scatter: 1.5, both_axes: true, ..Default::default() },
        ..brush()
    };
    assert_eq!(b.bounded_for_render(), b);
    let (dabs, duals) = all_dabs(&b, &line(10.0, 200.0, 50.0));
    assert!(dabs.iter().any(|d| (d.center.y - 50.0).abs() > 10.0) && dabs.iter().all(|d| (d.center.y - 50.0).abs() <= 20.0));
    assert!(duals.iter().any(|d| (d.center.y - 50.0).abs() > 1.0) && duals.iter().all(|d| (d.center.y - 50.0).abs() <= 4.5));
}

/// The dab rectangle of a hostile centre (non-finite or beyond `i32`), from a direct caller of the
/// public API, saturates instead of overflowing (#977).
#[test]
fn dab_rect_of_a_far_or_non_finite_centre_does_not_overflow() {
    let ctx = BrushContext::new(&brush());
    for c in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 1e300, -1e300, f64::from(i32::MAX), f64::from(i32::MIN)] {
        let d = Dab::round(Point::new(c, c), 10.0, 1.0);
        for r in [ctx.dab_rect(&d, false), ctx.dab_rect(&d, true), crate::retouch::dab_rect(&d, 1.0), crate::retouch::dab_rect(&d, 0.0)] {
            assert!(r.x0 <= r.x1 && r.y0 <= r.y1, "centre {c}: {r:?}");
        }
    }
    let huge = Dab::round(Point::new(5.0, 5.0), f32::INFINITY, 1.0);
    for hardness in [1.0, 0.0] {
        let r = crate::retouch::dab_rect(&huge, hardness);
        assert!(r.x0 <= r.x1 && r.y0 <= r.y1, "{r:?}");
    }
}

/// The rasterizer's computed tips are exactly the texel model: texels at whole-pixel offsets from
/// the dab centre (the relative radius on the ellipse, the first-order signed distance to its edge,
/// `Falloff::at`) placed bilinearly; its shortcuts (empty beyond the tail, full inside) change
/// nothing. Tips narrower than their tail (1 px) included.
#[test]
fn computed_tips_are_bilinearly_placed_texels() {
    for (size, hardness, roundness, angle) in
        [(1.0f32, 1.0f32, 1.0f32, 0.0f32), (3.0, 1.0, 1.0, 0.0), (9.0, 0.3, 1.0, 0.0), (60.0, 1.0, 0.2, 30.0), (40.0, 0.0, 0.5, -70.0)]
    {
        let b = BrushSettings { size, hardness, roundness, ..brush() };
        let ctx = BrushContext::new(&b);
        for centre in [Point::new(20.0, 20.0), Point::new(20.5, 20.5), Point::new(20.3, 20.7)] {
            let mut d = Dab::round(centre, size / 2.0, 1.0);
            d.roundness = roundness;
            d.angle = angle.to_radians();
            let rect = ctx.dab_rect(&d, false);
            let mut got = Vec::new();
            ctx.rasterize(&d, false, rect, &mut got);
            let (r, ro) = (d.radius, d.roundness.max(0.5 / d.radius).min(1.0));
            let rm = (r * ro).max(0.5);
            let (major, (sn, cs)) = (rm / ro, d.angle.sin_cos());
            let falloff = crate::Falloff::new(hardness, rm);
            // Texel at offset (tx, ty) from the centre (y down).
            let texel = |tx: f32, ty: f32| {
                let (dx, dy) = (tx, -ty);
                let (u, w) = (dx * cs + dy * sn, -dx * sn + dy * cs);
                let (qu, qv) = (u / major, w / rm);
                let q = (qu * qu + qv * qv).sqrt();
                let g = if q > 1e-6 { ((qu / major).powi(2) + (qv / rm).powi(2)).sqrt() / q } else { 0.0 };
                falloff.at(q, if g > 0.0 { (q - 1.0) / g } else { -rm })
            };
            for (i, v) in got.iter().enumerate() {
                let (x, y) = (rect.x0 + (i as u32 % rect.width()) as i32, rect.y0 + (i as u32 / rect.width()) as i32);
                let (dx, dy) = (x as f32 + 0.5 - centre.x as f32, y as f32 + 0.5 - centre.y as f32);
                let (tx, ty) = (dx.floor(), dy.floor());
                let (fx, fy) = (dx - tx, dy - ty);
                let top = texel(tx, ty) * (1.0 - fx) + texel(tx + 1.0, ty) * fx;
                let bottom = texel(tx, ty + 1.0) * (1.0 - fx) + texel(tx + 1.0, ty + 1.0) * fx;
                let want = top * (1.0 - fy) + bottom * fy;
                assert!((v - want).abs() < 1e-5, "size {size} round {roundness} at {centre:?} pixel ({x}, {y}): {v} vs {want}");
            }
        }
    }
}

/// Flow and Opacity apply as Photoshop's 8-bit levels (halves up), whatever the document depth.
#[test]
fn flow_and_opacity_apply_as_photoshop_levels() {
    use crate::brush::photoshop_level;
    for (pct, level) in [(1.0f32, 3.0f32), (2.0, 5.0), (3.0, 8.0), (10.0, 26.0), (30.0, 77.0), (50.0, 128.0), (100.0, 255.0), (0.0, 0.0)] {
        assert_eq!(photoshop_level(pct / 100.0), level / 255.0, "{pct} %");
    }
    assert_eq!(photoshop_level(f32::NAN), 0.0);
    assert_eq!(photoshop_level(2.0), 1.0);
    let b = BrushSettings { flow: 0.01, opacity: 0.5, ..brush() }.bounded_for_render();
    assert_eq!((b.flow, b.opacity), (3.0 / 255.0, 128.0 / 255.0));
}

#[test]
fn sequence_tips_alternate_by_dab_and_survive_json() {
    use crate::{BrushContext, Dab};
    let b = BrushSettings { tip: TipShape::Sequence(vec![GrayTile::from_fn(4, 4, |_, _| 1.0), GrayTile::from_fn(4, 4, |_, _| 0.0)]), ..brush() };
    let cx = BrushContext::new(&b);
    let mut dab = Dab::round(prism_geom::Point::new(10.0, 10.0), 4.0, 1.0);
    let mut pixels = Vec::new();
    for index in [0, 1, 2] {
        dab.index = index;
        cx.rasterize(&dab, false, cx.dab_rect(&dab, false), &mut pixels);
        assert_eq!(pixels.iter().any(|v| *v > 0.5), index != 1);
    }
    let bytes = serde_json::to_vec(&b).unwrap();
    assert_eq!(serde_json::from_slice::<BrushSettings>(&bytes).unwrap(), b);
    let empty = BrushSettings { tip: TipShape::Sequence(vec![]), ..brush() };
    let cx = BrushContext::new(&empty);
    cx.rasterize(&dab, false, cx.dab_rect(&dab, false), &mut pixels);
}

/// Merging sampled sequences must retain rotated corners and computed soft-tip tails alike.
#[test]
fn sequence_and_round_tip_bounds_preserve_all_coverage() {
    for dual in [false, true] {
        for tip in [TipShape::Round, TipShape::Sequence(vec![GrayTile::from_fn(16, 16, |_, _| 1.0)])] {
            let mut b = brush();
            b.hardness = 0.0;
            b.tip = tip.clone();
            b.dual_brush.enabled = dual;
            b.dual_brush.hardness = 0.0;
            b.dual_brush.tip = tip;
            let cx = BrushContext::new(&b);
            let mut dab = Dab::round(Point::new(32.25, 32.75), 16.0, 1.0);
            dab.angle = std::f32::consts::FRAC_PI_4;
            let bounds = cx.dab_rect(&dab, dual);
            let wide = Rect::new(-16, -16, 80, 80);
            let mut pixels = Vec::new();
            cx.rasterize(&dab, dual, wide, &mut pixels);
            let mut beyond_radius = false;
            for y in wide.y0..wide.y1 {
                for x in wide.x0..wide.x1 {
                    let value = pixels[((y - wide.y0) as u32 * wide.width() + (x - wide.x0) as u32) as usize];
                    if value > 0.0 {
                        assert!(bounds.contains(x, y), "clipped ({x},{y}), dual={dual}, tip={:?}", b.tip);
                        beyond_radius |= (x as f64 - dab.center.x).abs() > f64::from(dab.radius);
                    }
                }
            }
            assert!(beyond_radius, "fixture must exercise coverage outside the nominal radius");
        }
    }
}

#[test]
fn csp_tilt_response_scales_size_by_altitude_and_mouse_is_vertical() {
    let curve = PressureCurve::new(vec![[0.0, 1.0], [0.5, 1.0], [0.8, 0.0], [1.0, 0.0]]).unwrap();
    let tilt = CspTilt::new(0.5, 1.0, curve.clone()).unwrap();
    let b = BrushSettings {
        size: 20.0,
        shape_dynamics: ShapeDynamics { enabled: true, size: Dynamic { csp_tilt: Some(tilt.clone()), ..Default::default() }, ..Default::default() },
        ..brush()
    };
    let at = |tilt_x: f32| dabs_of(&b, &[StrokePoint { tilt_x, ..StrokePoint::new(10.0, 10.0, 1.0) }])[0].radius * 2.0;
    assert!((at(0.0) - 10.0).abs() < 1e-4, "mouse or vertical pen: input 1, response 0, 50%");
    assert!((at(90.0) - 20.0).abs() < 1e-4, "horizontal pen: input 0, response 1, 100%");
    // Unordered values are valid (the source interpolates either way); non-finite or huge ones are not.
    assert!(CspTilt::new(1.5, 0.2, curve.clone()).is_ok());
    for (lo, hi) in [(f32::NAN, 1.0), (0.5, 11.0), (-0.1, 1.0)] {
        assert!(CspTilt::new(lo, hi, curve.clone()).is_err());
    }
    let json = serde_json::to_string(&tilt).unwrap();
    assert_eq!(serde_json::from_str::<CspTilt>(&json).unwrap(), tilt);
    assert!(serde_json::from_str::<CspTilt>(&json.replace("0.5", "9.0")).is_err());
}

#[test]
fn csp_spray_size_ratio_follows_the_brush_size() {
    let b = BrushSettings { size: 50.0, csp_spray: Some(crate::CspSpray { count: 4, size: 3.0, size_ratio: Some(0.2), ..Default::default() }), ..brush() };
    let points = line(0.0, 0.0, 10.0);
    assert!(dabs_of(&b, &points).iter().all(|d| (d.radius - 5.0).abs() < 1e-4), "particle diameter 0.2 × 50");
    let resized = BrushSettings { size: 20.0, ..b.clone() };
    assert!(dabs_of(&resized, &points).iter().all(|d| (d.radius - 2.0).abs() < 1e-4));
    // Hostile ratios fall back to the stored particle size.
    for k in [f32::NAN, -1.0, 0.0] {
        let mut hostile = b.clone();
        hostile.csp_spray.as_mut().unwrap().size_ratio = Some(k);
        assert!(dabs_of(&hostile, &points).iter().all(|d| (d.radius - 1.5).abs() < 1e-4), "{k}");
    }
}

#[test]
fn csp_random_scales_each_dab_between_its_minimum_and_full_size() {
    let size = Dynamic { csp_random: Some(0.5), ..Default::default() };
    let b = BrushSettings { size: 40.0, spacing: 0.05, shape_dynamics: crate::ShapeDynamics { enabled: true, size, ..Default::default() }, ..brush() };
    let d = dabs_of(&b, &line(0.0, 400.0, 10.0));
    let radii: Vec<f32> = d.iter().map(|d| d.radius).collect();
    assert!(radii.iter().all(|r| (10.0 - 1e-3..=20.0 + 1e-3).contains(r)), "{radii:?}");
    assert!(radii.iter().any(|r| *r < 15.0) && radii.iter().any(|r| *r > 15.0), "random sizes, not one size");
    assert_eq!(serde_json::from_value::<Dynamic>(serde_json::to_value(&b.shape_dynamics.size).unwrap()).unwrap().csp_random, Some(0.5));
}

/// CLIP STUDIO PAINT with a 700 px colour tip drawn 78 px across (가을낙엽_낙엽): medium and
/// strong anti-aliasing keep the tip's thin dark outline (docs/sut-analysis.md › Image tip
/// anti-aliasing). They read the mip level at least twice the dab's size; a level at or below the
/// dab's size washes a thin line out.
#[test]
fn csp_image_tip_anti_aliasing_keeps_a_thin_line() {
    // A 512 px tip holding a ring 16 texels wide, drawn 64 px across: the ring is 2 px wide.
    let ring = GrayTile::from_fn(512, 512, |x, y| {
        let r = (x as f32 - 255.5).hypot(y as f32 - 255.5);
        if (200.0..216.0).contains(&r) { 1.0 } else { 0.0 }
    });
    let peak = |level: u8| {
        let b = BrushSettings { size: 64.0, pressure_size: false, csp_anti_alias: Some(level), tip: TipShape::Sampled(ring.clone()), ..brush() };
        let s = paint(&b, &[StrokePoint::new(50.0, 50.0, 1.0)], 100, 100);
        (0..100).map(|x| s.rgba(x, 50)[3]).fold(0.0, f32::max)
    };
    for level in 0..=3 {
        assert!(peak(level) > 0.95, "level {level}: {}", peak(level));
    }
    // Medium and strong still smooth the edge: some pixels are partly covered.
    let b = BrushSettings { size: 64.0, pressure_size: false, csp_anti_alias: Some(3), tip: TipShape::Sampled(ring.clone()), ..brush() };
    let s = paint(&b, &[StrokePoint::new(50.0, 50.0, 1.0)], 100, 100);
    assert!((0..100).any(|y| (0..100).any(|x| (0.05..0.95).contains(&s.rgba(x, y)[3]))));
}

/// CLIP STUDIO PAINT, 가을낙엽_낙엽 (docs/sut-analysis.md › 가을낙엽): a brush whose tip turns
/// with the direction of the line lays nothing for a tap, and a stroke ends with its last spaced
/// dab: the stabilizer's pen-up samples lay nothing in place.
#[test]
fn csp_line_following_brush_ignores_taps_and_does_not_pile_dabs_at_pen_up() {
    let mut follows = BrushSettings {
        size: 50.0,
        spacing: 1.0,
        pressure_size: false,
        csp_correction: true,
        csp_stabilizer: Some(crate::CspStabilizer { level: 5, ..Default::default() }),
        ..brush()
    };
    follows.shape_dynamics.enabled = true;
    follows.shape_dynamics.angle.control = Control::Direction;
    assert!(follows.csp_follows_line());
    let dabs = |b: &BrushSettings, pts: &[StrokePoint]| {
        let mut g = crate::dynamics::DabGenerator::new(b, 1.0);
        let (mut dabs, mut dual) = (Vec::new(), Vec::new());
        g.push(pts, &mut dabs, &mut dual);
        g.finish(&mut dabs, &mut dual);
        dabs
    };
    let at = |x: f64, pressure: f32, time: f64| StrokePoint { time, ..StrokePoint::new(x, 100.0, pressure) };
    // Taps: one sample, and a pen pressed harder in place.
    assert!(dabs(&follows, &[at(100.0, 1.0, 0.0)]).is_empty());
    let pressed: Vec<_> = (0..20).map(|i| at(100.0, 0.05 * f32::from(i as u8 + 1), f64::from(i) * 8.0)).collect();
    assert!(dabs(&follows, &pressed).is_empty());
    // A 500 px line: a dab every 50 px and nothing extra where the pen lifts.
    let line: Vec<_> = (0..=125).map(|i| at(100.0 + f64::from(i) * 4.0, 1.0, f64::from(i) * 8.0)).collect();
    let laid = dabs(&follows, &line);
    assert!((10..=11).contains(&laid.len()), "{}", laid.len());
    for pair in laid.windows(2) {
        assert!((pair[1].center.x - pair[0].center.x) > 40.0, "{:?}", laid.iter().map(|d| d.center.x).collect::<Vec<_>>());
    }
    // The same brush without the direction input still draws its tap, and a Photoshop brush
    // (no CSP correction) still lays a dab for a pressure change in place.
    let mut fixed = follows.clone();
    fixed.shape_dynamics.angle.control = Control::Off;
    assert_eq!(dabs(&fixed, &[at(100.0, 1.0, 0.0)]).len(), 1);
    // With post correction CLIP STUDIO draws the tap too (Chainmail 1 and 2 2-C, measured).
    let corrected = BrushSettings { csp_post_correction: Some(10.0), ..follows.clone() };
    assert!(!corrected.csp_follows_line());
    assert_eq!(dabs(&corrected, &[at(100.0, 1.0, 0.0)]).len(), 1);
    let photoshop = BrushSettings { size: 50.0, spacing: 1.0, ..brush() };
    assert!(dabs(&photoshop, &pressed).len() > 1);
}

/// CLIP STUDIO lays each dab onto the layer in turn (가을낙엽_낙엽: a later leaf covers an
/// earlier one, docs/sut-analysis.md › 가을낙엽). A CSP brush whose dabs carry their own colour
/// shows the last dab over a pixel; a Photoshop brush keeps its own build-up.
#[test]
fn csp_per_dab_colours_paint_over_earlier_dabs() {
    let mut b = BrushSettings { size: 40.0, hardness: 1.0, spacing: 0.25, pressure_size: false, csp_correction: true, csp_anti_alias: Some(0), ..brush() };
    b.color = [1.0, 0.0, 0.0, 1.0];
    b.color_dynamics.enabled = true;
    b.color_dynamics.per_tip = true;
    b.color_dynamics.hue_jitter = 1.0;
    // Dabs every 10 px from x = 50, 40 px across. Only the first dab reaches x = 35. At x = 65
    // the first dab is the earliest of five and the dab at 80 the latest.
    let pts = [StrokePoint::new(50.0, 50.0, 1.0), StrokePoint::new(150.0, 50.0, 1.0)];
    let same = |a: [f32; 4], b: [f32; 4]| (0..3).all(|i| (a[i] - b[i]).abs() < 0.02);
    let s = paint(&b, &pts, 200, 100);
    let (first, later) = (s.rgba(35, 50), s.rgba(65, 50));
    assert!(first[3] > 0.99 && later[3] > 0.99);
    assert!(!same(first, later), "the first dab still shows at x = 65: {first:?} {later:?}");
    b.csp_correction = false;
    let s = paint(&b, &pts, 200, 100);
    assert!(same(s.rgba(35, 50), s.rgba(65, 50)));
}

/// The one-pass colour-tip rasteriser gives exactly the coverage of `rasterize` and the colours of
/// `rasterize_tip_color`, at every anti-aliasing level, angle and flip; other tips decline it.
#[test]
fn csp_colour_tip_one_pass_equals_the_separate_passes() {
    let (w, h) = (61u32, 47u32);
    let tip = GrayTile::from_fn(w, h, |x, y| {
        let r = (x as f32 - 30.0).hypot(y as f32 - 23.0);
        if r < 9.0 {
            1.0
        } else if r < 21.0 {
            ((x * 7 + y * 13) % 11) as f32 / 10.0
        } else {
            0.0
        }
    });
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| [(i * 37 % 256) as u8, (i * 91 % 256) as u8, (i * 53 % 256) as u8]).collect();
    for level in 0..=3u8 {
        let mut b = BrushSettings {
            size: 53.0,
            spacing: 0.3,
            pressure_size: false,
            csp_correction: true,
            csp_anti_alias: Some(level),
            tip: TipShape::Sampled(tip.clone()),
            csp_tip_colors: vec![Some(crate::CspTipColor { width: w, height: h, rgb: rgb.clone().into() })],
            ..brush()
        };
        b.shape_dynamics.enabled = true;
        b.shape_dynamics.angle.jitter = 1.0;
        b.shape_dynamics.flip_x_jitter = true;
        b.shape_dynamics.flip_y_jitter = true;
        b.shape_dynamics.size.jitter = 0.6;
        let ctx = BrushContext::new(&b);
        let mut g = crate::dynamics::DabGenerator::new(&b, 1.0);
        let (mut dabs, mut dual) = (Vec::new(), Vec::new());
        g.push(&[StrokePoint::new(40.3, 40.7, 1.0), StrokePoint::new(260.9, 91.2, 1.0)], &mut dabs, &mut dual);
        g.finish(&mut dabs, &mut dual);
        assert!(dabs.len() > 8, "{}", dabs.len());
        for d in &dabs {
            let rect = ctx.dab_rect(d, false);
            let (mut cov, mut colour) = (Vec::new(), Vec::new());
            ctx.rasterize(d, false, rect, &mut cov);
            assert!(ctx.rasterize_tip_color(d, rect, &mut colour));
            let (mut cov1, mut colour1) = (Vec::new(), Vec::new());
            assert!(ctx.rasterize_colored(d, rect, &mut cov1, &mut colour1), "level {level}");
            assert!(cov.iter().any(|v| *v > 0.0));
            assert_eq!(cov, cov1, "level {level}");
            assert_eq!(colour, colour1, "level {level}");
        }
    }
    // A ribbon's slices: the same, at every level, with flips and a turning path.
    for level in [None, Some(0u8), Some(1), Some(2), Some(3)] {
        let mut b = BrushSettings {
            size: 48.0,
            spacing: 0.2,
            pressure_size: false,
            csp_correction: true,
            csp_anti_alias: level,
            tip: TipShape::Sampled(tip.clone()),
            csp_tip_colors: vec![Some(crate::CspTipColor { width: w, height: h, rgb: rgb.clone().into() })],
            csp_ribbon: Some(crate::csp_ribbon::CspRibbon::from_rotation(0.0)),
            ..brush()
        };
        b.shape_dynamics.enabled = true;
        b.shape_dynamics.flip_x_jitter = true;
        b.shape_dynamics.flip_y_jitter = true;
        let ctx = BrushContext::new(&b);
        let mut g = crate::dynamics::DabGenerator::new(&b, 1.0);
        let (mut dabs, mut dual) = (Vec::new(), Vec::new());
        let pts: Vec<StrokePoint> = (0..=30).map(|i| StrokePoint::new(60.3 + f64::from(i) * 8.0, 90.7 + (f64::from(i) * 0.4).sin() * 40.0, 1.0)).collect();
        g.push(&pts, &mut dabs, &mut dual);
        g.finish(&mut dabs, &mut dual);
        let mut slices = 0;
        for d in dabs.iter().filter(|d| d.ribbon.is_some()) {
            let rect = ctx.dab_rect(d, false);
            let (mut cov, mut colour) = (Vec::new(), Vec::new());
            ctx.rasterize(d, false, rect, &mut cov);
            assert!(ctx.rasterize_tip_color(d, rect, &mut colour));
            let (mut cov1, mut colour1) = (Vec::new(), Vec::new());
            assert!(ctx.rasterize_colored(d, rect, &mut cov1, &mut colour1), "ribbon level {level:?}");
            assert_eq!(cov, cov1, "ribbon level {level:?}");
            assert_eq!(colour, colour1, "ribbon level {level:?}");
            slices += usize::from(cov.iter().any(|v| *v > 0.0));
        }
        assert!(slices > 8, "ribbon level {level:?}: {slices}");
    }
    // A tip without colours, and Photoshop sampling, keep the separate passes.
    let plain = BrushSettings { size: 30.0, csp_anti_alias: Some(2), tip: TipShape::Sampled(tip.clone()), ..brush() };
    let ctx = BrushContext::new(&plain);
    let d = crate::dabs(&Stroke { brush: plain.clone(), points: vec![StrokePoint::new(20.0, 20.0, 1.0)] });
    let (mut cov, mut colour) = (Vec::new(), Vec::new());
    assert!(d.first().is_some_and(|d| !ctx.rasterize_colored(d, ctx.dab_rect(d, false), &mut cov, &mut colour)));
}

/// Dabs rasterised as a batch on all cores (a whole stroke pushed at once) and rows of a large
/// dab rasterised in parallel give the pixels of dabs rasterised one at a time (the stroke fed
/// point by point): a colour tip, a plain image tip, a computed tip and a ribbon, small and large.
#[test]
fn batched_and_row_parallel_dabs_equal_dabs_laid_one_at_a_time() {
    let (w, h) = (64u32, 40u32);
    let tip = GrayTile::from_fn(w, h, |x, y| if (x / 5 + y / 3) % 3 == 0 { 0.0 } else { ((x * 5 + y * 3) % 7) as f32 / 6.0 });
    let rgb: Vec<u8> = (0..w * h).flat_map(|i| [(i * 29 % 256) as u8, (i * 71 % 256) as u8, (i * 113 % 256) as u8]).collect();
    let colours = vec![Some(crate::CspTipColor { width: w, height: h, rgb: rgb.into() })];
    let image = |size: f32| BrushSettings {
        size,
        spacing: 0.2,
        pressure_size: false,
        csp_correction: true,
        csp_anti_alias: Some(2),
        tip: TipShape::Sampled(tip.clone()),
        ..brush()
    };
    let mut brushes = Vec::new();
    for size in [24.0, 260.0] {
        let mut turning = image(size);
        turning.shape_dynamics.enabled = true;
        turning.shape_dynamics.angle.jitter = 1.0;
        brushes.push(BrushSettings { csp_tip_colors: colours.clone(), ..turning.clone() });
        brushes.push(turning);
        brushes.push(BrushSettings { tip: TipShape::Round, hardness: 0.6, ..image(size) });
        brushes.push(BrushSettings { csp_ribbon: Some(crate::csp_ribbon::CspRibbon::from_rotation(0.0)), csp_tip_colors: colours.clone(), ..image(size) });
    }
    let pts: Vec<StrokePoint> = (0..=40).map(|i| StrokePoint::new(150.0 + f64::from(i) * 9.0, 200.0 + f64::from(i % 7) * 6.0, 1.0)).collect();
    for (k, b) in brushes.iter().enumerate() {
        let at_once = paint(b, &pts, 700, 500);
        let mut one_by_one = Surface::new(PixelFormat::RGBA32F);
        let pre = one_by_one.clone();
        let mut r = StrokeRenderer::new(b, Some(one_by_one.format()), 1.0).with_full_path(&pts).with_mixing_source(&pre);
        for p in &pts {
            r.push(std::slice::from_ref(p));
        }
        r.finish();
        r.composite(&pre, &mut one_by_one, None, false, true);
        let mut inked = 0;
        for y in (0..500).step_by(3) {
            for x in (0..700).step_by(3) {
                let (a, b) = (at_once.rgba(x, y), one_by_one.rgba(x, y));
                assert_eq!(a, b, "brush {k} at {x},{y}");
                inked += usize::from(a[3] > 0.0);
            }
        }
        assert!(inked > 200, "brush {k}: {inked}");
    }
}

/// Line width (ink across the stroke, in pixels) of a 60 px hard brush at 5 % spacing whose size
/// follows pen pressure, held at `pressure` along a horizontal line.
fn pressure_line_width(pressure: f32) -> f32 {
    let b = BrushSettings {
        size: 60.0,
        spacing: 0.05,
        pressure_size: false,
        shape_dynamics: ShapeDynamics { enabled: true, size: Dynamic::controlled(Control::PenPressure), ..Default::default() },
        ..brush()
    };
    let pts: Vec<StrokePoint> = (0..=100).map(|i| StrokePoint::new(100.0 + 2.0 * f64::from(i), 100.0, pressure)).collect();
    let s = paint(&b, &pts, 0, 0);
    // Mean over a few columns: dabs 1 px apart leave a slight ripple along a thin line.
    (190..210).map(|x| alpha_sum(&s, Rect::new(x, 40, x + 1, 160))).sum::<f32>() / 20.0
}

#[test]
fn a_pressure_thinned_line_is_as_wide_as_photoshops() {
    // Photoshop 2026, synthetic pen, 60 px hard round at 5 % spacing, size on Pen Pressure
    // (docs/pen-input-validation.md › Photoshop pressure and tilt): (pressure in 1/255 steps,
    // line width in px). Prism's lines at this spacing are still 0.3–1.2 px wider at every size
    // (an open gap, also without pressure); the bound keeps that from growing.
    let photoshop =
        [(4, 0.72), (5, 0.84), (8, 1.76), (11, 2.60), (16, 4.08), (22, 5.37), (27, 6.84), (33, 8.07), (38, 9.20), (51, 12.75), (128, 30.07), (255, 60.40)];
    for (level, width) in photoshop {
        let ours = pressure_line_width(level as f32 / 255.0);
        eprintln!("p={level}/255 d={:.2}: Photoshop {width:.2}, Prism {ours:.2}", 60.0 * level as f32 / 255.0);
        assert!((ours - width).abs() <= 1.3, "pressure {level}/255: {ours} vs Photoshop's {width}");
    }
    // The thin end, where the small tips' own profile would draw the line a third too thin.
    for (level, width) in [(8, 1.76), (11, 2.60), (16, 4.08)] {
        let ours = pressure_line_width(level as f32 / 255.0);
        assert!((ours - width).abs() <= 0.45, "pressure {level}/255: {ours} vs Photoshop's {width}");
    }
}

/// Dabs of a stroke under Photoshop's pen rules ([`StrokeRenderer::with_photoshop_pen`]).
fn photoshop_dabs(b: &BrushSettings, pts: &[StrokePoint], zoom: f32) -> Vec<Dab> {
    let mut r = StrokeRenderer::new(b, None, zoom).with_photoshop_pen().record_dabs();
    r.push(pts);
    r.finish();
    r.dabs().to_vec()
}

/// A pen resting at one spot for `ms`, one sample every 8 ms (a tablet's report rate).
fn rest(ms: u32, step: f64) -> Vec<StrokePoint> {
    (0..=ms / 8).map(|i| StrokePoint { x: 50.0 + f64::from(i) * step, time: f64::from(i * 8), ..StrokePoint::new(50.0, 50.0, 0.5) }).collect()
}

#[test]
fn a_resting_pen_keeps_laying_dabs_like_photoshop() {
    // Measured in Photoshop 2026 with the synthetic pen (docs/pen-input-validation.md › Photoshop
    // pen rules), 5 / 10 / 30 % flow, airbrush off or on, 5–200 % spacing: a hold of 0 / 40 / 96
    // / 200 / 400 / 800 ms leaves 1 / 2 / 2 / 4 / 6 / 10 dabs: the first, one more on the first
    // resting sample, then one every 100 ms. Lifting adds nothing.
    let b = BrushSettings { size: 60.0, hardness: 1.0, flow: 0.1, spacing: 0.05, ..brush() };
    for (ms, n) in [(0, 1), (40, 2), (96, 2), (104, 3), (200, 4), (400, 6), (800, 10)] {
        assert_eq!(photoshop_dabs(&b, &rest(ms, 0.0), 1.0).len(), n, "{ms} ms hold");
    }
    // The airbrush lays the same at its default rate (100 ms).
    let air = BrushSettings { build_up: true, ..b.clone() };
    for (ms, n) in [(0, 1), (40, 2), (200, 4), (400, 6), (800, 10)] {
        assert_eq!(photoshop_dabs(&air, &rest(ms, 0.0), 1.0).len(), n, "airbrush, {ms} ms hold");
    }
    // The Clip Studio rules (the walker's default) lay the first dab only.
    assert_eq!(dabs_of(&b, &rest(800, 0.0)).len(), 1);
    // A pen creeping 1 px or less per sample rests too; 1.5 px per sample does not.
    let creep = photoshop_dabs(&b, &rest(400, 1.0), 1.0).len();
    let moving = photoshop_dabs(&b, &rest(400, 1.5), 1.0).len();
    let spaced = dabs_of(&b, &rest(400, 1.5)).len();
    assert_eq!(moving, spaced, "no rest dabs while moving");
    assert_eq!(creep, dabs_of(&b, &rest(400, 1.0)).len() + 5, "one on the first resting sample, four 100 ms dabs");
    // The rest is in screen pixels: at 50 % zoom a 1.5 px document step is 0.75 px on screen.
    assert_eq!(photoshop_dabs(&b, &rest(400, 1.5), 0.5).len(), spaced + 5);
}

/// A 30 px line from x 0 to `end` over 496 ms, resting `pre` ms before and `post` ms after.
fn line_with_rests(end: f64, pre: u32, post: u32) -> Vec<StrokePoint> {
    let at = |x: f64, t: u32| StrokePoint { x, time: f64::from(t), ..StrokePoint::new(0.0, 50.0, 1.0) };
    let mut pts: Vec<_> = (0..pre).step_by(8).map(|t| at(0.0, t)).collect();
    pts.extend((0..=62).map(|i| at(end * f64::from(i) / 62.0, pre + i * 8)));
    pts.extend((8..=post).step_by(8).map(|t| at(end, pre + 496 + t)));
    pts
}

#[test]
fn photoshop_rests_inside_a_moving_stroke() {
    // Photoshop, 30 px hard round at 200 % spacing (separate dabs), a line to x = 500 (last
    // spaced dab at 480): resting 48 / 152 / 256 ms at the end lays 0 / 1 / 2 dabs where the pen
    // rests and nothing on lift; resting 152 ms at the start leaves 3 dabs there (the first, the
    // first resting sample's and one at 100 ms); a moving lift adds nothing.
    let b = BrushSettings { size: 30.0, hardness: 1.0, flow: 0.5, spacing: 2.0, ..brush() };
    let at = |d: &[Dab], x: f64| d.iter().filter(|d| (d.center.x - x).abs() < 0.5).count();
    let moving = photoshop_dabs(&b, &line_with_rests(500.0, 0, 0), 1.0);
    assert_eq!(moving.len(), dabs_of(&b, &line_with_rests(500.0, 0, 0)).len());
    assert_eq!((moving.len(), at(&moving, 500.0)), (9, 0));
    for (post, n) in [(48, 0), (152, 1), (256, 2)] {
        let d = photoshop_dabs(&b, &line_with_rests(500.0, 0, post), 1.0);
        assert_eq!((d.len(), at(&d, 500.0)), (9 + n, n), "{post} ms rest at the end");
    }
    let d = photoshop_dabs(&b, &line_with_rests(500.0, 152, 0), 1.0);
    assert_eq!((at(&d, 0.0), at(&d, 500.0)), (3, 0), "152 ms rest at the start");
}

#[test]
fn photoshop_pressure_at_rest_waits_for_the_next_resting_dab() {
    // Pressing harder at rest lays no dab per change (Photoshop: a 0.3 → 1 press at 10 % flow
    // leaves 47.6 % ink, Prism's old per-change dabs 99.6 %): the first resting sample's dab
    // and then the 100 ms dabs carry the pressure of their moment.
    let b = BrushSettings { size: 40.0, pressure_size: true, flow: 0.1, ..brush() };
    let press: Vec<_> =
        (0..=8).map(|i| StrokePoint { pressure: 0.3 + 0.7 * i as f32 / 8.0, time: f64::from(i * 8), ..StrokePoint::new(50.0, 50.0, 0.3) }).collect();
    let ps = photoshop_dabs(&b, &press, 1.0);
    let radii = |d: &[Dab]| d.iter().map(|d| (d.radius * 100.0).round() / 100.0).collect::<Vec<_>>();
    assert_eq!(radii(&ps), [6.0, 7.75], "the first dab and the first resting sample's");
    assert_eq!(dabs_of(&b, &press).len(), 9, "the Clip Studio rules lay one per pressure change");
    let mut held = press.clone();
    held.push(StrokePoint { time: 150.0, ..press[8] });
    let ps = photoshop_dabs(&b, &held, 1.0);
    assert_eq!(radii(&ps), [6.0, 7.75, 20.0], "the 100 ms dab at full pressure");
}

#[test]
fn hostile_rest_times_lay_a_bounded_number_of_dabs() {
    let b = brush();
    let a = StrokePoint::new(20.0, 20.0, 1.0);
    for t in [f64::MAX, f64::INFINITY, f64::NAN, -5.0] {
        let d = photoshop_dabs(&b, &[a, StrokePoint { time: t, ..a }], 1.0);
        assert!(d.len() <= 514, "{t}: {}", d.len());
    }
}

#[test]
fn photoshop_pressure_buttons_override_the_panel_controls() {
    // `usePressureOverridesSize` / `…Opacity`: the options-bar button wins over the panel's
    // control (Fade, Pen Tilt…), which follows pressure instead; Minimum stays.
    let mut b = BrushSettings { size: 40.0, pressure_size: true, pressure_opacity: true, ..brush() };
    b.shape_dynamics = ShapeDynamics { enabled: true, size: Dynamic { minimum: 0.5, ..Dynamic::controlled(Control::Fade) }, ..Default::default() };
    b.transfer.enabled = true;
    b.transfer.opacity = Dynamic::controlled(Control::PenTilt);
    let tap = [StrokePoint { tilt_x: 30.0, ..StrokePoint::new(50.0, 50.0, 0.4) }];
    let panel = dabs_of(&b, &tap);
    let ps = dabs_of(&b.clone().with_pressure_overrides(), &tap);
    assert_eq!(panel[0].radius, 20.0, "the panel's Fade starts at full size");
    assert_eq!(ps[0].radius, 20.0 * (0.5 + 0.5 * 0.4), "pressure 0.4 over the 50 % minimum");
    assert!((panel[0].opacity - 0.5).abs() < 1e-3, "Pen Tilt: half of the full 60° tilt");
    assert!((ps[0].opacity - 0.4).abs() < 1e-6, "opacity = pressure");
    // Buttons off, or controls off: nothing changes.
    let off = BrushSettings { pressure_size: false, pressure_opacity: false, ..b.clone() };
    assert_eq!(off.clone().with_pressure_overrides(), off);
    let mut plain = b.clone();
    plain.shape_dynamics.size.control = Control::Off;
    plain.transfer.opacity.control = Control::Off;
    assert_eq!(plain.clone().with_pressure_overrides(), plain);
    assert_eq!(dabs_of(&plain, &tap)[0].radius, 14.0, "a control that is off already takes the button's pressure (over the minimum)");
}

/// Where Photoshop's smoothing leaves the brush on a steady line from x 100 to 700 at `v` px/ms
/// sampled every 8 ms (the measured strokes): its lag behind the pen, in document pixels.
fn photoshop_lag(value: f64, v: f64, zoom: f32, compensate: bool) -> f64 {
    let cfg = Smoothing { amount: (value / 255.0) as f32, adjust_for_zoom: compensate, ..Default::default() };
    let mut s = crate::dynamics::Smoother::new(&cfg, zoom).photoshop();
    let mut out = Vec::new();
    let n = (600.0 / v / 8.0).round() as u32;
    for i in 0..=n {
        let t = f64::from(i) * 8.0;
        s.push(StrokePoint { time: t, ..StrokePoint::new(100.0 + v * t, 0.0, 1.0) }, &mut out);
    }
    700.0 - out.last().map_or(700.0, |p| p.x)
}

#[test]
fn smoothing_trails_the_pen_like_photoshop_at_every_zoom() {
    // Photoshop 27.4 with the synthetic pen (docs/pen-input-validation.md › Photoshop smoothing):
    // (Smoothing value 0–255, speed px/ms, zoom, Zoom Compensation, lag in px).
    let measured = [
        (32.0, 1.0, 1.0, true, 30.5),
        (32.0, 0.5, 1.0, true, 15.5),
        (64.0, 1.0, 1.0, true, 52.5),
        (96.0, 1.0, 1.0, true, 88.5),
        (96.0, 0.5, 1.0, true, 44.5),
        (128.0, 1.0, 1.0, true, 125.5),
        (128.0, 0.5, 1.0, true, 63.5),
        (128.0, 0.25, 1.0, true, 32.5),
        (160.0, 1.0, 1.0, true, 149.5),
        (160.0, 0.5, 1.0, true, 76.5),
        (191.0, 1.0, 1.0, true, 156.5),
        (224.0, 1.0, 1.0, true, 157.5),
        (255.0, 1.0, 1.0, true, 157.5),
        (255.0, 0.5, 1.0, true, 81.5),
        // Zoomed out, Zoom Compensation smooths more; off, it doesn't.
        (64.0, 1.0, 0.5, true, 74.5),
        (128.0, 1.0, 0.5, true, 152.5),
        (128.0, 0.5, 0.5, true, 78.5),
        (128.0, 0.25, 0.5, true, 39.5),
        (64.0, 1.0, 0.5, false, 52.5),
        (128.0, 1.0, 0.5, false, 126.5),
        (32.0, 1.0, 1.0 / 3.0, true, 43.5),
        (64.0, 1.0, 1.0 / 3.0, true, 90.5),
        (96.0, 1.0, 1.0 / 3.0, true, 142.5),
        (32.0, 1.0, 0.25, true, 42.5),
        (64.0, 1.0, 0.25, true, 95.5),
        (96.0, 1.0, 0.25, true, 146.5),
        (128.0, 1.0, 0.25, true, 157.5),
        // Zoomed in, nothing changes.
        (64.0, 1.0, 2.0, true, 52.5),
        (128.0, 1.0, 2.0, true, 125.5),
        (255.0, 1.0, 2.0, true, 157.5),
    ];
    let mut worst = 0.0f64;
    for (value, v, zoom, comp, lag) in measured {
        let got = photoshop_lag(value, v, zoom, comp);
        assert!((got - lag).abs() <= 3.5, "value {value} at {v} px/ms, zoom {zoom}, compensation {comp}: {got:.1} px, Photoshop {lag}");
        worst = worst.max((got - lag).abs());
    }
    assert!(worst <= 3.5);
    // Not matched: a short fast line (300 ms at 2 px/ms) trails 237.5 px in Photoshop, closer to
    // its steady lag than an exponential gets in that time.
    let short = photoshop_lag(128.0, 2.0, 1.0, true);
    assert!((215.0..237.5).contains(&short), "{short}");
    // The earlier per-16 ms model (still the Clip Studio rules') trails far less at 50 %.
    let cfg = Smoothing { amount: 128.0 / 255.0, ..Default::default() };
    let mut old = crate::dynamics::Smoother::new(&cfg, 1.0);
    let mut out = Vec::new();
    for i in 0..=75u32 {
        let t = f64::from(i) * 8.0;
        old.push(StrokePoint { time: t, ..StrokePoint::new(100.0 + t, 0.0, 1.0) }, &mut out);
    }
    assert!(700.0 - out.last().map_or(700.0, |p| p.x) < 30.0);
}

#[test]
fn photoshop_smoothing_survives_hostile_times_and_zooms() {
    for zoom in [f32::NAN, 0.0, -1.0, 1e-9, f32::INFINITY, 0.25] {
        let cfg = Smoothing { amount: 1.0, ..Default::default() };
        let mut s = crate::dynamics::Smoother::new(&cfg, zoom).photoshop();
        let mut out = Vec::new();
        for t in [0.0, f64::NAN, -5.0, 1e300, f64::INFINITY, 8.0] {
            s.push(StrokePoint { time: t, ..StrokePoint::new(10.0, 0.0, 1.0) }, &mut out);
            s.push(StrokePoint { time: t, ..StrokePoint::new(20.0, 5.0, 1.0) }, &mut out);
        }
        assert!(out.iter().all(|p| p.x.is_finite() && p.y.is_finite()), "zoom {zoom}");
    }
    assert_eq!(crate::dynamics::photoshop_smoothing_ms(f64::NAN), 0.0);
    assert_eq!(crate::dynamics::photoshop_zoom_amount(0.5, f64::NAN), 0.5);
}

/// Photoshop's smoothing on a line from x 100 to 500 at 1 px/ms (8 ms samples), then the pen
/// resting `rest` ms at 500: how far the brush is left behind when it lifts.
fn photoshop_rest_lag(value: f64, catch_up: bool, rest: u32) -> f64 {
    let cfg = Smoothing { amount: (value / 255.0) as f32, catch_up, ..Default::default() };
    let mut s = crate::dynamics::Smoother::new(&cfg, 1.0).photoshop();
    let mut out = Vec::new();
    for i in 0..=50u32 {
        let t = f64::from(i * 8);
        s.push(StrokePoint { time: t, ..StrokePoint::new(100.0 + t, 0.0, 1.0) }, &mut out);
    }
    for t in (8..=rest).step_by(8) {
        s.push(StrokePoint { time: f64::from(400 + t), ..StrokePoint::new(500.0, 0.0, 1.0) }, &mut out);
    }
    500.0 - out.last().map_or(500.0, |p| p.x)
}

#[test]
fn stroke_catch_up_while_resting_follows_photoshop() {
    // Photoshop 27.4 (docs/pen-input-validation.md › Photoshop Stroke Catch-up): (value, Stroke
    // Catch-up, rest ms, lag left in px).
    let measured = [
        (128.0, true, 0, 121.5),
        (128.0, true, 48, 106.5),
        (128.0, true, 96, 100.5),
        (128.0, true, 200, 77.5),
        (128.0, true, 400, 48.5),
        (128.0, true, 800, 18.5),
        (255.0, true, 0, 148.5),
        (255.0, true, 200, 104.5),
        (255.0, true, 400, 73.5),
        (255.0, true, 800, 36.5),
        (255.0, true, 1600, 9.5),
        (64.0, true, 0, 52.5),
        (64.0, true, 96, 31.5),
        (64.0, true, 200, 16.5),
        (64.0, true, 400, 5.5),
        (32.0, true, 0, 30.5),
        (32.0, true, 200, 4.5),
        // Without it, one more step after the pen stops, then nothing.
        (128.0, false, 96, 114.5),
        (128.0, false, 200, 113.5),
        (128.0, false, 400, 113.5),
        (128.0, false, 800, 112.5),
        (255.0, false, 200, 140.5),
        (255.0, false, 400, 140.5),
        (64.0, false, 400, 43.5),
    ];
    for (value, catch_up, rest, lag) in measured {
        let got = photoshop_rest_lag(value, catch_up, rest);
        assert!((got - lag).abs() <= 4.0, "value {value}, catch-up {catch_up}, {rest} ms rest: {got:.1} px, Photoshop {lag}");
    }
}

#[test]
fn photoshop_smoothing_paints_with_the_pens_pressure_and_pose_of_the_moment() {
    // Photoshop 27.4, synthetic pen (docs/pen-input-validation.md › Photoshop Pressure
    // Smoothing): a 24 px line x 100 → 700 at 0.5 px/ms whose pressure (size on Pen Pressure),
    // tilt 0 ↔ 60° (roundness on Pen Tilt, minimum 25 %) or rotation 0 ↔ 90° (angle on Rotation,
    // 20 % round tip) steps at x 400. The dab turns within one sample, where the brush is when
    // the pen steps: x ≈ 397 / 335 / 318 at Smoothing 0 / 128 / 255.
    type Probe = fn(&Dab) -> f32;
    type Set = fn(&mut StrokePoint, bool);
    let base = BrushSettings { size: 24.0, hardness: 1.0, spacing: 0.05, ..brush() };
    let mut pressure = base.clone();
    pressure.shape_dynamics.enabled = true;
    pressure.shape_dynamics.size.control = Control::PenPressure;
    let mut tilt = base.clone();
    tilt.shape_dynamics.enabled = true;
    tilt.shape_dynamics.roundness.control = Control::PenTilt;
    tilt.shape_dynamics.roundness.minimum = 0.25;
    let mut rotation = BrushSettings { roundness: 0.2, ..base };
    rotation.shape_dynamics.enabled = true;
    rotation.shape_dynamics.angle.control = Control::Rotation;
    let channels: [(&str, BrushSettings, Set, Probe); 3] = [
        ("pressure", pressure, |p, on| p.pressure = if on { 1.0 } else { 0.25 }, |d| d.radius),
        ("tilt", tilt, |p, on| p.tilt_x = if on { 60.0 } else { 0.0 }, |d| d.roundness),
        ("rotation", rotation, |p, on| p.rotation = if on { 90.0 } else { 0.0 }, |d| d.angle.sin().abs()),
    ];
    for (name, mut b, set, probe) in channels {
        for (value, at) in [(0.0, 397.0), (128.0, 335.0), (255.0, 318.0)] {
            b.smoothing = Smoothing { amount: (value / 255.0) as f32, ..Default::default() };
            for up in [true, false] {
                let pts: Vec<_> = (0..=150u32)
                    .map(|i| {
                        let t = f64::from(i * 8);
                        let mut p = StrokePoint { time: t, ..StrokePoint::new(100.0 + 0.5 * t, 50.0, 1.0) };
                        set(&mut p, (t >= 600.0) == up);
                        p
                    })
                    .collect();
                let d = photoshop_dabs(&b, &pts, 1.0);
                let (v0, v1) = (probe(&d[2]), probe(&d[d.len() - 2]));
                assert!((v0 - v1).abs() > 0.3, "{name}: the step shows ({v0} → {v1})");
                let mid = (v0 + v1) / 2.0;
                let first = d.iter().position(|d| (probe(d) > mid) == (v1 > v0)).unwrap();
                let x = d[first].center.x;
                assert!((x - at).abs() <= 4.0, "{name}, smoothing {value}, up {up}: step at {x}, Photoshop {at}");
                // Sharp: a few dabs before, the brush still has the old value.
                let before = probe(&d[first.saturating_sub(4)]);
                assert!((before - v0).abs() < 0.05, "{name}, smoothing {value}: {before} just before the step, {v0} earlier");
            }
        }
    }
}

/// Where Photoshop's pulled string leaves the brush on a steady line from x 100 to 700 at `v`
/// px/ms (8 ms samples): its lag behind the pen, in document pixels.
fn photoshop_string_lag(value: f64, v: f64, zoom: f32, compensate: bool) -> f64 {
    let cfg = Smoothing { amount: (value / 255.0) as f32, pulled_string: true, adjust_for_zoom: compensate, catch_up_on_end: true, ..Default::default() };
    let mut s = crate::dynamics::Smoother::new(&cfg, zoom).photoshop();
    let mut out = Vec::new();
    let n = (600.0 / v / 8.0).round() as u32;
    for i in 0..=n {
        let t = f64::from(i) * 8.0;
        s.push(StrokePoint { time: t, ..StrokePoint::new(100.0 + v * t, 0.0, 1.0) }, &mut out);
    }
    // Catch-up on Stroke End is set but does nothing in pulled-string mode.
    s.finish(&mut out);
    700.0 - out.last().map_or(700.0, |p| p.x)
}

#[test]
fn pulled_string_length_follows_photoshop() {
    // Photoshop 27.4, synthetic pen (docs/pen-input-validation.md › Photoshop pulled string):
    // (Smoothing value, speed px/ms, zoom, Adjust for Zoom, lag in px at the lift).
    let measured = [
        (33.0, 0.5, 1.0, true, 40.5),
        (64.0, 0.5, 1.0, true, 77.5),
        (128.0, 0.25, 1.0, true, 154.5),
        (128.0, 0.5, 1.0, true, 152.5),
        (128.0, 1.0, 1.0, true, 152.5),
        (128.0, 2.0, 1.0, true, 160.5),
        (191.0, 0.5, 1.0, true, 229.5),
        (255.0, 0.5, 1.0, true, 300.5),
        (255.0, 2.0, 1.0, true, 308.5),
        (64.0, 0.5, 0.5, true, 102.5),
        (128.0, 0.5, 0.5, true, 202.5),
        (255.0, 0.5, 0.5, true, 300.5),
        (64.0, 0.5, 0.5, false, 77.5),
        (128.0, 1.0, 0.5, false, 152.5),
        (64.0, 0.5, 2.0, true, 77.5),
        (128.0, 1.0, 2.0, true, 152.5),
        (255.0, 1.0, 2.0, false, 300.5),
    ];
    for (value, v, zoom, compensate, lag) in measured {
        let ours = photoshop_string_lag(value, v, zoom, compensate);
        // Photoshop's lags run up to one sample's step further than the string (its last
        // sample is not drawn yet when the pen lifts).
        assert!(ours - 4.0 <= lag && lag <= ours + 8.0 * v + 4.0, "{value} at {v} px/ms, zoom {zoom}, {compensate}: {ours} vs {lag}");
    }
}

#[test]
fn photoshop_pulled_string_paints_with_the_pens_pressure_of_the_moment() {
    // Measured: a 24 px pressure-size line at 0.5 px/ms, pressure stepping 0.25 ↔ 1 at x 400,
    // turns the width sharply where the brush is: x ≈ 321 at 64, ≈ 246 at 128.
    let mut b = BrushSettings { size: 24.0, hardness: 1.0, spacing: 0.05, ..brush() };
    b.shape_dynamics.enabled = true;
    b.shape_dynamics.size.control = Control::PenPressure;
    for (value, at) in [(64.0, 321.0), (128.0, 246.0)] {
        b.smoothing = Smoothing { amount: (value / 255.0) as f32, pulled_string: true, ..Default::default() };
        for up in [true, false] {
            let pts: Vec<_> = (0..=150u32)
                .map(|i| {
                    let t = f64::from(i * 8);
                    let p = if (t >= 600.0) == up { 1.0 } else { 0.25 };
                    StrokePoint { time: t, ..StrokePoint::new(100.0 + 0.5 * t, 50.0, p) }
                })
                .collect();
            let d = photoshop_dabs(&b, &pts, 1.0);
            let first = d.iter().position(|d| (d.radius > 7.5) == up).unwrap();
            let x = d[first].center.x;
            assert!((x - at).abs() <= 4.0, "{value}, up {up}: step at {x}, Photoshop {at}");
            let before = d[first.saturating_sub(4)].radius;
            let old = if up { 3.0 } else { 12.0 };
            assert!((before - old).abs() < 0.5, "{value}: {before} just before the step");
        }
    }
}

#[test]
fn smoothing_switched_off_does_not_smooth_whatever_the_amount() {
    // Photoshop's Brush Settings › Smoothing check box (`smoothing`): off, the options bar's value
    // is unavailable and the brush follows the pen.
    let line: Vec<_> = (0..=75u32).map(|i| StrokePoint { time: f64::from(i * 8), ..StrokePoint::new(100.0 + f64::from(i * 8), 50.0, 1.0) }).collect();
    let end = |enabled: bool| {
        let b = BrushSettings { size: 6.0, smoothing: Smoothing { enabled, amount: 0.5, ..Default::default() }, ..brush() };
        photoshop_dabs(&b, &line, 1.0).last().map_or(0.0, |d| d.center.x)
    };
    assert!(end(true) < 650.0, "on: the brush trails ({})", end(true));
    assert!(end(false) > 695.0, "off: it reaches the pen ({})", end(false));
    let off = BrushSettings { smoothing: Smoothing { enabled: false, amount: 0.7, ..Default::default() }, ..brush() };
    assert_eq!(off.effective_smoothing().amount, 0.0);
    // Older settings without the flag keep smoothing on.
    let old: Smoothing = serde_json::from_str(r#"{"amount":0.3}"#).unwrap();
    assert!(old.enabled);
}

#[test]
fn a_frozen_brush_still_lays_resting_dabs() {
    // Without Stroke Catch-up the brush stays put while the pen rests, but Photoshop's resting
    // pen still lays a dab every 100 ms there.
    let mut b = BrushSettings { size: 10.0, spacing: 0.25, ..brush() };
    b.smoothing = Smoothing { amount: 0.5, catch_up: false, ..Default::default() };
    let mut pts: Vec<_> = (0..=50u32).map(|i| StrokePoint { time: f64::from(i * 8), ..StrokePoint::new(100.0 + f64::from(i * 8), 50.0, 1.0) }).collect();
    let moving = photoshop_dabs(&b, &pts, 1.0).len();
    pts.extend((8..=400u32).step_by(8).map(|t| StrokePoint { time: f64::from(400 + t), ..StrokePoint::new(500.0, 50.0, 1.0) }));
    let d = photoshop_dabs(&b, &pts, 1.0);
    let end = d.last().map_or(0.0, |d| d.center.x);
    assert!((380.0..395.0).contains(&end), "the brush stays behind: {end}");
    assert!(d.len() >= moving + 3, "resting dabs where it stays: {} after {moving}", d.len());
}
