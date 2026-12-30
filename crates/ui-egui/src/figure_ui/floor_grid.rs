//! The floor under a 3D figure while it turns: a grid in the camera's perspective, as CLIP
//! STUDIO's, so the angle reads. An overlay like the editor's other marks: it is drawn over the
//! canvas, behind the figures, and never becomes part of the layer.
use super::{Control, Mode, figure_layer};
use crate::PrismApp;
use crate::canvas::ViewXform;
use egui::{Color32, Stroke};
use prism_algo::figure3d::floor;
use prism_doc::Layer;
use prism_geom::Rect;

/// Mid grey, half see-through: it reads on white paper and on a dark picture.
const COLOR: Color32 = Color32::from_rgba_premultiplied(56, 56, 56, 128);
/// How far apart (screen points) a line is checked for a figure in front of it.
const CHECK: f64 = 1.5;
/// A layer pixel at least this opaque is a figure's; the floor shadow is fainter.
const SOLID: f32 = 0.5;

/// A drag on the canvas is turning the camera or a whole figure.
pub fn turning(app: &PrismApp) -> bool {
    app.figure_drag.as_ref().is_some_and(|d| {
        d.moved && matches!(d.mode, Mode::Orbit | Mode::BaseRing { .. } | Mode::Bar(Control::CamOrbit | Control::TurnX | Control::TurnY | Control::TurnZ))
    })
}

fn slider_id() -> egui::Id {
    egui::Id::new("figure-floor-grid-slider")
}

/// Note that a camera slider in Properties is being dragged (its [`egui::Response`]).
pub fn slider(r: &egui::Response) {
    if r.dragged() {
        let pass = r.ctx.cumulative_pass_nr();
        r.ctx.data_mut(|d| d.insert_temp(slider_id(), pass));
    } else if r.drag_stopped() {
        r.ctx.data_mut(|d| d.remove::<u64>(slider_id()));
        r.ctx.request_repaint();
    }
}

/// The grid shows now. The panels may draw after the canvas, so a slider dragged in the last pass
/// counts.
pub fn shown(app: &PrismApp, ctx: &egui::Context) -> bool {
    turning(app) || ctx.data(|d| d.get_temp::<u64>(slider_id())).is_some_and(|pass| pass + 1 >= ctx.cumulative_pass_nr())
}

pub fn draw(app: &PrismApp, painter: &egui::Painter, xf: &ViewXform) {
    let Some(st) = app.session.active() else { return };
    let Some(layer) = st.active_layer.and_then(|l| figure_layer(&st.doc, l)) else { return };
    // The part of the canvas in the window.
    let clip = painter.clip_rect();
    let corners = [clip.left_top(), clip.right_top(), clip.right_bottom(), clip.left_bottom()].map(|p| xf.to_doc(p));
    let span = |k: usize| corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, c| (a.0.min(c[k]), a.1.max(c[k])));
    let ((x0, x1), (y0, y1)) = (span(0), span(1));
    let seen = Rect::new(x0.floor() as i32, y0.floor() as i32, x1.ceil() as i32, y1.ceil() as i32);
    for [a, b] in lines(layer, st.doc.bounds().intersect(&seen), f64::from(xf.zoom)) {
        painter.line_segment([xf.to_screen(a[0] as f32, a[1] as f32), xf.to_screen(b[0] as f32, b[1] as f32)], Stroke::new(1.0, COLOR));
    }
}

/// The grid of figure layer `layer` within `area` (document pixels), without what its figures hide.
pub fn lines(layer: &Layer, area: Rect, zoom: f64) -> Vec<[[f64; 2]; 2]> {
    let Some(scene) = layer.figure.as_ref() else { return Vec::new() };
    let grid = floor::grid(scene, area);
    let Some(surface) = layer.surface().filter(|_| !grid.in_front) else { return grid.lines };
    let Some(alpha) = surface.channels().checked_sub(1).filter(|_| surface.format().alpha) else { return grid.lines };
    let bounds = surface.tile_bounds();
    let hidden = |p: [f64; 2]| {
        let (x, y) = (p[0].floor() as i32, p[1].floor() as i32);
        bounds.contains(x, y) && surface.sample_channel(x, y, alpha) >= SOLID
    };
    let apart = (CHECK / zoom.max(1e-3)).max(0.5);
    grid.lines.iter().flat_map(|[a, b]| open_runs(*a, *b, apart, &hidden)).collect()
}

/// The parts of `a`–`b` that are not `hidden`, checked every `apart` pixels.
fn open_runs(a: [f64; 2], b: [f64; 2], apart: f64, hidden: &dyn Fn([f64; 2]) -> bool) -> Vec<[[f64; 2]; 2]> {
    let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / apart).ceil().clamp(1.0, 20_000.0) as usize;
    let at = |i: usize| {
        let t = i as f64 / steps as f64;
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    };
    let mut out = Vec::new();
    let mut from: Option<[f64; 2]> = None;
    let mut last = a;
    for p in (0..=steps).map(at) {
        if hidden(p) {
            if let Some(f) = from.take()
                && f != last
            {
                out.push([f, last]);
            }
        } else {
            from = from.or(Some(p));
        }
        last = p;
    }
    if let Some(f) = from
        && f != last
    {
        out.push([f, last]);
    }
    out
}
