use super::*;
use crate::figure3d::math::{add, axis_angle, between, cross, dot, normalize_or, qmul};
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

/// The light follows the posed surface. At rest the skin between thumb and palm lies folded
/// (every digit straight along the hand), and normals carried over from there turned the web of an
/// opened thumb away from the light: it showed as a dark dent.
#[test]
fn an_opened_hands_normals_face_out_of_its_skin() {
    let body = builtin().unwrap();
    for (what, wide) in [("at ease", 0.0), ("thumb out", 35.0f64)] {
        let mut f = relaxed_figure();
        for side in ["left", "right"] {
            let thumb = f.root.find_mut(&format!("{side}handthumb1_bb_")).unwrap();
            thumb.rotation = qmul(axis_angle([1.0, 0.0, 0.0], -wide.to_radians()), thumb.rotation);
        }
        let (at, normals) = skin(&body, &f);
        let thumbs: Vec<bool> = body.joints.iter().map(|n| n.contains("handthumb")).collect();
        let (mut seen, mut away) = (0, 0);
        for t in &body.triangles {
            let [a, b, c] = t.map(|i| i as usize);
            if !t.iter().any(|i| body.influences[*i as usize].iter().any(|(j, w)| thumbs[usize::from(*j)] && *w > 0.05)) {
                continue;
            }
            let face = cross(sub(at[b], at[a]), sub(at[c], at[a]));
            if len(face) < 1e-3 {
                continue;
            }
            seen += 1;
            let light = add(add(normals[a], normals[b]), normals[c]);
            if dot(face, light) <= 0.0 {
                away += 1;
            }
        }
        // A few triangles at ease lie in a real fold (14 before, 30 with the thumb out).
        assert!(seen > 400 && away <= 4, "{what}: {away} of {seen} thumb triangles are lit from behind");
    }
}

/// From the wrist to the thumb's second joint an open hand's outline runs straight or a little
/// full, as on a drawing figure. Skinning leaves the skin behind the thumb's first joint where it
/// rests, which made a hollow there (1.3 cm short of the line) until the body was filled out.
#[test]
fn the_hand_widens_straight_from_the_wrist_to_the_thumb() {
    let body = builtin().unwrap();
    for side in ["left", "right"] {
        let mut f = standing_figure();
        let rest = pose(&f);
        let at = |list: &[crate::figure3d::skeleton::Posed], n: &str| list.iter().find(|p| p.name == format!("{side}hand{n}_bb_")).unwrap().pos;
        let hand = at(&rest, "");
        let along = normalize_or(sub(at(&rest, "middle1"), hand), [0.0; 3]);
        let knuckles = sub(at(&rest, "pinky1"), at(&rest, "index1"));
        // Towards the thumb's side, and out of the palm.
        let out = normalize_or(sub(scale(along, dot(knuckles, along)), knuckles), [0.0; 3]);
        let palm = cross(along, out);
        let palm = if dot(sub(at(&rest, "thumb1"), hand), palm) < 0.0 { scale(palm, -1.0) } else { palm };
        // The thumb out as an open hand holds it: 31° from the index, 19° towards the palm.
        let (spread, curl) = (31.0f64.to_radians(), 19.0f64.to_radians());
        let aim = add(add(scale(along, curl.cos() * spread.cos()), scale(out, curl.cos() * spread.sin())), scale(palm, curl.sin()));
        let bone = normalize_or(sub(at(&rest, "thumb2"), at(&rest, "thumb1")), [0.0; 3]);
        f.root.find_mut(&format!("{side}handthumb1_bb_")).unwrap().rotation = between(bone, aim);
        let knuckle = dot(sub(at(&pose(&f), "thumb2"), hand), along);
        let (skinned, _) = skin(&body, &f);
        let flat: Vec<(f64, f64)> = skinned.iter().map(|p| (dot(sub(*p, hand), along), dot(sub(*p, hand), out))).collect();
        // The hand and the forearm's end, not the thigh beside them.
        let arm: Vec<bool> = body.joints.iter().map(|n| n.starts_with(&format!("{side}hand")) || n.starts_with(&format!("{side}forearm"))).collect();
        let near: Vec<bool> = body.influences.iter().map(|inf| inf.iter().filter(|(_, w)| *w > 0.0).all(|(j, _)| arm[usize::from(*j)])).collect();
        // How far the skin reaches towards the thumb's side at `x` along the hand.
        let reach = |x: f64| {
            let mut far = f64::NEG_INFINITY;
            for t in body.triangles.iter().filter(|t| t.iter().all(|i| near[*i as usize])) {
                for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                    let (a, b) = (flat[t[i] as usize], flat[t[j] as usize]);
                    if (a.0 - x) * (b.0 - x) < 0.0 {
                        far = far.max(a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0));
                    }
                }
            }
            far
        };
        let (from, to) = (-0.5, knuckle);
        let (a, b) = (reach(from), reach(to));
        assert!(b > a + 1.0, "{side}: the thumb is not out ({a} to {b})");
        for k in 1..10 {
            let t = f64::from(k) / 10.0;
            let short = a + (b - a) * t - reach(from + (to - from) * t);
            assert!(short < 0.2, "{side}: {t} of the way the outline is {short} cm inside the line");
        }
    }
}
