use super::*;
use crate::figure3d::body::relaxed_figure;
use crate::figure3d::{frame, ik, joint_points, orbit};

fn scene() -> FigureScene {
    let mut s = FigureScene { figures: vec![relaxed_figure()], ..Default::default() };
    frame(&mut s, &[None], [400.0, 500.0], 800.0, true).unwrap();
    s
}

fn at(s: &FigureScene, name: &str) -> [f64; 2] {
    joint_points(s).into_iter().find(|j| j.name == name).unwrap().doc
}

fn between(s: &FigureScene, a: &str, b: &str) -> [f64; 2] {
    let (a, b) = (at(s, a), at(s, b));
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

#[test]
fn the_skin_under_a_point_names_the_joint_it_follows() {
    let s = scene();
    let hit = surface_at(&s, &[None], between(&s, "leftforearm_bb_", "lefthand_bb_")).unwrap();
    assert_eq!((hit.figure, hit.joint.as_str()), (0, "leftforearm_bb_"));
    assert!(hit.depth > 0.0);
    assert_eq!(surface_at(&s, &[None], between(&s, "rightupleg_bb_", "rightleg_bb_")).unwrap().joint, "rightupleg_bb_");
    // Beside the figure, and at no point at all: nothing.
    assert_eq!(surface_at(&s, &[None], [5.0, 500.0]), None);
    assert_eq!(surface_at(&s, &[None], [f64::NAN, 0.0]), None);
    assert_eq!(surface_at(&FigureScene::default(), &[], [0.0, 0.0]), None);
}

#[test]
fn an_arm_in_front_of_the_body_is_what_is_grabbed() {
    let mut s = scene();
    let hips = ik::centre(&s.figures[0]);
    ik::reach(&mut s.figures[0], "lefthand_bb_", [hips[0], hips[1] + 12.0, hips[2] + 30.0]).unwrap();
    let hit = surface_at(&s, &[None], between(&s, "leftforearm_bb_", "lefthand_bb_")).unwrap();
    assert!(hit.joint.starts_with("left") && hit.joint.contains("arm"), "{hit:?}");
}

#[test]
fn a_part_shows_where_nothing_is_in_front_of_it() {
    let s = scene();
    let forearm = ["leftforearm_bb_".to_string()];
    let front = showing(&s, &[None], 0, &forearm);
    assert!(front.len() > 20, "{}", front.len());
    let (elbow, wrist) = (at(&s, "leftforearm_bb_"), at(&s, "lefthand_bb_"));
    let (lo, hi) = (elbow[1].min(wrist[1]) - 40.0, elbow[1].max(wrist[1]) + 40.0);
    assert!(front.iter().flatten().all(|p| p[1] > lo && p[1] < hi), "the forearm's skin lies along the forearm");
    // From one side the body hides the arm, from the other it does not.
    let seen = |yaw: f64| {
        let mut side = s.clone();
        orbit(&mut side, yaw, 0.0);
        showing(&side, &[None], 0, &forearm).len()
    };
    let (a, b) = (seen(90.0), seen(-90.0));
    assert!(a.min(b) * 3 < a.max(b), "{a} {b}");
    assert!(showing(&s, &[None], 0, &["tail_bb_".to_string()]).is_empty());
    assert!(showing(&s, &[None], 7, &forearm).is_empty());
}
