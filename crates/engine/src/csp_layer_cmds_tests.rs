use super::*;
use prism_doc::LayerId;
use prism_geom::Rect;

/// A 64 × 64 document at 72 ppi whose layer is a horizontal gray ramp, or a flat gray.
fn session(depth: u32, gray: Option<f32>) -> (Session, LayerId) {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 64, "height": 64, "depth": depth, "resolution": 72, "background": "transparent"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Art"})).unwrap();
    let id = s.active().unwrap().active_layer.unwrap();
    s.edit("paint", |doc, _| {
        let surf = doc.layer_mut(id).unwrap().surface_mut().unwrap();
        for x in 0..64 {
            let v = gray.unwrap_or(x as f32 / 63.0);
            surf.fill_rect(Rect::new(x, 0, x + 1, 64), &[v, v, v, 1.0]);
        }
        Ok(())
    })
    .unwrap();
    (s, id)
}

fn shown(s: &Session) -> Vec<[f32; 4]> {
    let doc = &s.active().unwrap().doc;
    prism_compose::render(doc, doc.bounds()).px
}
fn effects(s: &Session, id: LayerId) -> Vec<Effect> {
    s.active().unwrap().doc.layer(id).unwrap().effects.items.clone()
}
fn close(a: [f32; 4], b: [f32; 3]) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 0.01)
}

#[test]
fn layer_color_blends_from_the_colour_at_black_to_white() {
    for depth in [8, 16] {
        let (mut s, id) = session(depth, None);
        s.execute(COLOR, json!({"color": "#0000ff"})).unwrap();
        let px = shown(&s);
        assert!(close(px[0], [0.0, 0.0, 1.0]) && close(px[63], [1.0, 1.0, 1.0]), "{depth}: {:?} {:?}", px[0], px[63]);
        let v = 21.0 / 63.0;
        assert!(close(px[21], [v, v, 1.0]), "{depth}: {:?}", px[21]);
        // Off keeps the colour; on again shows it.
        s.execute(COLOR, json!({"enabled": false})).unwrap();
        assert!(close(shown(&s)[0], [0.0; 3]));
        s.execute(COLOR, json!({"enabled": true})).unwrap();
        assert!(close(shown(&s)[0], [0.0, 0.0, 1.0]));
        assert_eq!(effects(&s, id).len(), 2, "one overlay and the gray pass, not one per step");
        assert!(s.undo());
        assert!(close(shown(&s)[0], [0.0; 3]), "one undo step");
    }
}

#[test]
fn layer_color_ignores_the_hue_of_a_colour_layer() {
    let (mut s, id) = session(8, Some(0.0));
    s.edit("red", |doc, _| {
        doc.layer_mut(id).unwrap().surface_mut().unwrap().fill_rect(Rect::new(0, 0, 64, 64), &[1.0, 0.0, 0.0, 1.0]);
        Ok(())
    })
    .unwrap();
    s.execute(COLOR, json!({"color": [0.0, 0.0, 0.0]})).unwrap();
    let c = shown(&s)[0];
    assert!((c[0] - c[1]).abs() < 0.01 && (c[1] - c[2]).abs() < 0.01 && (0.2..0.4).contains(&c[0]), "{c:?}");
}

#[test]
fn turning_off_what_was_never_on_is_not_an_edit() {
    let (mut s, id) = session(8, None);
    let revision = s.active().unwrap().revision;
    for cmd in [COLOR, TONE, BORDER] {
        assert_eq!(s.execute(cmd, json!({"enabled": false})).unwrap()["changed"], json!(false));
    }
    assert_eq!(s.active().unwrap().revision, revision);
    assert!(effects(&s, id).is_empty());
}

#[test]
fn tone_turns_gray_into_dots_of_that_coverage() {
    for depth in [8, 16, 32] {
        for gray in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            // A linear (32-bit) document holds linear values; the same screen gray gives the same dots.
            let stored = if depth == 32 { prism_color::convert::srgb_to_linear(gray) } else { gray };
            let (mut s, _) = session(depth, Some(stored));
            // 9 lines at 72 ppi: cells of 8 px.
            s.execute(TONE, json!({"lines": 9, "angle": 0})).unwrap();
            let px = shown(&s);
            assert!(px.iter().all(|c| c[0] < 0.01 || c[0] > 0.99), "{depth} {gray}: only black and white");
            let black = px.iter().filter(|c| c[0] < 0.5).count() as f32 / px.len() as f32;
            assert!((black - (1.0 - gray)).abs() < 0.07, "{depth} {gray}: {black} black");
            if gray == 0.5 {
                assert!(px[4 * 64 + 4][0] < 0.5 && px[0][0] > 0.5, "the dot sits in the middle of its cell");
                assert_eq!((px[4 * 64 + 12], px[12 * 64 + 4]), (px[4 * 64 + 4], px[4 * 64 + 4]), "8 px apart");
            }
        }
    }
}

#[test]
fn tone_settings_add_up_and_take_the_layer_colour() {
    let (mut s, id) = session(8, Some(0.5));
    s.execute(TONE, json!({"enabled": true})).unwrap();
    let read = |s: &Session| Expression::read(&effects(s, id), 72.0);
    let (on, lines, angle) = read(&s).tone.unwrap();
    assert!(on && (lines - 60.0).abs() < 0.01 && angle == 45.0, "CLIP STUDIO's defaults");
    s.execute(COLOR, json!({"color": "#ff00ff"})).unwrap();
    s.execute(TONE, json!({"angle": 15})).unwrap();
    s.execute(TONE, json!({"lines": 9})).unwrap();
    let (on, lines, angle) = read(&s).tone.unwrap();
    assert!(on && (lines - 9.0).abs() < 0.01 && angle == 15.0);
    let px = shown(&s);
    assert!(px.iter().all(|c| close(*c, [1.0, 0.0, 1.0]) || close(*c, [1.0; 3])), "magenta dots on white");
    assert!(px.iter().any(|c| close(*c, [1.0, 0.0, 1.0])));
    assert_eq!(effects(&s, id).len(), 3);
    // Other effects of the layer stay.
    s.execute("layer.layerStyle.dropShadow", json!({})).unwrap();
    s.execute(TONE, json!({"enabled": false})).unwrap();
    assert!(effects(&s, id).iter().any(|e| matches!(e, Effect::DropShadow(_))));
    let (on, lines, _) = read(&s).tone.unwrap();
    assert!(!on && (lines - 9.0).abs() < 0.01, "off keeps the settings");
}

#[test]
fn border_effect_is_an_outside_stroke() {
    let (mut s, id) = session(8, None);
    s.edit("dot", |doc, _| {
        let surf = doc.layer_mut(id).unwrap().surface_mut().unwrap();
        surf.fill_rect(Rect::new(0, 0, 64, 64), &[0.0; 4]);
        surf.fill_rect(Rect::new(20, 20, 40, 40), &[0.0, 0.0, 0.0, 1.0]);
        Ok(())
    })
    .unwrap();
    s.execute(BORDER, json!({"enabled": true})).unwrap();
    s.execute(BORDER, json!({"color": "#ff0000"})).unwrap();
    s.execute(BORDER, json!({"width": 4})).unwrap();
    assert_eq!(effects(&s, id).len(), 1);
    let px = shown(&s);
    assert!(close(px[30 * 64 + 17], [1.0, 0.0, 0.0]) && px[30 * 64 + 17][3] > 0.99, "outside");
    assert!(close(px[30 * 64 + 21], [0.0; 3]), "the drawing is not covered");
    assert!(px[30 * 64 + 12][3] < 0.01);
}

#[test]
fn select_by_color_is_exact_at_every_depth() {
    for depth in [8, 16, 32] {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 4, "height": 1, "depth": depth, "background": "#fffffd"})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        s.execute("select.rect", json!({"x": 1, "y": 0, "width": 2, "height": 1})).unwrap();
        s.execute("edit.fill", json!({"contents": "color", "color": "#ffffff"})).unwrap();
        s.execute("select.deselect", json!({})).unwrap();
        s.execute("select.byColor", json!({"color": "#ffffff"})).unwrap();
        let sel = s.active().unwrap().doc.selection.as_ref().unwrap();
        let area = Rect::new(0, 0, 4, 1);
        assert_eq!(prism_algo::selection::mask_from_surface(Some(sel), area), [0.0, 1.0, 1.0, 0.0], "{depth}: not the near-white paper");
        s.execute("select.byColor", json!({"color": "#ffffff", "tolerance": 3})).unwrap();
        let sel = s.active().unwrap().doc.selection.as_ref().unwrap();
        assert_eq!(prism_algo::selection::mask_from_surface(Some(sel), area), [1.0; 4]);
        assert!(s.execute("select.byColor", json!({"color": "#00ff00"})).is_err(), "nothing to select");
    }
}

#[test]
fn steps_in_millimetres_play_at_the_document_resolution() {
    for (dpi, want) in [(127u32, 5), (254, 10)] {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 64, "height": 64, "resolution": dpi, "background": "transparent"})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 8, "height": 8})).unwrap();
        s.execute("edit.fill", json!({"contents": "black"})).unwrap();
        s.execute("select.deselect", json!({})).unwrap();
        let steps = vec![("layer.translate".to_string(), json!({"dx": {"mm": 1.0, "whole": true}, "dy": 0})).into()];
        s.actions.list = vec![crate::actions_cmds::Action { name: "Move".into(), set: "Set".into(), steps }];
        let r = s.execute("actions.play", json!({"action": 0})).unwrap();
        assert!(r.get("failed").is_none(), "{r}");
        let id = s.active().unwrap().active_layer.unwrap();
        let b = prism_compose::bounds::content_bounds(s.active().unwrap().doc.layer(id).unwrap().surface().unwrap());
        assert_eq!((b.x0, b.y0), (want, 0), "{dpi} ppi");
    }
}

#[test]
fn bad_parameters_are_errors_without_an_edit() {
    let (mut s, _) = session(8, None);
    let revision = s.active().unwrap().revision;
    for (cmd, p) in [
        (COLOR, json!({"color": "blue"})),
        (COLOR, json!({"color": [1, 2]})),
        (COLOR, json!({"color": [1, 2, null]})),
        (COLOR, json!({"color": "#éé"})),
        (COLOR, json!({"enabled": 1})),
        (COLOR, json!({"layer": 9999})),
        (TONE, json!({"lines": 0})),
        (TONE, json!({"lines": "60"})),
        (TONE, json!({"angle": 1e9})),
        (TONE, json!({"layer": 9999})),
        (BORDER, json!({"width": -1})),
        (BORDER, json!({"width": 1e9})),
        (BORDER, json!({"color": 3})),
        (BORDER, json!({"layer": 9999})),
        ("select.byColor", json!({})),
        ("select.byColor", json!({"color": "white"})),
        ("select.byColor", json!({"color": "#ffffff", "tolerance": -1})),
        ("select.byColor", json!({"color": "#ffffff", "sampleAllLayers": 1})),
    ] {
        assert!(s.execute(cmd, p.clone()).is_err(), "{cmd} {p}");
    }
    assert_eq!(s.active().unwrap().revision, revision);
    for cmd in [COLOR, TONE, BORDER, "select.byColor"] {
        assert!(Session::new().execute(cmd, json!({"color": "#ffffff"})).is_err(), "no document");
    }
}
