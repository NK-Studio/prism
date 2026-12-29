use super::*;
use crate::figure3d::math::{add, qconj, rotate};
use crate::figure3d::skeleton::pose;
use prism_doc::figure::standing_figure;

fn setup(weights: [f64; 3], closed: Closed) -> HandSetup {
    HandSetup { weights, closed, locked: [false; 5] }
}

fn at(f: &Figure, name: &str) -> V3 {
    pose(f).into_iter().find(|p| p.name == name).unwrap().pos
}

/// A joint's position in its hand's frame.
fn in_hand(f: &Figure, side: Side, name: &str) -> V3 {
    let posed = pose(f);
    let hand = posed.iter().find(|p| p.name == format!("{}hand_bb_", side.prefix())).unwrap();
    let j = posed.iter().find(|p| p.name == name).unwrap();
    rotate(qconj(hand.rot), sub(j.pos, hand.pos))
}

/// How far `digit`'s tip has come towards the palm, and how far it still points along the hand.
fn closing(f: &Figure, side: Side, digit: &str) -> (f64, f64) {
    let p = palm(&f.root, side).unwrap();
    let knuckle = in_hand(f, side, &format!("{}hand{digit}1_bb_", side.prefix()));
    let tip = in_hand(f, side, &format!("{}hand{digit}4_bb_", side.prefix()));
    let along =
        normalize_or(f.root.find(&format!("{}hand_bb_", side.prefix())).unwrap().children.iter().find(|c| c.name.contains("middle")).unwrap().offset, [0.0; 3]);
    let d = sub(tip, knuckle);
    (dot(d, p.normal), dot(normalize_or(d, [0.0; 3]), along))
}

#[test]
fn the_palm_faces_the_thumb_side() {
    let f = standing_figure();
    for side in [Side::Left, Side::Right] {
        let p = palm(&f.root, side).unwrap();
        let thumb = f.root.find(&format!("{}handthumb1_bb_", side.prefix())).unwrap().offset;
        assert!(dot(thumb, p.normal) > 0.0, "{side:?}");
        assert!((len(p.normal) - 1.0).abs() < 1e-9 && dot(p.normal, p.across).abs() < 1e-9);
    }
}

#[test]
fn a_fist_closes_every_finger_towards_the_palm() {
    let mut f = standing_figure();
    for side in [Side::Left, Side::Right] {
        set_hand(&mut f, side, &setup([0.0, 0.0, 1.0], Closed::Fist)).unwrap();
        for digit in ["index", "middle", "ring", "pinky"] {
            let (towards_palm, along) = closing(&f, side, digit);
            assert!(towards_palm > 1.0, "{side:?} {digit}: the tip comes over the palm ({towards_palm})");
            assert!(along < 0.0, "{side:?} {digit}: the tip curls back past the knuckle ({along})");
        }
    }
    // Flat: straight out along the hand.
    set_hand(&mut f, Side::Left, &setup([1.0, 0.0, 0.0], Closed::Fist)).unwrap();
    for digit in ["index", "middle", "ring", "pinky"] {
        let (towards_palm, along) = closing(&f, Side::Left, digit);
        assert!(along > 0.95 && towards_palm.abs() < 1.5, "{digit}: {along} {towards_palm}");
    }
}

#[test]
fn spreading_fans_the_fingers_out() {
    let fan = |w: [f64; 3]| {
        let mut f = standing_figure();
        set_hand(&mut f, Side::Left, &setup(w, Closed::Fist)).unwrap();
        let tip = |d: &str| in_hand(&f, Side::Left, &format!("lefthand{d}4_bb_"));
        len(sub(tip("index"), tip("pinky")))
    };
    let (flat, spread) = (fan([1.0, 0.0, 0.0]), fan([0.0, 1.0, 0.0]));
    assert!(spread > flat * 1.3, "spread {spread} vs flat {flat}");
    // Halfway lies between.
    let half = fan([0.5, 0.5, 0.0]);
    assert!(flat < half && half < spread);
}

#[test]
fn both_hands_mirror_each_other() {
    let mut f = standing_figure();
    for closed in Closed::ALL {
        for side in [Side::Left, Side::Right] {
            set_hand(&mut f, side, &setup([0.2, 0.3, 0.5], closed)).unwrap();
        }
        for digit in DIGITS {
            for k in 1..=4 {
                let (l, r) = (at(&f, &format!("lefthand{digit}{k}_bb_")), at(&f, &format!("righthand{digit}{k}_bb_")));
                assert!((l[0] + r[0]).abs() < 1e-6 && (l[1] - r[1]).abs() < 1e-6 && (l[2] - r[2]).abs() < 1e-6, "{closed:?} {digit}{k}: {l:?} vs {r:?}");
            }
        }
    }
}

#[test]
fn locked_fingers_keep_their_pose() {
    let mut f = standing_figure();
    set_hand(&mut f, Side::Left, &setup([0.0, 0.0, 1.0], Closed::Tube)).unwrap();
    let before: Vec<Q> = (1..=3).map(|k| f.root.find(&format!("lefthandthumb{k}_bb_")).unwrap().rotation).collect();
    let index_before = f.root.find("lefthandindex2_bb_").unwrap().rotation;
    let mut s = setup([0.0, 1.0, 0.0], Closed::Fist);
    s.locked[0] = true;
    set_hand(&mut f, Side::Left, &s).unwrap();
    let after: Vec<Q> = (1..=3).map(|k| f.root.find(&format!("lefthandthumb{k}_bb_")).unwrap().rotation).collect();
    assert_eq!(before, after, "the thumb is locked");
    assert_ne!(f.root.find("lefthandindex2_bb_").unwrap().rotation, index_before, "the index is not");
    // The other hand is untouched.
    assert_eq!(f.root.find("righthandindex2_bb_").unwrap().rotation, [1.0, 0.0, 0.0, 0.0]);
}

/// A CLIP STUDIO-style left hand (synthetic numbers): fingers along local +X, the knuckle line
/// along Z, the thumb's base on −Y. Its own hand setup poses curl the fingers about local −Z.
#[test]
fn csp_style_fingers_curl_about_negative_z() {
    let j = |name: &str, offset: V3, children: Vec<Joint>| Joint { name: name.into(), rotation: [1.0, 0.0, 0.0, 0.0], offset, children };
    let finger = |d: &str, base: V3| {
        j(
            &format!("lefthand{d}1_bb_"),
            base,
            vec![j(
                &format!("lefthand{d}2_bb_"),
                [3.5, 0.0, 0.0],
                vec![j(&format!("lefthand{d}3_bb_"), [2.2, 0.0, 0.0], vec![j(&format!("lefthand{d}4_bb_"), [2.0, 0.0, 0.0], vec![])])],
            )],
        )
    };
    let hand = j(
        "lefthand_bb_",
        [0.0, 0.0, 0.0],
        vec![
            finger("thumb", [1.3, -1.1, 1.9]),
            finger("index", [6.6, 0.0, 1.5]),
            finger("middle", [6.6, 0.0, 0.0]),
            finger("ring", [6.3, 0.0, -1.5]),
            finger("pinky", [5.8, -0.4, -2.8]),
        ],
    );
    let mut f = Figure { root: hand, ..Default::default() };
    set_hand(&mut f, Side::Left, &setup([0.0, 0.0, 1.0], Closed::Fist)).unwrap();
    let q = f.root.find("lefthandmiddle2_bb_").unwrap().rotation;
    let axis = normalize_or([q[1], q[2], q[3]], [0.0; 3]);
    assert!(axis[2] < -0.99, "about −Z: {axis:?}");
    assert!(q[0] < 0.75, "bent well over 80°: {q:?}");
    // The tips come round to the palm side (−Y).
    let tip = at(&f, "lefthandmiddle4_bb_");
    let knuckle = at(&f, "lefthandmiddle1_bb_");
    let d = sub(tip, knuckle);
    assert!(d[1] < -1.0 && d[0] < 0.0, "curled back under the knuckle: {d:?}");
}

#[test]
fn bad_setups_are_errors() {
    let mut f = standing_figure();
    for w in [[0.0, 0.0, 0.0], [-1.0, 1.0, 0.0], [f64::NAN, 1.0, 0.0], [f64::INFINITY, 0.0, 0.0]] {
        assert!(set_hand(&mut f, Side::Left, &setup(w, Closed::Fist)).is_err(), "{w:?}");
    }
    let mut empty = Figure::default();
    assert!(set_hand(&mut empty, Side::Right, &setup([1.0, 0.0, 0.0], Closed::Fist)).is_err());
    assert_eq!(Closed::from_id("CATPAW"), Some(Closed::CatPaw));
    assert_eq!(Closed::from_id("paw"), None);
    assert!(tip_direction(&f, Side::Left, "index").is_some());
}

/// A copy of one hand of `f` as a hand pose source.
fn hand_of(f: &Figure, side: Side) -> Joint {
    f.root.find(&format!("{}hand_bb_", side.prefix())).unwrap().clone()
}

#[test]
fn a_hand_pose_carries_onto_the_same_hand_unchanged() {
    let mut posed = standing_figure();
    set_hand(&mut posed, Side::Left, &setup([0.1, 0.3, 0.6], Closed::Tube)).unwrap();
    let mut f = standing_figure();
    apply_hand_pose(&mut f, Side::Left, &hand_of(&posed, Side::Left), Side::Left, [false; 5]).unwrap();
    for d in DIGITS {
        for k in 1..=3 {
            let n = format!("lefthand{d}{k}_bb_");
            let (a, b) = (posed.root.find(&n).unwrap().rotation, f.root.find(&n).unwrap().rotation);
            assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9), "{n}: {a:?} vs {b:?}");
        }
    }
}

#[test]
fn a_left_hand_pose_mirrors_onto_the_right_hand() {
    let mut posed = standing_figure();
    set_hand(&mut posed, Side::Left, &setup([0.0, 0.2, 0.8], Closed::CatPaw)).unwrap();
    let mut f = standing_figure();
    apply_hand_pose(&mut f, Side::Right, &hand_of(&posed, Side::Left), Side::Left, [false; 5]).unwrap();
    for d in DIGITS {
        for k in 1..=4 {
            let (l, r) = (at(&posed, &format!("lefthand{d}{k}_bb_")), at(&f, &format!("righthand{d}{k}_bb_")));
            assert!((l[0] + r[0]).abs() < 1e-6 && (l[1] - r[1]).abs() < 1e-6 && (l[2] - r[2]).abs() < 1e-6, "{d}{k}: {l:?} vs {r:?}");
        }
    }
}

/// A CLIP STUDIO-style left hand pose (fingers along local +X, the thumb's base on −Y, curled
/// about −Z as its own hand poses are; synthetic numbers) closes Prism's hands, whose fingers lie
/// along −Y: left and right alike.
#[test]
fn a_csp_hand_pose_closes_prisms_hands() {
    let curl = |deg: f64| axis_angle([0.0, 0.0, -1.0], deg.to_radians());
    let j = |name: &str, offset: V3, rotation: Q, children: Vec<Joint>| Joint { name: name.into(), rotation, offset, children };
    let finger = |d: &str, base: V3| {
        j(
            &format!("lefthand{d}1_bb_"),
            base,
            curl(85.0),
            vec![j(
                &format!("lefthand{d}2_bb_"),
                [3.5, 0.0, 0.0],
                curl(100.0),
                vec![j(
                    &format!("lefthand{d}3_bb_"),
                    [2.2, 0.0, 0.0],
                    curl(60.0),
                    vec![j(&format!("lefthand{d}4_bb_"), [2.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], vec![])],
                )],
            )],
        )
    };
    let source = j(
        "lefthand_bb_",
        [0.0; 3],
        [1.0, 0.0, 0.0, 0.0],
        vec![
            finger("thumb", [1.3, -1.1, 1.9]),
            finger("index", [6.6, 0.0, 1.5]),
            finger("middle", [6.6, 0.0, 0.0]),
            finger("ring", [6.3, 0.0, -1.5]),
            finger("pinky", [5.8, -0.4, -2.8]),
        ],
    );
    let mut f = standing_figure();
    for side in [Side::Left, Side::Right] {
        apply_hand_pose(&mut f, side, &source, Side::Left, [false; 5]).unwrap();
        for digit in ["index", "middle", "ring", "pinky"] {
            let (towards_palm, along) = closing(&f, side, digit);
            assert!(towards_palm > 1.0 && along < 0.0, "{side:?} {digit}: {towards_palm} {along}");
        }
    }
    for d in DIGITS {
        for k in 1..=4 {
            let (l, r) = (at(&f, &format!("lefthand{d}{k}_bb_")), at(&f, &format!("righthand{d}{k}_bb_")));
            assert!((l[0] + r[0]).abs() < 1e-6 && (l[1] - r[1]).abs() < 1e-6 && (l[2] - r[2]).abs() < 1e-6, "mirrored {d}{k}");
        }
    }
    // Locked fingers stay; a source without finger bases or a figure without hands is an error.
    let mut g = standing_figure();
    apply_hand_pose(&mut g, Side::Left, &source, Side::Left, [true, true, false, false, false]).unwrap();
    assert_eq!(g.root.find("lefthandindex2_bb_").unwrap().rotation, [1.0, 0.0, 0.0, 0.0]);
    assert_ne!(g.root.find("lefthandmiddle2_bb_").unwrap().rotation, [1.0, 0.0, 0.0, 0.0]);
    let bare = j("lefthand_bb_", [0.0; 3], [1.0, 0.0, 0.0, 0.0], vec![]);
    assert!(apply_hand_pose(&mut g, Side::Left, &bare, Side::Left, [false; 5]).is_err());
    assert!(apply_hand_pose(&mut Figure::default(), Side::Left, &source, Side::Left, [false; 5]).is_err());
}

/// CLIP STUDIO 5.0's hand poses add palm bones (`…0_bb_`) before the knuckles. On a figure
/// without them, a palm bone's turn goes into its knuckle: the same as a pose without palm bones
/// whose knuckles turn by both.
#[test]
fn palm_bones_fold_into_the_knuckles() {
    let j = |name: &str, offset: V3, rotation: Q, children: Vec<Joint>| Joint { name: name.into(), rotation, offset, children };
    let q0 = axis_angle(normalize_or([0.2, 0.5, -0.8], [0.0; 3]), 0.3);
    let q1 = axis_angle([0.0, 0.0, -1.0], 1.2);
    let id = [1.0, 0.0, 0.0, 0.0];
    let chain = |d: &str, k1: Q| j(&format!("lefthand{d}1_bb_"), [5.7, 0.0, 0.0], k1, vec![j(&format!("lefthand{d}2_bb_"), [3.5, 0.0, 0.0], q1, vec![])]);
    let base = |d: &str| -> V3 {
        match d {
            "thumb" => [1.5, -0.7, 2.3],
            "index" => [2.2, 0.4, 1.5],
            "middle" => [2.2, 0.9, 0.4],
            "ring" => [2.4, 0.9, -1.1],
            _ => [1.8, 0.6, -2.5],
        }
    };
    // With palm bones: hand → d0 (turned q0) → d1 (q1) → d2.
    let with = j(
        "lefthand_bb_",
        [0.0; 3],
        id,
        ["index", "middle", "ring", "pinky"]
            .iter()
            .map(|d| j(&format!("lefthand{d}0_bb_"), base(d), q0, vec![chain(d, q1)]))
            .chain([j("lefthandthumb1_bb_", base("thumb"), id, vec![])])
            .collect(),
    );
    // Without: the knuckle sits where the palm bone ends and turns by q0·q1.
    let without = j(
        "lefthand_bb_",
        [0.0; 3],
        id,
        ["index", "middle", "ring", "pinky"]
            .iter()
            .map(|d| {
                let mut c = chain(d, qmul(q0, q1));
                c.offset = add(base(d), [5.7, 0.0, 0.0]);
                c
            })
            .chain([j("lefthandthumb1_bb_", base("thumb"), id, vec![])])
            .collect(),
    );
    let (mut a, mut b) = (standing_figure(), standing_figure());
    apply_hand_pose(&mut a, Side::Right, &with, Side::Left, [false; 5]).unwrap();
    apply_hand_pose(&mut b, Side::Right, &without, Side::Left, [false; 5]).unwrap();
    for d in ["index", "middle", "ring", "pinky"] {
        for k in 1..=3 {
            let n = format!("righthand{d}{k}_bb_");
            let (x, y) = (a.root.find(&n).unwrap().rotation, b.root.find(&n).unwrap().rotation);
            assert!(x.iter().zip(y).all(|(p, q)| (p - q).abs() < 1e-9), "{n}: {x:?} vs {y:?}");
        }
    }
    assert_ne!(a.root.find("righthandindex1_bb_").unwrap().rotation, id);
}

/// A CLIP STUDIO 5.0 hand keeps its knuckles a little off the wrist's axis, while its fingers'
/// frames lie along local X. The palm is laid by the fingers' own axis, so a turn about a bone
/// stays a turn about that bone on Prism's hand: a thumb twisted about itself does not swing, and a
/// finger curled a quarter turn ends square to where it lay.
#[test]
fn turns_carry_about_the_fingers_own_axis() {
    let j = |name: &str, offset: V3, rotation: Q, children: Vec<Joint>| Joint { name: name.into(), rotation, offset, children };
    let id = [1.0, 0.0, 0.0, 0.0];
    let twist = axis_angle([1.0, 0.0, 0.0], 1.7);
    let curl = axis_angle([0.0, 0.0, -1.0], std::f64::consts::FRAC_PI_2);
    let chain = |d: &str, base: V3, first: Q| {
        j(&format!("lefthand{d}1_bb_"), base, first, vec![j(&format!("lefthand{d}2_bb_"), [4.0, 0.0, 0.0], id, vec![j(&format!("lefthand{d}3_bb_"), [2.5, 0.0, 0.0], id, vec![])])])
    };
    let source = j(
        "lefthand_bb_",
        [0.0; 3],
        id,
        vec![
            chain("thumb", [1.5, -0.7, 2.3], twist),
            chain("index", [8.0, 0.8, 2.6], curl),
            chain("middle", [7.9, 0.9, 0.4], id),
            chain("ring", [7.6, 0.9, -1.1], id),
            chain("pinky", [6.7, 0.6, -2.5], id),
        ],
    );
    let rest = standing_figure();
    let mut f = rest.clone();
    apply_hand_pose(&mut f, Side::Left, &source, Side::Left, [false; 5]).unwrap();
    for k in 2..=4 {
        let n = format!("lefthandthumb{k}_bb_");
        // (Prism's thumb lies within half a degree of its fingers' axis: a millimetre's leeway.)
        assert!(len(sub(at(&f, &n), at(&rest, &n))) < 0.15, "{n} stays where it was: the thumb only twists");
    }
    let bone = |f: &Figure| normalize_or(sub(at(f, "lefthandindex2_bb_"), at(f, "lefthandindex1_bb_")), [0.0; 3]);
    assert!(dot(bone(&f), bone(&rest)).abs() < 1e-3, "a quarter turn: {:?} {:?}", bone(&f), bone(&rest));
    assert!(len(sub(at(&f, "lefthandmiddle3_bb_"), at(&rest, "lefthandmiddle3_bb_"))) < 1e-9);
}

/// The thumb turns about a point inside the palm, not at the wrist: its first bone is about a
/// quarter of the hand, as on a drawing figure, so a pose that lays the thumb over a fist does.
#[test]
fn the_thumbs_first_bone_is_a_quarter_of_the_hand() {
    let f = standing_figure();
    let hand = len(sub(at(&f, "lefthandmiddle4_bb_"), at(&f, "lefthand_bb_")));
    let first = len(sub(at(&f, "lefthandthumb2_bb_"), at(&f, "lefthandthumb1_bb_")));
    assert!((0.2..0.3).contains(&(first / hand)), "{first} of {hand}");
    // A fist lays the thumb's tip in front of the curled fingers, not out past them.
    let mut fist = f.clone();
    set_hand(&mut fist, Side::Left, &setup([0.0, 0.0, 1.0], Closed::Fist)).unwrap();
    let (tip, knuckle) = (in_hand(&fist, Side::Left, "lefthandthumb4_bb_"), in_hand(&fist, Side::Left, "lefthandmiddle2_bb_"));
    assert!(len(sub(tip, knuckle)) < 5.0, "the thumb's tip lies by the middle finger: {tip:?} {knuckle:?}");
}

/// A finger turns about its knuckle inside the palm, not about the web where it leaves the palm:
/// the palm is about half the hand (as on CLIP STUDIO's drawing figure) and a finger's first bone
/// is its longest, so a fist is as deep as it is long.
#[test]
fn the_knuckles_lie_half_way_along_the_hand() {
    let f = standing_figure();
    let d = |a: &str, b: &str| len(sub(at(&f, a), at(&f, b)));
    for digit in ["index", "middle", "ring", "pinky"] {
        let j = |k: usize| format!("lefthand{digit}{k}_bb_");
        let palm = d(&j(1), "lefthand_bb_");
        let bones = [d(&j(2), &j(1)), d(&j(3), &j(2)), d(&j(4), &j(3))];
        let share = palm / (palm + bones.iter().sum::<f64>());
        assert!((0.44..0.54).contains(&share), "{digit}: the palm is {share} of the hand");
        assert!(bones[0] > bones[1] && bones[1] > bones[2], "{digit}: {bones:?}");
    }
}
