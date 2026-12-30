//! An imported CSP second brush (`DualBrush::csp_brush`): it runs through the first brush's own
//! code, so each test compares it with the same settings used as a brush by themselves.
use prism_color::{ColorMode, PixelFormat, SampleType};
use prism_raster::Surface;

use crate::brush::{BrushSettings, Control, CspDualAdd, CspTilt, DualBrush, Dynamic, ShapeDynamics, TipShape, Transfer};
use crate::csp_spray::CspSpray;
use crate::render::render_stroke;
use crate::tile::GrayTile;
use crate::{CspThickness, CspTipColor, StrokePoint};

fn linear() -> crate::PressureCurve {
    crate::PressureCurve::new(vec![[0.0, 0.0], [1.0, 1.0]]).unwrap()
}

fn solid(w: u32, h: u32) -> TipShape {
    TipShape::Sampled(GrayTile::from_fn(w, h, |_, _| 1.0))
}

/// A first brush that paints nothing, so only the adding second one shows.
fn only(second: &BrushSettings) -> BrushSettings {
    let dual_brush = DualBrush {
        enabled: true,
        csp_add: Some(CspDualAdd::Normal),
        tip: second.tip.clone(),
        size: second.size,
        hardness: second.hardness,
        spacing: second.spacing,
        angle: second.angle,
        csp_ribbon: second.csp_ribbon,
        csp_brush: Some(Box::new(BrushSettings { tip: TipShape::Round, ..second.clone() })),
        csp_apply_rgb: true,
        ..Default::default()
    };
    BrushSettings {
        size: 4.0,
        tip: TipShape::Sampled(GrayTile::from_fn(4, 4, |_, _| 0.0)),
        color: second.color,
        background: second.background,
        pressure_size: false,
        dual_brush,
        ..Default::default()
    }
}

fn brush(tip: TipShape, size: f32) -> BrushSettings {
    BrushSettings { tip, size, spacing: 1.0, pressure_size: false, csp_anti_alias: Some(1), color: [1.0, 0.0, 0.0, 1.0], ..Default::default() }
}

fn paint_in(format: PixelFormat, b: &BrushSettings, pts: &[StrokePoint]) -> Surface {
    let mut s = Surface::new(format);
    render_stroke(&mut s, b, pts, None, false, 1.0);
    s
}
fn paint(b: &BrushSettings, pts: &[StrokePoint]) -> Surface {
    paint_in(PixelFormat::RGBA32F, b, pts)
}

fn line(p0: f32, p1: f32) -> Vec<StrokePoint> {
    (0..=30).map(|i| StrokePoint::new(30.0 + f64::from(i) * 5.0, 50.0, p0 + (p1 - p0) * i as f32 / 30.0)).collect()
}

fn assert_same(own: &BrushSettings, pts: &[StrokePoint], what: &str) {
    let (a, b) = (paint(own, pts), paint(&only(own), pts));
    let mut inked = 0;
    for y in 0..110 {
        for x in 0..220 {
            let (p, q) = (a.rgba(x, y), b.rgba(x, y));
            inked += usize::from(p[3] > 0.1);
            assert!(p.iter().zip(&q).all(|(p, q)| (p - q).abs() < 0.01), "{what} at {x},{y}: {p:?} vs {q:?}");
        }
    }
    assert!(inked > 50, "{what} paints something ({inked})");
}

#[test]
fn the_second_brush_follows_pen_thickness_flips_and_flow_like_a_brush_of_its_own() {
    // An L-shaped tip, so flips and turns show.
    let mark = TipShape::Sampled(GrayTile::from_fn(20, 20, |x, y| if x < 6 || y > 14 { 1.0 } else { 0.0 }));
    let pressure = Dynamic { control: Control::PenPressure, minimum: 0.1, ..Default::default() };
    let base = brush(mark, 24.0);
    let cases = [
        ("size", BrushSettings { shape_dynamics: ShapeDynamics { enabled: true, size: pressure.clone(), ..Default::default() }, ..base.clone() }),
        ("flow", BrushSettings { flow: 0.8, transfer: Transfer { enabled: true, flow: pressure.clone(), ..Default::default() }, ..base.clone() }),
        ("flip", BrushSettings { flip_x: true, flip_y: true, ..base.clone() }),
        ("thickness", BrushSettings { csp_tip_scale: Some([0.5, 1.0]), ..base.clone() }),
        (
            "thickness by pen",
            BrushSettings {
                csp_tip_scale: Some([1.0; 2]),
                csp_thickness_dynamic: Some(CspThickness { dynamic: pressure.clone(), vertical: true }),
                ..base.clone()
            },
        ),
        ("spacing", BrushSettings { csp_spacing_dynamic: Some(pressure.clone()), ..base.clone() }),
        ("angle", BrushSettings { angle: 40.0, ..base.clone() }),
    ];
    for (what, own) in cases {
        assert_same(&own, &line(0.2, 1.0), what);
    }
}

#[test]
fn the_second_brush_sprays_inside_its_own_size() {
    let own = BrushSettings { csp_spray: Some(CspSpray { size: 6.0, count: 12, ..Default::default() }), ..brush(TipShape::Round, 60.0) };
    let s = paint(&only(&own), &[StrokePoint::new(60.0, 60.0, 1.0)]);
    let inked: Vec<_> = (0..120).flat_map(|y| (0..120).map(move |x| (x, y))).filter(|(x, y)| s.rgba(*x, *y)[3] > 0.5).collect();
    assert!(inked.len() > 60 && inked.len() < 12 * 40, "{} pixels", inked.len());
    assert!(inked.iter().all(|(x, y)| (x - 60).pow(2) + (y - 60).pow(2) <= 35 * 35));
}

#[test]
fn apply_rgb_lays_the_second_tips_own_colours_at_every_depth() {
    let (w, h) = (8, 8);
    let tip = solid(w, h);
    let colors = |px: [u8; 3]| vec![Some(CspTipColor { width: w, height: h, rgb: px.repeat((w * h) as usize).into() })];
    let own = BrushSettings { background: [0.0, 0.0, 1.0, 1.0], ..brush(tip, 20.0) };
    let green = BrushSettings { csp_tip_colors: colors([0, 255, 0]), ..own.clone() };
    // A quarter gray blends the brush colour a quarter of the way to the sub colour.
    let gray = BrushSettings { csp_tip_colors: colors([64; 3]), csp_tip_grays: vec![true], ..own };
    let dot = [StrokePoint::new(30.0, 30.0, 1.0)];
    for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
        let format = PixelFormat::new(ColorMode::Rgb, sample, true);
        let near = |b: &BrushSettings, want: [f32; 4]| {
            let got = paint_in(format, b, &dot).rgba(30, 30);
            assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 0.01), "{sample:?}: {got:?} vs {want:?}");
        };
        near(&only(&green), [0.0, 1.0, 0.0, 1.0]);
        near(&only(&gray), [0.75, 0.0, 0.25, 1.0]);
        // Without it, the second brush paints in the brush colour.
        let mut plain = only(&green);
        plain.dual_brush.csp_apply_rgb = false;
        near(&plain, [1.0, 0.0, 0.0, 1.0]);
        // Over a first brush that covers the same place, the second one's colours show.
        let mut over = only(&green);
        (over.tip, over.size) = (solid(8, 8), 40.0);
        near(&over, [0.0, 1.0, 0.0, 1.0]);
        let first = paint_in(format, &over, &dot).rgba(15, 30);
        assert!((first[0] - 1.0).abs() < 0.01 && first[1] < 0.01, "{sample:?}: {first:?}");
    }
}

#[test]
fn a_masking_second_brush_cuts_the_first_with_its_own_settings() {
    let second = BrushSettings { csp_tip_scale: Some([1.0, 0.25]), ..brush(solid(8, 8), 20.0) };
    let mut b = only(&second);
    (b.tip, b.size, b.csp_anti_alias) = (solid(8, 8), 40.0, Some(1));
    b.dual_brush.csp_add = None;
    b.dual_brush.mode = crate::MaskMode::Multiply;
    let s = paint(&b, &[StrokePoint::new(50.0, 50.0, 1.0)]);
    assert!(s.rgba(50, 50)[3] > 0.99 && s.rgba(43, 50)[3] > 0.99);
    // 20 × 5 px: thinner than the first brush's square and than the unscaled second one.
    assert!(s.rgba(50, 56)[3] < 0.01 && s.rgba(35, 50)[3] < 0.01);
}

/// R4_SPARKS 2: tilting the pen stretches the thickness past the brush size.
#[test]
fn tilt_can_stretch_the_thickness_past_its_base() {
    let tilt = CspTilt::new(0.5, 3.0, linear()).unwrap();
    let b = BrushSettings {
        csp_tip_scale: Some([1.0; 2]),
        csp_thickness_dynamic: Some(CspThickness { dynamic: Dynamic { csp_tilt: Some(tilt), ..Default::default() }, vertical: false }),
        ..brush(solid(8, 8), 20.0)
    };
    let width = |tilt_x: f32| {
        let s = paint(&b, &[StrokePoint { tilt_x, ..StrokePoint::new(100.0, 50.0, 1.0) }]);
        let across = |f: &dyn Fn(i32) -> [f32; 4]| (0..200).filter(|v| f(*v)[3] > 0.5).count();
        (across(&|x| s.rgba(x, 50)), across(&|y| s.rgba(100, y)))
    };
    let (narrow, wide) = (width(0.0), width(90.0));
    let (short, long) = if narrow.0 < wide.0 { (narrow, wide) } else { (wide, narrow) };
    assert!((9..=11).contains(&short.0) && (58..=62).contains(&long.0), "{short:?} {long:?}");
    assert!([short.1, long.1].iter().all(|h| (19..=21).contains(h)), "the height stays: {short:?} {long:?}");
    assert!(CspTilt::new(0.5, 10.5, linear()).is_err());
}

#[test]
fn a_hostile_second_brush_renders_without_panicking() {
    let nan = BrushSettings {
        size: f32::NAN,
        spacing: f32::NAN,
        flow: f32::INFINITY,
        angle: f32::NAN,
        csp_tip_scale: Some([f32::NAN, -1.0]),
        csp_tip_colors: vec![Some(CspTipColor { width: 9000, height: 1, rgb: vec![1, 2].into() }), None],
        csp_tip_grays: vec![true; 3],
        csp_spray: Some(CspSpray { size: f32::NAN, count: u32::MAX, bias: f32::NAN, ..Default::default() }),
        ..brush(solid(1, 1), 1.0)
    };
    // A second brush inside a second brush is ignored rather than followed.
    let nested = only(&only(&brush(solid(2, 2), 10.0)));
    assert!(!nested.csp_second_brush().unwrap().dual_brush.enabled);
    for b in [only(&nan), nested, only(&BrushSettings { tip: TipShape::Sequence(vec![]), ..nan.clone() })] {
        paint(&b, &line(0.0, 1.0)[..4]);
    }
}
