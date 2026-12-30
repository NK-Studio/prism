use super::*;

fn session(w: u32, h: u32) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": w, "height": h, "background": "transparent"})).unwrap();
    s
}

fn surface(s: &Session) -> Surface {
    let d = s.active().unwrap();
    d.doc.layer(d.active_layer.unwrap()).unwrap().surface().unwrap().clone()
}

fn rgba(s: &Session, x: i32, y: i32) -> [f32; 4] {
    surface(s).rgba(x, y)
}

fn same_pixels(a: &Surface, b: &Surface, r: Rect) -> bool {
    (r.y0..r.y1).all(|y| (r.x0..r.x1).all(|x| a.pixel(x, y) == b.pixel(x, y)))
}

#[test]
fn stroke_backwards_compatible() {
    let mut s = session(80, 40);
    let r = s.execute("paint.stroke", json!({"points": [[4, 20], [60, 20]], "size": 6, "color": "#0000ff"})).unwrap();
    assert_eq!(r["damage"].as_array().unwrap().len(), 4);
    assert_eq!(rgba(&s, 30, 20), [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(rgba(&s, 30, 30)[3], 0.0);
    // [x, y, pressure] with the default pressure-size brush: light pressure → thinner line.
    s.execute("paint.stroke", json!({"points": [[4, 5, 0.2], [60, 5, 0.2]], "size": 10})).unwrap();
    // A 2 px line on the row boundary y = 5 paints the two rows beside it (partly: their
    // anti-aliased edges) and nothing three rows away.
    assert!(rgba(&s, 30, 4)[3] > 0.5 && rgba(&s, 30, 5)[3] > 0.5 && rgba(&s, 30, 8)[3] < 0.01);
}

#[test]
fn stroke_accepts_full_points_brush_and_preset() {
    let mut s = session(200, 100);
    // 7-tuples plus a brush object with tilt-driven angle on a flat tip.
    let brush = json!({"size": 30, "roundness": 0.2, "pressureSize": false, "spacing": 0.1,
        "shapeDynamics": {"enabled": true, "angle": {"control": "penTilt"}}});
    s.execute("paint.stroke", json!({"points": [[50, 50, 1, 0, -45, 0, 0], [52, 50, 1, 0, -45, 0, 16]], "brush": brush})).unwrap();
    // A pen leaning up the screen: the flat tip lies across the lean, as in Photoshop (its height
    // turns towards the lean).
    assert!(rgba(&s, 40, 50)[3] > 0.9 && rgba(&s, 62, 50)[3] > 0.9 && rgba(&s, 50, 40)[3] < 0.01);
    // Leaning sideways stands it up.
    s.execute("paint.stroke", json!({"points": [[100, 50, 1, 45, 0, 0, 0], [100, 52, 1, 45, 0, 0, 16]], "brush": brush})).unwrap();
    assert!(rgba(&s, 100, 40)[3] > 0.9 && rgba(&s, 100, 62)[3] > 0.9 && rgba(&s, 110, 50)[3] < 0.01);
    // Object points.
    s.execute("paint.stroke", json!({"points": [{"x": 150, "y": 20}, {"x": 180, "y": 20, "pressure": 1.0}], "size": 4, "brush": {"pressureSize": false}}))
        .unwrap();
    assert!(rgba(&s, 165, 20)[3] > 0.9);
    // Presets by name.
    s.execute("paint.stroke", json!({"points": [[20, 80], [120, 80]], "preset": "Hard Round"})).unwrap();
    assert!(rgba(&s, 70, 80)[3] > 0.99);
    assert!(s.execute("paint.stroke", json!({"points": [[1, 1]], "preset": "Nope"})).is_err());
    assert!(s.execute("paint.stroke", json!({"points": [[1, 1]], "brush": {"size": "big"}})).is_err());
}

#[test]
fn paint_commands_bound_hostile_time_and_reject_oversized_brushes() {
    let mut s = session(32, 32);
    let timed = s.execute(
        "paint.stroke",
        json!({
            "points": [[16, 16, 1, 0, 0, 0, 0], [16, 16, 1, 0, 0, 0, 1.7976931348623157e308]],
            "brush": {"buildUp": true, "buildUpRate": 1000, "size": 4, "pressureSize": false}
        }),
    );
    assert!(timed.is_ok(), "the bounded airbrush catch-up should still commit: {timed:?}");

    for command in ["paint.stroke", "paint.pencil"] {
        let result = s.execute(command, json!({"points": [[8, 8]], "size": 1e30}));
        assert!(result.is_err(), "{command} must reject an oversized brush before rasterizing");
    }
    let result = s.execute("paint.stroke", json!({"points": [[8, 8]], "brush": {"dualBrush": {"enabled": true, "size": 1e30}}}));
    assert!(result.is_err(), "enabled dual brush dimensions are bounded too");

    s.execute("tools.setBrush", json!({"size": 5000})).expect("the shared brush limit is accepted");
    assert!(s.execute("tools.setBrush", json!({"size": 5001})).is_err(), "tools.setBrush must reject sizes above the shared limit");
    assert_eq!(s.tools.brush.size, 5000.0, "a rejected brush update must not change the session brush");
}

#[test]
fn replay_is_deterministic() {
    let params = json!({"points": [[10, 50], [60, 30, 0.7], [120, 60, 0.9], [180, 40]], "preset": "Spatter", "color": "#ff8800"});
    let run = || {
        let mut s = session(200, 100);
        s.execute("paint.stroke", params.clone()).unwrap();
        s.execute("tools.setBrush", json!({"preset": "Confetti"})).unwrap();
        s.execute("paint.stroke", json!({"points": [[10, 80], [190, 80]]})).unwrap();
        s
    };
    let (a, b) = (run(), run());
    let r = Rect::new(0, 0, 200, 100);
    assert!(same_pixels(&surface(&a), &surface(&b), r));
    // Replaying the journal into a fresh session reproduces the pixels.
    let mut c = session(200, 100);
    for (id, p) in a.journal.iter().skip(1) {
        c.execute(id, p.clone()).unwrap();
    }
    assert!(same_pixels(&surface(&a), &surface(&c), r));
    // A different explicit seed changes the scatter.
    let mut d = session(200, 100);
    let mut p2 = params.clone();
    p2["seed"] = json!(12345);
    d.execute("paint.stroke", p2).unwrap();
    let mut e = session(200, 100);
    e.execute("paint.stroke", params).unwrap();
    assert!(!same_pixels(&surface(&d), &surface(&e), r));
}

#[test]
fn pencil_is_aliased_and_auto_erases() {
    let mut s = session(60, 30);
    s.execute("paint.pencil", json!({"points": [[5, 10.3], [50, 10.3]], "size": 5, "color": "#000000"})).unwrap();
    let surf = surface(&s);
    for y in 0..30 {
        for x in 0..60 {
            let a = surf.rgba(x, y)[3];
            assert!(a == 0.0 || a == 1.0);
        }
    }
    s.execute("tools.setColors", json!({"foreground": "#000000", "background": "#ffffff"})).unwrap();
    // Starting on a foreground pixel: paints background.
    s.execute("paint.pencil", json!({"points": [[20, 10], [20, 25]], "size": 3, "autoErase": true})).unwrap();
    assert_eq!(rgba(&s, 20, 22), [1.0, 1.0, 1.0, 1.0]);
    // Starting elsewhere: paints foreground.
    s.execute("paint.pencil", json!({"points": [[40, 25], [40, 28]], "size": 3, "autoErase": true})).unwrap();
    assert_eq!(rgba(&s, 40, 26), [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn mixer_brush_reservoir_and_cleaning() {
    let mut s = session(200, 30);
    s.execute("tools.setColors", json!({"foreground": "#ff0000"})).unwrap();
    s.execute(
        "paint.mixerBrush",
        json!({"points": [[5, 15], [195, 15]], "size": 8, "wet": 0, "load": 0, "mix": 0, "brush": {"pressureSize": false, "spacing": 0.25}}),
    )
    .unwrap();
    assert!(rgba(&s, 10, 15)[3] > 0.95 && rgba(&s, 190, 15)[3] < 0.5, "low load dries out");
    assert!(s.tools.mixer.pickup.is_none(), "cleaned after stroke");
    // Wet, not cleaned: the pickup persists into the session.
    s.execute("paint.mixerBrush", json!({"points": [[5, 5], [100, 5]], "size": 8, "wet": 100, "mix": 80, "cleanAfterStroke": false})).unwrap();
    assert!(s.tools.mixer.pickup.is_some());
    // Sample All Layers path runs.
    s.execute("paint.mixerBrush", json!({"points": [[5, 25], [50, 25]], "size": 6, "sampleAllLayers": true})).unwrap();
}

#[test]
fn color_replacement_modes() {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 60, "height": 40, "background": "#33993f"})).unwrap();
    s.execute("tools.setColors", json!({"foreground": "#ff0000"})).unwrap();
    let before = rgba(&s, 30, 20);
    s.execute("paint.colorReplacement", json!({"points": [[10, 20], [50, 20]], "size": 20, "mode": "color", "tolerance": 20})).unwrap();
    let c = rgba(&s, 30, 20);
    let lum = |c: [f32; 4]| prism_color::blend::lum([c[0], c[1], c[2]]);
    assert!(c[0] > c[1], "{c:?}");
    assert!((lum(c) - lum(before)).abs() < 0.02);
    s.execute("paint.colorReplacement", json!({"points": [[10, 5], [50, 5]], "size": 6, "mode": "luminosity", "sampling": "once", "limits": "discontiguous"}))
        .unwrap();
    assert!((lum(rgba(&s, 30, 5)) - 0.3).abs() < 0.02);
    assert!(s.execute("paint.colorReplacement", json!({"points": [[1, 1]], "mode": "bogus"})).is_err());
}

#[test]
fn presets_save_load_delete_round_trip() {
    let mut s = session(10, 10);
    let n0 = s.execute("brush.presets.list", json!({})).unwrap()["presets"].as_array().unwrap().len();
    assert!(n0 >= 12);
    s.execute("brush.presets.save", json!({"name": "Mine", "brush": {"size": 77, "scattering": {"enabled": true, "count": 3}}})).unwrap();
    let list = s.execute("brush.presets.list", json!({"full": true})).unwrap();
    let mine = list["presets"].as_array().unwrap().iter().find(|p| p["name"] == "Mine").unwrap().clone();
    assert_eq!(mine["brush"]["size"], 77.0);
    assert_eq!(mine["brush"]["scattering"]["count"], 3);
    // Round trip: select it, read it back.
    let b = s.execute("tools.setBrush", json!({"preset": "mine"})).unwrap();
    assert_eq!(b["size"], 77.0);
    let back: BrushSettings = serde_json::from_value(s.execute("brush.get", json!({})).unwrap()).unwrap();
    assert_eq!(back, s.tools.brush);
    // Overwrite, then delete.
    s.execute("brush.presets.save", json!({"name": "Mine"})).unwrap();
    assert_eq!(s.tools.presets.len(), n0 + 1);
    s.execute("brush.presets.delete", json!({"name": "Mine"})).unwrap();
    assert_eq!(s.tools.presets.len(), n0);
    assert!(s.execute("brush.presets.delete", json!({"name": "Mine"})).is_err());
    assert!(s.execute("brush.presets.save", json!({})).is_err());
}

#[test]
fn set_brush_merges_fields() {
    let mut s = session(10, 10);
    s.execute("tools.setBrush", json!({"size": 55, "shapeDynamics": {"enabled": true, "size": {"jitter": 0.5}}})).unwrap();
    s.execute("tools.setBrush", json!({"shapeDynamics": {"angle": {"jitter": 0.25}}})).unwrap();
    let b = &s.tools.brush;
    assert_eq!(b.size, 55.0);
    assert!(b.shape_dynamics.enabled && b.shape_dynamics.size.jitter == 0.5 && b.shape_dynamics.angle.jitter == 0.25);
    s.execute("tools.setBrush", json!({"reset": true})).unwrap();
    assert_eq!(s.tools.brush, BrushSettings::default());
    // Protect texture carries the pattern across textured presets.
    s.execute("tools.setBrush", json!({"preset": "Chalk", "protectTexture": true})).unwrap();
    let chalk_pattern = s.tools.brush.texture.pattern.clone();
    s.execute("tools.setBrush", json!({"preset": "Canvas Texture"})).unwrap();
    assert_eq!(s.tools.brush.texture.pattern, chalk_pattern);
}

fn independent_pressure_curves_patch() -> Value {
    json!({
        "shapeDynamics": {"enabled": true, "size": {
            "control": "penPressure", "minimum": 0.1,
            "pressureCurve": [[0.0, 0.0], [0.25, 0.7], [1.0, 1.0]]
        }},
        "transfer": {"enabled": true,
            "opacity": {"control": "penPressure", "pressureCurve": [[0.0, 0.2], [0.5, 0.3], [1.0, 0.9]]},
            "flow": {"control": "penPressure", "pressureCurve": [[0.0, 1.0], [0.75, 0.6], [1.0, 0.1]]}
        },
        "texture": {"enabled": true, "eachTip": true, "depthJitter": {
            "control": "penPressure", "pressureCurve": [[0.0, 0.4], [0.5, 0.8], [1.0, 0.5]]
        }}
    })
}

const PRESSURE_CURVE_PATHS: [&str; 4] =
    ["/shapeDynamics/size/pressureCurve", "/transfer/opacity/pressureCurve", "/transfer/flow/pressureCurve", "/texture/depthJitter/pressureCurve"];

#[test]
fn set_brush_preserves_independent_pressure_curves_across_partial_patches() {
    let mut s = session(10, 10);
    let patch = independent_pressure_curves_patch();
    let initial = s.execute("tools.setBrush", patch.clone()).unwrap();
    for path in PRESSURE_CURVE_PATHS {
        assert_eq!(initial.pointer(path), patch.pointer(path), "{path}");
    }
    // Editing another field inside each dynamic must retain that dynamic's imported curve.
    for unrelated in [
        json!({"size": 31}),
        json!({"shapeDynamics": {"size": {"minimum": 0.3}}}),
        json!({"transfer": {"opacity": {"jitter": 0.2}, "flow": {"minimum": 0.4}}}),
        json!({"texture": {"depthJitter": {"jitter": 0.1}}}),
    ] {
        s.execute("tools.setBrush", unrelated).unwrap();
        let actual = s.execute("brush.get", json!({})).unwrap();
        for path in PRESSURE_CURVE_PATHS {
            assert_eq!(actual.pointer(path), patch.pointer(path), "{path}");
        }
    }
    // Clearing one response restores that controller's default without touching the others.
    let cleared = s.execute("tools.setBrush", json!({"transfer": {"opacity": {"pressureCurve": null}}})).unwrap();
    assert!(s.tools.brush.transfer.opacity.pressure_curve.is_none());
    for path in [PRESSURE_CURVE_PATHS[0], PRESSURE_CURVE_PATHS[2], PRESSURE_CURVE_PATHS[3]] {
        assert_eq!(cleared.pointer(path), patch.pointer(path), "{path}");
    }
}

#[test]
fn set_brush_rejects_invalid_pressure_curves_without_changing_settings() {
    let mut s = session(10, 10);
    let valid = independent_pressure_curves_patch();
    s.execute("tools.setBrush", valid.clone()).unwrap();
    let before = s.tools.brush.clone();
    let too_many: Vec<[f64; 2]> = (0..17).map(|i| [f64::from(i) / 16.0, 0.5]).collect();
    let malformed = [
        json!([]),
        json!([[0.0, 0.0]]),
        json!(too_many),
        json!([[-0.1, 0.0], [1.0, 1.0]]),
        json!([[0.0, 0.0], [1.1, 1.0]]),
        json!([[0.0, -0.1], [1.0, 1.0]]),
        json!([[0.0, 0.0], [1.0, 1.1]]),
        json!([[0.5, 0.0], [0.5, 1.0]]),
        json!([[1.0, 0.0], [0.0, 1.0]]),
        json!([[0.0, null], [1.0, 1.0]]),
        json!([[0.0, "invalid"], [1.0, 1.0]]),
        json!([[0.0], [1.0, 1.0]]),
        json!([[0.0, 0.0, 0.5], [1.0, 1.0]]),
        json!({"points": [[0.0, 0.0], [1.0, 1.0]]}),
    ];
    for path in PRESSURE_CURVE_PATHS {
        for curve in &malformed {
            let mut patch = valid.clone();
            *patch.pointer_mut(path).unwrap() = curve.clone();
            patch["size"] = json!(93);
            let error = s.execute("tools.setBrush", patch).unwrap_err();
            assert!(matches!(error, EngineError::BadParams { .. }), "{path}: {curve}: {error}");
            assert_eq!(s.tools.brush, before, "a rejected {path} must leave all brush settings intact: {curve}");
        }
    }
}

#[test]
fn csp_anti_alias_levels_validate_and_accept_legacy_flags() {
    let mut s = session(40, 40);
    for bad in [json!(4), json!(-1), json!(1.5), json!("strong")] {
        let before = s.tools.brush.clone();
        assert!(s.execute("tools.setBrush", json!({"brush": {"cspAntiAlias": bad}})).is_err(), "{bad}");
        assert_eq!(before, s.tools.brush);
    }
    for (value, level) in [(json!(3), 3), (json!(false), 0), (json!(true), 1)] {
        s.execute("tools.setBrush", json!({"brush": {"cspAntiAlias": value}})).unwrap();
        assert_eq!(s.tools.brush.csp_anti_alias, Some(level));
        s.execute("paint.stroke", json!({"points": [[10, 20], [30, 20]], "color": "#000000"})).unwrap();
    }
}

#[test]
fn brush_patch_removes_cleared_optional_settings_and_switches_enum_variants() {
    let cmd = "tools.setBrush";
    let curve = prism_paint::PressureCurve::new(vec![[0.0, 0.0], [0.5, 1.0], [1.0, 1.0]]).unwrap();
    let full = BrushSettings {
        csp_anti_alias: Some(0),
        csp_tip_scale: Some([1.0, 2.4]),
        csp_spray: Some(prism_paint::CspSpray::default()),
        csp_water_edge: Some(prism_paint::CspWaterEdge::default()),
        shape_dynamics: prism_paint::ShapeDynamics {
            enabled: true,
            size: prism_paint::Dynamic { pressure_curve: Some(curve), ..prism_paint::Dynamic::controlled(prism_paint::Control::PenPressure) },
            ..Default::default()
        },
        texture: prism_paint::Texture { pattern: prism_paint::Pattern::Tile(GrayTile::from_fn(4, 4, |x, _| x as f32 / 4.0)), ..Default::default() },
        ..Default::default()
    };
    let mut cleared = full.clone();
    cleared.csp_anti_alias = None;
    cleared.csp_tip_scale = None;
    cleared.csp_spray = None;
    cleared.csp_water_edge = None;
    cleared.shape_dynamics.size.pressure_curve = None;
    cleared.texture.pattern = prism_paint::Pattern::Procedural { style: prism_paint::PatternStyle::Dots, size: 32, seed: 2 };
    for (from, to) in [(&full, &cleared), (&cleared, &full)] {
        let patch = brush_patch(from, to);
        assert_eq!(merge_brush(from, &patch, cmd).unwrap(), *to, "{patch}");
    }
}

/// CSP post correction smooths the committed line; other brushes keep their input path.
#[test]
fn post_correction_smooths_the_committed_stroke_only_for_brushes_that_have_it() {
    let pts: Vec<Value> = (0..=60).map(|i| json!([10 + i * 3, if i % 2 == 0 { 44 } else { 56 }, 1.0])).collect();
    // Rows the zigzag reaches but a smoothed line through y = 50 does not.
    let far = |s: &Session| (40..160).filter(|x| rgba(s, *x, 43)[3] > 0.2 || rgba(s, *x, 57)[3] > 0.2).count();
    let brush = |extra: Value| {
        let mut b = json!({"size": 3, "hardness": 1.0, "pressureSize": false, "spacing": 0.1, "smoothing": {"amount": 0}});
        for (k, v) in extra.as_object().unwrap() {
            b[k] = v.clone();
        }
        b
    };
    let mut plain = session(200, 100);
    plain.execute("paint.stroke", json!({"points": pts, "brush": brush(json!({})), "seed": 1})).unwrap();
    assert!(far(&plain) > 20, "{}", far(&plain));
    let mut fixed = session(200, 100);
    fixed.execute("paint.stroke", json!({"points": pts, "brush": brush(json!({"cspPostCorrection": 100})), "seed": 1})).unwrap();
    assert_eq!(far(&fixed), 0);
    assert!(rgba(&fixed, 100, 50)[3] > 0.5, "the smoothed line runs through the middle");
    // Hostile levels and zooms never panic.
    for (level, zoom) in [(json!(1e30), json!(1e-9)), (json!(-3), json!(0)), (json!(100), json!(1e9))] {
        let mut s = session(200, 100);
        let _ = s.execute("paint.stroke", json!({"points": pts, "brush": brush(json!({"cspPostCorrection": level})), "zoom": zoom}));
    }
}

/// Flags stored only when on are switched off again by the panel's patch (a null).
#[test]
fn an_imported_second_brush_survives_patches_and_is_validated() {
    let second = BrushSettings { flip_x: true, flow: 0.4, ..Default::default() };
    let mut base = BrushSettings::default();
    (base.dual_brush.enabled, base.dual_brush.csp_brush) = (true, Some(Box::new(second)));
    // Untouched by other settings, and left out of patches that do not change it.
    let bigger = merge_brush(&base, &json!({"dualBrush": {"size": 77.0}}), "t").unwrap();
    assert_eq!((bigger.dual_brush.size, &bigger.dual_brush.csp_brush), (77.0, &base.dual_brush.csp_brush));
    let patch = brush_patch(&base, &bigger);
    assert_eq!(patch, json!({"dualBrush": {"size": 77.0}}));
    let edited = merge_brush(&base, &json!({"dualBrush": {"cspBrush": {"flow": 0.9}}}), "t").unwrap();
    let b = edited.dual_brush.csp_brush.as_deref().unwrap();
    assert!((b.flow - 0.9).abs() < 1e-6 && b.flip_x);
    // Turned into a Photoshop dual brush and back.
    let mut plain = base.clone();
    plain.dual_brush.csp_brush = None;
    for (from, to) in [(&base, &plain), (&plain, &base), (&base, &edited)] {
        assert_eq!(&merge_brush(from, &brush_patch(from, to), "t").unwrap(), to);
    }
    // Its limits are the brush's own.
    assert!(validate_brush(&base, "t").is_ok());
    let hostile = merge_brush(&base, &json!({"dualBrush": {"cspBrush": {"cspTipScale": [0.0, 1.0]}}}), "t").unwrap();
    assert!(validate_brush(&hostile, "t").is_err());
    assert!(merge_brush(&base, &json!({"dualBrush": {"cspBrush": 3}}), "t").is_err());
}

#[test]
fn brush_patch_switches_stored_when_on_flags_off() {
    let on = BrushSettings {
        csp_no_snap: true,
        csp_at_least_1px: true,
        csp_darken_tips: true,
        csp_flow_by_spacing: true,
        csp_size_by_view: true,
        ..Default::default()
    };
    let off = BrushSettings::default();
    for (from, to) in [(&on, &off), (&off, &on)] {
        let patch = brush_patch(from, to);
        assert_eq!(merge_brush(from, &patch, "tools.setBrush").unwrap(), *to, "{patch}");
    }
    // A null for any other setting resets it to its default; it never panics.
    assert!(merge_brush(&off, &json!({"size": null}), "tools.setBrush").is_ok_and(|b| b.size == off.size));
}

#[test]
fn set_brush_keeps_untouched_bitmaps_and_replaces_touched_ones() {
    let tile = |w, h, k: u32| GrayTile::from_fn(w, h, move |x, y| ((x * k + y) % 5) as f32 / 4.0);
    let base = BrushSettings {
        tip: TipShape::Sampled(tile(900, 700, 3)),
        dual_brush: prism_paint::DualBrush { tip: TipShape::Sampled(tile(30, 20, 2)), ..Default::default() },
        texture: prism_paint::Texture { pattern: prism_paint::Pattern::Tile(tile(64, 64, 1)), ..Default::default() },
        ..Default::default()
    };
    let cmd = "tools.setBrush";
    // Untouched bitmaps survive any patch that doesn't name them.
    for patch in [json!({"size": 12}), json!({"dualBrush": {"size": 9}}), json!({"texture": {"depth": 0.5}}), json!({})] {
        let b = merge_brush(&base, &patch, cmd).unwrap();
        assert_eq!((&b.tip, &b.dual_brush.tip, &b.texture.pattern), (&base.tip, &base.dual_brush.tip, &base.texture.pattern), "{patch}");
    }
    let b = merge_brush(&base, &json!({"size": 12, "dualBrush": {"size": 9}}), cmd).unwrap();
    assert_eq!((b.size, b.dual_brush.size), (12.0, 9.0));
    // Named ones are replaced.
    let b = merge_brush(
        &base,
        &json!({"tip": "round", "dualBrush": {"tip": "round"}, "texture": {"pattern": {"procedural": {"style": "dots", "size": 32, "seed": 2}}}}),
        cmd,
    )
    .unwrap();
    assert_eq!((&b.tip, &b.dual_brush.tip), (&TipShape::Round, &TipShape::Round));
    assert!(matches!(b.texture.pattern, prism_paint::Pattern::Procedural { size: 32, .. }));
    // A section replaced by a non-object is an error, not a silently kept bitmap.
    assert!(merge_brush(&base, &json!({"dualBrush": 3}), cmd).is_err());
    assert!(merge_brush(&base, &json!(null), cmd).is_err());
    // Speed: a panel edit on a big imported tip doesn't base64 the tip.
    let big = BrushSettings { tip: TipShape::Sampled(tile(2500, 2500, 7)), ..Default::default() };
    let t0 = std::time::Instant::now();
    for i in 0..10 {
        merge_brush(&big, &json!({"size": 10 + i}), cmd).unwrap();
    }
    let ms = t0.elapsed().as_secs_f64() * 100.0;
    eprintln!("merge_brush on a 2500 px tip: {ms:.2} ms per edit");
}

#[test]
fn define_brush_from_selection() {
    let mut s = session(40, 40);
    assert!(s.execute("brush.defineFromSelection", json!({"name": "Blob"})).is_err(), "needs a selection");
    // A black 6×4 block inside a larger selection.
    s.edit("setup", |doc, active| {
        doc.layer_mut(active.unwrap()).unwrap().surface_mut().unwrap().fill_rect(Rect::new(10, 12, 16, 16), &[0.0, 0.0, 0.0, 1.0]);
        Ok(())
    })
    .unwrap();
    s.execute("select.rect", json!({"x": 5, "y": 5, "width": 20, "height": 20})).unwrap();
    let r = s.execute("brush.defineFromSelection", json!({"name": "Blob"})).unwrap();
    assert_eq!((r["width"].as_u64(), r["height"].as_u64()), (Some(6), Some(4)));
    assert_eq!(s.tools.brush.size, 6.0);
    assert!(matches!(&s.tools.brush.tip, TipShape::Sampled(t) if t.width == 6 && t.height == 4 && t.get(0, 0) == 1.0));
    assert!(s.tools.presets.iter().any(|p| p.name == "Blob"));
    // Paint with it.
    s.execute("select.deselect", json!({})).unwrap();
    s.execute("paint.stroke", json!({"points": [[30, 32]], "color": "#ff0000"})).unwrap();
    assert!(rgba(&s, 30, 32)[3] > 0.9);
}

#[test]
fn works_on_cmyk_and_16_bit() {
    for (mode, depth) in [("cmyk", 8), ("rgb", 16), ("grayscale", 32)] {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 60, "height": 30, "mode": mode, "depth": depth})).unwrap();
        s.execute("paint.stroke", json!({"points": [[5, 15], [55, 15]], "preset": "Chalk", "color": "#000000"})).unwrap();
        s.execute("paint.pencil", json!({"points": [[5, 5], [55, 5]], "size": 2, "color": "#000000"})).unwrap();
        assert!(rgba(&s, 30, 5)[0] < 0.2, "{mode}/{depth}: {:?}", rgba(&s, 30, 5));
    }
}

#[test]
fn brush_blend_mode_multiply() {
    // Painting with a blend mode (options-bar "Mode"): blue × yellow = black (Multiply).
    let fill = |s: &mut Session| {
        s.edit("bg", |doc, a| {
            doc.layer_mut(a.unwrap()).unwrap().surface_mut().unwrap().fill_rect(Rect::new(0, 0, 40, 40), &[1.0, 1.0, 0.0, 1.0]);
            Ok(())
        })
        .unwrap();
    };
    let mut s = session(40, 40);
    fill(&mut s);
    s.execute("paint.stroke", json!({"points": [[5, 20], [35, 20]], "size": 12, "color": "#0000ff", "mode": "multiply", "brush": {"hardness": 1.0}})).unwrap();
    let c = rgba(&s, 20, 20);
    assert!(c[0] < 0.1 && c[1] < 0.1 && c[2] < 0.1, "multiply blue×yellow ≈ black: {c:?}");
    // Normal mode paints opaque blue at the same spot.
    let mut s2 = session(40, 40);
    fill(&mut s2);
    s2.execute("paint.stroke", json!({"points": [[5, 20], [35, 20]], "size": 12, "color": "#0000ff", "brush": {"hardness": 1.0}})).unwrap();
    let n = rgba(&s2, 20, 20);
    assert!(n[2] > 0.9 && n[0] < 0.1, "normal paints blue: {n:?}");
}

#[test]
fn eraser_on_background_layer_paints_the_background_colour() {
    // Issue #15: erasing the Background layer (locked transparency) must paint the background
    // colour, not silently do nothing (opacity can't be removed there).
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 20, "height": 20, "background": "white"})).unwrap();
    s.execute("tools.setColors", json!({"background": "#ff0000"})).unwrap();
    s.execute("paint.stroke", json!({"points": [[2, 10], [18, 10]], "size": 8, "erase": true, "brush": {"hardness": 1.0}})).unwrap();
    let st = s.active().unwrap();
    let c = st.doc.layers[0].surface().unwrap().rgba(10, 10);
    assert!(c[0] > 0.9 && c[1] < 0.1 && c[2] < 0.1 && c[3] > 0.99, "erased to opaque background red: {c:?}");
    // A corner the stroke didn't touch stays white.
    let w = st.doc.layers[0].surface().unwrap().rgba(10, 2);
    assert!(w[0] > 0.9 && w[1] > 0.9 && w[2] > 0.9, "untouched stays white: {w:?}");
}

#[test]
fn live_stroke_matches_the_committed_stroke() {
    // The canvas previews strokes with `LiveStroke`; it must show what `paint.stroke` commits
    // (soft edge, scatter seed), not a stand-in.
    let mut s = session(200, 100);
    let pts = [[10.0, 50.0, 1.0], [60.0, 30.0, 0.7], [120.0, 60.0, 0.9], [180.0, 40.0, 1.0]];
    let p = json!({"points": [pts[0]], "preset": "Spatter", "brush": {"hardness": 0.0}, "smoothing": 0.0, "target": "pixels"});
    let mut live = LiveStroke::begin(&s, &p).unwrap();
    for c in pts[1..].chunks(2) {
        let sp: Vec<StrokePoint> = c.iter().map(|q| StrokePoint::new(q[0], q[1], q[2] as f32)).collect();
        assert!(!live.push(&sp).unwrap().is_empty());
    }
    let mut commit = p.clone();
    commit["points"] = json!(pts);
    commit["seed"] = json!(live.seed);
    s.execute("paint.stroke", commit).unwrap();
    let shown = live.doc.layer(s.active().unwrap().active_layer.unwrap()).unwrap().surface().unwrap().clone();
    assert!(same_pixels(&shown, &surface(&s), Rect::new(0, 0, 200, 100)));
    assert!((0..100).any(|y| (0..200).any(|x| (0.05..0.95).contains(&shown.rgba(x, y)[3]))), "soft edge previewed");
    // Bad input is an error, not a panic.
    assert!(LiveStroke::begin(&s, &json!({"points": []})).is_err());
    assert!(LiveStroke::begin(&s, &json!({"points": [[1, 1]], "target": {"channel": 9}})).is_err());
    assert!(LiveStroke::begin(&Session::new(), &json!({"points": [[1, 1]]})).is_err());
}

/// A soft wavy `paint.stroke` drawn live in batches of three, its params and its points.
fn wavy_live(s: &Session, symmetric: bool) -> (LiveStroke, Value, Vec<[f64; 3]>) {
    let pts: Vec<[f64; 3]> = (0..30).map(|i| f64::from(i) / 29.0).map(|t| [20.0 + 160.0 * t, 50.0 + 25.0 * (t * 9.0).sin(), 0.3 + 0.7 * t]).collect();
    let mut p = json!({"points": [pts[0]], "brush": {"size": 24, "hardness": 0.2, "pressureSize": true, "smoothing": {"amount": 0.4}}, "target": "pixels"});
    if symmetric {
        p["zoom"] = json!(1.0);
    }
    let mut live = LiveStroke::begin(s, &p).unwrap();
    for c in pts[1..].chunks(3) {
        let sp: Vec<StrokePoint> = c.iter().map(|q| StrokePoint::new(q[0], q[1], q[2] as f32)).collect();
        live.push(&sp).unwrap();
    }
    (live, p, pts)
}

fn commit_params(p: &Value, pts: &[[f64; 3]], seed: u64) -> Value {
    let mut commit = p.clone();
    commit["points"] = json!(pts);
    commit["seed"] = json!(seed);
    commit
}

#[test]
fn an_offered_live_stroke_is_its_commit_without_rendering_again() {
    // Releasing the pen used to render the whole stroke again (21–147 ms for a 3 s stroke): the
    // commit now takes the live stroke's pixels when it reproduces the same stroke.
    let mut s = session(200, 100);
    let mut plain = session(200, 100);
    let (live, p, pts) = wavy_live(&s, false);
    live.offer(&mut s);
    assert!(s.prepared_stroke.is_some());
    s.execute("paint.stroke", commit_params(&p, &pts, live.seed)).unwrap();
    assert!(s.prepared_stroke.is_none(), "the commit takes the offer");
    let shown = live.doc.layer(s.active().unwrap().active_layer.unwrap()).unwrap().surface().unwrap().clone();
    assert!(same_pixels(&shown, &surface(&s), Rect::new(0, 0, 200, 100)), "exactly what the canvas showed");
    // The same as rendering the stroke from its points (within the preview's rounding).
    plain.execute("paint.stroke", commit_params(&p, &pts, live.seed)).unwrap();
    let (a, b) = (surface(&s), surface(&plain));
    let worst = (0..100)
        .flat_map(|y| (0..200).map(move |x| (x, y)))
        .map(|(x, y)| (0..4).map(|i| (a.rgba(x, y)[i] - b.rgba(x, y)[i]).abs()).fold(0.0f32, f32::max))
        .fold(0.0f32, f32::max);
    assert!(worst <= 1.0 / 255.0, "{worst}");
    assert!(b.rgba(20, 50)[3] > 0.0 || b.rgba(100, 50)[3] > 0.0 || a.rgba(180, 50)[0] < 1.0, "the stroke is there");
    // It really is the offer that lands (a marker in the offered pixels shows up).
    let mut marked = session(200, 100);
    let (live, p, pts) = wavy_live(&marked, false);
    live.offer(&mut marked);
    let prep = marked.prepared_stroke.as_mut().unwrap();
    prep.surface.write_region(Rect::new(0, 0, 1, 1), &[1.0, 0.0, 0.0, 1.0]);
    marked.execute("paint.stroke", commit_params(&p, &pts, live.seed)).unwrap();
    assert_eq!(surface(&marked).rgba(0, 0), [1.0, 0.0, 0.0, 1.0]);
    // One history step, undone like any stroke.
    assert_eq!(s.active().unwrap().history.past_len(), plain.active().unwrap().history.past_len());
    s.execute("edit.undo", json!({})).unwrap();
    assert!(same_pixels(&surface(&s), &surface(&session(200, 100)), Rect::new(0, 0, 200, 100)));
}

#[test]
fn a_commit_that_differs_from_the_offer_renders_its_own_stroke() {
    let reference = |pts: &[[f64; 3]], p: &Value, seed: u64| {
        let mut r = session(200, 100);
        r.execute("paint.stroke", commit_params(p, pts, seed)).unwrap();
        surface(&r)
    };
    // Other points.
    let mut s = session(200, 100);
    let (live, p, pts) = wavy_live(&s, false);
    live.offer(&mut s);
    let other: Vec<[f64; 3]> = pts.iter().map(|q| [q[0], q[1] + 20.0, q[2]]).collect();
    s.execute("paint.stroke", commit_params(&p, &other, live.seed)).unwrap();
    assert!(same_pixels(&surface(&s), &reference(&other, &p, live.seed), Rect::new(0, 0, 200, 100)));
    assert!(s.prepared_stroke.is_none(), "a stale offer is dropped");
    // Another seed, other settings, or an edit in between.
    for change in 0..3 {
        let mut s = session(200, 100);
        let (live, p, pts) = wavy_live(&s, false);
        live.offer(&mut s);
        let (mut commit, mut want) = (commit_params(&p, &pts, live.seed), session(200, 100));
        match change {
            0 => commit["seed"] = json!(live.seed.wrapping_add(1)),
            1 => commit["brush"]["hardness"] = json!(1.0),
            _ => {
                s.execute("edit.fill", json!({"color": "#336699"})).unwrap();
                want.execute("edit.fill", json!({"color": "#336699"})).unwrap();
            }
        }
        s.execute("paint.stroke", commit.clone()).unwrap();
        want.execute("paint.stroke", commit).unwrap();
        assert!(same_pixels(&surface(&s), &surface(&want), Rect::new(0, 0, 200, 100)), "change {change}");
    }
    // Clearing drops it.
    let mut s = session(200, 100);
    let (live, ..) = wavy_live(&s, false);
    live.offer(&mut s);
    s.clear_prepared_stroke();
    assert!(s.prepared_stroke.is_none());
}

#[test]
fn stroke_coordinate_validation_keeps_the_existing_bounds() {
    let edges = [StrokePoint::new(-MAX_COORD, MAX_COORD, 1.0), StrokePoint::new(MAX_COORD, -MAX_COORD, 1.0)];
    assert!(check_coords(&edges, "paint.stroke").is_ok());
    assert!(check_coords(&[], "paint.stroke").is_ok(), "an empty live update is allowed");
    for (x, y) in [(MAX_COORD + 1.0, 0.0), (0.0, -MAX_COORD - 1.0), (f64::NAN, 0.0), (0.0, f64::INFINITY)] {
        assert!(check_coords(&[StrokePoint::new(x, y, 1.0)], "paint.stroke").is_err());
    }
    // The command parser still rejects empty strokes and shares the same inclusive boundary.
    assert!(parse_points(&json!({"points": []}), "paint.stroke").is_err());
    assert!(parse_points(&json!({"points": [[MAX_COORD, -MAX_COORD]]}), "paint.stroke").is_ok());
}

#[test]
fn live_brush_and_pencil_reject_invalid_batches_without_changing_the_preview() {
    for depth in [8, 16, 32] {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 32, "height": 32, "depth": depth, "background": "transparent"})).unwrap();
        let st = s.active().unwrap();
        let (doc, revision, history) = (st.doc.clone(), st.revision, st.history.past_len());
        let id = st.active_layer.unwrap();
        for (cmd, erase) in [("paint.stroke", false), ("paint.stroke", true), ("paint.pencil", false)] {
            let p = json!({"points": [[8, 16]], "size": 4, "erase": erase, "seed": 7});
            let mut live = LiveStroke::begin_with(&s, cmd, &p).unwrap();
            let mut control = LiveStroke::begin_with(&s, cmd, &p).unwrap();
            // NaN first: on an unguarded renderer this fails without starting the enormous segment.
            for (x, y) in [(f64::NAN, 16.0), (16.0, f64::NAN), (f64::INFINITY, 16.0), (16.0, f64::NEG_INFINITY), (1e300, 16.0), (16.0, -MAX_COORD - 1.0)] {
                let shown = live.doc.clone();
                let bounds = live.bounds();
                let batch = [StrokePoint::new(12.0, 18.0, 1.0), StrokePoint::new(x, y, 1.0)];
                let err = live.push(&batch).unwrap_err();
                assert!(matches!(err, EngineError::BadParams { cmd: ref actual, ref msg }
                    if actual == cmd && msg.contains("point coordinates must be finite")));
                assert!(std::sync::Arc::ptr_eq(&shown, &live.doc), "reject the whole batch before touching the preview");
                assert_eq!(live.bounds(), bounds);
            }
            // A rejected batch must not advance the renderer; resuming is identical to never
            // receiving it. Ordinary off-canvas points remain valid too.
            let next = [StrokePoint::new(-4.0, 16.0, 1.0), StrokePoint::new(24.0, 16.0, 1.0)];
            assert_eq!(live.push(&next).unwrap(), control.push(&next).unwrap());
            assert_eq!(live.bounds(), control.bounds());
            let (got, want) = (live.doc.layer(id).unwrap().surface().unwrap(), control.doc.layer(id).unwrap().surface().unwrap());
            assert!(same_pixels(got, want, live.bounds()));
            assert_eq!(got.content_bounds(), want.content_bounds());
        }
        let st = s.active().unwrap();
        assert!(std::sync::Arc::ptr_eq(&doc, &st.doc));
        assert_eq!((st.revision, st.history.past_len()), (revision, history));
    }
}

#[test]
fn live_pencil_matches_the_committed_pencil_and_auto_erases() {
    let mut s = session(80, 40);
    s.execute("tools.setColors", json!({"foreground": "#000000", "background": "#ffffff"})).unwrap();
    // A soft, low-flow session brush: the Pencil is still hard, aliased and full flow.
    s.execute("tools.setBrush", json!({"brush": {"size": 3, "hardness": 0.0, "flow": 0.3}})).unwrap();
    let pts = [[5.0, 5.0, 1.0], [30.2, 17.7, 0.6], [70.0, 33.0, 1.0]];
    for (auto, start) in [(false, pts[0]), (true, [30.4, 17.2, 1.0])] {
        let p = json!({"points": [start], "autoErase": auto, "smoothing": 0.0});
        let mut live = LiveStroke::begin_with(&s, "paint.pencil", &p).unwrap();
        let rest: Vec<StrokePoint> = pts.iter().map(|q| StrokePoint::new(q[0], q[1], q[2] as f32)).collect();
        live.push(&rest).unwrap();
        let mut commit = p.clone();
        let mut all = vec![start];
        all.extend(pts);
        commit["points"] = json!(all);
        commit["seed"] = json!(live.seed);
        s.execute("paint.pencil", commit).unwrap();
        let shown = live.doc.layer(s.active().unwrap().active_layer.unwrap()).unwrap().surface().unwrap().clone();
        assert!(same_pixels(&shown, &surface(&s), Rect::new(0, 0, 80, 40)), "auto erase {auto}");
        for y in 0..40 {
            for x in 0..80 {
                let a = shown.rgba(x, y)[3];
                assert!(a == 0.0 || a == 1.0, "partial alpha {a} at ({x},{y})");
            }
        }
    }
    // The second stroke started on the first one's black: Auto Erase painted white.
    assert_eq!(rgba(&s, 70, 33), [1.0, 1.0, 1.0, 1.0]);
    // Only the Brush and the Pencil stroke live.
    assert!(LiveStroke::begin_with(&s, "paint.mixerBrush", &json!({"points": [[1, 1]]})).is_err());
    assert!(LiveStroke::begin_with(&s, "paint.pencil", &json!({"points": "none"})).is_err());
}

/// Pencil latency on a 24 MP document: the time to start a live stroke, per pointer move, and
/// to commit. `cargo test -p prism-engine --release --lib pencil_latency -- --ignored --nocapture`
#[test]
#[ignore]
fn pencil_latency_24mp() {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 6000, "height": 4000, "background": "white"})).unwrap();
    for size in [1.0f64, 9.0, 40.0] {
        let p = json!({"points": [[100.0, 100.0]], "size": size, "smoothing": 0.0});
        let t = std::time::Instant::now();
        let mut live = LiveStroke::begin_with(&s, "paint.pencil", &p).unwrap();
        let begin = t.elapsed().as_secs_f64() * 1000.0;
        let mut steps = Vec::new();
        let mut all = vec![[100.0, 100.0]];
        for i in 1..=300 {
            let q = [100.0 + i as f64 * 15.0, 100.0 + (i as f64 * 0.07).sin() * 900.0 + 1000.0];
            all.push(q);
            let t = std::time::Instant::now();
            live.push(&[StrokePoint::new(q[0], q[1], 1.0)]).unwrap();
            steps.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let mut commit = p.clone();
        commit["points"] = json!(all);
        commit["seed"] = json!(live.seed);
        let t = std::time::Instant::now();
        s.execute("paint.pencil", commit).unwrap();
        let done = t.elapsed().as_secs_f64() * 1000.0;
        steps.sort_by(f64::total_cmp);
        println!(
            "pencil {size:>4} px: begin {begin:.2} ms, per move p50 {:.3} ms p95 {:.3} ms max {:.3} ms, commit {done:.1} ms",
            steps[steps.len() / 2],
            steps[steps.len() * 95 / 100],
            steps[steps.len() - 1]
        );
    }
}

#[test]
fn live_stroke_equals_the_commit_at_every_zoom_with_smoothing() {
    // #189: the preview while dragging must be the committed stroke (within 1/255), with a soft
    // brush on an opaque Background with content, at any zoom (the smoothing string scales with
    // it), with smoothing on, pressure, 8 and 16 bits, and points fed one pointer move at a time.
    let pts: Vec<[f64; 3]> = (0..40)
        .map(|i| {
            let t = f64::from(i) / 39.0;
            [40.0 + 120.0 * t, 60.0 + 30.0 * (t * 7.0).sin(), 0.3 + 0.7 * t]
        })
        .collect();
    for depth in [8, 16] {
        for zoom in [0.25, 1.0, 4.0, 16.0] {
            for (amount, pulled) in [(0.1, false), (0.5, false), (0.3, true)] {
                let mut s = Session::new();
                s.execute("file.new", json!({"width": 200, "height": 120, "depth": depth, "background": "white"})).unwrap();
                s.execute("edit.fill", json!({"color": "#1a2550"})).unwrap();
                s.execute("paint.stroke", json!({"points": [[20, 20], [180, 100]], "size": 8, "hardness": 1.0, "color": "#ffffff"})).unwrap();
                s.tools.foreground = [0.0, 0.0, 0.0, 1.0];
                let brush = json!({"size": 40, "hardness": 0.0, "pressureSize": true, "smoothing": {"amount": amount, "pulledString": pulled}});
                let p = json!({"points": [pts[0]], "brush": brush, "zoom": zoom, "target": "pixels"});
                let mut live = LiveStroke::begin(&s, &p).unwrap();
                for q in &pts[1..] {
                    live.push(&[StrokePoint::new(q[0], q[1], q[2] as f32)]).unwrap();
                }
                let mut commit = p.clone();
                commit["points"] = json!(pts);
                commit["seed"] = json!(live.seed);
                s.execute("paint.stroke", commit).unwrap();
                let shown = live.doc.layer(s.active().unwrap().active_layer.unwrap()).unwrap().surface().unwrap().clone();
                let done = surface(&s);
                let worst = (0..120).flat_map(|y| (0..200).map(move |x| (x, y))).map(|(x, y)| {
                    let (a, b) = (shown.rgba(x, y), done.rgba(x, y));
                    (0..4).map(|i| (a[i] - b[i]).abs()).fold(0.0f32, f32::max)
                });
                let worst = worst.fold(0.0f32, f32::max);
                let label = format!("depth {depth}, zoom {zoom}, smoothing {amount} (pulled string {pulled})");
                assert!(worst <= 1.0 / 255.0, "{label}: preview differs from the commit by {worst}");
                // Not two blank canvases: the soft stroke is there, edge included.
                assert!(done.rgba(40, 60)[0] < 0.1 && (0.05..0.9).contains(&done.rgba(40, 60 - 14)[2]), "{label}: soft stroke");
            }
        }
    }
}

#[test]
fn new_brush_controls_round_trip_through_set_brush() {
    let mut s = session(40, 40);
    let patch = json!({
        "spacingEnabled": false,
        "shapeDynamics": {"tiltScale": 1.5, "brushProjection": true},
        "transfer": {"wetness": {"jitter": 0.3, "control": "penPressure"}, "mix": {"jitter": 0.6, "minimum": 0.2}},
        "locks": {"shapeDynamics": true, "texture": true, "noise": true},
        "mixer": {"wet": 0.8, "load": 0.25, "mix": 0.4, "flow": 0.9, "sampleAllLayers": true},
    });
    s.execute("tools.setBrush", json!({ "brush": patch })).unwrap();
    let b = &s.tools.brush;
    assert!(!b.spacing_enabled && b.shape_dynamics.brush_projection && b.shape_dynamics.tilt_scale == 1.5);
    assert_eq!(b.transfer.wetness.control, prism_paint::Control::PenPressure);
    assert_eq!((b.transfer.mix.jitter, b.transfer.mix.minimum), (0.6, 0.2));
    assert!(b.locks.shape_dynamics && b.locks.texture && b.locks.noise && !b.locks.scattering);
    assert_eq!((b.mixer.wet, b.mixer.load, b.mixer.mix, b.mixer.flow, b.mixer.sample_all_layers), (0.8, 0.25, 0.4, 0.9, true));
    // brush.get reports them, and a fresh session gets the same brush from the reported JSON.
    let got = s.execute("brush.get", json!({})).unwrap();
    for (path, want) in [
        ("/spacingEnabled", json!(false)),
        ("/shapeDynamics/tiltScale", json!(1.5)),
        ("/shapeDynamics/brushProjection", json!(true)),
        ("/transfer/wetness/control", json!("penPressure")),
        ("/locks/texture", json!(true)),
        ("/mixer/sampleAllLayers", json!(true)),
        ("/mixer/load", json!(0.25)),
    ] {
        assert_eq!(got.pointer(path), Some(&want), "{path}");
    }
    let mut t = session(40, 40);
    t.execute("tools.setBrush", json!({ "brush": got })).unwrap();
    assert_eq!(t.tools.brush, s.tools.brush);
    // Locked sections survive picking a preset through the command.
    s.execute("tools.setBrush", json!({"preset": "Chalk"})).unwrap();
    assert!(s.tools.brush.shape_dynamics.brush_projection && s.tools.brush.locks.texture);
    // Wrong types are errors and leave the brush alone.
    let before = s.tools.brush.clone();
    for bad in
        [json!({"spacingEnabled": 3}), json!({"locks": {"texture": "yes"}}), json!({"mixer": {"wet": "wet"}}), json!({"shapeDynamics": {"tiltScale": []}})]
    {
        assert!(s.execute("tools.setBrush", json!({ "brush": bad })).is_err());
    }
    assert_eq!(s.tools.brush, before);
}

#[test]
fn mixer_brush_uses_the_brush_mixer_settings() {
    let mut s = session(200, 30);
    s.execute("tools.setColors", json!({"foreground": "#ff0000"})).unwrap();
    // No wet/load params: the brush's Mixer settings (a dry brush with 0 % Load) apply.
    // Test paint load at the raw endpoint independently of the smoothing defaults.
    s.execute(
        "tools.setBrush",
        json!({"brush": {"pressureSize": false, "spacing": 0.25, "smoothing": {"amount": 0}, "mixer": {"wet": 0, "load": 0, "mix": 0}}}),
    )
    .unwrap();
    s.execute("paint.mixerBrush", json!({"points": [[5, 15], [195, 15]], "size": 8})).unwrap();
    assert!(rgba(&s, 10, 15)[3] > 0.95 && rgba(&s, 190, 15)[3] < 0.5, "the brush's 0 % Load dries out");
    // A param still overrides the brush.
    s.execute("paint.mixerBrush", json!({"points": [[5, 5], [195, 5]], "size": 8, "load": 100})).unwrap();
    assert!(rgba(&s, 190, 5)[3] > 0.95);
}

#[test]
fn coalesced_set_brush_calls_journal_once_per_gesture() {
    let mut s = session(20, 20);
    let n = s.journal.len();
    for k in 1..=10 {
        s.execute("tools.setBrush", json!({"brush": {"opacity": k as f32 / 20.0}, "coalesce": "bar:1"})).unwrap();
        s.execute("brush.get", json!({})).unwrap();
    }
    s.execute("tools.setBrush", json!({"brush": {"shapeDynamics": {"tiltScale": 0.5}}, "coalesce": "bar:1"})).unwrap();
    assert_eq!(s.journal.len(), n + 1, "one gesture, one entry");
    let (id, p) = s.journal.last().unwrap();
    assert_eq!(id, "tools.setBrush");
    assert_eq!(p["brush"], json!({"opacity": 0.5, "shapeDynamics": {"tiltScale": 0.5}}));
    // A new gesture is a new entry; so is an uncoalesced call.
    s.execute("tools.setBrush", json!({"brush": {"flow": 0.5}, "coalesce": "bar:2"})).unwrap();
    s.execute("tools.setBrush", json!({"brush": {"flow": 0.4}, "coalesce": "bar:2"})).unwrap();
    s.execute("tools.setBrush", json!({"brush": {"size": 33}})).unwrap();
    assert_eq!(s.journal.len(), n + 3);
    // Another command in between ends the gesture.
    s.execute("tools.setBrush", json!({"brush": {"size": 34}, "coalesce": "bar:3"})).unwrap();
    s.execute("paint.stroke", json!({"points": [[2, 2], [10, 10]]})).unwrap();
    s.execute("tools.setBrush", json!({"brush": {"size": 35}, "coalesce": "bar:3"})).unwrap();
    assert_eq!(s.journal.len(), n + 6);
    // Replay gives the same brush.
    let mut t = session(20, 20);
    for (id, p) in s.journal.iter().skip(1) {
        t.execute(id, p.clone()).unwrap();
    }
    assert_eq!(t.tools.brush, s.tools.brush);
}

/// A Scatter amount beyond the 1000 % maximum (the issue's 1e38, just above the maximum, or one
/// that only fits as infinity) is rejected naming the value, before the session brush changes, by
/// `tools.setBrush` and by a stroke's own brush patch; the maximum itself and an ordinary amount
/// above 100 % still paint (#977).
#[test]
fn out_of_range_scatter_is_rejected_and_the_maximum_still_paints() {
    let new = || {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 32, "height": 32})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        s
    };
    let scatter = |j: f64| json!({"scattering": {"enabled": true, "bothAxes": true, "scatter": {"jitter": j}}});
    let dual = |j: f64| json!({"dualBrush": {"enabled": true, "bothAxes": true, "size": 6, "scatter": j}});
    let stroke = json!({"points": [[10, 10]]});
    for (j, shown) in [(1e38, "1e38"), (10.01, "10.01"), (1e39, "inf"), (-1.0, "-1.0")] {
        for (patch, what) in [(scatter(j), "scatter"), (dual(j), "dual brush scatter")] {
            let mut s = new();
            let before = s.tools.brush.clone();
            let err = s.execute("tools.setBrush", json!({ "brush": patch.clone() })).unwrap_err();
            let msg = err.to_string();
            assert!(matches!(err, EngineError::BadParams { .. }) && msg.contains(what) && msg.contains(shown), "{j}: {msg}");
            assert_eq!(s.tools.brush, before, "a rejected scatter must not change the session brush");
            let (doc, revision) = (s.active().unwrap().doc.clone(), s.active().unwrap().revision);
            let err = paint_stroke(&mut s, &json!({"points": [[10, 10]], "brush": patch})).unwrap_err();
            assert!(matches!(err, EngineError::BadParams { .. }) && err.to_string().contains(shown), "{j}: {err}");
            assert!(std::sync::Arc::ptr_eq(&doc, &s.active().unwrap().doc) && s.active().unwrap().revision == revision);
        }
    }
    // The issue's repro, end to end: a stroke after the rejected update still paints normally.
    let mut s = new();
    assert!(s.execute("tools.setBrush", json!({ "brush": scatter(1e38) })).is_err());
    assert!(s.execute("paint.stroke", stroke.clone()).is_ok());
    // The maximum (1000 %) is accepted and paints a finite, well-formed dab.
    for patch in [scatter(10.0), dual(10.0)] {
        let mut s = new();
        s.execute("tools.setBrush", json!({ "brush": patch })).unwrap();
        let r = s.execute("paint.stroke", stroke.clone()).unwrap();
        let d: Vec<i64> = r["damage"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        assert!(d[0].abs() < 1000 && d[1].abs() < 1000 && d[2] > 0 && d[3] > 0, "{r}");
    }
    // Control: 200 % scatter is not capped: the one dab lands within two radii of the point (its
    // damage is one dab rectangle, edge included).
    let mut s = new();
    s.execute("tools.setBrush", json!({ "brush": scatter(2.0) })).unwrap();
    let r = s.execute("paint.stroke", stroke).unwrap();
    let d: Vec<f64> = r["damage"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    let (cx, cy, radius) = (d[0] + d[2] / 2.0, d[1] + d[3] / 2.0, f64::from(s.tools.brush.size) / 2.0);
    assert!((cx - 10.0).hypot(cy - 10.0) <= 2.0 * radius + 1.5 && d[2] == d[3], "{r}");
}

#[test]
fn csp_spray_command_validation_and_persistence() {
    let mut s = session(48, 48);
    for spray in [
        json!({"size": 1e38}),
        json!({"count": 0}),
        json!({"count": 257}),
        json!({"bias": 2}),
        json!({"angle": 1e39}),
        json!({"sizeRatio": -1}),
        json!({"sizeRatio": 1000}),
    ] {
        let before = s.tools.brush.clone();
        assert!(s.execute("tools.setBrush", json!({"brush": {"cspSpray": spray}})).is_err());
        assert_eq!(before, s.tools.brush);
    }
    s.execute("tools.setBrush", json!({"brush": {"cspSpray": {"size": 2, "count": 8, "bias": -1}}})).unwrap();
    let serialized = serde_json::to_vec(&s.tools.brush).unwrap();
    assert_eq!(serde_json::from_slice::<prism_paint::BrushSettings>(&serialized).unwrap(), s.tools.brush);
    assert!(s.execute("paint.stroke", json!({"points": [[12, 12], [32, 24]]})).is_ok());
}

#[test]
fn csp_water_edge_command_validation_persistence_and_after_drag_halo() {
    let mut s = session(64, 64);
    for edge in [json!({"radius": -1}), json!({"radius": 101}), json!({"opacity": 2}), json!({"darkness": -0.5}), json!({"blur": 1e39}), json!({"radius": "x"})]
    {
        let before = s.tools.brush.clone();
        assert!(s.execute("tools.setBrush", json!({"brush": {"cspWaterEdge": edge}})).is_err(), "{edge}");
        assert_eq!(before, s.tools.brush);
    }
    s.execute("tools.setBrush", json!({"brush": {"size": 8, "cspWaterEdge": {"radius": 2, "opacity": 0.15, "blur": 6, "afterDrag": true}}})).unwrap();
    let edge = s.tools.brush.csp_water_edge.clone().unwrap();
    assert_eq!((edge.radius, edge.opacity, edge.blur, edge.after_drag), (2.0, 0.15, 6.0, true));
    let serialized = serde_json::to_vec(&s.tools.brush).unwrap();
    assert_eq!(serde_json::from_slice::<prism_paint::BrushSettings>(&serialized).unwrap(), s.tools.brush);
    // The committed stroke's damage includes the blurred halo around the dabs.
    let r = s.execute("paint.stroke", json!({"points": [[20, 32], [44, 32]]})).unwrap();
    let d: Vec<f64> = r["damage"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(d[1] < 32.0 - 4.0 - 1.0 && d[3] > 8.0 + 2.0, "{r}");
    s.execute("tools.setBrush", json!({"brush": {"cspWaterEdge": null}})).unwrap();
    assert!(s.tools.brush.csp_water_edge.is_none());
}

#[test]
fn csp_stabilizer_command_validation_and_persistence() {
    let mut s = session(48, 48);
    for stabilizer in [json!({"level": 101}), json!({"stickiness": 500}), json!({"level": -1}), json!({"level": "x"})] {
        let before = s.tools.brush.clone();
        assert!(s.execute("tools.setBrush", json!({"brush": {"cspStabilizer": stabilizer}})).is_err(), "{stabilizer}");
        assert_eq!(before, s.tools.brush);
    }
    s.execute("tools.setBrush", json!({"brush": {"cspStabilizer": {"level": 10, "adjustBySpeed": true}}})).unwrap();
    let serialized = serde_json::to_vec(&s.tools.brush).unwrap();
    assert_eq!(serde_json::from_slice::<prism_paint::BrushSettings>(&serialized).unwrap(), s.tools.brush);
    let points: Vec<_> = (0..30).map(|i| json!([4 + i, 20 + i % 3, 1.0, 0, 0, 0, i * 8])).collect();
    assert!(s.execute("paint.stroke", json!({"points": points})).is_ok());
    s.execute("tools.setBrush", json!({"brush": {"cspStabilizer": null}})).unwrap();
    assert!(s.tools.brush.csp_stabilizer.is_none());
}

#[test]
fn csp_start_and_end_validation_and_tapered_commit() {
    let mut s = session(80, 40);
    for in_out in [
        json!({"mode": "percent", "start": 2.0, "targets": [{"param": "size", "minimum": 0}]}),
        json!({"start": -1.0, "targets": [{"param": "size", "minimum": 0}]}),
        json!({"start": 5.0, "targets": [{"param": "size", "minimum": 3}]}),
        json!({"start": 5.0, "targets": [{"param": "colour", "minimum": 0}]}),
    ] {
        let before = s.tools.brush.clone();
        assert!(s.execute("tools.setBrush", json!({"brush": {"cspInOut": in_out}})).is_err(), "{in_out}");
        assert_eq!(before, s.tools.brush);
    }
    s.execute("tools.setBrush", json!({"brush": {"size": 10, "cspInOut": {"start": 20, "end": 20, "targets": [{"param": "size", "minimum": 0}]}}})).unwrap();
    let serialized = serde_json::to_vec(&s.tools.brush).unwrap();
    assert_eq!(serde_json::from_slice::<prism_paint::BrushSettings>(&serialized).unwrap(), s.tools.brush);
    s.execute("paint.stroke", json!({"points": [[5, 20], [75, 20]], "color": "#000000"})).unwrap();
    // Composite alpha 3 px off the stroke's centre line (transparent document).
    let mut alpha = |x: i64| serde_json::from_value::<Vec<f32>>(s.execute("document.pixel", json!({"x": x, "y": 23})).unwrap()).unwrap()[3];
    assert!(alpha(40) > 0.5, "full size in the middle");
    let (start, end) = (alpha(8), alpha(72));
    assert!(start < 0.1 && end < 0.1, "tapered at both ends: {start} {end}");
}

#[test]
fn csp_color_mixing_validation_and_pick_up_on_the_layer() {
    let mut s = session(80, 40);
    for mixing in [json!({"amount": 2}), json!({"density": -1}), json!({"stretch": 1e39}), json!({"amount": "x"})] {
        let before = s.tools.brush.clone();
        assert!(s.execute("tools.setBrush", json!({"brush": {"cspMixing": mixing}})).is_err(), "{mixing}");
        assert_eq!(before, s.tools.brush);
    }
    // A red stroke, then a blue mixing stroke that starts on it.
    s.execute("tools.setBrush", json!({"brush": {"size": 10, "pressureSize": false}})).unwrap();
    s.execute("paint.stroke", json!({"points": [[5, 20], [30, 20]], "color": "#ff0000"})).unwrap();
    s.execute("tools.setBrush", json!({"brush": {"cspMixing": {"amount": 0.2, "density": 1, "stretch": 0.5}}})).unwrap();
    let serialized = serde_json::to_vec(&s.tools.brush).unwrap();
    assert_eq!(serde_json::from_slice::<prism_paint::BrushSettings>(&serialized).unwrap(), s.tools.brush);
    s.execute("paint.stroke", json!({"points": [[10, 20], [70, 20]], "color": "#0000ff"})).unwrap();
    let px = serde_json::from_value::<Vec<f32>>(s.execute("document.pixel", json!({"x": 50, "y": 20})).unwrap()).unwrap();
    assert!(px[0] > 0.1 && px[2] > 0.1, "red carried into the blue stroke: {px:?}");
}

#[test]
fn csp_tip_scale_validation_preserves_state_and_paints() {
    let mut s = session(48, 48);
    for scale in [json!([0, 1]), json!([1, 11]), json!([1e39, 1]), json!([1])] {
        let before = s.tools.brush.clone();
        assert!(s.execute("tools.setBrush", json!({"brush":{"cspTipScale":scale}})).is_err());
        assert_eq!(s.tools.brush, before);
    }
    assert!(s.execute("tools.setBrush", json!({"brush":{"size":5000,"cspTipScale":[1,2.4]}})).is_err());
    s.execute("tools.setBrush", json!({"brush":{"size":15,"cspTipScale":[1,2.4]}})).unwrap();
    assert_eq!(s.tools.brush.csp_tip_scale, Some([1.0, 2.4]));
    assert!(s.execute("paint.stroke", json!({"points":[[12,12],[32,24]]})).is_ok());
}

#[test]
fn brush_get_without_images_reports_lengths_and_keeps_the_settings() {
    let mut s = Session::new();
    let tile = GrayTile::from_fn(300, 200, |x, y| ((x * 3 + y) % 5) as f32 / 4.0);
    s.tools.brush = BrushSettings { size: 33.0, tip: TipShape::Sampled(tile), ..Default::default() };
    let full = s.execute("brush.get", json!({})).unwrap();
    let small = s.execute("brush.get", json!({"images": false})).unwrap();
    assert_eq!(small["size"], json!(33.0));
    assert!(small.to_string().len() < 20_000, "{}", small.to_string().len());
    assert!(full.to_string().len() > small.to_string().len() * 2);
    assert!(small["tip"].to_string().contains("omitted"), "{}", small["tip"]);
    // Wrong types fall back to the full brush; nothing panics.
    for bad in [json!({"images": 3}), json!({"images": null})] {
        assert_eq!(s.execute("brush.get", bad).unwrap()["size"], json!(33.0));
    }
    assert!(s.execute("brush.get", json!([])).is_err());
}
