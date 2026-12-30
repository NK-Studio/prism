//! Prism's built-in figure body: a human mesh drawn for every figure without a character model,
//! in place of the capsule mannequin ([`super::mannequin`], kept as the fallback).
//!
//! The mesh is `assets/figure/body.bin`, made from Blender Studio's Human Base Meshes (CC0) by
//! `tools/figure-body/build_body.py` and bound to the joints of
//! [`standing_figure`](prism_doc::figure::standing_figure), its rest pose. Figures on another
//! skeleton (an applied CLIP STUDIO pose, a figure saved before the body existed) are carried
//! onto the standing skeleton before they are drawn ([`driver`]), so the body keeps its own
//! proportions.
//!
//! File layout (little-endian): `b"PRBD"`, version (1), joint count, vertex count, triangle
//! count (`u32` each); the joint names (`u8` length + UTF-8); positions (`[f32; 3]`, centimetres,
//! Y up, facing +Z); four influences per vertex (`u8` joint, `u8` weight out of 255); triangles
//! (`[u16; 3]`).
use super::math::{V3, len, scale, sub};
use super::mesh::{Material, Model, smooth_normals};
use super::retarget;
use super::skeleton::pose;
use prism_doc::figure::{Figure, Joint, standing_figure};
use std::sync::{Arc, OnceLock};

static BYTES: &[u8] = include_bytes!("../../assets/figure/body.bin");

/// Most joints, vertices and triangles a body file may claim.
const MAX_JOINTS: usize = 255;
const MAX_VERTICES: usize = 65_535;
const MAX_TRIANGLES: usize = 400_000;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).ok_or("the body file is damaged")?;
        let out = self.bytes.get(self.at..end).ok_or("the body file is cut short")?;
        self.at = end;
        Ok(out)
    }

    fn u32(&mut self) -> Result<usize, String> {
        let b = self.take(4)?;
        let v = u32::from_le_bytes([b.first().copied().unwrap_or(0), b.get(1).copied().unwrap_or(0), b.get(2).copied().unwrap_or(0), b.get(3).copied().unwrap_or(0)]);
        usize::try_from(v).map_err(|_| "the body file is damaged".to_string())
    }
}

/// Read a body file into a model resting on the standing figure.
pub fn parse(bytes: &[u8]) -> Result<Model, String> {
    let mut r = Reader { bytes, at: 0 };
    if r.take(4)? != b"PRBD" {
        return Err("not a Prism body file".into());
    }
    if r.u32()? != 1 {
        return Err("the body file is of an unknown version".into());
    }
    let (joints, vertices, triangles) = (r.u32()?, r.u32()?, r.u32()?);
    if joints == 0 || joints > MAX_JOINTS || vertices == 0 || vertices > MAX_VERTICES || triangles == 0 || triangles > MAX_TRIANGLES {
        return Err("the body file's sizes are out of range".into());
    }
    let mut names = Vec::with_capacity(joints);
    for _ in 0..joints {
        let n = usize::from(r.take(1)?.first().copied().unwrap_or(0));
        names.push(std::str::from_utf8(r.take(n)?).map_err(|_| "the body file has a malformed joint name")?.to_string());
    }
    let positions: Vec<V3> = r
        .take(vertices * 12)?
        .chunks_exact(4)
        .map(|b| f64::from(f32::from_le_bytes([b.first().copied().unwrap_or(0), b.get(1).copied().unwrap_or(0), b.get(2).copied().unwrap_or(0), b.get(3).copied().unwrap_or(0)])))
        .collect::<Vec<f64>>()
        .chunks_exact(3)
        .map(|p| [p.first().copied().unwrap_or(0.0), p.get(1).copied().unwrap_or(0.0), p.get(2).copied().unwrap_or(0.0)])
        .collect();
    let influences: Vec<[(u16, f32); 4]> = r
        .take(vertices * 8)?
        .chunks_exact(8)
        .map(|b| std::array::from_fn(|k| (u16::from(b.get(k * 2).copied().unwrap_or(0)), f32::from(b.get(k * 2 + 1).copied().unwrap_or(0)) / 255.0)))
        .collect();
    let tris: Vec<[u32; 3]> = r
        .take(triangles * 6)?
        .chunks_exact(6)
        .map(|b| std::array::from_fn(|k| u32::from(u16::from_le_bytes([b.get(k * 2).copied().unwrap_or(0), b.get(k * 2 + 1).copied().unwrap_or(0)]))))
        .collect();
    if r.at != bytes.len() {
        return Err("the body file has trailing bytes".into());
    }
    if tris.iter().flatten().any(|i| *i as usize >= vertices) {
        return Err("a body triangle refers to a missing vertex".into());
    }
    if positions.iter().flatten().any(|v| !v.is_finite()) {
        return Err("the body file has a vertex out of range".into());
    }
    let rest = standing_figure().root;
    if names.iter().any(|n| rest.find(n).is_none()) {
        return Err("the body is bound to a joint the standing figure lacks".into());
    }
    let normals = smooth_normals(&positions, &tris);
    let guide = super::guide::Guide::of_body(&positions, &influences, &names, &rest);
    let model = Model {
        guide,
        title: "Prism figure".into(),
        uvs: vec![[0.0; 2]; vertices],
        triangle_material: vec![0; tris.len()],
        materials: vec![Material::default()],
        positions,
        normals,
        influences,
        triangles: tris,
        joints: names,
        rest,
        matte: true,
        ..Default::default()
    };
    model.validate()?;
    Ok(model)
}

/// The built-in body (read once), or `None` when it cannot be read: figures then fall back to
/// the capsule mannequin.
pub fn builtin() -> Option<Arc<Model>> {
    static BODY: OnceLock<Option<Arc<Model>>> = OnceLock::new();
    BODY.get_or_init(|| parse(BYTES).ok().map(Arc::new)).clone()
}

/// Largest gap (centimetres) between a figure's joint offset and the standing figure's that still
/// counts as the same skeleton.
const SAME_SKELETON: f64 = 0.05;

/// Whether `figure` stands on the skeleton `rest`: every joint of `rest` below the hips is there
/// at the same offset (the root and the hips only place the figure).
pub(super) fn on_skeleton(figure: &Figure, rest: &Joint) -> bool {
    rest.walk().into_iter().all(|(depth, j)| {
        let Some(f) = figure.root.find(&j.name) else { return false };
        depth == 0 || j.name == "hips_bb_" || len(sub(f.offset, j.offset)) <= SAME_SKELETON
    })
}

/// Leg length (thigh + shin) of a posed skeleton, for scaling how high the hips sit.
fn leg_length(figure: &Figure) -> Option<f64> {
    let posed = pose(figure);
    let at = |n: &str| posed.iter().find(|p| p.name == n).map(|p| p.pos);
    let (a, b, c) = (at("leftupleg_bb_")?, at("leftleg_bb_")?, at("leftfoot_bb_")?);
    let l = len(sub(b, a)) + len(sub(c, b));
    (l.is_finite() && l > 1e-6).then_some(l)
}

/// `source`'s pose on the standing skeleton `rest`, under `source`'s own root: the joint tree a
/// figure drawn with the built-in body takes when a pose is applied to it. The pose keeps where
/// its hips sit (scaled by the legs' lengths, so the feet stay on the floor) and every bone's
/// direction; bone lengths are the body's.
pub fn pose_on_rest(source: &Figure, rest: &Joint) -> Result<Joint, String> {
    // Offsets are kept in the body's own size: the figure's shape plays no part here.
    let source = &Figure { shape: Default::default(), ..source.clone() };
    let mut target = Figure { root: rest.clone(), ..Default::default() };
    target.root.offset = source.root.offset;
    target.root.rotation = source.root.rotation;
    // Prism's own skeleton (bones along their offsets, no rest turn): the joints' turns carry over
    // as they are. CLIP STUDIO's skeleton lies along local X (its spine's offset is `[x, 0, 0]`).
    let prism_frames = source.root.find("spine_bb_").is_none_or(|s| s.offset[1].abs() >= s.offset[0].abs());
    if prism_frames {
        for (_, j) in source.root.walk() {
            if let Some(t) = target.root.find_mut(&j.name) {
                t.rotation = j.rotation;
            }
        }
    } else {
        retarget::retarget(source, &mut target, rest)?;
    }
    // Where the hips sit in the root's frame.
    let rest_figure = Figure { root: rest.clone(), ..Default::default() };
    let ratio = match (leg_length(&rest_figure), leg_length(source)) {
        (Some(a), Some(b)) => (a / b).clamp(0.2, 5.0),
        _ => 1.0,
    };
    let mut unplaced = source.clone();
    unplaced.root.offset = [0.0; 3];
    unplaced.root.rotation = [1.0, 0.0, 0.0, 0.0];
    let hips = pose(&unplaced).into_iter().find(|p| p.name == "hips_bb_").map(|p| p.pos);
    if let (Some(h), Some(t)) = (hips, target.root.find_mut("hips_bb_")) {
        let at = scale(h, ratio);
        if at.iter().all(|v| v.is_finite()) {
            t.offset = at;
        }
    }
    Ok(target.root)
}

/// The figure the built-in body is skinned by: `figure` itself when it stands on the body's
/// skeleton, else its pose carried onto that skeleton (at worst the body at rest in its place).
pub fn driver(figure: &Figure, body: &Model) -> Figure {
    if on_skeleton(figure, &body.rest) {
        return figure.clone();
    }
    let root = pose_on_rest(figure, &body.rest).unwrap_or_else(|_| {
        let mut r = body.rest.clone();
        r.offset = figure.root.offset;
        r.rotation = figure.root.rotation;
        r
    });
    Figure { root, ..figure.clone() }
}

/// The built-in mesh a figure without a character model is drawn with (the whole body, or a hand by
/// itself: [`super::hand_model`]) and the figure that skins it; `None` when it cannot be read.
pub fn worn(figure: &Figure) -> Option<(Figure, Arc<Model>)> {
    let Some(side) = super::hand_model::side_of(figure) else {
        let body = builtin()?;
        return Some((driver(figure, &body), body));
    };
    let hand = super::hand_model::model(side)?;
    if on_skeleton(figure, &hand.rest) {
        return Some((figure.clone(), hand));
    }
    // A hand on other bones: its turns on the model's own.
    let mut root = hand.rest.clone();
    for (_, j) in figure.root.walk() {
        if let Some(t) = root.find_mut(&j.name) {
            t.rotation = j.rotation;
        }
    }
    root.offset = figure.root.offset;
    root.rotation = figure.root.rotation;
    Some((Figure { root, ..figure.clone() }, hand))
}

/// `figure` as it first stands (its own kind: the whole figure, or a hand upright on its cut).
pub fn at_ease(figure: &Figure) -> Figure {
    super::hand_model::side_of(figure).and_then(super::hand_model::relaxed).unwrap_or_else(relaxed_figure)
}

/// Prism's figure as it first stands: the standing figure with its hands at ease (fingers a
/// little curled), as a drawing mannequin holds them. The bind pose itself
/// ([`standing_figure`]) keeps the fingers straight.
pub fn relaxed_figure() -> Figure {
    use super::hand::{Closed, HandSetup, Side, set_hand};
    let mut figure = standing_figure();
    let setup = HandSetup { weights: [0.72, 0.0, 0.28], closed: Closed::Fist, locked: [false; 5] };
    for side in [Side::Left, Side::Right] {
        let mut eased = figure.clone();
        // A hand that cannot be set stays straight.
        if set_hand(&mut eased, side, &setup).is_ok() {
            figure = eased;
        }
    }
    figure
}

#[cfg(test)]
#[path = "body_tests.rs"]
mod tests;
