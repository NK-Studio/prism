use super::*;
use prism_doc::figure::standing_figure;

fn at(f: &Figure, name: &str) -> V3 {
    find(&pose(f), name).unwrap().pos
}

#[test]
fn a_hand_pulled_past_its_reach_leans_the_body_and_a_pinned_chest_stops_that() {
    let mut f = standing_figure();
    let (hand, shoulder) = (at(&f, "lefthand_bb_"), at(&f, "leftarm_bb_"));
    let far = add(hand, [60.0, 40.0, 40.0]);
    drag(&mut f, "lefthand_bb_", far).unwrap();
    let pulled = at(&f, "lefthand_bb_");
    assert!(len(sub(at(&f, "leftarm_bb_"), shoulder)) > 1.0, "the shoulder follows");
    // With two-bone IK alone the hand stops at the arm's length.
    let mut plain = standing_figure();
    reach(&mut plain, "lefthand_bb_", far).unwrap();
    assert!(len(sub(pulled, far)) < len(sub(at(&plain, "lefthand_bb_"), far)) - 1.0);
    assert!(len(sub(at(&f, "hips_bb_"), at(&standing_figure(), "hips_bb_"))) < 1e-9, "the hips stay");

    let mut held = standing_figure();
    set_pin(&mut held, "leftshoulder_bb_", Some(true)).unwrap();
    drag(&mut held, "lefthand_bb_", far).unwrap();
    assert!(len(sub(at(&held, "leftshoulder_bb_"), at(&standing_figure(), "leftshoulder_bb_"))) < 1e-6, "a pinned joint stays");
    assert!(len(sub(at(&held, "spine1_bb_"), at(&standing_figure(), "spine1_bb_"))) < 1e-9, "and so does all above it");
}

#[test]
fn dragging_the_hips_with_pinned_feet_bends_the_knees() {
    let mut f = standing_figure();
    let (lf, rf, knee, hips) = (at(&f, "leftfoot_bb_"), at(&f, "rightfoot_bb_"), at(&f, "leftleg_bb_"), at(&f, "hips_bb_"));
    set_pin(&mut f, "leftfoot_bb_", None).unwrap();
    set_pin(&mut f, "rightfoot_bb_", Some(true)).unwrap();
    drag(&mut f, "hips_bb_", add(hips, [0.0, -25.0, 0.0])).unwrap();
    assert!((at(&f, "hips_bb_")[1] - (hips[1] - 25.0)).abs() < 1e-6);
    assert!(len(sub(at(&f, "leftfoot_bb_"), lf)) < 1e-4 && len(sub(at(&f, "rightfoot_bb_"), rf)) < 1e-4, "the feet stay");
    assert!(len(sub(at(&f, "leftleg_bb_"), knee)) > 5.0, "the knee bends");
    let (k, h, a) = (at(&f, "leftleg_bb_"), at(&f, "leftupleg_bb_"), at(&f, "leftfoot_bb_"));
    assert!(k[2] > h[2].max(a[2]) + 5.0, "the knee bends forwards, not sideways: {k:?}");
    assert!((k[0] - knee[0]).abs() < 3.0, "the knee stays over the foot: {k:?}");
    let toe = |f: &Figure| sub(at(f, "lefttoebase_bb_"), at(f, "leftfoot_bb_"));
    assert!(len(sub(toe(&f), toe(&standing_figure()))) < 1e-6, "the fixed foot stays flat");
    // Pulled up past the legs' length, the fixed feet hold the body back.
    drag(&mut f, "hips_bb_", add(hips, [0.0, 60.0, 0.0])).unwrap();
    assert!(len(sub(at(&f, "leftfoot_bb_"), lf)) < 0.05, "the fixed foot does not lift");
    assert!(at(&f, "hips_bb_")[1] < hips[1] + 5.0, "so the hips cannot rise far");
    // Nothing pinned: the whole body goes along.
    let mut free = standing_figure();
    drag(&mut free, "hips_bb_", add(hips, [10.0, 0.0, 0.0])).unwrap();
    assert!((at(&free, "leftfoot_bb_")[0] - lf[0] - 10.0).abs() < 1e-6);
}

#[test]
fn an_elbow_turns_its_upper_arm_and_a_foot_past_its_reach_takes_the_hips() {
    let mut f = standing_figure();
    let (elbow, shoulder) = (at(&f, "leftforearm_bb_"), at(&f, "leftarm_bb_"));
    let l = len(sub(elbow, shoulder));
    drag(&mut f, "leftforearm_bb_", add(shoulder, [l, 0.0, 0.0])).unwrap();
    assert!(len(sub(at(&f, "leftforearm_bb_"), add(shoulder, [l, 0.0, 0.0]))) < 0.5, "the elbow went there");
    let mut g = standing_figure();
    let (foot, hips) = (at(&g, "leftfoot_bb_"), at(&g, "hips_bb_"));
    drag(&mut g, "leftfoot_bb_", add(foot, [0.0, -30.0, 0.0])).unwrap();
    assert!(at(&g, "hips_bb_")[1] < hips[1] - 20.0, "the hips come down with the foot");
    assert!(len(sub(at(&g, "leftfoot_bb_"), add(foot, [0.0, -30.0, 0.0]))) < 0.5);
}

#[test]
fn bad_drags_are_errors_and_pins_toggle() {
    let mut f = standing_figure();
    assert!(drag(&mut f, "lefthand_bb_", [f64::NAN, 0.0, 0.0]).is_err());
    assert!(drag(&mut f, "tail_bb_", [0.0; 3]).is_err());
    assert!(set_pin(&mut f, "tail_bb_", None).is_err());
    assert!(set_pin(&mut f, "head_bb_", None).unwrap());
    assert!(!set_pin(&mut f, "head_bb_", None).unwrap());
    assert!(f.pins.is_empty());
    // A drag onto the joint's parent, or of the root, does not panic.
    let p = at(&f, "leftarm_bb_");
    drag(&mut f, "leftforearm_bb_", p).unwrap();
    let root = f.root.name.clone();
    drag(&mut f, &root, [1.0, 2.0, 3.0]).unwrap();
}

#[test]
fn flipping_mirrors_the_pose_and_twice_restores_it() {
    let mut f = standing_figure();
    let goal = add(at(&f, "leftarm_bb_"), [10.0, 30.0, 20.0]);
    reach(&mut f, "lefthand_bb_", goal).unwrap();
    set_pin(&mut f, "leftfoot_bb_", Some(true)).unwrap();
    let (left, right) = (at(&f, "lefthand_bb_"), at(&f, "righthand_bb_"));
    let before = f.clone();
    flip(&mut f);
    let mirror = |p: V3| [-p[0], p[1], p[2]];
    assert!(len(sub(at(&f, "righthand_bb_"), mirror(left))) < 0.2, "{:?} {:?}", at(&f, "righthand_bb_"), mirror(left));
    assert!(len(sub(at(&f, "lefthand_bb_"), mirror(right))) < 0.2);
    assert_eq!(f.pins, vec!["rightfoot_bb_".to_string()]);
    flip(&mut f);
    assert!(len(sub(at(&f, "lefthand_bb_"), left)) < 1e-6);
    assert_eq!(f.pins, before.pins);
}

#[test]
fn a_figure_moves_turns_and_stands_on_the_floor() {
    let mut f = standing_figure();
    let rest = standing_figure();
    let head = at(&f, "head_bb_");
    translate(&mut f, [5.0, 30.0, -2.0]).unwrap();
    assert!(len(sub(at(&f, "head_bb_"), add(head, [5.0, 30.0, -2.0]))) < 1e-9);
    assert!(translate(&mut f, [f64::INFINITY, 0.0, 0.0]).is_err());
    ground(&mut f, &rest);
    assert!((at(&f, "head_bb_")[1] - head[1]).abs() < 1e-9, "back on the floor");
    let c = centre(&f);
    turn(&mut f, super::super::math::axis_angle([0.0, 1.0, 0.0], std::f64::consts::PI), c);
    assert!(len(sub(centre(&f), c)) < 1e-9, "turning keeps the hips in place");
    assert!((at(&f, "lefthand_bb_")[0] + (at(&rest, "lefthand_bb_")[0] - at(&rest, "hips_bb_")[0]) - c[0]).abs() < 1e-6, "left is now on the other side");
}

#[test]
fn the_chest_pulled_down_leans_the_trunk_and_then_squats_on_fixed_feet() {
    let mut f = standing_figure();
    f.pins = vec!["leftfoot_bb_".into(), "rightfoot_bb_".into()];
    let (chest, hips, lf, head) = (at(&f, "spine1_bb_"), at(&f, "hips_bb_"), at(&f, "leftfoot_bb_"), at(&f, "head_bb_"));
    // In steps, as a drag arrives.
    for k in 1..=10 {
        drag(&mut f, "spine1_bb_", add(chest, [0.0, -4.0 * f64::from(k), 3.0 * f64::from(k)])).unwrap();
    }
    let (chest2, hips2, head2) = (at(&f, "spine1_bb_"), at(&f, "hips_bb_"), at(&f, "head_bb_"));
    assert!(len(sub(chest2, add(chest, [0.0, -40.0, 30.0]))) < 1.0, "the chest follows the pull: {chest2:?}");
    assert!(len(sub(at(&f, "leftfoot_bb_"), lf)) < 0.1, "the feet stay");
    assert!(hips2[1] < hips[1] - 15.0, "the hips come down (the knees bend): {hips2:?}");
    assert!(head2[1] > chest2[1], "the trunk leans, it does not fold over: head {head2:?} chest {chest2:?}");
    assert!(head[1] - head2[1] > 20.0);
    // No trunk joint is turned past its limit.
    for n in ["spine_bb_", "spine1_bb_", "spine2_bb_", "neck_bb_"] {
        if let Some(j) = f.root.find(n) {
            let angle = 2.0 * j.rotation[0].abs().min(1.0).acos().to_degrees();
            assert!(angle <= 35.5, "{n} turned {angle}°");
        }
    }
}

#[test]
fn an_elbow_and_a_knee_do_not_bend_backwards_and_joints_stop_at_their_limits() {
    use crate::figure3d::math::axis_angle;
    let turned = |f: &Figure, n: &str| 2.0 * f.root.find(n).unwrap().rotation[0].abs().min(1.0).acos().to_degrees();
    // A knee turned so the shin swings forwards is put back; backwards it bends.
    for (joint, wrong) in [("leftleg_bb_", -1.0), ("rightforearm_bb_", 1.0)] {
        let mut f = standing_figure();
        let before = f.clone();
        rotate_joint(&mut f, joint, axis_angle([1.0, 0.0, 0.0], wrong * 0.6)).unwrap();
        keep_limits(&mut f, &before);
        assert!(turned(&f, joint) < 1e-6, "{joint} bent the wrong way: {}", turned(&f, joint));
        rotate_joint(&mut f, joint, axis_angle([1.0, 0.0, 0.0], -wrong * 0.6)).unwrap();
        keep_limits(&mut f, &before);
        assert!((turned(&f, joint) - 0.6f64.to_degrees()).abs() < 1e-6);
    }
    // A wrist stops at its limit, however far it is turned.
    let mut f = standing_figure();
    let before = f.clone();
    rotate_joint(&mut f, "lefthand_bb_", axis_angle([0.0, 0.0, 1.0], 2.5)).unwrap();
    keep_limits(&mut f, &before);
    assert!((turned(&f, "lefthand_bb_") - 85.0).abs() < 1e-6, "{}", turned(&f, "lefthand_bb_"));
    // A pose that came in past a limit keeps it, and may come back.
    let mut far = standing_figure();
    rotate_joint(&mut far, "lefthand_bb_", axis_angle([0.0, 0.0, 1.0], 2.5)).unwrap();
    let before = far.clone();
    rotate_joint(&mut far, "lefthand_bb_", axis_angle([0.0, 0.0, 1.0], -0.2)).unwrap();
    keep_limits(&mut far, &before);
    assert!((turned(&far, "lefthand_bb_") - 2.3f64.to_degrees()).abs() < 1e-6);
}

#[test]
fn held_hands_and_feet_stay_while_they_reach_and_never_hold_the_body_back() {
    let rest = standing_figure();
    let held: Vec<String> = ["leftfoot_bb_", "rightfoot_bb_", "lefthand_bb_", "righthand_bb_"].iter().map(|s| s.to_string()).collect();
    let hips = at(&rest, "hips_bb_");
    // Down: the hips go where they are pulled, the hands and feet stay, and nothing is pinned after.
    let mut f = standing_figure();
    drag_holding(&mut f, "hips_bb_", add(hips, [0.0, -20.0, 0.0]), &held).unwrap();
    assert!((at(&f, "hips_bb_")[1] - (hips[1] - 20.0)).abs() < 1e-6);
    for n in &held {
        assert!(len(sub(at(&f, n), at(&rest, n))) < 0.5, "{n} stays");
    }
    assert!(f.pins.is_empty());
    // Up past the legs' reach: the hips still go all the way (a pin would stop them).
    let mut up = standing_figure();
    drag_holding(&mut up, "hips_bb_", add(hips, [0.0, 30.0, 0.0]), &held).unwrap();
    assert!((at(&up, "hips_bb_")[1] - (hips[1] + 30.0)).abs() < 1e-6, "{:?}", at(&up, "hips_bb_"));
    assert!(at(&up, "leftfoot_bb_")[1] > at(&rest, "leftfoot_bb_")[1] + 5.0, "the feet leave the floor");
    // A held name that is no joint, or the pulled joint itself, is nothing to hold.
    let mut odd = standing_figure();
    drag_holding(&mut odd, "hips_bb_", add(hips, [5.0, 0.0, 0.0]), &["nope".to_string(), "hips_bb_".to_string()]).unwrap();
    assert!((at(&odd, "hips_bb_")[0] - (hips[0] + 5.0)).abs() < 1e-6);
}
