//! A modal that floats in a borderless OS window of its own, above Prism's document windows,
//! instead of inside one window (where it would be clipped to that window and hidden behind
//! floating documents). Sized to its contents and opened centred over the window it came from.

use crate::PrismApp;

/// Shows `viewport` from its host window's `ctx`. `add` draws the contents into the new window's
/// context and returns the area they cover once laid out (`None` during a sizing pass). Headless
/// and embedded contexts have no OS windows: there `add` draws into `ctx` itself.
pub fn show(
    app: &mut PrismApp,
    ctx: &egui::Context,
    key: egui::Id,
    viewport: egui::ViewportId,
    title: String,
    add: impl FnMut(&mut PrismApp, &egui::Context) -> Option<egui::Rect>,
) {
    show_impl(app, ctx, key, viewport, title, Chrome::Borderless, add);
}

/// [`show`] for a window that is one of the system's own (File › New, as in Photoshop): on macOS
/// it wears the system's title bar (the title centred, the traffic lights, rounded corners, moved
/// by its title bar), in the theme's light or dark appearance; the close button is live (its click
/// is the window's close request, for `add` to read and cancel on), minimise and zoom are off.
/// The contents then draw no title row of their own ([`system_title_bar`]). Elsewhere it is the
/// same borderless window as [`show`].
pub fn show_titled(
    app: &mut PrismApp,
    ctx: &egui::Context,
    key: egui::Id,
    viewport: egui::ViewportId,
    title: String,
    add: impl FnMut(&mut PrismApp, &egui::Context) -> Option<egui::Rect>,
) {
    show_impl(app, ctx, key, viewport, title, Chrome::SystemTitle, add);
}

/// [`show_titled`] with the title drawn by the contents, centred as Photoshop's dialogs have it
/// (Layer Style): on macOS the system's window buttons stay (close live, minimise and zoom off)
/// over a transparent title bar, and the contents draw their own title band under them,
/// [`BUTTONS_BAR_H`] tall so the buttons sit centred on it. Elsewhere the same borderless window
/// as [`show`].
pub fn show_with_buttons(
    app: &mut PrismApp,
    ctx: &egui::Context,
    key: egui::Id,
    viewport: egui::ViewportId,
    title: String,
    add: impl FnMut(&mut PrismApp, &egui::Context) -> Option<egui::Rect>,
) {
    show_impl(app, ctx, key, viewport, title, Chrome::Buttons, add);
}

/// The height of macOS's title bar, where a [`show_with_buttons`] window's buttons sit.
pub const BUTTONS_BAR_H: f32 = 32.0;

/// Whether a [`show_titled`] window's contents sit under the system's title bar (macOS, in a
/// window of its own: `own_window`), so they draw none themselves.
pub fn system_title_bar(own_window: bool) -> bool {
    own_window && cfg!(target_os = "macos")
}

/// Whether a [`show_with_buttons`] window's contents have the system's window buttons over their
/// title band (macOS, in a window of its own), so they leave those to the system.
pub fn system_buttons(own_window: bool) -> bool {
    own_window && cfg!(target_os = "macos")
}

/// How much of the system's window a floating modal shows on macOS.
#[derive(Clone, Copy, PartialEq)]
enum Chrome {
    /// None: the contents are the whole window.
    Borderless,
    /// The system's title bar with its title and buttons.
    SystemTitle,
    /// The system's buttons over the contents' own title band.
    Buttons,
}

fn show_impl(
    app: &mut PrismApp,
    ctx: &egui::Context,
    key: egui::Id,
    viewport: egui::ViewportId,
    title: String,
    chrome: Chrome,
    mut add: impl FnMut(&mut PrismApp, &egui::Context) -> Option<egui::Rect>,
) {
    if ctx.embed_viewports() {
        add(app, ctx);
        return;
    }
    let measured: Option<egui::Vec2> = ctx.data(|m| m.get_temp(key.with("size")));
    let position = match ctx.data(|m| m.get_temp::<egui::Pos2>(key.with("pos"))) {
        Some(p) => p,
        None => {
            let host = ctx
                .input(|i| i.viewport().outer_rect)
                .filter(|r| r.is_finite())
                .unwrap_or(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)));
            match measured {
                // Centred once its real size is known; until then it is hidden.
                Some(size) => {
                    let p = (host.center() - size / 2.0).max(egui::pos2(host.left().min(0.0), 24.0));
                    ctx.data_mut(|m| m.insert_temp(key.with("pos"), p));
                    p
                }
                None => host.center(),
            }
        }
    };
    // macOS: a titled window with its title bar and buttons hidden and the content under it, for
    // the system's rounded corners and shadow (or with them shown, or only the buttons shown over
    // the content). Elsewhere a plain borderless window.
    let mac = cfg!(target_os = "macos");
    let system_bar = mac && chrome == Chrome::SystemTitle;
    let buttons = mac && chrome != Chrome::Borderless;
    let builder = egui::ViewportBuilder::default()
        .with_title(title)
        .with_decorations(mac)
        .with_fullsize_content_view(mac && !system_bar)
        .with_titlebar_shown(system_bar)
        .with_title_shown(system_bar)
        .with_titlebar_buttons_shown(buttons)
        .with_resizable(false)
        .with_taskbar(false)
        .with_minimize_button(false)
        .with_maximize_button(false)
        .with_inner_size(measured.unwrap_or(egui::vec2(380.0, 200.0)))
        .with_position(position)
        .with_visible(measured.is_some())
        .with_window_level(crate::doc_windows::dialog_level(app, ctx));
    let mut relayout = false;
    ctx.show_viewport_immediate(viewport, builder, |ui, _| {
        let child = ui.ctx().clone();
        // Windows fades a new window in over about 125 ms: set while it is still hidden.
        if measured.is_none()
            && let Some(instant) = app.services.instant_window.as_mut()
        {
            instant(&child);
        }
        app.collect_screenshots(&child);
        crate::native_list::allow(&child, app.services.popup_list.is_some() && !app.automation_input);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |_| {});
        if child.input(|i| i.viewport().close_requested()) {
            child.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if buttons {
            // The system's title bar and buttons in the theme's appearance (a dark bar over
            // Prism's dark themes even when macOS is light), sent when it changes.
            let theme = if crate::theme::Tokens::get(&child).dark() { egui::SystemTheme::Dark } else { egui::SystemTheme::Light };
            let sent = key.with("theme");
            if child.data(|m| m.get_temp::<egui::SystemTheme>(sent)) != Some(theme) {
                child.data_mut(|m| m.insert_temp(sent, theme));
                child.send_viewport_cmd(egui::ViewportCommand::SetTheme(theme));
            }
        }
        let size = add(app, &child).map(|r| r.size().round()).filter(|s| s.is_finite() && s.x >= 1.0 && s.y >= 1.0);
        if let Some(size) = size
            && measured != Some(size)
        {
            child.data_mut(|m| m.insert_temp(key.with("size"), size));
            child.request_repaint();
        }
        relayout = measured.is_none() || size.is_some_and(|s| measured != Some(s));
    });
    if relayout {
        // The host draws the next frame, not the window: eframe holds a hidden window's repaints
        // back by 100 ms, so each step of laying it out unseen would delay it that much.
        ctx.request_repaint();
    }
}

/// Whether the window shown under `key` has been laid out (and so is visible).
pub fn measured(ctx: &egui::Context, key: egui::Id) -> bool {
    ctx.data(|m| m.get_temp::<egui::Vec2>(key.with("size"))).is_some()
}

/// The frame of a modal drawn in its own window: the OS window is its edge, so no shadow or
/// rounding to clip. On macOS the window draws its own rounded border too.
pub fn frame(ctx: &egui::Context) -> egui::Frame {
    let frame = egui::Frame::popup(&ctx.global_style()).shadow(egui::Shadow::NONE).corner_radius(0);
    if cfg!(target_os = "macos") { frame.stroke(egui::Stroke::NONE) } else { frame }
}

/// The modal's area pinned to the window's top-left corner.
pub fn area(id: egui::Id) -> egui::Area {
    egui::Modal::default_area(id).anchor(egui::Align2::LEFT_TOP, egui::Vec2::ZERO)
}

/// A drag that started on the title row moves the whole OS window.
pub fn drag_window(ctx: &egui::Context, title: &egui::Response) {
    if title.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// The title row of a dialog window without the system's title bar (off macOS, and headless): the
/// name centred over a hairline, with Close at the right off macOS. Returns the row, which drags
/// the window, and whether Close was clicked.
pub fn title_row(ui: &mut egui::Ui, title: &str, id: egui::Id) -> (egui::Response, bool) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    let galley = ui.painter().layout_no_wrap(title.to_owned(), crate::theme::semibold(13.0), t.text);
    ui.painter().galley(bar.center() - galley.size() / 2.0, galley, t.text);
    // Painted text: name the row, so tests and agents find the dialog by its title.
    let drag = ui.interact(bar, id.with("title"), egui::Sense::drag());
    drag.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, title));
    let mut close = false;
    if !cfg!(target_os = "macos") {
        // The same answer as Cancel (no accessibility name of its own, so it never doubles it).
        let r = egui::Rect::from_center_size(egui::pos2(bar.right() - 14.0, bar.center().y), egui::vec2(28.0, 20.0));
        let hit = ui.interact(r, id.with("close"), egui::Sense::click());
        if hit.hovered() {
            ui.painter().rect_filled(r, t.radius_sm, t.hover);
        }
        let (c, s) = (r.center(), 4.5);
        let ink = egui::Stroke::new(1.3, if hit.hovered() { t.text } else { t.text_dim });
        ui.painter().line_segment([c + egui::vec2(-s, -s), c + egui::vec2(s, s)], ink);
        ui.painter().line_segment([c + egui::vec2(-s, s), c + egui::vec2(s, -s)], ink);
        close = hit.clicked();
    }
    ui.add_space(4.0);
    crate::widgets::hairline(ui);
    ui.add_space(10.0);
    (drag, close)
}

/// While a floating modal owns the app, a window behind it takes no pointer or keyboard input:
/// a full-window catcher above everything else, and no widget keeps text focus. `dim` shades the
/// window, so the modal reads as the one thing to answer.
pub fn block(ctx: &egui::Context, dim: bool) {
    let rect = ctx.content_rect();
    egui::Area::new(egui::Id::new("floating-modal-blocker")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        let r = egui::Rect::from_min_size(rect.min, rect.size());
        ui.allocate_rect(r, egui::Sense::click_and_drag());
        if dim {
            ui.painter().rect_filled(r, 0.0, egui::Color32::from_black_alpha(90));
        }
    });
    ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
}

/// Turns `ctx`'s window title-bar buttons (close, minimise, zoom) on or off, sending the command
/// only when that changes (a builder change would recreate the window).
pub fn enable_buttons(ctx: &egui::Context, enabled: bool) {
    let key = egui::Id::new(("window-buttons-enabled", ctx.viewport_id()));
    if ctx.data(|m| m.get_temp::<bool>(key)).unwrap_or(true) != enabled {
        ctx.data_mut(|m| m.insert_temp(key, enabled));
        ctx.send_viewport_cmd(egui::ViewportCommand::EnableButtons { close: enabled, minimized: enabled, maximize: enabled });
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;

    #[test]
    fn a_blocked_window_ignores_clicks_even_in_its_floating_panels() {
        for blocked in [false, true] {
            let mut clicks = 0;
            let mut h = egui_kittest::Harness::new_ui(|ui| {
                if ui.button("Edit layer").clicked() {
                    clicks += 1;
                }
                // Panels in their own egui windows too, which `ui.disable` would not reach.
                egui::Window::new("Layers").default_pos([300.0, 200.0]).show(ui.ctx(), |ui| {
                    if ui.button("Delete layer").clicked() {
                        clicks += 1;
                    }
                });
                if blocked {
                    super::block(ui.ctx(), true);
                }
            });
            h.get_by_label("Edit layer").click();
            h.run();
            h.get_by_label("Delete layer").click();
            h.run();
            drop(h);
            assert_eq!(clicks, if blocked { 0 } else { 2 }, "blocked={blocked}");
        }
    }
}
