//! Safe Win32 window opacity for the document docking preview (including caption buttons) and
//! the unsaved-changes prompt's fade between documents; and dialogs without the system's fade.
use prism_ui_egui::WindowOpacityFn;
use winsafe::{HWND, co};

/// Turns off the system's fade when the window `ctx` draws in opens or closes. Cosmetic: a window
/// that isn't found keeps the system's animation.
pub fn no_transitions(ctx: &egui::Context) {
    let key = egui::Id::new(("eframe-native-window", ctx.viewport_id()));
    let Some(window) = ctx.data(|d| d.get_temp::<std::sync::Weak<winit::window::Window>>(key)).and_then(|w| w.upgrade()) else { return };
    // On Windows winit's id is the window handle; matching it among this process's own windows
    // needs no raw pointer.
    let id = u64::from(window.id());
    let _ = winsafe::EnumWindows(|h| {
        if h.ptr() as u64 != id {
            return true;
        }
        if let Err(e) = h.DwmSetWindowAttribute(winsafe::DwmAttr::TransitionsForceDisabled(true)) {
            log::debug!("window transitions: {e}");
        }
        false
    });
}

pub fn service() -> WindowOpacityFn {
    // Only faded windows are retained; restoring releases the association. Preserve pre-existing
    // extended styles, and never enumerate or change another process's windows.
    let mut windows = std::collections::HashMap::<egui::ViewportId, (HWND, bool)>::new();
    Box::new(move |ctx, opacity| {
        let id = ctx.viewport_id();
        let known = windows.remove(&id).filter(|(h, _)| h.IsWindow() && h.GetWindowThreadProcessId().1 == std::process::id());
        let found = known.or_else(|| {
            let expected = ctx.input(|i| i.viewport().outer_rect)? * ctx.pixels_per_point();
            let mut found = None;
            let _ = winsafe::EnumWindows(|h| {
                if h.GetWindowThreadProcessId().1 != std::process::id() {
                    return true;
                }
                let matches = h.IsWindowVisible()
                    && h.GetWindowRect().is_ok_and(|r| {
                        let actual = egui::Rect::from_min_max(egui::pos2(r.left as f32, r.top as f32), egui::pos2(r.right as f32, r.bottom as f32));
                        (actual.min - expected.min).length() < 3.0 && (actual.size() - expected.size()).length() < 3.0
                    });
                if matches {
                    let was_layered = h.style_ex().has(co::WS_EX::LAYERED);
                    found = Some((h, was_layered));
                    return false;
                }
                true
            });
            found
        });
        let Some((window, was_layered)) = found else { return false };
        let opacity = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 1.0 };
        window.set_style_ex(window.style_ex() | co::WS_EX::LAYERED);
        if let Err(e) = window.SetLayeredWindowAttributes(winsafe::COLORREF::from_rgb(0, 0, 0), (opacity * 255.0).round() as u8, co::LWA::ALPHA) {
            if !was_layered {
                window.set_style_ex(window.style_ex() & !co::WS_EX::LAYERED);
            }
            log::warn!("document window opacity: {e}");
            return false;
        }
        if opacity == 1.0 {
            if !was_layered {
                window.set_style_ex(window.style_ex() & !co::WS_EX::LAYERED);
            }
            windows.remove(&id);
        } else {
            windows.insert(id, (window, was_layered));
        }
        true
    })
}
