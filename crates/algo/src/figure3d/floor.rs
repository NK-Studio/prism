//! The floor grid: evenly spaced lines on the floor (`y = 0`) as the camera sees them, which the
//! editor shows while a scene turns so its perspective reads (CLIP STUDIO's floor grid). It is an
//! aid of the editor, never part of the rendered layer.
use super::camera::{NEAR, View};
use super::math::V3;
use prism_doc::figure::FigureScene;
use prism_geom::{Point, Rect};

/// Distance between two lines, centimetres.
pub const CELL: f64 = 50.0;
/// Cells from the middle of the grid to its edge.
pub const CELLS: i32 = 10;

/// The floor grid on the document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloorGrid {
    /// Lines (from, to), document pixels, within the area asked for.
    pub lines: Vec<[[f64; 2]; 2]>,
    /// The camera is under the floor: the grid lies in front of the figures, not behind them.
    pub in_front: bool,
}

/// The grid of `scene` within `area` (document pixels). Its lines keep their places in the world
/// (multiples of [`CELL`]) and reach [`CELLS`] cells round the point the camera looks at.
pub fn grid(scene: &FigureScene, area: Rect) -> FloorGrid {
    let Some(view) = View::new(&scene.camera, scene.placement) else { return FloorGrid::default() };
    let [tx, _, tz] = scene.camera.target;
    if !(tx.is_finite() && tz.is_finite()) || area.is_empty() {
        return FloorGrid::default();
    }
    let (cx, cz) = ((tx / CELL).round() * CELL, (tz / CELL).round() * CELL);
    let reach = f64::from(CELLS) * CELL;
    let lines = (-CELLS..=CELLS)
        .flat_map(|k| {
            let at = f64::from(k) * CELL;
            [([cx + at, 0.0, cz - reach], [cx + at, 0.0, cz + reach]), ([cx - reach, 0.0, cz + at], [cx + reach, 0.0, cz + at])]
        })
        .filter_map(|(a, b)| line(&view, a, b, area))
        .collect();
    FloorGrid { lines, in_front: view.eye[1] < 0.0 }
}

/// The world line `a`–`b` on the document: the part in front of the camera and within `area`.
fn line(view: &View, a: V3, b: V3, area: Rect) -> Option<[[f64; 2]; 2]> {
    let (a, b) = (view.to_camera(a), view.to_camera(b));
    // A little past the near plane, so the cut end still projects.
    let near = NEAR * 1.001;
    let ahead = |from: V3, to: V3| -> Option<V3> {
        if from[2] >= near {
            return Some(from);
        }
        let t = (near - from[2]) / (to[2] - from[2]);
        (to[2] > near).then(|| [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t, near])
    };
    let on = |c: V3| {
        let [x, y] = view.image_of(c)?;
        let d = view.placement.apply(Point::new(x, y));
        (d.x.is_finite() && d.y.is_finite()).then_some([d.x, d.y])
    };
    clip(on(ahead(a, b)?)?, on(ahead(b, a)?)?, area)
}

/// The part of the segment `a`–`b` inside `area` (Liang–Barsky).
fn clip(a: [f64; 2], b: [f64; 2], area: Rect) -> Option<[[f64; 2]; 2]> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (lo, hi) = ([f64::from(area.x0), f64::from(area.y0)], [f64::from(area.x1), f64::from(area.y1)]);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for k in 0..2 {
        if d[k].abs() < 1e-12 {
            if a[k] < lo[k] || a[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (u, v) = ((lo[k] - a[k]) / d[k], (hi[k] - a[k]) / d[k]);
        t0 = t0.max(u.min(v));
        t1 = t1.min(u.max(v));
    }
    let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
    (t0 < t1).then(|| [at(t0), at(t1)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_doc::figure::FigureCamera;
    use prism_geom::Affine;

    const AREA: Rect = Rect::new(0, 0, 1000, 800);

    fn scene(yaw: f64, pitch: f64) -> FigureScene {
        FigureScene { camera: FigureCamera { yaw, pitch, ..Default::default() }, placement: Affine::translate(500.0, 400.0), ..Default::default() }
    }

    /// The floor point under a document pixel.
    fn on_floor(view: &View, p: [f64; 2]) -> [f64; 2] {
        let (o, d) = view.ray(p);
        let t = -o[1] / d[1];
        [o[0] + d[0] * t, o[2] + d[2] * t]
    }

    #[test]
    fn every_line_lies_on_the_floor_a_whole_number_of_cells_out() {
        for (yaw, pitch) in [(0.0, 20.0), (35.0, 15.0), (200.0, 60.0), (90.0, -30.0)] {
            let s = scene(yaw, pitch);
            let view = View::new(&s.camera, s.placement).unwrap();
            let g = grid(&s, AREA);
            assert!(g.lines.len() > 8, "{yaw} {pitch}: {}", g.lines.len());
            for [a, b] in &g.lines {
                for p in [a, b] {
                    assert!((-1e-6..=1000.0 + 1e-6).contains(&p[0]) && (-1e-6..=800.0 + 1e-6).contains(&p[1]), "{p:?}");
                }
                let (a, b) = (on_floor(&view, *a), on_floor(&view, *b));
                let whole = |k: usize| (a[k] - b[k]).abs() < 1e-3 && (a[k] / CELL - (a[k] / CELL).round()).abs() < 1e-4;
                assert!(whole(0) || whole(1), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn it_turns_with_the_camera_and_lies_in_front_seen_from_below() {
        assert_ne!(grid(&scene(0.0, 20.0), AREA), grid(&scene(10.0, 20.0), AREA));
        assert!(!grid(&scene(0.0, 20.0), AREA).in_front);
        assert!(grid(&scene(0.0, -40.0), AREA).in_front);
    }

    #[test]
    fn odd_cameras_and_areas_give_finite_lines_or_none() {
        assert!(grid(&scene(0.0, 20.0), Rect::EMPTY).lines.is_empty());
        let mut flat = scene(0.0, 20.0);
        flat.placement = Affine { m: [0.0; 6] };
        assert!(grid(&flat, AREA).lines.is_empty());
        let mut lost = scene(0.0, 20.0);
        lost.camera.target = [f64::NAN, 0.0, 0.0];
        assert!(grid(&lost, AREA).lines.is_empty());
        // On the floor, over it with the grid all round the eye, and as far out as it goes.
        for (target, pitch, distance) in [([0.0; 3], 0.0, 100.0), ([0.0, 5.0, 0.0], 0.0, 1.0), ([1e6, 90.0, -1e6], 89.0, 1e5)] {
            let mut s = scene(12.0, pitch);
            (s.camera.target, s.camera.distance) = (target, distance);
            assert!(grid(&s, AREA).lines.iter().flatten().flatten().all(|v| v.is_finite()));
        }
    }
}
