//! Render the full Prism UI offscreen (no window, no focus stealing) and save a PNG.
//!
//! ```sh
//! cargo run --release -p prism-ui-egui --example snapshot -- \
//!     --out ui.png --size 1440x900 --scale 2 --open photo.jpg \
//!     --script '[["ui.set", {"tool": "type"}], ["ui.menu.invoke", {"id": "image.imageSize"}]]'
//! ```
//!
//! `--safe-gpu` draws the canvas on the CPU path, like the app's `--safe-gpu` launch.
//! `--custom-titlebar` draws the Windows/FreeBSD title bar (caption buttons in the top bar).
//!
//! `--monitor 1366x768 --window-top 31` simulates the display the window is on (in points) and
//! where its content starts on it, e.g. a window running under a Windows taskbar.
//!
//! `--script` is a JSON array of `[method, params]` control-protocol calls (see
//! docs/control-protocol.md), applied in order with a few frames between them.
//! `--right-click-at X,Y` opens a screen-space context menu after the script, including panel
//! and document-tab menus that are outside the document-coordinate control pointer.
//! `--drag-from X,Y --drag-to X,Y` holds a screen-space drag for transient-preview QA.
//! `--cursor-pack DIR --hover-at X,Y` paints optional cursor artwork for offscreen review.
//! `--click-at X,Y` opens a screen-space menu (for example the top Select menu) after the script.
//! `--update-offer VERSION` fakes an update server offering VERSION, so the launch check pops up
//! the "Do you want to update now?" dialog with three sample changes (`--update-no-notes`: a feed
//! that lists none). `--update-offer none` reports no update,
//! `--update-offer offline` a failed check. Confirming the dialog (`ui.dialog.confirm`) shows a
//! download stopped at 43%; `--update-ready` finishes it at once.

use prism_ui_egui::control::{ControlRequest, Outcome, handle};
use prism_ui_egui::update_ui::{Offer, UpdateEvent, Updater};
use prism_ui_egui::{PrismApp, Services};
use serde_json::Value;

/// `--update-offer`: every check finds `version` as an installable update.
struct FakeUpdater {
    version: String,
    /// The download completes instead of stopping part-way.
    ready: bool,
    /// The feed lists what changed.
    notes: bool,
    events: Vec<UpdateEvent>,
}

impl Updater for FakeUpdater {
    fn check(&mut self) {
        let mut offer = Offer {
            version: self.version.clone(),
            current: prism_engine::build_info::VERSION.into(),
            notes_url: Some("https://example.com/notes".into()),
            notes: [
                (
                    "ko",
                    [
                        "업데이트가 올라오면 실행할 때마다 알려 줘요.",
                        "소프트웨어 업데이트 창이 별도 창으로 떠서 어디로든 옮길 수 있어요.",
                        "회전 보기 커서와 나침반이 Photoshop과 같아졌어요.",
                    ],
                ),
                (
                    "en",
                    [
                        "Prism tells you about an update at every launch.",
                        "Software Update is a window of its own that you can move anywhere.",
                        "Rotate View has Photoshop's cursor and compass.",
                    ],
                ),
            ]
            .into_iter()
            .map(|(lang, lines)| (lang.to_string(), lines.iter().map(|l| l.to_string()).collect()))
            .collect(),
            can_install: true,
            ..Default::default()
        };
        if !self.notes {
            offer.notes.clear();
        }
        self.events.push(UpdateEvent::Checked(match self.version.as_str() {
            "none" => Ok(None),
            "offline" => Err("couldn't reach the update server: no connection".into()),
            _ => Ok(Some(offer)),
        }));
    }
    fn download(&mut self) {
        self.events.push(if self.ready { UpdateEvent::Ready } else { UpdateEvent::Progress { received: 12_274_000, total: 28_544_573 } });
    }
    fn cancel(&mut self) {}
    fn poll(&mut self) -> Vec<UpdateEvent> {
        std::mem::take(&mut self.events)
    }
    fn install_on_exit(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = arg(&args, "--out").unwrap_or_else(|| "snapshot.png".into());
    let (w, h) = arg(&args, "--size")
        .and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?))))
        .unwrap_or((1440.0, 900.0));
    let scale: f32 = arg(&args, "--scale").and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let script: Vec<(String, Value)> =
        arg(&args, "--script").map(|s| serde_json::from_str::<Vec<(String, Value)>>(&s).expect("--script must be [[method, params], …]")).unwrap_or_default();

    let mut services = Services {
        import: Some(Box::new(|name: &str, bytes: &[u8]| prism_io::import(name, bytes).map(|r| (r.document, r.warnings)).map_err(|e| e.to_string()))),
        export: Some(Box::new(|doc: &prism_doc::Document, path: &str, settings: &prism_ui_egui::ExportSettings| {
            let mut opts = prism_io::ExportOptions::default();
            if let Some(q) = settings.jpeg_quality {
                opts.encode.jpeg_quality = q;
            }
            opts.encode.jpeg_chroma_subsampling = !settings.jpeg_chroma_444;
            opts.encode.jpeg_format = settings.jpeg_format;
            opts.matte = settings.matte;
            opts.encode.webp_lossless = settings.webp_lossless;
            if let Some(q) = settings.webp_quality {
                opts.encode.webp_quality = q;
            }
            prism_io::export(doc, path, &opts).map(|r| (r.bytes, r.warnings)).map_err(|e| e.to_string())
        })),
        write: Some(Box::new(|path: &str, bytes: &[u8]| prism_format::atomic_write(std::path::Path::new(path), bytes).map_err(|e| e.to_string()))),
        ..Default::default()
    };
    if let Some(version) = arg(&args, "--update-offer") {
        let ready = args.iter().any(|a| a == "--update-ready");
        let notes = !args.iter().any(|a| a == "--update-no-notes");
        services.updater = Some(Box::new(FakeUpdater { version, ready, notes, events: Vec::new() }));
    }
    let open = arg(&args, "--open");
    let cursor_pack = arg(&args, "--cursor-pack");
    let safe_gpu = args.iter().any(|a| a == "--safe-gpu");
    // `--background-jobs`: long commands run as background jobs, as in the desktop app (#210).
    let background_jobs = args.iter().any(|a| a == "--background-jobs");
    let custom_titlebar = args.iter().any(|a| a == "--custom-titlebar");
    // `--settle-ms N`: keep rendering frames for N ms before the capture (e.g. mid-job).
    let settle_ms: u64 = arg(&args, "--settle-ms").and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut harness =
        egui_kittest::Harness::builder().with_size(egui::vec2(w, h)).with_pixels_per_point(scale).with_max_steps(64).wgpu().build_eframe(move |cc| {
            PrismApp::setup_context(&cc.egui_ctx, Default::default());
            if let Some(path) = &cursor_pack
                && let Err(error) = prism_ui_egui::cursor_pack::install(&cc.egui_ctx, std::path::Path::new(path), true)
            {
                eprintln!("cursor pack: {error}");
            }
            let mut app = PrismApp::new(prism_engine::Session::new(), services);
            app.background_jobs = background_jobs;
            app.custom_titlebar = custom_titlebar;
            // `--safe-gpu`: the CPU canvas, as the desktop app's `--safe-gpu` launch.
            if safe_gpu {
                app.perf.gpu_info.selected = "cpu".into();
                app.perf.gpu_info.canvas = "cpu".into();
                app.perf.gpu_info.fallback = Some("--safe-gpu: CPU renderer for this launch".into());
                if let Some(rs) = cc.wgpu_render_state.as_ref() {
                    app.perf.gpu_info.set_adapter(&rs.adapter.get_info());
                }
            } else if let Some(rs) = cc.wgpu_render_state.as_ref() {
                app.set_wgpu(rs.clone());
            }
            if let Some(path) = &open {
                app.open_path(path).expect("open --open file");
            }
            app
        });
    if let Some((mw, mh)) = arg(&args, "--monitor").and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))) {
        let top: f32 = arg(&args, "--window-top").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let v = harness.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default();
        v.monitor_size = Some(egui::vec2(mw, mh));
        v.inner_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, top), egui::vec2(w, h)));
        v.maximized = Some(false);
    }
    harness.run_steps(4);
    let ctx = harness.ctx.clone();
    let timing = std::env::var_os("SNAPSHOT_TIMING").is_some();
    for (method, params) in script {
        let t0 = std::time::Instant::now();
        let label = format!("{method} {}", params.get("command").and_then(Value::as_str).unwrap_or(""));
        let (req, _rx) = ControlRequest::new(&method, params);
        let outcome = handle(harness.state_mut(), &ctx, &req);
        if let Outcome::Done(v) = &outcome
            && v.get("ok") == Some(&Value::Bool(false))
        {
            eprintln!("{method}: {v}");
        }
        // The harness doesn't call raw_input_hook: feed queued synthetic input step by step.
        loop {
            let step = harness.state_mut().take_synthetic_step();
            if step.is_empty() {
                break;
            }
            for e in step {
                harness.event(e);
            }
            harness.step();
        }
        harness.run_steps(4);
        if timing {
            eprintln!("{:>8.1} ms  {label}", t0.elapsed().as_secs_f64() * 1000.0);
        }
    }
    for (flag, button) in [("--click-at", egui::PointerButton::Primary), ("--right-click-at", egui::PointerButton::Secondary)] {
        let Some((x, y)) = arg(&args, flag).and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?)))) else {
            continue;
        };
        let pos = egui::pos2(x, y);
        harness.event(egui::Event::PointerMoved(pos));
        harness.step();
        harness.event(egui::Event::PointerButton { pos, button, pressed: true, modifiers: egui::Modifiers::NONE });
        harness.step();
        harness.event(egui::Event::PointerButton { pos, button, pressed: false, modifiers: egui::Modifiers::NONE });
        harness.run_steps(4);
    }
    if let Some((x, y)) = arg(&args, "--hover-at").and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?)))) {
        harness.event(egui::Event::PointerMoved(egui::pos2(x, y)));
        harness.run_steps(3);
    }
    // Hold a real tab drag for visual review of its detach placeholder; release is deliberately
    // omitted, so the offscreen snapshot captures the same transient frame as a mouse drag.
    if let Some((x, y)) = arg(&args, "--drag-to").and_then(|s| s.split_once(',').and_then(|(x, y)| Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))))
        && let Some(start) =
            arg(&args, "--drag-from").and_then(|s| s.split_once(',').and_then(|(x, y)| Some(egui::pos2(x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))))
    {
        harness.event(egui::Event::PointerMoved(start));
        harness.step();
        harness.event(egui::Event::PointerButton { pos: start, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        harness.step();
        harness.event(egui::Event::PointerMoved(egui::pos2(x, y)));
        harness.step();
    }
    let t_settle = std::time::Instant::now();
    while t_settle.elapsed() < std::time::Duration::from_millis(settle_ms) {
        harness.step();
    }
    // Let fade animations settle.
    for _ in 0..12 {
        harness.step();
    }
    let (req, _rx) = ControlRequest::new("ui.inspect", Value::Null);
    if let Outcome::Done(v) = handle(harness.state_mut(), &ctx, &req) {
        println!("perf: {}", v["result"]["perf"]["timings"]);
    }
    println!(
        "language: {}",
        serde_json::json!({"preference": harness.state().session.prefs().interface.language, "resolved": prism_ui_egui::i18n::current().code()})
    );
    let img = harness.render().expect("render");
    img.save(&out).expect("save png");
    println!("wrote {out} ({}×{})", img.width(), img.height());
}
