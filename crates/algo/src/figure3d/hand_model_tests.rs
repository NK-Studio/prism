use super::*;
use crate::figure3d::math::cross;
use crate::figure3d::mesh::skin;

const SIDES: [Side; 2] = [Side::Left, Side::Right];

fn joint_at(f: &Figure, name: &str) -> V3 {
    pose(f).into_iter().find(|p| p.name == name).unwrap().pos
}

#[test]
fn a_hand_is_told_apart_from_a_figure() {
    for side in SIDES {
        let f = relaxed(side).unwrap();
        f.validate().unwrap();
        assert_eq!(side_of(&f), Some(side));
        assert_eq!(f.root.walk().len(), 2 + 1 + 20, "root, stump, hand and five fingers of four");
    }
    assert_eq!(side_of(&standing_figure()), None);
    assert_eq!(side_of(&Figure::default()), None);
}

/// Every edge of the surface is shared by two triangles that run along it opposite ways: the cut
/// is closed, and the cap faces outwards like the skin does.
#[test]
fn the_cut_hand_is_a_closed_surface() {
    for side in SIDES {
        let m = model(side).unwrap();
        // The cap's corners double the rim's: match them by place.
        let key = |i: u32| m.positions[i as usize].map(|v| (v * 1e4).round() as i64);
        let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
        let mut volume = 0.0;
        for t in &m.triangles {
            let [a, b, c] = t.map(|i| m.positions[i as usize]);
            volume += dot(a, cross(b, c)) / 6.0;
            for (i, j) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (a, b) = (key(i), key(j));
                if a != b {
                    *edges.entry((a, b)).or_default() += 1;
                    *edges.entry((b, a)).or_default() -= 1;
                }
            }
        }
        assert_eq!(edges.values().filter(|n| **n != 0).count(), 0, "{side:?}: open edges");
        assert!((250.0..900.0).contains(&volume), "{side:?}: a hand and a stump hold {volume} cm³");
    }
}

/// It stands on its cut, fingers up, showing its back; the thumbs of the two hands point at each
/// other's side (a left hand's to the right of the picture).
#[test]
fn a_hand_stands_upright_with_its_back_to_the_viewer() {
    for (side, x) in [(Side::Left, 1.0), (Side::Right, -1.0)] {
        let f = relaxed(side).unwrap();
        let m = model(side).unwrap();
        let (pos, _) = skin(&m, &f);
        let (lo, hi) = pos.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
        assert!(lo.abs() < 1.5 && (20.0..30.0).contains(&hi), "{side:?}: {lo} to {hi}");
        let name = |n: &str| format!("{}hand{n}_bb_", side.prefix());
        let across = sub(joint_at(&f, &name("thumb3")), joint_at(&f, &name("pinky1")));
        assert!(across[0] * x > 4.0, "{side:?}: thumb {across:?}");
        let front = facing(&f).unwrap();
        assert!(front[2] > 0.99, "{side:?}: {front:?}");
        // Fingers curl towards the palm, away from the viewer.
        assert!(joint_at(&f, &name("middle4"))[2] < joint_at(&f, &name("middle1"))[2] - 0.5);
    }
}

/// The hand model bends as the same hand does on the whole body.
#[test]
fn a_pose_looks_the_same_on_a_hand_and_on_a_figure() {
    let fist = HandSetup { weights: [0.0, 0.0, 1.0], closed: Closed::Fist, locked: [false; 5] };
    for side in SIDES {
        let (mut hand, mut whole) = (relaxed(side).unwrap(), standing_figure());
        set_hand(&mut hand, side, &fist).unwrap();
        set_hand(&mut whole, side, &fist).unwrap();
        hand.root.rotation = IDENTITY;
        let (h, _) = skin(&model(side).unwrap(), &hand);
        let (w, _) = skin(&body::builtin().unwrap(), &whole);
        let shift = sub(joint_at(&whole, &format!("{}hand_bb_", side.prefix())), joint_at(&hand, &format!("{}hand_bb_", side.prefix())));
        // Beyond the wrist every vertex of the hand lies on one of the body's.
        let wrist = joint_at(&hand, &format!("{}hand_bb_", side.prefix()));
        for p in h.iter().filter(|p| p[1] < wrist[1] - 1.0).step_by(7) {
            let q = add(*p, shift);
            let near = w.iter().map(|v| len(sub(*v, q))).fold(f64::INFINITY, f64::min);
            assert!(near < 1e-3, "{side:?}: {p:?} is {near} off the body");
        }
    }
}

#[test]
fn mirroring_gives_the_other_hand_and_back() {
    let f = relaxed(Side::Left).unwrap();
    let other = mirrored(&f).unwrap();
    assert_eq!(side_of(&other), Some(Side::Right));
    assert!(body::on_skeleton(&other, &model(Side::Right).unwrap().rest), "on the right hand's own bones");
    let (a, b) = (joint_at(&f, "lefthandthumb4_bb_"), joint_at(&other, "righthandthumb4_bb_"));
    assert!(len(sub([-a[0], a[1], a[2]], b)) < 1e-9, "{a:?} {b:?}");
    let back = mirrored(&other).unwrap();
    assert!(len(sub(joint_at(&back, "lefthandthumb4_bb_"), a)) < 1e-9);
    assert!(mirrored(&standing_figure()).is_none());
}
