//! A `ui.screenshot` whose capture never arrives (the window isn't on screen) is answered with an
//! error and forgotten, and waiting for it doesn't draw frame after frame.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use egui_kittest::{Harness, LazyRenderer};
use serde_json::json;

use crate::PrismApp;
use crate::control::{ControlRequest, ControlResponse};

/// A window that is never on screen. The harness renders and delivers captures itself, so give it a
/// renderer that can't: one with nothing to build.
fn no_screen() -> LazyRenderer {
    LazyRenderer::Uninitialized { textures_delta: Default::default(), builder: None }
}

/// The app with one `ui.screenshot` request queued.
fn asking(deadline: Option<Instant>) -> (Harness<'static, PrismApp>, Receiver<ControlResponse>) {
    let (tx, rx) = channel();
    let (mut request, reply) = ControlRequest::new("ui.screenshot", json!({}));
    request.deadline = deadline;
    tx.send(request).unwrap();
    let harness = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).with_step_dt(1.0 / 60.0).renderer(no_screen()).build_eframe(move |cc| {
        PrismApp::setup_context(&cc.egui_ctx, crate::theme::ThemeKind::ALL[0]);
        PrismApp::new(prism_engine::Session::new(), Default::default()).with_control(rx)
    });
    (harness, reply)
}

fn step_in_real_time(h: &mut Harness<'static, PrismApp>) {
    std::thread::sleep(Duration::from_millis(10));
    h.step();
}

#[test]
fn a_capture_that_never_arrives_is_answered_with_an_error_and_forgotten() {
    let (mut h, reply) = asking(Some(Instant::now() + Duration::from_secs(2)));
    let give_up = Instant::now() + Duration::from_secs(8);
    let answer = loop {
        step_in_real_time(&mut h);
        if let Ok(answer) = reply.try_recv() {
            break answer;
        }
        assert!(Instant::now() < give_up, "no answer to ui.screenshot");
    };
    assert_eq!(answer["ok"], false);
    assert!(answer["error"].as_str().is_some_and(|e| e.contains("screenshot")), "{answer}");
    assert!(h.state().pending_screenshots.is_empty());
    assert!(h.state().queued_screenshots.is_empty());
}

#[test]
fn waiting_for_a_capture_does_not_draw_frame_after_frame() {
    let (mut h, _reply) = asking(None);
    let give_up = Instant::now() + Duration::from_secs(5);
    while h.state().pending_screenshots.is_empty() || !h.state().queued_screenshots.is_empty() {
        assert!(Instant::now() < give_up, "the capture was never asked for");
        step_in_real_time(&mut h);
    }
    for _ in 0..10 {
        step_in_real_time(&mut h);
    }
    assert_eq!(h.state().pending_screenshots.len(), 1, "still waiting");
    let delay = h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.repaint_delay);
    assert!(delay.is_some_and(|d| d >= Duration::from_millis(50)), "next frame after {delay:?}");
}

#[test]
fn a_request_without_a_deadline_still_gives_up() {
    let (mut h, reply) = asking(None);
    step_in_real_time(&mut h);
    let wait = h.state().pending_screenshots.first().map(|(.., expiry)| expiry.saturating_duration_since(Instant::now()));
    assert!(wait.is_some_and(|w| w <= crate::SCREENSHOT_TIMEOUT), "{wait:?}");
    // Skip the wait.
    for (.., expiry) in &mut h.state_mut().pending_screenshots {
        *expiry = Instant::now();
    }
    step_in_real_time(&mut h);
    assert_eq!(reply.try_recv().ok().map(|a| a["ok"].clone()), Some(json!(false)));
    assert!(h.state().pending_screenshots.is_empty());
    assert!(h.state().queued_screenshots.is_empty());
}
