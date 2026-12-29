use super::*;
use crate::figure3d::math::axis_angle;
use crate::figure3d::mesh::skin;

#[test]
fn the_builtin_body_is_a_valid_model() {
    let body = builtin().expect("the built-in body reads");
    let n = body.positions.len();
    assert!((5_000..40_000).contains(&n), "{n} vertices");
    assert!(body.matte);
    let standing = standing_figure();
    for j in &body.joints {
        assert!(standing.root.find(j).is_some(), "{j}");
    }
    for p in &body.positions {
        assert!(p[0].abs() < 60.0 && (-0.01..175.0).contains(&p[1]) && p[2].abs() < 30.0, "{p:?}");
    }
    let lowest = body.positions.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    assert!(lowest.abs() < 0.01, "the soles stand on the floor: {lowest}");
}

#[test]
fn the_body_stands_on_the_standing_figure() {
    let body = builtin().unwrap();
    let posed = pose(&standing_figure());
    let at = |n: &str| posed.iter().find(|p| p.name == n).unwrap().pos;
    for name in ["leftforearm_bb_", "rightleg_bb_", "head_bb_", "lefthandindex2_bb_"] {
        let j = at(name);
        let nearest = body.positions.iter().map(|p| len(sub(*p, j))).fold(f64::INFINITY, f64::min);
        assert!(nearest < 9.0, "{name}: the skin is {nearest} cm away");
    }
    // What mostly follows the head is the head: above the collar.
    let head = body.joints.iter().position(|j| j == "head_bb_").unwrap();
    for (p, inf) in body.positions.iter().zip(&body.influences) {
        if inf.iter().any(|(j, w)| usize::from(*j) == head && *w > 0.9) {
            assert!(p[1] > 140.0, "{p:?}");
        }
    }
    // At rest the skin is the mesh as stored.
    let (skinned, _) = skin(&body, &standing_figure());
    for (a, b) in skinned.iter().zip(&body.positions) {
        assert!(len(sub(*a, *b)) < 1e-6);
    }
}

#[test]
fn a_damaged_body_is_an_error_not_a_panic() {
    for n in [0, 1, 7, 20, 21, BYTES.len() / 2, BYTES.len() - 1] {
        assert!(parse(&BYTES[..n]).is_err(), "cut at {n}");
    }
    for field in 0..4 {
        let mut b = BYTES.to_vec();
        b[4 + field * 4..8 + field * 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse(&b).is_err(), "count field {field}");
    }
    let mut b = BYTES.to_vec();
    b.push(0);
    assert!(parse(&b).is_err(), "trailing bytes");
    // A triangle pointing past the last vertex.
    let mut b = BYTES.to_vec();
    let last = b.len() - 2;
    b[last..].copy_from_slice(&u16::MAX.to_le_bytes());
    assert!(parse(&b).is_err());
}

#[test]
fn a_figure_on_the_standing_skeleton_drives_the_body_itself() {
    let body = builtin().unwrap();
    let mut f = standing_figure();
    f.root.find_mut("leftforearm_bb_").unwrap().rotation = axis_angle([1.0, 0.0, 0.0], -1.2);
    f.root.find_mut("hips_bb_").unwrap().offset = [5.0, 60.0, 0.0];
    assert_eq!(driver(&f, &body), f);
}

/// A figure saved before the body existed: Prism's frames, other bone lengths.
fn older_figure() -> Figure {
    let mut f = standing_figure();
    for name in ["leftleg_bb_", "rightleg_bb_", "leftforearm_bb_", "lefthandindex1_bb_"] {
        let j = f.root.find_mut(name).unwrap();
        j.offset = scale(j.offset, 0.8);
    }
    f
}

#[test]
fn a_figure_on_another_skeleton_is_carried_onto_the_bodys() {
    let body = builtin().unwrap();
    let mut f = older_figure();
    let bend = axis_angle([1.0, 0.0, 0.0], -1.0);
    f.root.find_mut("leftforearm_bb_").unwrap().rotation = bend;
    f.root.offset = [30.0, 0.0, -10.0];
    let d = driver(&f, &body);
    assert!(on_skeleton(&d, &body.rest), "the body keeps its own bone lengths");
    assert_eq!(d.root.find("leftforearm_bb_").unwrap().rotation, bend, "the pose carries over");
    assert_eq!(d.root.offset, [30.0, 0.0, -10.0], "and where the figure stands");
    // Shorter legs: the hips sit lower on the source, and as much higher again on the body.
    let (src_hips, hips) = (f.root.find("hips_bb_").unwrap().offset[1], d.root.find("hips_bb_").unwrap().offset[1]);
    assert!(hips > src_hips && hips < standing_figure().root.find("hips_bb_").unwrap().offset[1] + 20.0, "{src_hips} -> {hips}");
    let (skinned, _) = skin(&body, &d);
    assert!(skinned.iter().flatten().all(|v| v.is_finite()));
}

#[test]
fn a_figure_missing_joints_still_drives_the_body() {
    let body = builtin().unwrap();
    let mut f = standing_figure();
    f.root.find_mut("lefthand_bb_").unwrap().children.clear();
    f.root.find_mut("rightfoot_bb_").unwrap().children.clear();
    let d = driver(&f, &body);
    assert!(on_skeleton(&d, &body.rest));
    let (skinned, _) = skin(&body, &d);
    assert!(skinned.iter().flatten().all(|v| v.is_finite()));
    // Nothing at all to go by: the body at rest.
    let empty = Figure::default();
    assert!(on_skeleton(&driver(&empty, &body), &body.rest));
}

#[test]
fn the_figure_first_stands_with_its_hands_at_ease() {
    let (bind, eased) = (standing_figure(), relaxed_figure());
    // Same skeleton, so it drives the body itself; only the fingers have turned.
    assert!(on_skeleton(&eased, &bind.root));
    let turned = |name: &str| eased.root.find(name).map(|j| j.rotation) != bind.root.find(name).map(|j| j.rotation);
    assert!(turned("lefthandindex1_bb_") && turned("righthandpinky2_bb_"));
    assert!(!turned("leftforearm_bb_") && !turned("hips_bb_"));
}

#[test]
fn the_body_shape_scales_the_skin_with_the_skeleton() {
    let body = builtin().expect("the built-in body");
    let extent = |f: &Figure| {
        let (lo, hi) = crate::figure3d::mesh::posed_bounds(&body, f).unwrap();
        [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
    };
    let plain = standing_figure();
    let e = extent(&plain);
    let mut tall = plain.clone();
    tall.shape.height = 1.25;
    let t = extent(&tall);
    assert!((t[1] / e[1] - 1.25).abs() < 0.01 && (t[2] / e[2] - 1.25).abs() < 0.01, "{e:?} {t:?}");
    let mut slim = plain.clone();
    slim.shape.build = 0.7;
    let n = extent(&slim);
    assert!((n[1] / e[1] - 1.0).abs() < 0.01, "as tall: {e:?} {n:?}");
    assert!(n[2] / e[2] < 0.9, "but thinner front to back: {e:?} {n:?}");
    let mut big = plain.clone();
    big.shape.head = 1.5;
    let (_, hi) = crate::figure3d::mesh::posed_bounds(&body, &big).unwrap();
    let (_, hi0) = crate::figure3d::mesh::posed_bounds(&body, &plain).unwrap();
    assert!(hi[1] > hi0[1] + 5.0, "a bigger head stands higher: {} {}", hi0[1], hi[1]);
    // A shape that is not a number is the plain body.
    let mut odd = plain.clone();
    odd.shape.height = f64::NAN;
    assert_eq!(extent(&odd), e);
}
