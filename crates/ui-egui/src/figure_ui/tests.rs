use super::*;
use crate::canvas::tool_event;

fn app() -> PrismApp {
    let mut app = PrismApp::new(prism_engine::Session::new(), Default::default());
    app.run("file.new", json!({"width": 200, "height": 300, "background": "white"})).unwrap();
    app.run("layer.figure.new", json!({})).unwrap();
    app.ui.tool = Tool::Move;
    app
}

fn find(app: &PrismApp, joint: &str) -> Handle {
    current(app).into_iter().find(|h| h.joint == joint).unwrap()
}

fn steps(app: &PrismApp) -> usize {
    app.session.active().unwrap().history.entries().len()
}

fn scene(app: &PrismApp) -> prism_doc::FigureScene {
    let st = app.session.active().unwrap();
    st.doc.layer(st.active_layer.unwrap()).unwrap().figure.clone().unwrap()
}

fn drag(app: &mut PrismApp, from: [f64; 2], to: [f64; 2], mods: egui::Modifiers) {
    tool_event(app, ToolEvent::Down { x: from[0], y: from[1], pressure: 1.0 }, mods);
    for t in [0.3, 0.7, 1.0] {
        tool_event(app, ToolEvent::Move { x: from[0] + (to[0] - from[0]) * t, y: from[1] + (to[1] - from[1]) * t, pressure: 1.0 }, mods);
    }
    tool_event(app, ToolEvent::Up { x: to[0], y: to[1] }, mods);
}

#[test]
fn the_main_joints_get_handles_only_with_the_move_tool() {
    let mut app = app();
    let hs = current(&app);
    for name in ["head_bb_", "lefthand_bb_", "rightforearm_bb_", "leftleg_bb_", "rightfoot_bb_"] {
        assert!(hs.iter().any(|h| h.joint == name), "{name}");
    }
    assert!(!hs.iter().any(|h| h.joint.contains("index") || h.joint.contains("_end_") || h.joint == "root_group_"));
    assert!(find(&app, "lefthand_bb_").end && !find(&app, "leftforearm_bb_").end);
    assert_eq!(inspect(&app).as_array().unwrap().len(), hs.len());
    app.ui.tool = Tool::Brush;
    assert!(current(&app).is_empty());
    app.ui.tool = Tool::Move;
    app.run("layer.new.layer", json!({})).unwrap();
    assert!(current(&app).is_empty(), "only on a figure layer");
}

#[test]
fn the_body_joints_are_no_dots_a_press_there_pulls_the_part() {
    let mut app = app();
    let layer = app.session.active().unwrap().active_layer.unwrap();
    // As in CLIP STUDIO the body shows no joint dots: none is grabbed, on any main joint.
    assert!(dots(&current(&app)).is_empty());
    for h in current(&app) {
        assert!(at(&dots(&current(&app)), [h.x, h.y], 1.0).is_none(), "{}", h.joint);
    }
    // A drag from the elbow pulls the arm by its skin (no bone turned about the shoulder), in one
    // history step, and the part stays selected.
    let (elbow, hand) = (find(&app, "leftforearm_bb_"), find(&app, "lefthand_bb_"));
    let before = steps(&app);
    drag(&mut app, [elbow.x, elbow.y], [elbow.x + 18.0, elbow.y - 20.0], egui::Modifiers::NONE);
    assert_eq!(steps(&app), before + 1, "one history step");
    assert!(app.figure_drag.is_none());
    let (elbow2, hand2) = (find(&app, "leftforearm_bb_"), find(&app, "lefthand_bb_"));
    assert!((elbow2.x - elbow.x).hypot(elbow2.y - elbow.y) + (hand2.x - hand.x).hypot(hand2.y - hand.y) > 10.0, "{elbow:?} {elbow2:?}");
    assert!(controls::selected(&app, layer).is_some_and(|(f, j)| f == 0 && j.starts_with("left")));
}

#[test]
fn dragging_elsewhere_moves_the_camera() {
    let mut app = app();
    let cam = scene(&app).camera;
    let before = steps(&app);
    drag(&mut app, [20.0, 20.0], [60.0, 20.0], egui::Modifiers::NONE);
    assert_eq!(steps(&app), before + 1);
    assert!((scene(&app).camera.yaw - cam.yaw).abs() > 1.0, "orbit");
    let placement = scene(&app).placement;
    drag(&mut app, [20.0, 20.0], [30.0, 25.0], egui::Modifiers::SHIFT);
    let moved = scene(&app).placement;
    assert!((moved.m[4] - placement.m[4] - 10.0).abs() < 1e-6 && (moved.m[5] - placement.m[5] - 5.0).abs() < 1e-6, "pan");
    let d = scene(&app).camera.distance;
    drag(&mut app, [20.0, 20.0], [20.0, 80.0], egui::Modifiers::ALT);
    assert!(scene(&app).camera.distance > d, "dolly out");
    // A plain press and release changes nothing.
    let n = steps(&app);
    tool_event(&mut app, ToolEvent::Down { x: 50.0, y: 50.0, pressure: 1.0 }, egui::Modifiers::NONE);
    tool_event(&mut app, ToolEvent::Up { x: 50.0, y: 50.0 }, egui::Modifiers::NONE);
    assert_eq!(steps(&app), n);
}

#[test]
fn finger_joint_names_parse() {
    assert_eq!(finger_joint("lefthandindex3_bb_"), Some(("lefthand_bb_".to_string(), 3)));
    assert_eq!(finger_joint("RightHandThumb1_bb_"), Some(("righthand_bb_".to_string(), 1)));
    for name in ["lefthand_bb_", "leftforearm_bb_", "lefthandindex_bb_", "lefthandindexx_bb_", "lefthandindex3", "hand", "ハンド", ""] {
        assert_eq!(finger_joint(name), None, "{name}");
    }
    assert!(is_end("lefthandpinky4_bb_") && !is_end("lefthandpinky3_bb_") && is_end("righthand_bb_"));
}

#[test]
fn zoomed_in_hands_show_their_finger_joints() {
    let mut app = app();
    assert!(!current(&app).iter().any(|h| h.finger), "a small hand shows no finger joints");
    app.ui.views[0].zoom = 8.0;
    let hs = current(&app);
    for side in ["left", "right"] {
        for digit in DIGITS {
            for seg in 1..=4 {
                let name = format!("{side}hand{digit}{seg}_bb_");
                let h = hs.iter().find(|h| h.joint == name).unwrap_or_else(|| panic!("{name}"));
                assert!(h.finger && h.end == (seg == 4), "{h:?}");
            }
        }
    }
    let v = inspect(&app);
    assert!(v.as_array().unwrap().iter().any(|h| h["finger"] == json!(true)));
}

#[test]
fn dragging_a_finger_joint_bends_that_finger_only() {
    let mut app = app();
    app.ui.views[0].zoom = 8.0;
    let (knuckle, tip) = (find(&app, "lefthandmiddle3_bb_"), find(&app, "lefthandmiddle4_bb_"));
    let others = |app: &PrismApp| ["lefthand_bb_", "lefthandmiddle3_bb_", "lefthandindex4_bb_", "righthandmiddle4_bb_"].map(|n| find(app, n));
    let before_others = others(&app);
    let before = steps(&app);
    // Curl the tip a quarter turn round its knuckle.
    let r = (tip.x - knuckle.x).hypot(tip.y - knuckle.y);
    assert!(r * 8.0 > 6.0, "the segment is long enough on screen to grab: {r}");
    let to = [knuckle.x - (tip.y - knuckle.y), knuckle.y + (tip.x - knuckle.x)];
    drag(&mut app, [tip.x, tip.y], to, egui::Modifiers::NONE);
    assert_eq!(steps(&app), before + 1, "one history step");
    let moved = find(&app, "lefthandmiddle4_bb_");
    assert!((moved.x - to[0]).hypot(moved.y - to[1]) < 0.25 * r, "the tip follows the pointer: {moved:?} vs {to:?}");
    for (a, b) in before_others.iter().zip(others(&app)) {
        assert!((a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6, "{} stays", a.joint);
    }
    // ⌘/Ctrl on a fingertip: reach with IK, bending the middle and end segments.
    let (base, tip) = (find(&app, "lefthandmiddle2_bb_"), find(&app, "lefthandmiddle4_bb_"));
    let goal = [(base.x + tip.x) / 2.0 + 0.3, (base.y + tip.y) / 2.0 + 0.3];
    drag(&mut app, [tip.x, tip.y], goal, egui::Modifiers::COMMAND);
    let reached = find(&app, "lefthandmiddle4_bb_");
    assert!((reached.x - goal[0]).hypot(reached.y - goal[1]) < 0.2, "{reached:?} vs {goal:?}");
    assert!((find(&app, "lefthandmiddle2_bb_").x - base.x).abs() < 1e-6, "the finger's base stays");
    // A finger dot under the hand's controller disc is still the finger's: the disc takes only
    // presses off the dots. (Seen from well above, the hanging hand's knuckles lie under its disc.)
    app.run("layer.figure.setCamera", json!({"pitch": 60.0})).unwrap();
    let layer = app.session.active().unwrap().active_layer.unwrap();
    let disc = controls::controllers(&app.session.active().unwrap().doc, layer, 0).into_iter().find(|c| c.joint == "lefthand_bb_").unwrap();
    let dot = current(&app)
        .into_iter()
        .find(|h| h.finger && h.joint.starts_with("lefthand") && h.parent.as_deref() != Some("lefthand_bb_") && (h.x - disc.x).hypot(h.y - disc.y) < disc.radius(8.0) * 0.9)
        .expect("a finger joint lies under the hand's disc");
    let (wrist, root) = (find(&app, "lefthand_bb_"), find(&app, dot.parent.as_deref().unwrap()));
    drag(&mut app, [dot.x, dot.y], [dot.x + 1.5, dot.y + 0.5], egui::Modifiers::NONE);
    let (wrist2, dot2) = (find(&app, "lefthand_bb_"), find(&app, &dot.joint));
    assert!((wrist2.x - wrist.x).hypot(wrist2.y - wrist.y) < 1e-6, "the hand is not pulled");
    let root2 = find(&app, &root.joint);
    assert!((dot2.x - dot.x).hypot(dot2.y - dot.y) > 0.5 && (root2.x - root.x).abs() < 1e-6, "{} turns at {}", dot.joint, root.joint);
}

#[test]
fn overlapping_dots_pick_the_one_in_front() {
    let h = |joint: &str, x: f64, depth: f64| Handle { figure: 0, joint: joint.into(), parent: None, x, y: 0.0, end: false, finger: true, depth };
    let dots = [h("behind", 0.0, 120.0), h("front", 0.5, 100.0), h("far-off", 30.0, 10.0)];
    assert_eq!(at(&dots, [0.0, 0.0], 1.0).unwrap().joint, "front", "within the overlap, the nearer to the camera wins");
    // Clearly nearer on screen beats depth.
    let dots = [h("behind", 0.0, 120.0), h("front", 5.0, 100.0)];
    assert_eq!(at(&dots, [0.0, 0.0], 1.0).unwrap().joint, "behind");
    assert!(at(&dots, [50.0, 0.0], 1.0).is_none());
}

#[test]
fn the_hand_pad_maps_corners_to_shapes() {
    let r = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 120.0));
    let c = pad_corners(r);
    for (k, corner) in c.iter().enumerate() {
        let w = pad_weights(c, *corner);
        assert!((w[k] - 1.0).abs() < 1e-5, "{k}: {w:?}");
        assert!((pad_point(c, w) - *corner).length() < 1e-3);
    }
    // Outside the triangle clamps onto it; the centre blends all three.
    let w = pad_weights(c, egui::pos2(-50.0, -50.0));
    assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5 && w.iter().all(|v| *v >= 0.0));
    let centre = egui::pos2((c[0].x + c[1].x + c[2].x) / 3.0, (c[0].y + c[1].y + c[2].y) / 3.0);
    assert!(pad_weights(c, centre).iter().all(|v| (v - 1.0 / 3.0).abs() < 1e-4));
    assert_eq!(pad_weights([egui::Pos2::ZERO; 3], egui::Pos2::ZERO), [1.0, 0.0, 0.0], "a degenerate pad");
}

#[test]
fn the_hand_pad_runs_set_hand() {
    let mut app = app();
    let layer = app.session.active().unwrap().active_layer.unwrap().0;
    let pad = HandPad { weights: [0.0, 0.0, 1.0], closed: 2, locked: [true, false, false, false, false], side: 1, ..Default::default() };
    let p = pad.params(layer);
    assert_eq!(p["closed"], "tube");
    assert_eq!(p["side"], "left");
    assert_eq!(p["locked"], json!(["thumb"]));
    // A new figure stands with its hands at ease, so compare with how they were.
    let was = scene(&app).figures[0].clone();
    app.run("layer.figure.setHand", p).unwrap();
    let f = scene(&app).figures[0].clone();
    let rot = |f: &prism_doc::Figure, n: &str| f.root.find(n).unwrap().rotation;
    assert_ne!(rot(&f, "lefthandmiddle2_bb_"), rot(&was, "lefthandmiddle2_bb_"));
    assert_eq!(rot(&f, "righthandmiddle2_bb_"), rot(&was, "righthandmiddle2_bb_"), "left only");
    assert_eq!(rot(&f, "lefthandthumb2_bb_"), rot(&was, "lefthandthumb2_bb_"), "thumb locked");
    // The labels have their own translations: "Ring" is a finger, not a ring.
    let ko = crate::i18n::Lang::from_pref("ko");
    assert_eq!(crate::i18n::tr_ctx(ko, "hand", "Ring"), "약지");
    assert_eq!(crate::i18n::tr_ctx(ko, "hand", "Spread"), "벌린 손");
}

fn click_at(app: &mut PrismApp, p: [f64; 2]) {
    tool_event(app, ToolEvent::Down { x: p[0], y: p[1], pressure: 1.0 }, egui::Modifiers::NONE);
    // A wobble of a point is still a click.
    tool_event(app, ToolEvent::Move { x: p[0] + 0.2, y: p[1], pressure: 1.0 }, egui::Modifiers::NONE);
    tool_event(app, ToolEvent::Up { x: p[0] + 0.2, y: p[1] }, egui::Modifiers::NONE);
}

#[test]
fn clicking_a_hand_picks_it_for_hand_poses() {
    let mut app = app();
    let layer = app.session.active().unwrap().active_layer.unwrap();
    let rot = |app: &PrismApp, n: &str| scene(app).figures[0].root.find(n).unwrap().rotation;
    let steps = steps(&app);
    let hand = find(&app, "righthand_bb_");
    click_at(&mut app, [hand.x, hand.y]);
    assert_eq!(steps, crate::figure_ui::tests::steps(&app), "a click poses nothing");
    let pick = picked(&app, layer).expect("the right hand is picked");
    assert!(pick.hand == Some(false) && pick.figure == 0);
    assert_eq!(inspect_pick(&app)["hand"], json!("right"));
    // The hand setup and hand poses go to that hand only.
    let pad = HandPad { weights: [0.0, 0.0, 1.0], ..Default::default() };
    let left = rot(&app, "lefthandmiddle2_bb_");
    run_hand(&mut app, &pad, layer.0, false);
    assert!(rot(&app, "righthandmiddle2_bb_")[0] < 0.9);
    assert_eq!(rot(&app, "lefthandmiddle2_bb_"), left, "the left hand stays");
    // A click on another joint picks the whole figure (both hands again); a finger picks its
    // hand; empty canvas drops the pick.
    let knee = find(&app, "leftleg_bb_");
    click_at(&mut app, [knee.x, knee.y]);
    let pick = picked(&app, layer).expect("the figure is picked");
    assert!(pick.hand.is_none() && pick.figure == 0);
    assert!(inspect_pick(&app)["hand"].is_null());
    run_hand(&mut app, &HandPad { weights: [0.0, 1.0, 0.0], ..Default::default() }, layer.0, false);
    assert!(rot(&app, "lefthandmiddle2_bb_") != [1.0, 0.0, 0.0, 0.0] && rot(&app, "righthandmiddle2_bb_")[0] > 0.95, "both hands of the picked figure");
    app.ui.views[0].zoom = 8.0;
    let tip = find(&app, "lefthandindex4_bb_");
    click_at(&mut app, [tip.x, tip.y]);
    assert_eq!(picked(&app, layer).unwrap().hand, Some(true), "a finger picks its hand");
    app.ui.views[0].zoom = 1.0;
    click_at(&mut app, [5.0, 150.0]);
    assert!(picked(&app, layer).is_none() && inspect_pick(&app).is_null());
    // A drag still poses (and picks nothing).
    let (elbow, wrist) = (find(&app, "rightforearm_bb_"), find(&app, "righthand_bb_"));
    drag(&mut app, [wrist.x, wrist.y], [elbow.x - (wrist.y - elbow.y), elbow.y], egui::Modifiers::NONE);
    assert!(picked(&app, layer).is_none());
    assert!(crate::figure_ui::tests::steps(&app) > steps);
    // A pick on another layer counts for nothing here.
    app.figure_pick = Some(FigurePick { layer: LayerId(9999), figure: 0, hand: Some(true) });
    assert!(picked(&app, layer).is_none());
}

/// A tiny glTF character (JSON, buffer inline): hips with a hair bone, a quad on the hips.
fn tiny_character() -> Vec<u8> {
    let floats = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let mut bin = floats(&[-0.2, 1.0, 0.0, 0.2, 1.0, 0.0, -0.2, 1.4, 0.0, 0.2, 1.4, 0.0]);
    bin.extend([0u8, 0, 1, 0, 3, 0, 0, 0, 3, 0, 2, 0]);
    let uri = format!("data:application/octet-stream;base64,{}", prism_paint::tile::b64_encode(&bin));
    json!({
        "asset": {"version": "2.0"},
        "buffers": [{"uri": uri, "byteLength": bin.len()}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 48}, {"buffer": 0, "byteOffset": 48, "byteLength": 12}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"}, {"bufferView": 1, "componentType": 5123, "count": 6, "type": "SCALAR"}],
        "nodes": [{"name": "Hips", "translation": [0.0, 1.0, 0.0], "children": [1, 2]}, {"name": "Hair", "translation": [0.0, 0.6, 0.0]}, {"name": "Body", "mesh": 0}],
        "skins": [{"joints": [0, 1]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "extensions": {"VRMC_vrm": {"humanoid": {"humanBones": {"hips": {"node": 0}}}}}
    })
    .to_string()
    .into_bytes()
}

#[test]
fn characters_open_and_show_only_their_humanoid_joints() {
    let mut app = PrismApp::new(prism_engine::Session::new(), Default::default());
    app.open_bytes("tiny.gltf", &tiny_character()).unwrap();
    app.ui.tool = Tool::Move;
    let st = app.session.active().unwrap();
    let l = st.doc.layer(st.active_layer.unwrap()).unwrap();
    let f = &l.figure.as_ref().unwrap().figures[0];
    assert!(f.model.is_some() && f.root.find("node:Hair").is_some());
    let names: Vec<String> = current(&app).into_iter().map(|h| h.joint).collect();
    assert!(names.contains(&"hips_bb_".to_string()), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with("node:")), "hair bones get no dots: {names:?}");
}

/// NV-1: a camera angle typed in Properties is one step on Enter and none on Esc.
#[test]
fn typing_a_camera_angle_is_one_step_or_none() {
    use egui_kittest::kittest::Queryable;
    for (key, added) in [(egui::Key::Enter, 1), (egui::Key::Escape, 0)] {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(320.0, 1200.0)).build_ui_state(
            |ui, app: &mut PrismApp| {
                if !ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                    return;
                }
                let layer = app.session.active().and_then(|st| st.doc.layer(st.active_layer?).cloned());
                if let Some(layer) = layer {
                    properties(app, ui, &layer);
                }
            },
            app(),
        );
        PrismApp::setup_context(&h.ctx, Default::default());
        h.run_steps(4);
        let label = h.query_all_by_label("Tilt").next().expect("Tilt").rect();
        let field = h.query_all_by_role(egui::accesskit::Role::SpinButton).map(|n| n.rect()).find(|r| r.y_range().contains(label.center().y)).expect("field");
        let (before, pitch) = (steps(h.state()), scene(h.state()).camera.pitch);
        h.hover_at(field.center());
        h.run_steps(1);
        h.drag_at(field.center());
        h.run_steps(1);
        h.drop_at(field.center());
        h.run_steps(3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        for c in ["3", "6"] {
            h.event(egui::Event::Text(c.into()));
            h.run_steps(2);
        }
        assert!((scene(h.state()).camera.pitch - 36.0).abs() < 1e-3, "live");
        h.key_press(key);
        h.run_steps(4);
        assert_eq!(steps(h.state()), before + added, "{key:?}");
        assert_eq!(scene(h.state()).camera.pitch == pitch, added == 0, "{key:?}");
    }
}

fn mid(a: &Handle, b: &Handle) -> [f64; 2] {
    [(a.x + b.x) / 2.0, (a.y + b.y) / 2.0]
}

#[test]
fn a_body_part_is_pulled_fixed_by_a_right_click_and_gets_rings_on_a_click() {
    let mut a = app();
    let layer = a.session.active().unwrap().active_layer.unwrap();
    let (elbow, wrist) = (find(&a, "leftforearm_bb_"), find(&a, "lefthand_bb_"));
    // The forearm below the elbow is no dot (and clear of the hand's disc), but it is the forearm.
    let on_arm = (30..70)
        .map(|k| f64::from(k) / 100.0)
        .map(|k| [elbow.x + (wrist.x - elbow.x) * k, elbow.y + (wrist.y - elbow.y) * k])
        .find(|p| {
            let doc = &a.session.active().unwrap().doc;
            at(&current(&a), *p, 1.0).is_none() && controls::controller_at(&controls::controllers(doc, layer, 0), *p, 1.0).is_none()
        })
        .unwrap();
    assert!(at(&current(&a), on_arm, 1.0).is_none());
    let part = controls::part_at(&a.session.active().unwrap().doc, layer, on_arm, 1.0).unwrap();
    assert_eq!((part.drag.as_str(), part.turn.as_str()), ("lefthand_bb_", "leftforearm_bb_"));
    assert_eq!(cursor(&a, on_arm), Some(egui::CursorIcon::Grab));
    // Pulling it moves the hand with the pointer, in one history step.
    let before = steps(&a);
    drag(&mut a, on_arm, [on_arm[0] + 20.0, on_arm[1] - 25.0], Default::default());
    assert_eq!(steps(&a), before + 1);
    let moved = find(&a, "lefthand_bb_");
    assert!((moved.x - wrist.x).hypot(moved.y - wrist.y) > 15.0, "{wrist:?} {moved:?}");
    // The pulled part stays selected, with its rings; a click on nothing lets go of it.
    assert_eq!(controls::selected(&a, layer), Some((0, "leftforearm_bb_".to_string())));
    click_at(&mut a, [5.0, 150.0]);
    assert_eq!(controls::selected(&a, layer), None);
    // Right-click on a foot fixes it; the trunk pulled down then bends the knees.
    let foot = find(&a, "leftfoot_bb_");
    assert!(controls::secondary(&mut a, [foot.x, foot.y]));
    assert_eq!(scene(&a).figures[0].pins, vec!["leftfoot_bb_".to_string()]);
    assert_eq!(controls::pins(&a.session.active().unwrap().doc, layer).len(), 1);
    let (hips, spine) = (find(&a, "hips_bb_"), find(&a, "spine1_bb_"));
    let belly = [(hips.x + spine.x) / 2.0 + 11.0, (hips.y + spine.y) / 2.0];
    assert!(at(&current(&a), belly, 1.0).is_none(), "no dot there");
    assert_eq!(controls::part_at(&a.session.active().unwrap().doc, layer, belly, 1.0).unwrap().drag, "hips_bb_");
    drag(&mut a, belly, [belly[0], belly[1] + 15.0], Default::default());
    let foot2 = find(&a, "leftfoot_bb_");
    assert!((foot2.x - foot.x).hypot(foot2.y - foot.y) < 1.5, "the fixed foot stays: {foot:?} {foot2:?} hips {hips:?} -> {:?}", find(&a, "hips_bb_"));
    assert!(find(&a, "hips_bb_").y > hips.y + 10.0);
    // Right-click again frees it; a right-click on empty canvas is not ours.
    assert!(controls::secondary(&mut a, [foot2.x, foot2.y]));
    assert!(scene(&a).figures[0].pins.is_empty());
    assert!(!controls::secondary(&mut a, [2.0, 2.0]));
    // A click on a part shows its rings; a ring turns the joint about its axis.
    let (knee, ankle) = (find(&a, "rightleg_bb_"), find(&a, "rightfoot_bb_"));
    let shin = mid(&knee, &ankle);
    tool_event(&mut a, ToolEvent::Down { x: shin[0], y: shin[1], pressure: 1.0 }, Default::default());
    tool_event(&mut a, ToolEvent::Up { x: shin[0], y: shin[1] }, Default::default());
    assert_eq!(controls::selected(&a, layer), Some((0, "rightleg_bb_".to_string())));
    let s = scene(&a);
    let (centre, rings) = controls::rings(&s, 0, "rightleg_bb_").unwrap();
    assert_eq!(rings.len(), 3);
    let (index, ring) = rings.iter().enumerate().max_by(|x, y| x.1.points.len().cmp(&y.1.points.len())).unwrap();
    // Grab the ring at the point farthest from its centre (not under a dot) and turn a little.
    let p = *ring.points.iter().max_by(|x, y| (x[0] - centre[0]).hypot(x[1] - centre[1]).total_cmp(&(y[0] - centre[0]).hypot(y[1] - centre[1]))).unwrap();
    assert!(controls::ring_at(&rings, p, 1.0).is_some(), "ring {index}");
    let q0 = s.figures[0].root.find("rightleg_bb_").unwrap().rotation;
    let before = steps(&a);
    let t = [centre[0] + (p[1] - centre[1]) * 0.5 + (p[0] - centre[0]), centre[1] - (p[0] - centre[0]) * 0.5 + (p[1] - centre[1])];
    drag(&mut a, p, t, Default::default());
    assert_ne!(scene(&a).figures[0].root.find("rightleg_bb_").unwrap().rotation, q0);
    assert_eq!(steps(&a), before + 1);
    // A click on empty canvas drops the rings.
    tool_event(&mut a, ToolEvent::Down { x: 3.0, y: 3.0, pressure: 1.0 }, Default::default());
    tool_event(&mut a, ToolEvent::Up { x: 3.0, y: 3.0 }, Default::default());
    assert_eq!(controls::selected(&a, layer), None);
}

#[test]
fn the_button_rows_move_the_camera_and_the_figure() {
    use controls::Control;
    let mut a = app();
    let layer = a.session.active().unwrap().active_layer.unwrap();
    let all = controls::buttons(&a.session.active().unwrap().doc, layer, 0, 1.0);
    assert_eq!(all.len(), 16);
    let centre = |a: &PrismApp, c: Control| {
        let all = controls::buttons(&a.session.active().unwrap().doc, layer, 0, 1.0);
        let b = all.iter().find(|b| b.control == c).unwrap();
        [(b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0]
    };
    let head = find(&a, "head_bb_");
    // The upper row is above the head, the lower one below the feet; none overlaps another.
    assert!(all.iter().filter(|b| b.control.dragged()).all(|b| b.y1 < head.y));
    assert!(all.iter().filter(|b| !b.control.dragged()).all(|b| b.y0 > find(&a, "leftfoot_bb_").y));
    for b in &all {
        assert_eq!(controls::button_at(&all, [(b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0]), Some(b.control));
    }
    let click = |a: &mut PrismApp, p: [f64; 2]| {
        tool_event(a, ToolEvent::Down { x: p[0], y: p[1], pressure: 1.0 }, Default::default());
        tool_event(a, ToolEvent::Up { x: p[0], y: p[1] }, Default::default());
    };
    // Drag on the camera's turn button: the camera turns, nothing else.
    let p = centre(&a, Control::CamOrbit);
    let before = steps(&a);
    drag(&mut a, p, [p[0] + 30.0, p[1]], Default::default());
    assert!(scene(&a).camera.yaw != 0.0);
    assert_eq!(steps(&a), before + 1);
    // Angle button: steps through the fixed angles; from an odd angle it starts at the front.
    let p = centre(&a, Control::Angle);
    click(&mut a, p);
    assert_eq!((scene(&a).camera.yaw, scene(&a).camera.pitch), (0.0, 0.0));
    let p = centre(&a, Control::Angle);
    click(&mut a, p);
    assert_eq!((scene(&a).camera.yaw, scene(&a).camera.pitch), controls::ANGLES[1]);
    assert_eq!(controls::next_angle(0.0, 80.0), (0.0, 0.0));
    let p = centre(&a, Control::Angle);
    click(&mut a, p);
    let p = centre(&a, Control::Angle);
    click(&mut a, p);
    let p = centre(&a, Control::Angle);
    click(&mut a, p);
    let p = centre(&a, Control::Angle);
    click(&mut a, p);
    let p = centre(&a, Control::Angle);
    click(&mut a, p);
    assert_eq!((scene(&a).camera.yaw, scene(&a).camera.pitch), (0.0, 0.0));
    // Figure buttons: up, then back on the floor; turn about; flip; free; reset.
    let root = scene(&a).figures[0].root.offset;
    let p = centre(&a, Control::MoveHeight);
    drag(&mut a, p, [p[0], p[1] - 30.0], Default::default());
    assert!(scene(&a).figures[0].root.offset[1] > root[1] + 5.0);
    let p = centre(&a, Control::Ground);
    click(&mut a, p);
    assert!((scene(&a).figures[0].root.offset[1] - root[1]).abs() < 1e-6);
    let p = centre(&a, Control::MoveFloor);
    drag(&mut a, p, [p[0] + 20.0, p[1]], Default::default());
    assert!(scene(&a).figures[0].root.offset[0] > root[0] + 1.0);
    let q = scene(&a).figures[0].root.rotation;
    for c in [Control::TurnX, Control::TurnY, Control::TurnZ] {
        let p = centre(&a, c);
        drag(&mut a, p, [p[0] + 25.0, p[1] + 25.0], Default::default());
    }
    assert_ne!(scene(&a).figures[0].root.rotation, q);
    a.run("layer.figure.setPin", json!({"joint": "head_bb_"})).unwrap();
    let p = centre(&a, Control::Free);
    click(&mut a, p);
    assert!(scene(&a).figures[0].pins.is_empty());
    let hand = scene(&a).figures[0].root.find("lefthand_bb_").unwrap().rotation;
    a.run("layer.figure.setJoint", json!({"joint": "leftarm_bb_", "rotateBy": {"axis": [0.0, 0.0, 1.0], "degrees": 40.0}})).unwrap();
    let raised = scene(&a).figures[0].root.find("leftarm_bb_").unwrap().rotation;
    let p = centre(&a, Control::Flip);
    click(&mut a, p);
    assert_ne!(scene(&a).figures[0].root.find("rightarm_bb_").unwrap().rotation, scene(&a).figures[0].root.find("leftarm_bb_").unwrap().rotation);
    assert_ne!(scene(&a).figures[0].root.find("leftarm_bb_").unwrap().rotation, raised);
    let p = centre(&a, Control::Reset);
    click(&mut a, p);
    assert_eq!(scene(&a).figures[0].root.find("lefthand_bb_").unwrap().rotation, hand);
    let p = centre(&a, Control::Fit);
    click(&mut a, p);
    // Agents see the controls.
    let v = controls::inspect(&a);
    assert_eq!(v["buttons"].as_array().unwrap().len(), 16);
    assert_eq!(v["buttons"][0]["control"], "camOrbit");
}

#[test]
fn the_root_manipulator_slides_turns_and_sizes_the_figure() {
    let mut a = app();
    // From a little above and aside, so every ring is an ellipse and every arrow shows.
    a.run("layer.figure.setCamera", json!({"pitch": 25.0, "yaw": 20.0})).unwrap();
    let base = |a: &PrismApp| controls::base(&scene(a), 0).unwrap();
    let floor = |a: &PrismApp| prism_algo::figure3d::skeleton::pose(&scene(a).figures[0]).iter().map(|j| j.pos[1]).fold(f64::INFINITY, f64::min);
    let hips = |a: &PrismApp| prism_algo::figure3d::ik::centre(&scene(a).figures[0]);
    let b = base(&a);
    assert_eq!((b.rings.len(), b.arrows.len()), (3, 3));
    assert_eq!(controls::base_at(&b, b.centre, 1.0), Some(controls::BaseHit::Middle));
    assert_eq!(controls::base_at(&b, [b.centre[0] + b.size, b.centre[1]], 1.0), Some(controls::BaseHit::Size));
    assert_eq!(controls::base_at(&b, [b.centre[0] + b.size * 3.0, b.centre[1]], 1.0), None);
    // The middle, pulled right: the figure slides over the floor, and the manipulator with it.
    let (c, before, at) = (b.centre, steps(&a), hips(&a));
    drag(&mut a, c, [c[0] + 50.0, c[1]], Default::default());
    assert_eq!(steps(&a), before + 1);
    assert!(hips(&a)[0] > at[0] + 1.0 && (hips(&a)[1] - at[1]).abs() < 1e-9, "{:?} {:?}", at, hips(&a));
    assert!((35.0..70.0).contains(&(base(&a).centre[0] - c[0])));
    assert!(floor(&a).abs() < 1e-6, "still on the floor");
    // The ring about the vertical, pulled along itself: the figure turns where it stands.
    let b = base(&a);
    let (p, along) = b.rings[1].points.iter().find_map(|p| match controls::base_at(&b, *p, 1.0) {
        Some(controls::BaseHit::Ring(1, along)) => Some((*p, along)),
        _ => None,
    }).expect("a free point of the ring");
    let (at, turned) = (hips(&a), scene(&a).figures[0].root.rotation);
    drag(&mut a, p, [p[0] + along[0] * 30.0, p[1] + along[1] * 30.0], Default::default());
    let q = scene(&a).figures[0].root.rotation;
    let degrees = 2.0 * (q[0] * turned[0] + q[1] * turned[1] + q[2] * turned[2] + q[3] * turned[3]).abs().min(1.0).acos().to_degrees();
    assert!((degrees - 30.0).abs() < 1.0, "pulled 30 degrees round: {degrees}");
    assert!(prism_algo::figure3d::math::len(prism_algo::figure3d::math::sub(hips(&a), at)) < 1e-6, "it turns on the spot");
    assert_eq!(scene(&a).camera.yaw, 20.0, "the camera stays");
    // The outer ring, pulled outwards: the figure grows on its feet.
    let b = base(&a);
    let rim = [b.centre[0] + b.size, b.centre[1]];
    drag(&mut a, rim, [b.centre[0] + b.size * 1.2, b.centre[1]], Default::default());
    assert!((scene(&a).figures[0].shape.height - 1.2).abs() < 0.02, "{}", scene(&a).figures[0].shape.height);
    assert!(floor(&a).abs() < 1e-6);
    assert!(base(&a).size > b.size * 1.1, "and the manipulator with it");
    // The arrow along X slides the figure along X only; the one along Y lifts it.
    let b = base(&a);
    let arrow = |b: &controls::Base, axis: usize| b.arrows.iter().find(|r| r.axis[axis] == 1.0).cloned().unwrap();
    let on = |r: &controls::Arrow| [r.shafts[0].0[0] + (r.shafts[0].1[0] - r.shafts[0].0[0]) * 0.9, r.shafts[0].0[1] + (r.shafts[0].1[1] - r.shafts[0].0[1]) * 0.9];
    let (x, at) = (arrow(&b, 0), hips(&a));
    assert!(matches!(controls::base_at(&b, on(&x), 1.0), Some(controls::BaseHit::Arrow(_))));
    let dir = [x.shafts[0].1[0] - x.shafts[0].0[0], x.shafts[0].1[1] - x.shafts[0].0[1]];
    let l = dir[0].hypot(dir[1]);
    drag(&mut a, on(&x), [on(&x)[0] + dir[0] / l * 40.0, on(&x)[1] + dir[1] / l * 40.0], Default::default());
    let now = hips(&a);
    assert!(now[0] > at[0] + 5.0 && (now[1] - at[1]).abs() < 1e-6 && (now[2] - at[2]).abs() < 1e-6, "{at:?} {now:?}");
    let y = arrow(&base(&a), 1);
    drag(&mut a, on(&y), [on(&y)[0], on(&y)[1] - 30.0], Default::default());
    assert!(floor(&a) > 3.0, "lifted off the floor: {}", floor(&a));
    // With a part selected the manipulator is away: its middle no longer moves the figure.
    let layer = a.session.active().unwrap().active_layer.unwrap();
    a.figure_joint = Some((layer, 0, "leftforearm_bb_".to_string()));
    assert!(controls::inspect(&a)["selected"].is_object());
}

#[test]
fn the_controller_discs_pull_their_parts_and_the_hips_disc_keeps_the_feet() {
    let mut a = app();
    let layer = a.session.active().unwrap().active_layer.unwrap();
    let discs = |a: &PrismApp| controls::controllers(&a.session.active().unwrap().doc, layer, 0);
    let list = discs(&a);
    assert_eq!(list.len(), 7);
    let disc = |a: &PrismApp, joint: &str| discs(a).into_iter().find(|c| c.joint == joint).unwrap();
    assert_eq!(controls::controller_at(&list, [disc(&a, "hips_bb_").x, disc(&a, "hips_bb_").y], 1.0).unwrap().joint, "hips_bb_");
    assert_eq!(controls::controller_at(&list, [2.0, 2.0], 1.0), None);
    // The hips' disc, pulled down: the hips go down, the feet stay, the knees bend.
    let world = |a: &PrismApp, n: &str| prism_algo::figure3d::skeleton::pose(&scene(a).figures[0]).into_iter().find(|j| j.name == n).unwrap().pos;
    let (h, feet, knee, before) = (disc(&a, "hips_bb_"), [world(&a, "leftfoot_bb_"), world(&a, "rightfoot_bb_")], world(&a, "leftleg_bb_"), steps(&a));
    drag(&mut a, [h.x, h.y], [h.x, h.y + 12.0], Default::default());
    assert_eq!(steps(&a), before + 1);
    assert!(world(&a, "hips_bb_")[1] < world(&app(), "hips_bb_")[1] - 1.0);
    for (was, n) in feet.iter().zip(["leftfoot_bb_", "rightfoot_bb_"]) {
        assert!(prism_algo::figure3d::math::len(prism_algo::figure3d::math::sub(world(&a, n), *was)) < 0.5, "{n} stays");
    }
    assert!(world(&a, "leftleg_bb_")[2] > knee[2] + 0.5, "the knee comes forwards");
    assert!(scene(&a).figures[0].pins.is_empty(), "nothing stays fixed afterwards");
    assert_eq!(controls::selected(&a, layer), Some((0, "hips_bb_".to_string())));
    // A disc is as wide as it is on the body (about the head's width), and never too small to press.
    let discs = controls::controllers(&a.session.active().unwrap().doc, layer, 0);
    let (head, top) = (find(&a, "head_bb_"), prism_engine::figure_cmds::joints(&a.session.active().unwrap().doc, layer).into_iter().find(|j| j.parent.as_deref() == Some("head_bb_")).unwrap());
    let tall = (head.x - top.doc[0]).hypot(head.y - top.doc[1]);
    for d in &discs {
        assert!(d.r > tall * 0.2 && d.r < tall * 1.5, "{} {} {tall}", d.joint, d.r);
        assert!(d.radius(1e-2) > d.r * 10.0 && (d.radius(1e3) - d.r).abs() < 1e-9);
    }
    // The hands were left where they were too (the arms gave), as CLIP STUDIO's waist controller.
    let rest = app();
    for n in ["lefthand_bb_", "righthand_bb_"] {
        assert!(prism_algo::figure3d::math::len(prism_algo::figure3d::math::sub(world(&a, n), world(&rest, n))) < 0.5, "{n} stays");
    }
    // The selected controller has arrows: the one along X slides the hips sideways, and only so.
    let arrows = controls::joint_arrows(&scene(&a), 0, "hips_bb_");
    assert!(arrows.len() >= 2 && controls::joint_arrows(&scene(&a), 0, "leftforearm_bb_").is_empty());
    let x = arrows.iter().find(|r| r.axis[0] == 1.0).unwrap();
    let (from, tip) = x.shafts[0];
    let on = [from[0] + (tip[0] - from[0]) * 0.8, from[1] + (tip[1] - from[1]) * 0.8];
    let was = world(&a, "hips_bb_");
    drag(&mut a, on, [on[0] + 8.0, on[1] + 5.0], Default::default());
    let now = world(&a, "hips_bb_");
    assert!(now[0] > was[0] + 1.0 && (now[1] - was[1]).abs() < 0.3, "{was:?} {now:?}");
    assert_eq!(controls::selected(&a, layer), Some((0, "hips_bb_".to_string())));
    // A hand's disc pulls the hand; a click on a disc selects its part.
    click_at(&mut a, [3.0, 150.0]);
    let (hand, was) = (disc(&a, "lefthand_bb_"), world(&a, "lefthand_bb_"));
    drag(&mut a, [hand.x, hand.y], [hand.x + 10.0, hand.y - 8.0], Default::default());
    assert!(world(&a, "lefthand_bb_")[1] > was[1] + 1.0);
    let head = disc(&a, "head_bb_");
    click_at(&mut a, [head.x, head.y]);
    assert_eq!(controls::selected(&a, layer), Some((0, "head_bb_".to_string())));
    assert_eq!(controls::inspect(&a)["controllers"].as_array().unwrap().len(), 7);
}

#[test]
fn a_part_is_grabbed_by_the_skin_that_shows_and_marked_where_it_shows() {
    let mut a = app();
    let layer = a.session.active().unwrap().active_layer.unwrap();
    let part = |a: &PrismApp, p: [f64; 2]| controls::part_at(&a.session.active().unwrap().doc, layer, p, 1.0);
    let (elbow, wrist) = (find(&a, "leftforearm_bb_"), find(&a, "lefthand_bb_"));
    let got = part(&a, mid(&elbow, &wrist)).unwrap();
    assert_eq!((got.turn.as_str(), got.drag.as_str()), ("leftforearm_bb_", "lefthand_bb_"));
    // Just beside the figure there is no skin: nothing to grab (the camera turns instead).
    assert_eq!(part(&a, [3.0, 150.0]), None);
    // The pelvis moves the hips; a thigh turns at the hip and is pulled by the knee.
    let hips = find(&a, "hips_bb_");
    assert_eq!(part(&a, [hips.x, hips.y]).unwrap().drag, "hips_bb_");
    let got = part(&a, mid(&find(&a, "rightupleg_bb_"), &find(&a, "rightleg_bb_"))).unwrap();
    assert_eq!((got.turn.as_str(), got.drag.as_str()), ("rightupleg_bb_", "rightleg_bb_"));
    // The selected part's skin is marked, and only while it is selected.
    let marked = controls::marked(&a.session.active().unwrap().doc, layer, 0, "leftforearm_bb_");
    assert!(marked.len() > 10);
    let (lo, hi) = (elbow.y.min(wrist.y) - 12.0, elbow.y.max(wrist.y) + 12.0);
    assert!(marked.iter().flatten().all(|p| p[1] > lo && p[1] < hi));
    assert!(controls::marked(&a.session.active().unwrap().doc, layer, 0, "tail_bb_").is_empty());
    let _ = &mut a;
}

#[test]
fn the_buttons_step_through_the_figures_of_a_layer() {
    let mut a = app();
    let layer = a.session.active().unwrap().active_layer.unwrap();
    a.run("layer.figure.addPose", json!({})).ok();
    let count = scene(&a).figures.len();
    let centre = |a: &PrismApp, c: Control| {
        let b = controls::buttons(&a.session.active().unwrap().doc, layer, controls::target(a, layer), 1.0).into_iter().find(|b| b.control == c).unwrap();
        [(b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0]
    };
    let p = centre(&a, Control::Next);
    click_at(&mut a, p);
    assert_eq!(controls::target(&a, layer), 1 % count);
    let p = centre(&a, Control::Previous);
    click_at(&mut a, p);
    assert_eq!(controls::target(&a, layer), 0);
}

#[test]
fn the_body_shape_sliders_have_a_command_and_the_manipulator_follows_the_height() {
    let mut a = app();
    let r0 = controls::base(&scene(&a), 0).unwrap();
    a.run("layer.figure.setShape", json!({"height": 1.4})).unwrap();
    let r1 = controls::base(&scene(&a), 0).unwrap();
    assert!(r1.size > r0.size * 1.2, "a taller figure has a wider manipulator");
    assert_eq!(scene(&a).figures[0].shape.height, 1.4);
}

#[test]
fn a_right_click_over_the_control_channel_fixes_the_joint_instead_of_opening_the_layer_menu() {
    let mut a = app();
    let foot = find(&a, "leftfoot_bb_");
    let ctx = egui::Context::default();
    let right = |a: &mut PrismApp, x: f64, y: f64| {
        let (req, _) = crate::control::ControlRequest::new("ui.pointer", json!({"button": "right", "events": [{"kind": "down", "x": x, "y": y}, {"kind": "up", "x": x, "y": y}]}));
        let _ = crate::control::handle(a, &ctx, &req);
    };
    right(&mut a, foot.x, foot.y);
    assert_eq!(scene(&a).figures[0].pins, vec!["leftfoot_bb_".to_string()]);
    assert!(a.ui.layer_menu.is_none());
    // Off the figure it is the layer menu, as before.
    right(&mut a, 3.0, 150.0);
    assert_eq!(scene(&a).figures[0].pins.len(), 1);
}

#[test]
fn the_floor_grid_shows_only_while_the_scene_turns() {
    let mut app = app();
    let ctx = egui::Context::default();
    let shown = |app: &PrismApp| floor_grid::shown(app, &ctx);
    assert!(!shown(&app));
    let hold = |app: &mut PrismApp, mods: egui::Modifiers| {
        tool_event(app, ToolEvent::Down { x: 20.0, y: 20.0, pressure: 1.0 }, mods);
        assert!(!shown(app), "a press alone may be a click");
        tool_event(app, ToolEvent::Move { x: 40.0, y: 30.0, pressure: 1.0 }, mods);
        let on = shown(app);
        assert_eq!(controls::inspect(app)["floorGrid"], json!(on));
        tool_event(app, ToolEvent::Up { x: 40.0, y: 30.0 }, mods);
        assert!(!shown(app), "gone on release");
        on
    };
    assert!(hold(&mut app, egui::Modifiers::NONE), "orbit");
    assert!(!hold(&mut app, egui::Modifiers::SHIFT), "pan");
    // Turning the figure itself by a button of the upper row.
    let st = app.session.active().unwrap();
    let b = controls::buttons(&st.doc, st.active_layer.unwrap(), 0, 1.0).into_iter().find(|b| b.control == Control::TurnY).unwrap();
    let (x, y) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
    tool_event(&mut app, ToolEvent::Down { x, y, pressure: 1.0 }, egui::Modifiers::NONE);
    tool_event(&mut app, ToolEvent::Move { x: x + 20.0, y, pressure: 1.0 }, egui::Modifiers::NONE);
    assert!(shown(&app), "turning the figure");
    tool_event(&mut app, ToolEvent::Up { x: x + 20.0, y }, egui::Modifiers::NONE);
}

#[test]
fn the_figure_hides_the_floor_grid_behind_it() {
    let mut app = app();
    app.run("layer.figure.setCamera", json!({"yaw": 30.0, "pitch": 25.0})).unwrap();
    let hidden = |app: &PrismApp| {
        let st = app.session.active().unwrap();
        let layer = st.doc.layer(st.active_layer.unwrap()).unwrap();
        let surface = layer.surface().unwrap();
        let alpha = |p: [f64; 2]| surface.sample_channel(p[0].floor() as i32, p[1].floor() as i32, surface.channels() - 1);
        let lines = floor_grid::lines(layer, st.doc.bounds(), 1.0);
        assert!(lines.len() > 8, "{}", lines.len());
        // Middles of the drawn pieces that lie on a figure.
        lines.iter().flat_map(|[a, b]| (1..10).map(move |k| [a[0] + (b[0] - a[0]) * f64::from(k) / 10.0, a[1] + (b[1] - a[1]) * f64::from(k) / 10.0])).filter(|p| alpha(*p) > 0.95).count()
    };
    assert!(hidden(&app) <= 1, "behind the figure: {}", hidden(&app));
    app.run("layer.figure.setCamera", json!({"pitch": -40.0})).unwrap();
    assert!(hidden(&app) > 3, "from under the floor the grid lies in front of the figure");
}

#[test]
fn dragging_a_camera_slider_shows_the_floor_grid() {
    let app = app();
    let ctx = egui::Context::default();
    // One pass with a control where the slider would be; whether the grid shows after it.
    let pass = |events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(200.0, 100.0))), events, ..Default::default() };
        ctx.run_ui(input, |ui| floor_grid::slider(&ui.allocate_response(egui::vec2(100.0, 50.0), egui::Sense::click_and_drag()))).textures_delta.clear();
        floor_grid::shown(&app, &ctx)
    };
    let at = |x: f32| egui::pos2(x, 25.0);
    let button = |x: f32, pressed: bool| egui::Event::PointerButton { pos: at(x), button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    assert!(!pass(vec![egui::Event::PointerMoved(at(20.0))]));
    pass(vec![button(20.0, true)]);
    assert!(pass(vec![egui::Event::PointerMoved(at(60.0))]), "while the slider is dragged");
    assert!(!pass(vec![button(60.0, false)]), "gone on release");
}

/// A hand pose put on the canvas by itself: a hand to pose by its finger dots, with nothing of a
/// whole figure's tools over it.
#[test]
fn a_hand_by_itself_shows_its_fingers_and_no_body_tools() {
    let mut a = PrismApp::new(prism_engine::Session::new(), Default::default());
    a.run("file.new", json!({"width": 600, "height": 600})).unwrap();
    let pep = r#"<pose><node name="lefthandindex1_bb_" rotquat="0.7 0 0 -0.7" trans="6.6 0 1.5"/><node name="lefthandmiddle1_bb_" rotquat="0.7 0 0 -0.7" trans="6.6 0 0"><node name="lefthandmiddle2_bb_" rotquat="0.6 0 0 -0.8" trans="3.8 0 0"/></node><node name="lefthandpinky1_bb_" rotquat="0.7 0 0 -0.7" trans="5.8 -0.4 -2.8"/><node name="lefthandthumb1_bb_" rotquat="0.9 0.3 0 0" trans="1.3 -1.1 1.9"/></pose>"#;
    a.run("layer.figure.new", json!({"data": prism_paint::tile::b64_encode(pep.as_bytes())})).unwrap();
    let st = a.session.active().unwrap();
    let layer = st.active_layer.unwrap();
    let scene = figure_layer(&st.doc, layer).unwrap().figure.clone().unwrap();
    assert!(is_hand_model(&scene.figures[0]));
    let dots = dots(&handles(&st.doc, layer, 1.0));
    assert_eq!(dots.len(), 20, "five fingers of four joints");
    assert!(controls::controllers(&st.doc, layer, 0).is_empty(), "no disc over the hand");
    // The root manipulator is a hand's size, not a body's.
    let base = controls::base(&scene, 0).unwrap();
    assert!(base.size < 300.0, "{}", base.size);
    // The palm is grabbed as the hand.
    let at = |n: &str| handles(&st.doc, layer, 1.0).into_iter().find(|h| h.joint == n).map(|h| [h.x, h.y]).unwrap();
    let (w, k) = (at("lefthand_bb_"), at("lefthandmiddle1_bb_"));
    let part = controls::part_at(&st.doc, layer, [(w[0] + k[0]) / 2.0, (w[1] + k[1]) / 2.0], 1.0).unwrap();
    assert_eq!((part.drag.as_str(), part.turn.as_str()), ("lefthand_bb_", "lefthand_bb_"));
}
