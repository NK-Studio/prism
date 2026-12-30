//! The hand model: a hand by itself with a stump of forearm, as the one CLIP STUDIO puts on the
//! canvas for a hand pose. It is cut from Prism's built-in body ([`body::builtin`]), so a hand
//! pose looks the same on it as on a whole figure.
//!
//! A hand is an ordinary [`Figure`] whose joints say so: under the root stands one forearm joint
//! (at the cut), and under it the hand with its fingers, all with the body's joint names. Poses,
//! handles and saved files therefore need nothing new. The root sits at the middle of the cut.
use super::body;
use super::hand::{Closed, HandSetup, Side, palm, set_hand};
use super::math::{IDENTITY, Q, V3, add, axis_angle, between, dot, len, normalize_or, qmul, qnorm, rotate, scale, sub};
use super::mesh::{Material, Model, smooth_normals};
use super::skeleton::pose;
use prism_doc::figure::{Figure, Joint, MAX_DEPTH, standing_figure};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Centimetres of forearm left on the hand (as much as CLIP STUDIO's hand model shows).
const STUMP: f64 = 7.0;
/// How far apart hands stand that are put into one layer together (centimetres).
pub const APART: f64 = 24.0;

/// Which hand `figure` is, when it is a hand by itself; `None` for a whole figure or a character.
pub fn side_of(figure: &Figure) -> Option<Side> {
    if figure.model.is_some() {
        return None;
    }
    let [top] = figure.root.children.as_slice() else { return None };
    [Side::Left, Side::Right].into_iter().find(|s| top.name == format!("{}forearm_bb_", s.prefix()))
}

/// The joints of `side`'s hand at rest, the cut at the origin, and where the cut is on the body
/// and which way the arm runs there (towards the hand).
fn rest(side: Side) -> Option<(Joint, V3, V3)> {
    let standing = standing_figure();
    let (fore, hand) = (format!("{}forearm_bb_", side.prefix()), format!("{}hand_bb_", side.prefix()));
    let posed = pose(&standing);
    let at = |n: &str| posed.iter().find(|p| p.name == n).map(|p| p.pos);
    let (elbow, wrist) = (at(&fore)?, at(&hand)?);
    let along = normalize_or(sub(wrist, elbow), [0.0; 3]);
    if len(along) < 0.5 {
        return None;
    }
    let cut = sub(wrist, scale(along, STUMP));
    let mut fingers = standing.root.find(&hand)?.clone();
    fingers.offset = sub(wrist, cut);
    let stump = Joint { name: fore, rotation: IDENTITY, offset: [0.0; 3], children: vec![fingers] };
    Some((Joint { name: "root_group_".into(), rotation: IDENTITY, offset: [0.0; 3], children: vec![stump] }, cut, along))
}

/// The hand of `side` as it first stands: upright on its cut, the back of the hand to the viewer
/// and the fingers at ease. `None` when the standing figure has no such hand.
pub fn relaxed(side: Side) -> Option<Figure> {
    let (mut root, ..) = rest(side)?;
    root.rotation = upright(&root, side)?;
    let mut figure = Figure { name: "Hand".into(), root, ..Default::default() };
    let setup = HandSetup { weights: [0.72, 0.0, 0.28], closed: Closed::Fist, locked: [false; 5] };
    set_hand(&mut figure, side, &setup).ok()?;
    Some(figure)
}

/// The turn that stands a resting hand up: its fingers up, its back towards +Z (the viewer).
fn upright(root: &Joint, side: Side) -> Option<Q> {
    let p = palm(root, side)?;
    let up = between(p.along, [0.0, 1.0, 0.0]);
    let n = rotate(up, p.normal);
    // The palm looks away: turn its heading to −Z.
    let round = std::f64::consts::PI - n[0].atan2(n[2]);
    Some(qnorm(qmul(axis_angle([0.0, 1.0, 0.0], round), up)))
}

/// The direction the back of a hand model shows (horizontal), as [`super::facing`] gives a whole
/// figure's front; `None` for other figures and a hand lying flat.
pub fn facing(figure: &Figure) -> Option<V3> {
    let side = side_of(figure)?;
    let back = scale(palm(&figure.root, side)?.normal, -1.0);
    let hand = pose(figure).into_iter().find(|p| p.name == format!("{}hand_bb_", side.prefix()))?;
    let f = rotate(hand.rot, back);
    let f = [f[0], 0.0, f[2]];
    (len(f) > 0.2).then(|| normalize_or(f, [0.0, 0.0, 1.0]))
}

/// The other hand in the mirrored pose, standing where this one does; `None` when `figure` is not
/// a hand model.
pub fn mirrored(figure: &Figure) -> Option<Figure> {
    fn other(name: &str, from: &str, to: &str) -> String {
        name.strip_prefix(from).map_or_else(|| name.to_string(), |rest| format!("{to}{rest}"))
    }
    fn go(j: &Joint, from: &str, to: &str, depth: usize) -> Joint {
        let ([w, x, y, z], [ox, oy, oz]) = (qnorm(j.rotation), j.offset);
        Joint {
            name: other(&j.name, from, to),
            rotation: [w, x, -y, -z],
            offset: [-ox, oy, oz],
            children: if depth < MAX_DEPTH { j.children.iter().map(|c| go(c, from, to, depth + 1)).collect() } else { Vec::new() },
        }
    }
    let (from, to) = match side_of(figure)? {
        Side::Left => ("left", "right"),
        Side::Right => ("right", "left"),
    };
    let mut root = go(&figure.root, from, to, 0);
    root.offset = figure.root.offset;
    let pins = figure.pins.iter().map(|p| other(p, from, to)).collect();
    Some(Figure { root, pins, ..figure.clone() })
}

/// The mesh of a hand model (cut once from the built-in body), or `None` when the body cannot be
/// read.
pub fn model(side: Side) -> Option<Arc<Model>> {
    static LEFT: OnceLock<Option<Arc<Model>>> = OnceLock::new();
    static RIGHT: OnceLock<Option<Arc<Model>>> = OnceLock::new();
    let slot = match side {
        Side::Left => &LEFT,
        Side::Right => &RIGHT,
    };
    slot.get_or_init(|| cut(&*body::builtin()?, side).map(Arc::new)).clone()
}

type Influence = [(u16, f32); 4];

/// The part of `body`'s surface beyond the cut, closed there with a flat cap.
fn cut(body: &Model, side: Side) -> Option<Model> {
    let (rest, origin, along) = rest(side)?;
    let joints: Vec<String> = rest.walk().into_iter().map(|(_, j)| j.name.clone()).filter(|n| n != &rest.name).collect();
    // The body's joints as the hand's own.
    let own: Vec<Option<u16>> = body.joints.iter().map(|n| joints.iter().position(|j| j == n).and_then(|i| u16::try_from(i).ok())).collect();
    let stump = u16::try_from(joints.iter().position(|n| n.ends_with("forearm_bb_"))?).ok()?;
    let ours = |inf: &Influence| -> Influence {
        inf.map(|(j, w)| own.get(usize::from(j)).copied().flatten().map_or((0, 0.0), |k| (k, w)))
    };
    // A resting arm hangs beside the thigh: only skin that follows this arm counts.
    let on_arm = |i: u32| body.influences.get(i as usize).is_some_and(|inf| ours(inf).iter().map(|(_, w)| *w).sum::<f32>() > 0.5);
    let height = |i: u32| body.positions.get(i as usize).map(|p| dot(sub(*p, origin), along));

    let mut positions: Vec<V3> = Vec::new();
    let mut influences: Vec<Influence> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut kept: HashMap<u32, u32> = HashMap::new();
    let mut split: HashMap<(u32, u32), u32> = HashMap::new();
    let mut rim: Vec<(u32, u32)> = Vec::new();
    for t in &body.triangles {
        if !t.iter().all(|i| on_arm(*i)) {
            continue;
        }
        let [Some(a), Some(b), Some(c)] = t.map(height) else { continue };
        let h = [a, b, c];
        if h.iter().all(|v| *v < 0.0) {
            continue;
        }
        // Clip the triangle at the cut; `true` marks corners made on it.
        let mut corners: Vec<(u32, bool)> = Vec::with_capacity(4);
        for (k, (i, hi)) in t.iter().zip(h).enumerate() {
            let next = (k + 1) % 3;
            let (Some(j), Some(hj)) = (t.get(next).copied(), h.get(next).copied()) else { continue };
            let p = *body.positions.get(*i as usize)?;
            if hi >= 0.0 {
                let at = match kept.get(i) {
                    Some(at) => *at,
                    None => {
                        let at = u32::try_from(positions.len()).ok()?;
                        positions.push(sub(p, origin));
                        influences.push(ours(body.influences.get(*i as usize)?));
                        kept.insert(*i, at);
                        at
                    }
                };
                corners.push((at, false));
            }
            if (hi >= 0.0) != (hj >= 0.0) {
                let edge = (*i.min(&j), *i.max(&j));
                let at = match split.get(&edge) {
                    Some(at) => *at,
                    None => {
                        let q = *body.positions.get(j as usize)?;
                        let at = u32::try_from(positions.len()).ok()?;
                        positions.push(sub(add(p, scale(sub(q, p), hi / (hi - hj))), origin));
                        influences.push([(stump, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
                        split.insert(edge, at);
                        at
                    }
                };
                corners.push((at, true));
            }
        }
        let Some((first, _)) = corners.first().copied() else { continue };
        for w in corners.get(1..).unwrap_or(&[]).windows(2) {
            if let [(b, _), (c, _)] = w {
                triangles.push([first, *b, *c]);
            }
        }
        for (k, (from, on)) in corners.iter().enumerate() {
            if let Some((to, true)) = corners.get((k + 1) % corners.len()).copied()
                && *on
            {
                rim.push((*from, to));
            }
        }
    }
    if triangles.is_empty() || rim.is_empty() {
        return None;
    }
    // The cap has corners of its own, so the shading keeps a hard edge round it.
    let mut lids: HashMap<u32, u32> = HashMap::new();
    let mut middle = [0.0; 3];
    for (from, to) in &rim {
        for i in [from, to] {
            if !lids.contains_key(i) {
                let p = *positions.get(*i as usize)?;
                lids.insert(*i, u32::try_from(positions.len()).ok()?);
                positions.push(p);
                influences.push([(stump, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
                middle = add(middle, p);
            }
        }
    }
    let centre = u32::try_from(positions.len()).ok()?;
    positions.push(scale(middle, 1.0 / lids.len() as f64));
    influences.push([(stump, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
    for (from, to) in &rim {
        triangles.push([centre, *lids.get(to)?, *lids.get(from)?]);
    }
    let normals = smooth_normals(&positions, &triangles);
    let model = Model {
        title: "Prism hand".into(),
        uvs: vec![[0.0; 2]; positions.len()],
        triangle_material: vec![0; triangles.len()],
        materials: vec![Material::default()],
        positions,
        normals,
        influences,
        triangles,
        joints,
        rest,
        matte: true,
        ..Default::default()
    };
    model.validate().ok()?;
    Some(model)
}

#[cfg(test)]
#[path = "hand_model_tests.rs"]
mod tests;
