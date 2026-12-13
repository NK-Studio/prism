//! How long closing takes to show on screen, in real windows (ignored: it opens them).
//!
//! `cargo test -p prism --bin prism --profile fast close_timing -- --ignored --nocapture --test-threads 1`
//!
//! Prints the time from the close request until the unsaved-changes prompt is visible, and
//! until the window is gone when there is nothing to ask (`PRISM_CLOSE_DIRTY` unset).

use std::sync::mpsc;
use std::time::{Duration, Instant};

use prism_engine::Session;
use prism_ui_egui::{PrismApp, Services};
use serde_json::json;
use winit::platform::windows::EventLoopBuilderExtWindows as _;

/// Frames before the close request: fonts, panels and the first layout settle.
const WARM_UP: u32 = 60;

struct Probe {
    app: PrismApp,
    frames: u32,
    asked: mpsc::Sender<Instant>,
}

impl eframe::App for Probe {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.frames += 1;
        if self.frames < WARM_UP {
            ctx.request_repaint();
        } else if self.frames == WARM_UP {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            let _ = self.asked.send(Instant::now());
        }
        self.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }
}

/// This process's visible windows of some size (not the IME's and the like).
fn visible_windows() -> usize {
    let mut n = 0;
    let _ = winsafe::EnumWindows(|h| {
        let ours = h.GetWindowThreadProcessId().1 == std::process::id() && h.IsWindowVisible();
        n += usize::from(ours && h.GetWindowRect().is_ok_and(|r| r.right - r.left > 60));
        true
    });
    n
}

/// One event loop per process, so one case per run: `PRISM_CLOSE_DIRTY=1` for the prompt.
#[test]
#[ignore = "opens windows"]
fn closing_shows_at_once() {
    let dirty = std::env::var_os("PRISM_CLOSE_DIRTY").is_some();
    let (asked, when) = mpsc::channel::<Instant>();
    let watcher = std::thread::spawn(move || {
        let start = when.recv().unwrap();
        // The prompt appears beside the window, or the window goes.
        let wanted = if dirty { 2 } else { 0 };
        while visible_windows() != wanted {
            assert!(start.elapsed() < Duration::from_secs(5), "nothing changed on screen");
            std::thread::sleep(Duration::from_micros(500));
        }
        println!("{}: {:.1} ms", if dirty { "prompt visible" } else { "window gone" }, start.elapsed().as_secs_f64() * 1000.0);
        if dirty {
            // Nobody answers the prompt, so the event loop would never return.
            std::process::exit(0);
        }
    });
    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(|b| {
            b.with_any_thread(true);
        })),
        // Never the user's own saved layout.
        persistence_path: Some(std::env::temp_dir().join("prism-close-timing.ron")),
        ..super::native_options(false)
    };
    eframe::run_native(
        "Prism close timing",
        options,
        Box::new(move |cc| {
            let services = Services {
                window_opacity: Some(crate::window_opacity::service()),
                instant_window: Some(Box::new(crate::window_opacity::no_transitions)),
                ..Default::default()
            };
            let mut app = PrismApp::new(Session::new(), services);
            app.run("file.new", json!({"width": 2000, "height": 2000}))?;
            if dirty {
                app.run("layer.new.layer", json!({}))?;
            }
            if let Some(rs) = cc.wgpu_render_state.clone() {
                app.set_wgpu(rs);
            }
            Ok(Box::new(Probe { app, frames: 0, asked }))
        }),
    )
    .unwrap();
    watcher.join().unwrap();
}
