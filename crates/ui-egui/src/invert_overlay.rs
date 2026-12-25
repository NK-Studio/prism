//! Overlay marks that invert the pixels beneath them, as Photoshop draws the Magnetic Lasso:
//! dark on light and light on dark, on any image.
//!
//! The marks are first rasterized here into a [`Mask`] of device pixels, where overlaps keep the
//! larger coverage: blending them one by one would invert a crossing twice and show it unmarked.
//! A paint callback then blends the mask's runs as `dst + cover × (1 − 2 × dst)`.

use std::collections::HashMap;
use std::sync::OnceLock;

use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use eframe::wgpu;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

/// The faint square around a fastening point: a quarter of the way to the inverse.
pub(crate) const HALO: u8 = 64;
/// A line or a point's square: the full inverse.
pub(crate) const FULL: u8 = 255;

/// The fastening point's square and the faint one around it (points).
const SQUARE: f32 = 6.0;
const AROUND: f32 = 8.0;
/// The largest screen side marked (device px).
const MAX_SIDE: i32 = 16_384;
/// Line ends farther out than this are pulled in (device px): no screen or zoom gets near it.
const FAR: f64 = 1e7;
/// The most runs one callback draws.
const MAX_RUNS: usize = 500_000;

/// A horizontal run of device pixels `x0..x1` on row `y`, all with coverage `cover`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub x0: i32,
    pub x1: i32,
    pub y: i32,
    pub cover: u8,
}

/// How much each device pixel inside a clip rectangle is inverted.
pub(crate) struct Mask {
    /// `[x0, y0, x1, y1]`, the pixels that can be marked.
    clip: [i32; 4],
    /// 16 × 16 pixel tiles, keyed by tile column and row.
    tiles: HashMap<(i32, i32), [u8; 256]>,
}

impl Mask {
    pub(crate) fn new(clip: [i32; 4]) -> Self {
        Self { clip: clip.map(|v| v.clamp(0, MAX_SIDE)), tiles: HashMap::new() }
    }

    fn mark(&mut self, x: i32, y: i32, cover: u8) {
        let [x0, y0, x1, y1] = self.clip;
        if cover == 0 || x < x0 || y < y0 || x >= x1 || y >= y1 {
            return;
        }
        let tile = self.tiles.entry((x >> 4, y >> 4)).or_insert([0; 256]);
        if let Some(c) = tile.get_mut((((y & 15) << 4) | (x & 15)) as usize) {
            *c = (*c).max(cover);
        }
    }

    /// An anti-aliased line `width` pixels wide from `a` to `b` (device pixels).
    pub(crate) fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32) {
        if !(width > 0.0 && width <= 64.0) || a.iter().chain(&b).any(|v| !v.is_finite()) {
            return;
        }
        let [ax, ay] = a.map(|v| f64::from(v).clamp(-FAR, FAR));
        let [bx, by] = b.map(|v| f64::from(v).clamp(-FAR, FAR));
        let reach = f64::from(width) / 2.0 + 0.5;
        // Walk the longer axis (`m`), and across the line at each step (`n`).
        let steep = (by - ay).abs() > (bx - ax).abs();
        let (am, an, bm, bn) = if steep { (ay, ax, by, bx) } else { (ax, ay, bx, by) };
        let [cx0, cy0, cx1, cy1] = self.clip;
        let (m_lo, m_hi) = if steep { (cy0, cy1) } else { (cx0, cx1) };
        let (dm, dn) = (bm - am, bn - an);
        let slope = if dm == 0.0 { 0.0 } else { dn / dm };
        let spread = reach * (1.0 + slope * slope).sqrt();
        let len2 = dm * dm + dn * dn;
        let first = ((am.min(bm) - reach).floor() as i32).max(m_lo);
        let last = ((am.max(bm) + reach).ceil() as i32).min(m_hi);
        for m in first..last {
            let pm = f64::from(m) + 0.5;
            let along = pm.clamp(am.min(bm), am.max(bm));
            let centre = an + (along - am) * slope;
            for n in (centre - spread - 0.5).floor() as i32..=(centre + spread).ceil() as i32 {
                let pn = f64::from(n) + 0.5;
                let t = if len2 > 0.0 { (((pm - am) * dm + (pn - an) * dn) / len2).clamp(0.0, 1.0) } else { 0.0 };
                let d = (pm - am - t * dm).hypot(pn - an - t * dn);
                let cover = ((reach - d).clamp(0.0, 1.0) * 255.0).round() as u8;
                let (x, y) = if steep { (n, m) } else { (m, n) };
                self.mark(x, y, cover);
            }
        }
    }

    /// The pixels `[x0, y0, x1, y1]` at coverage `cover`.
    pub(crate) fn fill(&mut self, r: [i32; 4], cover: u8) {
        let [x0, y0, x1, y1] = self.clip;
        for y in r[1].max(y0)..r[3].min(y1) {
            for x in r[0].max(x0)..r[2].min(x1) {
                self.mark(x, y, cover);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn get(&self, x: i32, y: i32) -> u8 {
        self.tiles.get(&(x >> 4, y >> 4)).and_then(|t| t.get((((y & 15) << 4) | (x & 15)) as usize)).copied().unwrap_or(0)
    }

    /// The marked pixels, row by row from the top, neighbours of one coverage joined.
    pub(crate) fn runs(&self) -> Vec<Run> {
        let mut keys: Vec<(i32, i32)> = self.tiles.keys().copied().collect();
        keys.sort_unstable_by_key(|&(x, y)| (y, x));
        let mut out: Vec<Run> = Vec::new();
        for row in keys.chunk_by(|a, b| a.1 == b.1) {
            for line in 0..16 {
                for &(tx, ty) in row {
                    let y = (ty << 4) + line;
                    let Some(cells) = self.tiles.get(&(tx, ty)).and_then(|t| t.as_chunks::<16>().0.get(line as usize)) else { continue };
                    for (i, &cover) in (0..).zip(cells) {
                        let x = (tx << 4) + i;
                        match out.last_mut() {
                            _ if cover == 0 => {}
                            Some(r) if r.y == y && r.x1 == x && r.cover == cover => r.x1 = x + 1,
                            _ => out.push(Run { x0: x, x1: x + 1, y, cover }),
                        }
                    }
                }
            }
        }
        out
    }
}

/// Mark a Magnetic Lasso border and its fastening points (screen points): a 1 pt line, hollow
/// squares, and the newest point (the last of `anchors`) filled.
pub(crate) fn lasso(mask: &mut Mask, ppp: f32, border: &[Pos2], anchors: &[Pos2]) {
    if !(ppp.is_finite() && ppp > 0.0 && ppp <= 8.0) {
        return;
    }
    for w in border.windows(2) {
        if let [a, b] = w {
            mask.line([a.x * ppp, a.y * ppp], [b.x * ppp, b.y * ppp], ppp);
        }
    }
    let around = (AROUND * ppp).round() as i32;
    let inset = (around - (SQUARE * ppp).round() as i32) / 2;
    let edge = (ppp.round() as i32).max(1);
    for (i, p) in anchors.iter().enumerate() {
        if !(p.x.is_finite() && p.y.is_finite()) {
            continue;
        }
        let x0 = (p.x * ppp - around as f32 / 2.0).round() as i32;
        let y0 = (p.y * ppp - around as f32 / 2.0).round() as i32;
        let (x1, y1) = (x0.saturating_add(around), y0.saturating_add(around));
        mask.fill([x0, y0, x1, y1], HALO);
        let [x0, y0, x1, y1] = [x0.saturating_add(inset), y0.saturating_add(inset), x1.saturating_sub(inset), y1.saturating_sub(inset)];
        if i + 1 == anchors.len() {
            mask.fill([x0, y0, x1, y1], FULL);
        } else {
            mask.fill([x0, y0, x1, y0.saturating_add(edge)], FULL);
            mask.fill([x0, y1.saturating_sub(edge), x1, y1], FULL);
            mask.fill([x0, y0, x0.saturating_add(edge), y1], FULL);
            mask.fill([x1.saturating_sub(edge), y0, x1, y1], FULL);
        }
    }
}

/// Draw [`lasso`] with `painter`: by inverting what is beneath when `gpu` (after [`register`]),
/// else in black with a light halo.
pub(crate) fn paint(painter: &Painter, gpu: bool, border: &[Pos2], anchors: &[Pos2]) {
    if !gpu {
        two_tone(painter, border, anchors);
        return;
    }
    let ppp = painter.ctx().pixels_per_point();
    let rect = painter.clip_rect().intersect(painter.ctx().content_rect());
    if !rect.is_positive() {
        return;
    }
    let px = |v: f32| (v * ppp).round() as i32;
    let mut mask = Mask::new([px(rect.min.x), px(rect.min.y), px(rect.max.x), px(rect.max.y)]);
    lasso(&mut mask, ppp, border, anchors);
    let mut runs = mask.runs();
    runs.truncate(MAX_RUNS);
    if !runs.is_empty() {
        painter.add(egui_wgpu::Callback::new_paint_callback(rect, InvertCallback { runs, buffer: OnceLock::new() }));
    }
}

/// Without the GPU canvas the pixels beneath can't be read back: black, set off by a light halo.
fn two_tone(painter: &Painter, border: &[Pos2], anchors: &[Pos2]) {
    let halo = Color32::from_white_alpha(170);
    if border.len() >= 2 {
        painter.add(Shape::line(border.to_vec(), Stroke::new(3.0, halo)));
        painter.add(Shape::line(border.to_vec(), Stroke::new(1.0, Color32::BLACK)));
    }
    for (i, &p) in anchors.iter().enumerate() {
        let r = Rect::from_center_size(p, vec2(SQUARE, SQUARE));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, halo), StrokeKind::Outside);
        if i + 1 == anchors.len() {
            painter.rect_filled(r, 0.0, Color32::BLACK);
        } else {
            painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
        }
    }
}

struct InvertPipeline(wgpu::RenderPipeline);

/// Put the inverting pipeline in the renderer's resources.
pub(crate) fn register(rs: &RenderState) {
    let module = rs.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("pc_invert"), source: wgpu::ShaderSource::Wgsl(WGSL.into()) });
    let layout = rs.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("pc_invert"), ..Default::default() });
    // source × (1 − destination) + destination × (1 − source), the source grey being the cover.
    let color =
        wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDst, dst_factor: wgpu::BlendFactor::OneMinusSrc, operation: wgpu::BlendOperation::Add };
    let alpha = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
    let pipeline = rs.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("pc_invert"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 12,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32],
            })],
            compilation_options: Default::default(),
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format: rs.target_format,
                blend: Some(wgpu::BlendState { color, alpha }),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    });
    rs.renderer.write().callback_resources.insert(InvertPipeline(pipeline));
}

const WGSL: &str = r#"
struct V { @builtin(position) pos: vec4<f32>, @location(0) cover: f32 };
@vertex fn vs(@location(0) pos: vec2<f32>, @location(1) cover: f32) -> V {
    return V(vec4<f32>(pos, 0.0, 1.0), cover);
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> {
    return vec4<f32>(v.cover);
}
"#;

struct InvertCallback {
    runs: Vec<Run>,
    buffer: OnceLock<wgpu::Buffer>,
}

impl CallbackTrait for InvertCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let [sw, sh] = screen.size_in_pixels.map(|v| v.max(1) as f32);
        let mut data = Vec::with_capacity(self.runs.len().saturating_mul(6 * 12));
        for r in &self.runs {
            let (x0, x1) = (r.x0 as f32 / sw * 2.0 - 1.0, r.x1 as f32 / sw * 2.0 - 1.0);
            let (y0, y1) = (1.0 - r.y as f32 / sh * 2.0, 1.0 - (r.y as f32 + 1.0) / sh * 2.0);
            let cover = f32::from(r.cover) / 255.0;
            for [x, y] in [[x0, y0], [x1, y0], [x0, y1], [x0, y1], [x1, y0], [x1, y1]] {
                data.extend([x, y, cover].iter().flat_map(|v| v.to_ne_bytes()));
            }
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pc_invert"),
            size: data.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, &data);
        // `prepare` runs once per callback; a second buffer would be dropped unused.
        let _ = self.buffer.set(buffer);
        Vec::new()
    }

    fn paint(&self, info: egui::PaintCallbackInfo, pass: &mut wgpu::RenderPass<'static>, resources: &CallbackResources) {
        let (Some(pipeline), Some(buffer)) = (resources.get::<InvertPipeline>(), self.buffer.get()) else { return };
        let [sw, sh] = info.screen_size_px;
        let clip = info.clip_rect_in_pixels();
        if clip.width_px <= 0 || clip.height_px <= 0 || sw == 0 || sh == 0 {
            return;
        }
        // Vertices are whole-screen coordinates; the scissor does the clipping.
        pass.set_viewport(0.0, 0.0, sw as f32, sh as f32, 0.0, 1.0);
        pass.set_scissor_rect(clip.left_px.max(0) as u32, clip.top_px.max(0) as u32, clip.width_px as u32, clip.height_px as u32);
        pass.set_pipeline(&pipeline.0);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..(self.runs.len() as u32).saturating_mul(6), 0..1);
    }
}

#[cfg(test)]
mod tests {
    use egui::{Color32, pos2, vec2};
    use egui_kittest::Harness;

    use super::*;

    #[test]
    fn a_line_is_as_wide_as_asked_and_crisp_on_the_pixel_grid() {
        let mut m = Mask::new([0, 0, 100, 100]);
        m.line([10.0, 50.0], [40.0, 50.0], 2.0);
        assert_eq!([48, 49, 50, 51].map(|y| m.get(20, y)), [0, 255, 255, 0]);
        assert_eq!((m.get(5, 49), m.get(45, 49)), (0, 0), "it ends at its ends");
        // A vertical line one pixel wide, through pixel centres.
        m.line([70.5, 10.0], [70.5, 20.0], 1.0);
        assert_eq!([69, 70, 71].map(|x| m.get(x, 15)), [0, 255, 0]);
    }

    #[test]
    fn overlaps_keep_the_larger_coverage() {
        let mut m = Mask::new([0, 0, 100, 100]);
        m.fill([10, 45, 30, 55], HALO);
        m.line([0.0, 50.0], [60.0, 50.0], 2.0);
        m.fill([10, 45, 30, 55], HALO);
        assert_eq!((m.get(20, 49), m.get(20, 46), m.get(40, 49)), (FULL, HALO, FULL));
    }

    #[test]
    fn runs_cover_exactly_the_marked_pixels() {
        let mut m = Mask::new([0, 0, 100, 100]);
        m.fill([2, 3, 40, 5], FULL);
        m.fill([10, 3, 20, 4], HALO);
        m.fill([50, 3, 52, 4], HALO);
        assert_eq!(m.runs(), [Run { x0: 2, x1: 40, y: 3, cover: FULL }, Run { x0: 50, x1: 52, y: 3, cover: HALO }, Run { x0: 2, x1: 40, y: 4, cover: FULL }]);
    }

    #[test]
    fn only_the_newest_fastening_point_is_filled() {
        let mut m = Mask::new([0, 0, 200, 100]);
        lasso(&mut m, 2.0, &[], &[pos2(10.0, 10.0), pos2(30.0, 10.0)]);
        // The older point at device (20, 20): a 2 px ring 12 px across inside a faint 16 px square.
        assert_eq!((m.get(20, 20), m.get(14, 20), m.get(15, 20), m.get(25, 20)), (HALO, FULL, FULL, FULL));
        assert_eq!((m.get(12, 20), m.get(27, 20), m.get(11, 20), m.get(28, 20)), (HALO, HALO, 0, 0));
        // The newest at (60, 20) is filled.
        assert_eq!((m.get(60, 20), m.get(54, 20), m.get(52, 20)), (FULL, FULL, HALO));
    }

    #[test]
    fn hostile_coordinates_are_bounded_and_never_panic() {
        let mut m = Mask::new([0, 0, 50, 50]);
        m.line([-1e30, 5.0], [1e30, 5.0], 2.0);
        assert_eq!((m.get(25, 4), m.get(25, 5)), (FULL, FULL), "a line through the clip stays");
        m.line([f32::NAN, 0.0], [10.0, 10.0], 2.0);
        m.line([0.0, 20.0], [10.0, 20.0], f32::NAN);
        m.line([0.0, 30.0], [10.0, 30.0], f32::INFINITY);
        m.fill([i32::MIN, i32::MIN, i32::MAX, i32::MAX], HALO);
        assert_eq!(m.runs().iter().map(|r| i64::from(r.x1 - r.x0)).sum::<i64>(), 2500, "nothing outside the clip");
        lasso(&mut m, f32::NAN, &[pos2(f32::INFINITY, 0.0), pos2(1.0, 1.0)], &[pos2(f32::NAN, 0.0)]);
    }

    #[test]
    fn the_gpu_inverts_the_pixels_beneath() {
        let rs = std::panic::catch_unwind(|| egui_kittest::wgpu::create_render_state(crate::gpu_canvas::wgpu_setup(), Default::default()));
        let Ok(rs) = rs else {
            eprintln!("skipping inversion readback: no GPU adapter");
            return;
        };
        register(&rs);
        let mut h = Harness::builder().with_size(vec2(100.0, 60.0)).renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs)).build_ui(|ui| {
            let p = ui.painter();
            p.rect_filled(egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(50.0, 60.0)), 0.0, Color32::WHITE);
            p.rect_filled(egui::Rect::from_min_max(pos2(50.0, 0.0), pos2(100.0, 60.0)), 0.0, Color32::BLACK);
            paint(p, true, &[pos2(10.0, 30.5), pos2(90.0, 30.5)], &[]);
        });
        h.run();
        let image = h.render().unwrap();
        let grey = |x: u32, y: u32| image.get_pixel(x, y).0[0];
        assert_eq!((grey(30, 30), grey(70, 30)), (0, 255), "black on white, white on black");
        assert_eq!((grey(30, 25), grey(70, 25)), (255, 0), "the rest is untouched");
    }
}
