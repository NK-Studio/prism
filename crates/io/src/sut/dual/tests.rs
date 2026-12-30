//! Dual brush: mapping, unsupported settings and hostile values.
use super::super::material::tests::{c2f, database_sized, tar, tile_fixture_color};
use super::super::tests::reference_blob;
use super::super::{AbrImport, Row, read_tool};
use super::*;
use prism_paint::csp_ribbon::CspRibbon;
use prism_paint::{Control, CspDualAdd, MaskMode};

fn row(fields: &[(&str, Value)]) -> Row {
    fields.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}
fn int(v: i64) -> Value {
    Value::Integer(v)
}
/// A 2×1 tip material at `path`.
fn material(path: &str) -> Row {
    let pixels = tar(&c2f(&database_sized(1, 1024, tile_fixture_color(2, 1, &[255, 128], &[[0, 0, 0]; 2]))));
    row(&[("OriginalPath", Value::Text(path.into())), ("FileData", Value::Blob(pixels))])
}
fn import_with(fields: &[(&str, Value)], materials: &dyn Fn() -> Result<Vec<Row>, String>) -> AbrImport {
    let node = row(&[("NodeName", Value::Text("Dual".into()))]);
    read_tool(&node, &row(fields), materials, "SUT", &prism_raster::Interrupt::NONE).unwrap()
}
fn import(fields: &[(&str, Value)]) -> AbrImport {
    import_with(fields, &|| Ok(Vec::new()))
}
fn dual(code: i64, more: &[(&str, Value)]) -> AbrImport {
    let mut fields = vec![("UseDualBrush", int(1)), ("DualBrushCompositeMode", int(code))];
    fields.extend(more.iter().cloned());
    import(&fields)
}

#[test]
fn masking_modes_run_with_a_round_second_tip() {
    for (code, mode) in [(1, MaskMode::Multiply), (3, MaskMode::Subtract), (4, MaskMode::Darken), (11, MaskMode::HardMix), (12, MaskMode::LinearHeight)] {
        let imported = dual(
            code,
            &[("DualSize", Value::Number(40.0)), ("DualHardness", int(50)), ("DualAutoIntervalType", int(0)), ("DualInterval", Value::Number(25.0))],
        );
        let d = &imported.presets[0].brush.dual_brush;
        assert!(d.enabled, "{code}");
        assert_eq!(d.mode, mode);
        assert_eq!(d.tip, TipShape::Round);
        assert_eq!((d.size, d.hardness, d.spacing), (40.0, 0.5, 0.25));
        assert!(imported.warnings.is_empty(), "{code}: {:?}", imported.warnings);
    }
}

#[test]
fn adding_modes_run_as_union_dual_brushes() {
    for (code, add) in [(0, CspDualAdd::Normal), (2, CspDualAdd::Add), (5, CspDualAdd::Lighten), (6, CspDualAdd::Screen)] {
        let imported = dual(code, &[("DualSize", Value::Number(30.0))]);
        let d = &imported.presets[0].brush.dual_brush;
        assert!(d.enabled, "{code}");
        assert_eq!(d.csp_add, Some(add), "{code}");
        assert_eq!(d.size, 30.0);
        assert!(imported.warnings.is_empty(), "{code}: {:?}", imported.warnings);
    }
    // Masking modes keep masking.
    assert_eq!(dual(1, &[]).presets[0].brush.dual_brush.csp_add, None);
}

#[test]
fn unknown_modes_leave_the_dual_brush_off() {
    for (code, warning) in [(13, "mode 13 is not supported"), (-4, "mode -4")] {
        let imported = dual(code, &[]);
        assert!(!imported.presets[0].brush.dual_brush.enabled, "{code}");
        assert!(imported.warnings.iter().any(|w| w.contains(warning)), "{code}: {:?}", imported.warnings);
    }
    assert!(!import(&[("DualBrushCompositeMode", int(1))]).presets[0].brush.dual_brush.enabled, "off without UseDualBrush");
}

fn second(imported: &AbrImport) -> &BrushSettings {
    imported.presets[0].brush.dual_brush.csp_brush.as_deref().expect("a second brush")
}

#[test]
fn spray_thickness_and_rotation_map_onto_the_second_brush() {
    let imported = dual(
        1,
        &[
            ("DualSize", Value::Number(100.0)),
            ("DualUseSpray", int(1)),
            ("DualSpraySize", Value::Number(10.0)),
            ("DualSprayDensity", int(40)),
            ("DualSprayBias", int(-50)),
            ("DualSpraySizeSyncBrushSize", int(1)),
            ("DualThickness", int(50)),
            ("DualRotation", Value::Number(30.0)),
            ("DualRotationInSpray", Value::Number(20.0)),
            ("DualRotationEffector", int(1)),
            ("DualRotationEffectorInSpray", int(0xc1)),
            ("DualRotationRandomInSpray", int(50)),
        ],
    );
    let (d, b) = (&imported.presets[0].brush.dual_brush, second(&imported));
    assert_eq!((d.size, d.angle, b.csp_tip_scale), (100.0, -30.0, Some([0.5, 1.0])));
    let spray = b.csp_spray.as_ref().unwrap();
    assert_eq!((spray.size, spray.count, spray.bias, spray.angle, spray.size_ratio), (10.0, 40, -0.5, -20.0, Some(0.1)));
    assert_eq!((spray.angle_input, spray.angle_jitter), (prism_paint::csp_spray::CspParticleAngle::Direction, 0.5));
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    let tall = dual(1, &[("DualSize", Value::Number(10.0)), ("DualThickness", int(200)), ("DualVerticalThicknes", int(1))]);
    assert_eq!((tall.presets[0].brush.dual_brush.size, second(&tall).csp_tip_scale), (10.0, Some([1.0, 2.0])));
}

/// D/Kaminari (size by pressure, flips, tip colours, darken) and Crystal sparkles (random flow and
/// particle size, density by pressure) under their `Dual*` keys.
#[test]
fn pen_input_random_and_colours_map_onto_the_second_brush() {
    use super::super::tests::curve_effector;
    let linear = [[0.0, 0.0], [1.0, 1.0]];
    let imported = dual(
        0,
        &[
            ("DualSizeEffector", Value::Blob(curve_effector(&linear, 20))),
            ("DualIntervalEffector", Value::Blob(curve_effector(&linear, 40))),
            ("DualThicknessEffector", Value::Blob(curve_effector(&linear, 75))),
            ("DualFlowEffector", Value::Blob(curve_effector(&linear, 0))),
            ("DualFlow", int(20)),
            ("DualRotationEffector", int(0xc3)),
            ("DualRotationRandomScale", int(100)),
            ("DualPatternReverseHorizontal", int(1)),
            ("DualPatternReverseVertical", int(1)),
            ("DualBlendPatternByDarken", int(1)),
            ("DualAdjustFlowByInterval", int(1)),
            ("ChangeRGBByDual", int(1)),
        ],
    );
    assert!(imported.warnings.is_empty(), "{:?}", imported.warnings);
    let b = second(&imported);
    assert!(imported.presets[0].brush.dual_brush.csp_apply_rgb);
    assert_eq!((b.flow, b.flip_x, b.flip_y, b.csp_darken_tips, b.csp_flow_by_spacing), (0.2, true, true, true, true));
    assert!(b.shape_dynamics.enabled && b.transfer.enabled);
    assert_eq!((b.shape_dynamics.size.control, b.shape_dynamics.size.minimum), (Control::PenPressure, 0.2));
    assert_eq!((b.shape_dynamics.angle.control, b.shape_dynamics.angle.jitter), (Control::Direction, 0.5));
    assert_eq!(b.csp_spacing_dynamic.as_ref().map(|d| d.minimum), Some(0.4));
    assert_eq!(b.csp_thickness_dynamic.as_ref().map(|t| t.dynamic.minimum), Some(0.75));
    // The settings survive a saved preset.
    let brush = &imported.presets[0].brush;
    let back: BrushSettings = serde_json::from_str(&serde_json::to_string(brush).unwrap()).unwrap();
    assert_eq!(&back, brush);
}

#[test]
fn unsupported_dual_settings_are_named_in_one_warning() {
    let imported = dual(1, &[("DualTextureImage", Value::Blob(vec![0; 8])), ("DualContinuousPlot", int(1)), ("DualSizeUnit", int(1))]);
    assert!(imported.presets[0].brush.dual_brush.enabled);
    let warning = imported.warnings.iter().find(|w| w.contains("dual brush settings")).expect("one warning");
    for part in ["texture", "continuous spraying", "size units"] {
        assert!(warning.contains(part), "{part}: {warning}");
    }
    // A density no step can lay is limited, as the first brush's.
    let dense = dual(1, &[("DualUseSpray", int(1)), ("DualSprayDensity", int(4000))]);
    assert_eq!(second(&dense).csp_spray.as_ref().unwrap().count, prism_paint::csp_spray::MAX_PARTICLES);
    assert!(dense.warnings.iter().any(|w| w.contains("limited")), "{:?}", dense.warnings);
}

#[test]
fn image_tips_are_read_and_broken_ones_keep_the_brush() {
    let materials = || Ok(vec![material("a.layer"), material("b.layer")]);
    let fields = [
        ("UseDualBrush", int(1)),
        ("DualBrushCompositeMode", int(1)),
        ("DualUsePatternImage", int(1)),
        ("DualPatternImageArray", Value::Blob(reference_blob(&["a.layer", "b.layer"]))),
    ];
    let imported = import_with(&fields, &materials);
    match &imported.presets[0].brush.dual_brush.tip {
        TipShape::Sequence(tips) => assert_eq!(tips.len(), 2),
        other => panic!("expected two tips, got {other:?}"),
    }
    let one = [
        ("UseDualBrush", int(1)),
        ("DualBrushCompositeMode", int(1)),
        ("DualUsePatternImage", int(1)),
        ("DualPatternImageArray", Value::Blob(reference_blob(&["a.layer"]))),
    ];
    assert!(matches!(import_with(&one, &materials).presets[0].brush.dual_brush.tip, TipShape::Sampled(_)));
    // Missing tip materials (a download cache without them) keep the dual brush on.
    let missing = import_with(&one, &|| Ok(Vec::new()));
    let d = &missing.presets[0].brush.dual_brush;
    assert!(d.enabled);
    assert_eq!(d.tip, TipShape::Round);
    assert!(
        missing.warnings.iter().any(|w| w.contains("1 of 1 referenced SUT dual brush tips are missing; the dual brush uses a round tip")),
        "{:?}",
        missing.warnings
    );
    let two = [
        ("UseDualBrush", int(1)),
        ("DualBrushCompositeMode", int(1)),
        ("DualUsePatternImage", int(1)),
        ("DualPatternImageArray", Value::Blob(reference_blob(&["a.layer", "gone.layer", "b.layer"]))),
    ];
    let partial = import_with(&two, &materials);
    match &partial.presets[0].brush.dual_brush.tip {
        TipShape::Sequence(tips) => assert_eq!(tips.len(), 2),
        other => panic!("expected the two present tips, got {other:?}"),
    }
    assert!(partial.warnings.iter().any(|w| w.contains("1 of 3") && w.contains("remaining tips")), "{:?}", partial.warnings);
    // Ambiguous paths are a broken file, not a missing asset: the dual brush stays off.
    let twice = || Ok(vec![material("a.layer"), material("a.layer")]);
    let ambiguous = import_with(&one, &twice);
    assert!(!ambiguous.presets[0].brush.dual_brush.enabled);
    assert!(ambiguous.warnings.iter().any(|w| w.contains("ambiguous")), "{:?}", ambiguous.warnings);
    let garbage =
        [("UseDualBrush", int(1)), ("DualBrushCompositeMode", int(1)), ("DualUsePatternImage", int(1)), ("DualPatternImageArray", Value::Blob(vec![1; 3]))];
    assert!(!import_with(&garbage, &materials).presets[0].brush.dual_brush.enabled);
}

/// D/Kaminari and D/Raigeki: an adding (Normal) dual brush whose only tip material is missing
/// painted its round stand-in as solid `DualSize` discs over the stroke.
#[test]
fn adding_dual_brush_without_any_tip_is_left_off() {
    for (code, add) in [(0, CspDualAdd::Normal), (2, CspDualAdd::Add), (5, CspDualAdd::Lighten), (6, CspDualAdd::Screen)] {
        let fields = [
            ("UseDualBrush", int(1)),
            ("DualBrushCompositeMode", int(code)),
            ("DualUsePatternImage", int(1)),
            ("DualPatternImageArray", Value::Blob(reference_blob(&["gone.layer"]))),
            ("DualSize", Value::Number(746.0)),
            ("DualRibbon", int(1)),
        ];
        let imported = import_with(&fields, &|| Ok(Vec::new()));
        let b = &imported.presets[0].brush;
        assert!(!b.dual_brush.enabled, "{code}");
        assert_eq!(b.dual_brush.csp_add, None, "{code}");
        assert!(
            imported.warnings.iter().any(|w| w.contains("1 of 1 referenced SUT dual brush tips are missing; the adding dual brush is not applied")),
            "{code}: {:?}",
            imported.warnings
        );
        // Settings of a dual brush that is not applied are not reported as ignored.
        assert!(!imported.warnings.iter().any(|w| w.contains("ribbon")), "{code}: {:?}", imported.warnings);
        // With its tip present the same brush adds as before, its tip laid as a ribbon.
        let present = import_with(&fields, &|| Ok(vec![material("gone.layer")]));
        assert_eq!(present.presets[0].brush.dual_brush.csp_ribbon, Some(CspRibbon::default()), "{code}");
        assert!(!present.warnings.iter().any(|w| w.contains("ribbon")), "{code}: {:?}", present.warnings);
        assert_eq!(present.presets[0].brush.dual_brush.csp_add, Some(add), "{code}");
    }
}

/// A dual ribbon snaps its rotation to quarter turns, and is only laid with tip images and
/// without spraying (as the brush's own), with its thickness and flips.
#[test]
fn dual_ribbons_need_a_tip_image_and_no_spray() {
    let fields = |more: &[(&'static str, Value)]| {
        let mut f = vec![
            ("UseDualBrush", int(1)),
            ("DualUsePatternImage", int(1)),
            ("DualPatternImageArray", Value::Blob(reference_blob(&["a.layer"]))),
            ("DualSize", Value::Number(100.0)),
            ("DualRibbon", int(1)),
        ];
        f.extend(more.iter().cloned());
        import_with(&f, &|| Ok(vec![material("a.layer")]))
    };
    let turned = fields(&[("DualRotation", Value::Number(100.0)), ("DualThickness", int(200)), ("DualPatternReverseHorizontal", int(1))]);
    let d = &turned.presets[0].brush.dual_brush;
    assert_eq!((d.csp_ribbon, d.size), (Some(CspRibbon { quarter_turns: 1 }), 100.0));
    assert_eq!((second(&turned).csp_tip_scale, second(&turned).flip_x), (Some([2.0, 1.0]), true));
    assert!(turned.warnings.is_empty(), "{:?}", turned.warnings);
    for off in [fields(&[("DualUseSpray", int(1))]), fields(&[("DualUsePatternImage", int(0))])] {
        assert_eq!(off.presets[0].brush.dual_brush.csp_ribbon, None);
        assert!(off.warnings.is_empty(), "{:?}", off.warnings);
    }
}

#[test]
fn hostile_dual_values_stay_bounded() {
    for value in [Value::Number(f64::NAN), Value::Number(-1e300), Value::Number(1e300), int(i64::MIN), Value::Text("x".into())] {
        let fields: Vec<(&str, Value)> = [
            "DualSize",
            "DualHardness",
            "DualThickness",
            "DualRotation",
            "DualInterval",
            "DualAutoIntervalType",
            "DualSpraySize",
            "DualSprayDensity",
            "DualRotationEffector",
        ]
        .into_iter()
        .map(|k| (k, value.clone()))
        .chain([("DualUseSpray", int(1))])
        .collect();
        let imported = dual(1, &fields);
        let d = &imported.presets[0].brush.dual_brush;
        assert!(d.size.is_finite() && (0.5..=MAX_BRUSH_SIZE).contains(&d.size), "{value:?}: {}", d.size);
        let spray = second(&imported).csp_spray.as_ref().unwrap();
        assert!((0.5..=MAX_BRUSH_SIZE).contains(&spray.size) && (1..=prism_paint::csp_spray::MAX_PARTICLES).contains(&spray.count), "{value:?}");
        assert!(second(&imported).csp_tip_scale.unwrap().iter().all(|s| (0.01..=10.0).contains(s)), "{value:?}");
        assert!(d.spacing.is_finite() && d.spacing > 0.0);
        assert!(d.angle.is_finite());
    }
}

/// Crystal sparkles synchronizes its second brush with the brush size; D/Kaminari does not.
#[test]
fn a_synchronized_second_brush_follows_the_brush_size() {
    let resized = |sync: i64| {
        let imported = dual(1, &[("BrushSize", Value::Number(50.0)), ("DualSize", Value::Number(20.0)), ("SyncDualBrushSize", int(sync))]);
        let b = BrushSettings { size: 100.0, ..imported.presets[0].brush.clone() };
        (b.csp_second_brush().unwrap().size, b.bounded_for_render().dual_brush.size)
    };
    assert_eq!((resized(1), resized(0)), ((40.0, 40.0), (20.0, 20.0)));
}
