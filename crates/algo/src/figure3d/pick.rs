//! Which part of a figure's skin is under a point of the picture, and where a part's skin shows:
//! the editor grabs and marks body parts by the surface that is drawn, not by the bones under it.
use super::camera::View;
use super::mesh::{Model, skin};
use super::{Models, cast};
use prism_doc::figure::FigureScene;

/// The skin under a point of the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinHit {
    pub figure: usize,
    /// The joint the skin there follows most.
    pub joint: String,
    /// Distance from the camera, centimetres.
    pub depth: f64,
}

/// Most cells along a side of the depth grid a part's visible skin is found with.
const GRID: usize = 192;
/// Skin this much (centimetres) behind the nearest surface still counts as showing.
const SHOWING: f64 = 2.5;

type Corner = Option<([f64; 2], f64)>;

/// A figure's model with every vertex projected to the document.
struct Skin<'a> {
    figure: usize,
    model: &'a Model,
    points: Vec<Corner>,
}

fn skins<'a>(cast: &'a super::Cast, view: &View) -> Vec<Skin<'a>> {
    cast.figures
        .iter()
        .zip(&cast.models)
        .enumerate()
        .filter_map(|(figure, (f, m))| {
            let model = m.as_deref()?;
            let (pos, _) = skin(model, f);
            Some(Skin { figure, model, points: pos.iter().map(|p| view.project(*p)).collect() })
        })
        .collect()
}

impl Skin<'_> {
    fn corners(&self, t: &[u32; 3]) -> Option<[([f64; 2], f64); 3]> {
        let at = |i: u32| self.points.get(i as usize).copied().flatten().filter(|(p, z)| p.iter().all(|v| v.is_finite()) && *z > 0.0);
        Some([at(t[0])?, at(t[1])?, at(t[2])?])
    }

    /// The joint (index into the model's joints) the triangle follows most at the weights `w`.
    fn owner(&self, t: &[u32; 3], w: [f64; 3]) -> Option<usize> {
        let mut sums: Vec<(u16, f64)> = Vec::with_capacity(12);
        for (i, wk) in t.iter().zip(w) {
            for (j, weight) in self.model.influences.get(*i as usize)? {
                let share = f64::from(*weight) * wk;
                if share <= 0.0 {
                    continue;
                }
                match sums.iter_mut().find(|(k, _)| k == j) {
                    Some(s) => s.1 += share,
                    None => sums.push((*j, share)),
                }
            }
        }
        sums.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(j, _)| usize::from(j))
    }
}

/// The weights of `p` in the triangle `a b c`, when it is inside.
fn inside(p: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<[f64; 3]> {
    let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if area.abs() < 1e-12 {
        return None;
    }
    let w0 = ((b[0] - p[0]) * (c[1] - p[1]) - (b[1] - p[1]) * (c[0] - p[0])) / area;
    let w1 = ((c[0] - p[0]) * (a[1] - p[1]) - (c[1] - p[1]) * (a[0] - p[0])) / area;
    let w2 = 1.0 - w0 - w1;
    (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0).then_some([w0, w1, w2])
}

fn depth_at(w: [f64; 3], z: [f64; 3]) -> Option<f64> {
    let iz = w[0] / z[0] + w[1] / z[1] + w[2] / z[2];
    (iz > 0.0 && iz.is_finite()).then(|| 1.0 / iz)
}

/// The skin of the scene's figures under the document point `doc`: the nearest one. `None` on
/// empty picture, and for figures drawn without a mesh.
pub fn surface_at(scene: &FigureScene, models: &Models, doc: [f64; 2]) -> Option<SkinHit> {
    if !doc.iter().all(|v| v.is_finite()) {
        return None;
    }
    let view = View::new(&scene.camera, scene.placement)?;
    let cast = cast(scene, models);
    let mut best: Option<SkinHit> = None;
    for s in skins(&cast, &view) {
        for t in &s.model.triangles {
            let Some([a, b, c]) = s.corners(t) else { continue };
            if doc[0] < a.0[0].min(b.0[0]).min(c.0[0]) || doc[0] > a.0[0].max(b.0[0]).max(c.0[0]) || doc[1] < a.0[1].min(b.0[1]).min(c.0[1]) || doc[1] > a.0[1].max(b.0[1]).max(c.0[1]) {
                continue;
            }
            let Some(w) = inside(doc, a.0, b.0, c.0) else { continue };
            let Some(depth) = depth_at(w, [a.1, b.1, c.1]) else { continue };
            if best.as_ref().is_some_and(|h| h.depth <= depth) {
                continue;
            }
            let Some(joint) = s.owner(t, w).and_then(|j| s.model.joints.get(j)) else { continue };
            best = Some(SkinHit { figure: s.figure, joint: joint.clone(), depth });
        }
    }
    best
}

/// The triangles (document pixels) of figure `figure`'s skin that follow one of `joints` most and
/// show: nothing of the scene is in front of them.
pub fn showing(scene: &FigureScene, models: &Models, figure: usize, joints: &[String]) -> Vec<[[f64; 2]; 3]> {
    let Some(view) = View::new(&scene.camera, scene.placement) else { return Vec::new() };
    let cast = cast(scene, models);
    let skins = skins(&cast, &view);
    let Some(own) = skins.iter().find(|s| s.figure == figure) else { return Vec::new() };
    let wanted: Vec<usize> = own.model.joints.iter().enumerate().filter(|(_, n)| joints.contains(n)).map(|(i, _)| i).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let third = [1.0 / 3.0; 3];
    let part: Vec<[([f64; 2], f64); 3]> =
        own.model.triangles.iter().filter(|t| own.owner(t, third).is_some_and(|j| wanted.contains(&j))).filter_map(|t| own.corners(t)).collect();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for (p, _) in part.iter().flatten() {
        x0 = x0.min(p[0]);
        y0 = y0.min(p[1]);
        x1 = x1.max(p[0]);
        y1 = y1.max(p[1]);
    }
    if !(x0 < x1 && y0 < y1) || ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
        return Vec::new();
    }
    // The nearest surface over the part's box, on a coarse grid.
    let step = ((x1 - x0).max(y1 - y0) / GRID as f64).max(0.25);
    let cols = (((x1 - x0) / step).ceil() as usize + 1).min(GRID + 1);
    let rows = (((y1 - y0) / step).ceil() as usize + 1).min(GRID + 1);
    let mut nearest = vec![f64::INFINITY; cols * rows];
    for s in &skins {
        for t in &s.model.triangles {
            let Some([a, b, c]) = s.corners(t) else { continue };
            let (bx0, bx1) = (a.0[0].min(b.0[0]).min(c.0[0]), a.0[0].max(b.0[0]).max(c.0[0]));
            let (by0, by1) = (a.0[1].min(b.0[1]).min(c.0[1]), a.0[1].max(b.0[1]).max(c.0[1]));
            if bx1 < x0 || bx0 > x1 || by1 < y0 || by0 > y1 {
                continue;
            }
            let cell = |v: f64, lo: f64| ((v - lo) / step).max(0.0);
            let (c0, c1) = (cell(bx0, x0).ceil() as usize, (cell(bx1, x0).floor() as usize + 1).min(cols));
            let (r0, r1) = (cell(by0, y0).ceil() as usize, (cell(by1, y0).floor() as usize + 1).min(rows));
            for r in r0..r1 {
                for col in c0..c1 {
                    let p = [x0 + col as f64 * step, y0 + r as f64 * step];
                    let Some(z) = inside(p, a.0, b.0, c.0).and_then(|w| depth_at(w, [a.1, b.1, c.1])) else { continue };
                    if let Some(d) = nearest.get_mut(r * cols + col)
                        && z < *d
                    {
                        *d = z;
                    }
                }
            }
        }
    }
    part.into_iter()
        .filter(|t| {
            let mid = [(t[0].0[0] + t[1].0[0] + t[2].0[0]) / 3.0, (t[0].0[1] + t[1].0[1] + t[2].0[1]) / 3.0];
            let z = (t[0].1 + t[1].1 + t[2].1) / 3.0;
            let (col, r) = (((mid[0] - x0) / step).round() as usize, ((mid[1] - y0) / step).round() as usize);
            nearest.get(r * cols + col).is_none_or(|d| z <= *d + SHOWING)
        })
        .map(|t| [t[0].0, t[1].0, t[2].0])
        .collect()
}

#[cfg(test)]
#[path = "pick_tests.rs"]
mod tests;
