//! Render the default 3D figure to PPM files, to look at the built-in body:
//! `cargo run --release -p prism-algo --example figure_preview -- OUT_DIR`.
use prism_algo::figure3d::{self, RenderOptions, math::axis_angle};
use prism_color::PixelFormat;
use prism_doc::figure::{Figure, FigureScene, standing_figure};
use prism_geom::Rect;
use prism_raster::Interrupt;
use std::io::Write;

fn turn(f: &mut Figure, name: &str, axis: [f64; 3], degrees: f64) {
    if let Some(j) = f.root.find_mut(name) {
        j.rotation = axis_angle(axis, degrees.to_radians());
    }
}

fn shot(dir: &str, name: &str, figure: Figure, yaw: f64, pitch: f64) -> Result<(), String> {
    shot_at(dir, name, figure, yaw, pitch, None)
}

/// `close`: look at this joint from this far (centimetres) instead of framing the figure.
fn shot_at(dir: &str, name: &str, figure: Figure, yaw: f64, pitch: f64, close: Option<(&str, f64)>) -> Result<(), String> {
    let (w, h) = (700, 1000);
    let at = close.and_then(|(j, _)| figure3d::skeleton::pose(&figure).into_iter().find(|p| p.name == j).map(|p| p.pos));
    let mut scene = FigureScene { figures: vec![figure], ..Default::default() };
    figure3d::frame(&mut scene, &[], [f64::from(w) / 2.0, f64::from(h) / 2.0], f64::from(h) * 0.9, true)?;
    scene.camera.yaw += yaw;
    scene.camera.pitch = pitch;
    if let (Some(at), Some((_, d))) = (at, close) {
        scene.camera.target = at;
        scene.camera.distance = d;
    }
    let t = std::time::Instant::now();
    let out = figure3d::render(&scene, &[], PixelFormat::RGBA8, Rect::new(0, 0, w, h), RenderOptions::default(), &Interrupt::NONE)?;
    eprintln!("{name}: {:?}", t.elapsed());
    let mut bytes = format!("P6 {w} {h} 255\n").into_bytes();
    let mut px = [0.0f32; 4];
    for y in 0..h {
        for x in 0..w {
            out.read_pixel(x, y, &mut px);
            // Over white.
            bytes.extend(px.iter().take(3).map(|c| ((c * px[3] + (1.0 - px[3])).clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
        }
    }
    std::fs::File::create(format!("{dir}/{name}.ppm")).and_then(|mut f| f.write_all(&bytes)).map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    shot(&dir, "front", standing_figure(), 0.0, 0.0)?;
    shot(&dir, "quarter", standing_figure(), 35.0, 10.0)?;
    shot(&dir, "side", standing_figure(), 90.0, 0.0)?;
    shot(&dir, "side80", standing_figure(), 80.0, 0.0)?;
    shot(&dir, "back", standing_figure(), 180.0, 0.0)?;
    shot(&dir, "top", standing_figure(), 180.0, 80.0)?;
    let mut t = standing_figure();
    turn(&mut t, "leftarm_bb_", [0.0, 0.0, 1.0], 77.0);
    turn(&mut t, "rightarm_bb_", [0.0, 0.0, 1.0], -77.0);
    shot(&dir, "tback", t, 180.0, 0.0)?;
    let mut f = standing_figure();
    turn(&mut f, "leftarm_bb_", [0.0, 0.0, 1.0], 70.0);
    turn(&mut f, "leftforearm_bb_", [1.0, 0.0, 0.0], -90.0);
    turn(&mut f, "rightarm_bb_", [1.0, 0.0, 0.0], -80.0);
    turn(&mut f, "rightforearm_bb_", [1.0, 0.0, 0.0], -60.0);
    turn(&mut f, "leftupleg_bb_", [1.0, 0.0, 0.0], -70.0);
    turn(&mut f, "leftleg_bb_", [1.0, 0.0, 0.0], 90.0);
    turn(&mut f, "head_bb_", [0.0, 1.0, 0.0], 35.0);
    turn(&mut f, "spine1_bb_", [1.0, 0.0, 0.0], 15.0);
    shot(&dir, "posed", f.clone(), 30.0, 8.0)?;
    shot(&dir, "posed_back", f, 200.0, 8.0)?;
    use figure3d::hand::{Closed, HandSetup, Side, set_hand};
    for (name, weights) in [("rest", None), ("flat", Some([1.0, 0.0, 0.0])), ("spread", Some([0.0, 1.0, 0.0])), ("fist", Some([0.0, 0.0, 1.0])), ("half", Some([0.5, 0.0, 0.5]))] {
        let mut f = standing_figure();
        turn(&mut f, "leftarm_bb_", [0.0, 0.0, 1.0], 80.0);
        if let Some(weights) = weights {
            set_hand(&mut f, Side::Left, &HandSetup { weights, closed: Closed::Fist, locked: [false; 5] })?;
        }
        shot_at(&dir, &format!("hand_{name}_palm"), f.clone(), 0.0, -70.0, Some(("lefthandmiddle1_bb_", 60.0)))?;
        shot_at(&dir, &format!("hand_{name}_back"), f, 0.0, 70.0, Some(("lefthandmiddle1_bb_", 60.0)))?;
    }
    Ok(())
}
