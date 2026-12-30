//! Character meshes (VRM / glTF models) for 3D figure layers: a skinned triangle mesh in the
//! skeleton's rest pose, with materials and textures, deformed by the figure's pose.
//!
//! The mesh is kept in **rest world space** (centimetres, Y up, facing +Z, Prism's figure
//! convention), and the skeleton it was bound to is kept as a Prism joint tree (`rest`): the
//! same tree a figure is posed with. Skinning therefore needs only each joint's rigid change from
//! its rest place to its posed place (`posed · rest⁻¹`), matched by joint name, whatever the
//! original file's bind matrices and scales were (the reader bakes those in).
use super::math::{IDENTITY, Q, V3, add, axis_angle, cross, dot, len, normalize_or, qconj, qmul, rotate, scale, sub};
use super::skeleton::{Posed, pose};
use prism_doc::figure::{Figure, Joint};
use rayon::prelude::*;
use std::collections::HashMap;

/// Most vertices and triangles a model may hold.
pub const MAX_VERTICES: usize = 4_000_000;
pub const MAX_TRIANGLES: usize = 2_000_000;
/// Largest texture side.
pub const MAX_TEXTURE: u32 = 8192;

/// An RGBA8 texture (straight alpha, the file's colour encoding).
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Texture {
    /// Bilinear sample at `uv` (repeating), as 0..1 RGBA.
    pub fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        let (w, h) = (self.width.max(1) as f32, self.height.max(1) as f32);
        let wrap = |v: f32| if v.is_finite() { v - v.floor() } else { 0.0 };
        let (x, y) = (wrap(uv[0]) * w - 0.5, wrap(uv[1]) * h - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |xi: f32, yi: f32| -> [f32; 4] {
            let xi = (xi as i64).rem_euclid(i64::from(self.width.max(1))) as usize;
            let yi = (yi as i64).rem_euclid(i64::from(self.height.max(1))) as usize;
            let i = (yi * self.width as usize + xi) * 4;
            match self.rgba.get(i..i + 4) {
                Some(p) => [f32::from(p[0]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[2]) / 255.0, f32::from(p[3]) / 255.0],
                None => [1.0; 4],
            }
        };
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
        let mut out = [0.0; 4];
        for (k, o) in out.iter_mut().enumerate() {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bottom = c[k] + (d[k] - c[k]) * fx;
            *o = top + (bottom - top) * fy;
        }
        out
    }
}

/// How a material's alpha is used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    Opaque,
    /// Drawn where alpha ≥ the cutoff (hair cards, lashes).
    Mask(f32),
    /// Semi-transparent in the file; drawn as a cut-out at half alpha.
    Blend,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Base colour factor (linear multiplier on the texture), RGBA.
    pub color: [f32; 4],
    /// Index into [`Model::textures`].
    pub texture: Option<usize>,
    pub alpha: AlphaMode,
}

impl Default for Material {
    fn default() -> Self {
        Self { color: [1.0; 4], texture: None, alpha: AlphaMode::Opaque }
    }
}

/// A skinned character mesh in rest world space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// The character's name (from its file's metadata, else the file name).
    pub title: String,
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    /// Up to four influences per vertex: indices into [`Model::joints`] and weights summing to 1
    /// (all zero: the vertex follows nothing and stays at rest).
    pub influences: Vec<[(u16, f32); 4]>,
    pub triangles: Vec<[u32; 3]>,
    /// Material of each triangle (index into [`Model::materials`]).
    pub triangle_material: Vec<u16>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// Names of the skeleton joints the influences refer to (joints of [`Model::rest`]).
    pub joints: Vec<String>,
    /// The skeleton in its rest pose; a figure using this model starts from it.
    pub rest: Joint,
    /// Drawn in the scene's figure colour with the mannequin's light (Prism's built-in body),
    /// not with its own materials under the characters' flat light.
    pub matte: bool,
    /// Guide lines drawn on a matte model (Prism's built-in body); one row per vertex.
    pub guide: Option<super::guide::Guide>,
}

impl Model {
    /// Check sizes and every index, so rendering can trust them.
    pub fn validate(&self) -> Result<(), String> {
        let n = self.positions.len();
        if n > MAX_VERTICES || self.triangles.len() > MAX_TRIANGLES {
            return Err("the model has too many vertices or triangles".into());
        }
        if self.normals.len() != n || self.uvs.len() != n || self.influences.len() != n {
            return Err("the model's vertex attributes disagree in length".into());
        }
        if self.guide.as_ref().is_some_and(|g| g.fields.len() != n) {
            return Err("the model's guide lines disagree with its vertices".into());
        }
        if self.triangle_material.len() != self.triangles.len() {
            return Err("the model's triangles and materials disagree".into());
        }
        if self.positions.iter().any(|p| p.iter().any(|v| !v.is_finite() || v.abs() > 1e7)) {
            return Err("the model has a vertex out of range".into());
        }
        if self.triangles.iter().flatten().any(|i| *i as usize >= n) {
            return Err("a triangle refers to a missing vertex".into());
        }
        if self.triangle_material.iter().any(|m| usize::from(*m) >= self.materials.len()) {
            return Err("a triangle refers to a missing material".into());
        }
        if self.materials.iter().any(|m| m.texture.is_some_and(|t| t >= self.textures.len())) {
            return Err("a material refers to a missing texture".into());
        }
        for t in &self.textures {
            let need = (t.width as usize).checked_mul(t.height as usize).and_then(|p| p.checked_mul(4));
            if t.width == 0 || t.height == 0 || t.width > MAX_TEXTURE || t.height > MAX_TEXTURE || need != Some(t.rgba.len()) {
                return Err("the model has a malformed texture".into());
            }
        }
        if self.influences.iter().flatten().any(|(j, w)| usize::from(*j) >= self.joints.len().max(1) || !w.is_finite()) {
            return Err("a vertex refers to a missing joint".into());
        }
        Figure { root: self.rest.clone(), ..Default::default() }.validate()
    }

    /// Bytes this model holds, for cache budgets.
    pub fn byte_size(&self) -> usize {
        self.positions.len() * (24 * 2 + 8 + 32) + self.triangles.len() * 14 + self.textures.iter().map(|t| t.rgba.len()).sum::<usize>()
    }
}

/// A joint's change from rest to posed: `p ↦ rot·S(p − from) + to`, where `S` scales by `size`
/// and, across the bone `axis`, by `girth` as well (the figure's body shape).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Delta {
    rot: Q,
    from: V3,
    to: V3,
    size: f64,
    girth: f64,
    axis: V3,
    /// How far the joint is turned about its own bone against its parent (radians), where that
    /// turn spreads along the bone instead of sitting at the joint ([`spreads_twist`]); else 0.
    twist: f64,
    /// The bone's length at rest: the stretch the twist spreads over.
    reach: f64,
    /// The joint (an index into the model's joints) at or above this one whose twist spreads:
    /// this joint's skin already goes round with it.
    root: Option<u16>,
}

impl Delta {
    const NONE: Delta = Delta { rot: IDENTITY, from: [0.0; 3], to: [0.0; 3], size: 1.0, girth: 1.0, axis: [0.0, 1.0, 0.0], twist: 0.0, reach: 0.0, root: None };

    /// The turn of a point `v` from the joint (at rest). A joint whose twist spreads along its bone
    /// carries none of it at its head, where its skin meets the parent's, and all of it at its
    /// far end: skin blended between the two there would else be wrung to a crease.
    fn rot_at(&self, v: V3) -> Q {
        if self.twist == 0.0 || self.reach <= 1e-9 {
            return self.rot;
        }
        qmul(self.rot, axis_angle(self.axis, -self.twist * (1.0 - self.along(v))))
    }

    /// How much of the twist a point `v` from the joint has taken up: 0 at the joint, 1 from the
    /// bone's end on.
    fn along(&self, v: V3) -> f64 {
        if self.reach <= 1e-9 {
            return 1.0;
        }
        let t = (dot(v, self.axis) / self.reach).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    fn shaped(&self, v: V3) -> V3 {
        if self.girth == 1.0 {
            return scale(v, self.size);
        }
        let along = scale(self.axis, dot(v, self.axis));
        scale(add(along, scale(sub(v, along), self.girth)), self.size)
    }
}

fn is_head(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("head")
}

/// Joints whose turn about their own bone spreads along it: the thumb's first bone lies inside the
/// ball of the thumb, whose flesh follows the thumb round little by little.
fn spreads_twist(name: &str) -> bool {
    name.to_ascii_lowercase().contains("thumb1")
}

/// The angle of `q`'s turn about `axis` (its twist, the rest being a swing of the axis).
fn twist_about(q: Q, axis: V3) -> f64 {
    let along = dot([q[1], q[2], q[3]], axis);
    let a = 2.0 * along.atan2(q[0]);
    if a > std::f64::consts::PI {
        a - std::f64::consts::TAU
    } else if a < -std::f64::consts::PI {
        a + std::f64::consts::TAU
    } else {
        a
    }
}

/// Joints whose skin keeps its thickness whatever the build: the head, hands and feet.
fn keeps_girth(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    is_head(name) || ["hand", "foot", "toe", "thumb", "index", "middle", "ring", "pinky", "little"].iter().any(|k| n.contains(k))
}

fn deltas(model: &Model, figure: &Figure) -> Vec<Delta> {
    let rest = pose(&Figure { root: model.rest.clone(), ..Default::default() });
    let mut shape = figure.shape.clamped();
    if super::hand_model::side_of(figure).is_some() {
        // Hands keep their thickness whatever the build, and so does the stump on one.
        shape.build = 1.0;
    }
    // Each bone's direction at rest (towards its first child; the trunk's is up).
    let axes: HashMap<String, V3> = rest
        .iter()
        .enumerate()
        .map(|(i, j)| {
            let child = rest.iter().find(|c| c.parent == Some(i));
            let axis = child.map_or([0.0, 1.0, 0.0], |c| normalize_or(sub(c.pos, j.pos), [0.0, 1.0, 0.0]));
            (j.name.clone(), rotate(qconj(j.rot), axis))
        })
        .collect();
    // Each joint's parent and bone length at rest.
    let bones: HashMap<String, (Option<String>, f64)> = rest
        .iter()
        .enumerate()
        .map(|(i, j)| {
            let reach = rest.iter().find(|c| c.parent == Some(i)).map_or(0.0, |c| len(sub(c.pos, j.pos)));
            (j.name.clone(), (j.parent.and_then(|k| rest.get(k)).map(|p| p.name.clone()), reach))
        })
        .collect();
    let posed = &pose(figure)[..];
    let by_name = |list: &[Posed]| -> HashMap<String, (V3, Q)> { list.iter().map(|p| (p.name.clone(), (p.pos, p.rot))).collect() };
    let (rest, posed) = (by_name(&rest), by_name(posed));
    let turn = |name: &str| Some(qmul(posed.get(name)?.1, qconj(rest.get(name)?.1)));
    let mut out: Vec<Delta> = model
        .joints
        .iter()
        .map(|name| match (rest.get(name), posed.get(name)) {
            (Some((rp, rq)), Some((pp, pq))) => {
                let rot = qmul(*pq, qconj(*rq));
                let axis = axes.get(name).map_or([0.0, 1.0, 0.0], |a| rotate(*rq, *a));
                let (parent, reach) = bones.get(name).cloned().unwrap_or((None, 0.0));
                let twist = match parent.as_deref().and_then(turn) {
                    Some(up) if spreads_twist(name) => twist_about(qmul(qconj(up), rot), axis),
                    _ => 0.0,
                };
                Delta {
                    rot,
                    from: *rp,
                    to: *pp,
                    size: shape.height * if is_head(name) { shape.head } else { 1.0 },
                    girth: if keeps_girth(name) { 1.0 } else { shape.build },
                    // In the model's rest space (where `p − from` lives).
                    axis,
                    twist,
                    reach,
                    root: None,
                }
            }
            _ => Delta::NONE,
        })
        .collect();
    // Every joint under a twisted spreading joint (and that joint itself) names it.
    let index: HashMap<&str, usize> = model.joints.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    for (i, name) in model.joints.iter().enumerate() {
        let mut at = Some(name.clone());
        for _ in 0..prism_doc::figure::MAX_DEPTH {
            let Some(n) = at else { break };
            if let Some(&r) = index.get(n.as_str())
                && out.get(r).is_some_and(|d| d.twist != 0.0)
            {
                if let Some(d) = out.get_mut(i) {
                    d.root = u16::try_from(r).ok();
                }
                break;
            }
            at = bones.get(&n).and_then(|(parent, _)| parent.clone());
        }
    }
    out
}

/// Smooth normals of a surface: every vertex takes its faces' normals, weighted by their area
/// (a vertex without any faces up).
pub(super) fn smooth_normals(positions: &[V3], triangles: &[[u32; 3]]) -> Vec<V3> {
    let mut normals = vec![[0.0f64; 3]; positions.len()];
    for t in triangles {
        let corner = |k: usize| t.get(k).and_then(|i| positions.get(*i as usize)).copied();
        let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2)) else { continue };
        let n = cross(sub(b, a), sub(c, a));
        for i in t {
            if let Some(slot) = normals.get_mut(*i as usize) {
                *slot = add(*slot, n);
            }
        }
    }
    normals.into_iter().map(|n| normalize_or(n, [0.0, 1.0, 0.0])).collect()
}

/// The model's vertices and normals posed like `figure` (whose joints carry the model's joint
/// names; joints it lacks leave their vertices at rest). A matte model's normals are those of its
/// posed surface: the built-in body rests with folds (between thumb and palm, every digit
/// straight along the hand) that a pose opens, and the fold's own normals would leave a dark dent
/// there. A character keeps the normals its file gives it, turned with its bones.
pub fn skin(model: &Model, figure: &Figure) -> (Vec<V3>, Vec<V3>) {
    let d = deltas(model, figure);
    let (positions, normals): (Vec<V3>, Vec<V3>) = model
        .positions
        .par_iter()
        .zip(model.normals.par_iter())
        .zip(model.influences.par_iter())
        .map(|((p, n), inf)| {
            let (mut pos, mut nor, mut total) = ([0.0; 3], [0.0; 3], 0.0f64);
            let of = |j: u16| d.get(usize::from(j)).copied().unwrap_or(Delta::NONE);
            // Skin shared between a twisting joint (a thumb) and the part it grows from (the
            // palm): the palm's share goes round the thumb's bone too, by as much of the twist as
            // has built up there and as the thumb holds of the vertex (all of it from half on).
            // The two shares then differ by the thumb's swing alone and their blend keeps its bulk.
            let lead = inf.iter().filter(|(_, w)| *w > 0.0).find_map(|(j, _)| of(*j).root);
            let carried = lead.and_then(|r| {
                let root = of(r);
                let (mut held, mut all) = (0.0f64, 0.0f64);
                for (j, w) in inf.iter().filter(|(_, w)| *w > 0.0) {
                    all += f64::from(*w);
                    if of(*j).root == lead {
                        held += f64::from(*w);
                    }
                }
                (held < all).then(|| {
                    let turn = root.twist * root.along(sub(*p, root.from)) * (2.0 * held / all).min(1.0);
                    (root.from, axis_angle(root.axis, turn))
                })
            });
            for (j, w) in inf {
                if *w <= 0.0 {
                    continue;
                }
                let delta = of(*j);
                let w = f64::from(*w);
                let (p, n, rot) = match carried {
                    Some((pivot, q)) if delta.root != lead => (add(pivot, rotate(q, sub(*p, pivot))), rotate(q, *n), delta.rot),
                    _ => (*p, *n, delta.rot_at(sub(*p, delta.from))),
                };
                pos = add(pos, scale(add(rotate(rot, delta.shaped(sub(p, delta.from))), delta.to), w));
                nor = add(nor, scale(rotate(rot, n), w));
                total += w;
            }
            if total <= 1e-9 {
                return (*p, *n);
            }
            (scale(pos, 1.0 / total), normalize_or(nor, *n))
        })
        .unzip();
    let normals = if model.matte { smooth_normals(&positions, &model.triangles) } else { normals };
    (positions, normals)
}

/// The axis-aligned box (min, max) of the model posed like `figure`.
pub fn posed_bounds(model: &Model, figure: &Figure) -> Option<(V3, V3)> {
    let (pos, _) = skin(model, figure);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &pos {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    lo.iter().zip(&hi).all(|(a, b)| a <= b).then_some((lo, hi))
}

#[cfg(test)]
#[path = "mesh_tests.rs"]
mod tests;
