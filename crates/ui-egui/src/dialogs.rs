//! Dialogs rendered from `UiState::dialogs`. Field values live in the dialog data, so automation can
//! set them (`ui.dialog.set`) and confirm (`ui.dialog.confirm`) exactly like a user.

use serde_json::{Value, json};

use crate::PrismApp;
use crate::state::{Dialog, DialogKind};
use crate::widgets::{ButtonRole, DialogButton, dialog_buttons};

/// Where this frame's dialogs are on screen (the canvas reads last frame's: it draws first).
const RECTS: &str = "pc-dialog-rects";

pub(crate) fn rects(ctx: &egui::Context) -> Vec<egui::Rect> {
    ctx.data(|m| m.get_temp(egui::Id::new(RECTS))).unwrap_or_default()
}

/// With a dialog open the rest of the window is inert (egui's modal layer), but like Photoshop the
/// image can still be panned and zoomed under it. The pointer position when it is over `canvas`
/// and not over a dialog or one of its popups.
pub fn free_pointer_over(ctx: &egui::Context, canvas: egui::Rect) -> Option<egui::Pos2> {
    if egui::Popup::is_any_open(ctx) {
        return None;
    }
    let p = ctx.pointer_hover_pos()?;
    let rects = rects(ctx);
    (canvas.contains(p) && !rects.iter().any(|r| r.contains(p))).then_some(p)
}

/// Pan drag under an open dialog: Space-drag, middle-drag, or a drag with the Hand tool, started on
/// the free canvas. Returns this frame's pointer movement.
pub fn pan_delta(ctx: &egui::Context, canvas: egui::Rect, hand: bool) -> Option<egui::Vec2> {
    let rects = rects(ctx);
    let (origin, panning, delta) = ctx.input(|i| {
        let p = &i.pointer;
        (p.press_origin(), p.middle_down() || (p.primary_down() && (hand || i.key_down(egui::Key::Space))), p.delta())
    });
    let origin = origin?;
    (panning && canvas.contains(origin) && !rects.iter().any(|r| r.contains(origin))).then_some(delta)
}

/// A click or drag with the primary button started on the free canvas under an open dialog, Space
/// not held: where the pointer is this frame. The press itself counts even when it is released in
/// the same frame (a quick click, `ui.click`); the drag only while it stays on the free canvas.
pub fn free_press(ctx: &egui::Context, canvas: egui::Rect) -> Option<egui::Pos2> {
    if egui::Popup::is_any_open(ctx) {
        return None;
    }
    let rects = rects(ctx);
    let free = |p: egui::Pos2| canvas.contains(p) && !rects.iter().any(|r| r.contains(p));
    ctx.input(|i| {
        if i.key_down(egui::Key::Space) {
            return None;
        }
        let pressed = i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. } => Some(*pos),
            _ => None,
        });
        if let Some(p) = pressed {
            return free(p).then_some(p);
        }
        let held = i.pointer.primary_down() && i.pointer.press_origin().is_some_and(free);
        i.pointer.latest_pos().filter(|p| held && free(*p))
    })
}

pub fn show(app: &mut PrismApp, ctx: &egui::Context) {
    crate::color_picker_ui::serve_swatches(app, ctx);
    crate::native_dialogs::show(app, ctx);
    forward_keys(app, ctx);
    let dialogs = app.ui.dialogs.clone();
    let mut shown = Vec::new();
    for d in dialogs {
        if d.presentation == crate::state::DialogPresentation::Native || crate::doc_windows::viewport(d.window) != ctx.viewport_id() {
            continue;
        }
        // Embedded viewports (headless) have no OS windows: a floating dialog is drawn here like
        // any other, and its area is the window's, so the canvas under it knows where it is.
        if floats(&d) && !ctx.embed_viewports() {
            floating(app, ctx, &d);
        } else if let Some(rect) = show_one(app, ctx, &d, false) {
            shown.push(rect);
        }
    }
    ctx.data_mut(|m| m.insert_temp(egui::Id::new(RECTS), shown));
}

/// A dialog opened from a detached document window gets an OS window of its own, above the
/// document windows, like Photoshop's floating dialogs: drawn inside the document window it would
/// be clipped to that window and could not be dragged past its edges. So do File › New and Layer
/// Style from any window: Photoshop's are windows of their own, moved anywhere on screen by their
/// title bars.
pub fn floats(d: &Dialog) -> bool {
    d.presentation == crate::state::DialogPresentation::Embedded
        && (d.window.is_some() || system_window(d) || crate::color_picker_ui::floats(&d.fields) || crate::update_ui::owns(&d.fields))
}

/// A test for one kind of dialog in [`IN_WINDOW`].
type IsDialog = fn(&Dialog) -> bool;

/// The dialogs still drawn inside the main window, from before the rule that every dialog is a
/// window of its own (`doc/Spec.1.7.0.md` WN-01). All of them have moved: it stays empty.
pub(crate) const IN_WINDOW: &[(&str, IsDialog)] = &[];

/// Dialogs that are one of the system's own windows, as in Photoshop: the system's window buttons
/// on macOS ([`crate::floating_window::show_titled`], Layer Style with its title centred:
/// [`crate::floating_window::show_with_buttons`]), app-modal ([`blocks_host`]). That is every
/// dialog not in [`IN_WINDOW`] (Software Update is a window too, but not app-modal).
fn system_window(d: &Dialog) -> bool {
    !crate::update_ui::owns(&d.fields) && !IN_WINDOW.iter().any(|(_, is)| is(d))
}

/// [`floats`]: the dialog in its own borderless window, dragged by the title row (File › New and
/// Layer Style with the system's window buttons on macOS).
fn floating(app: &mut PrismApp, ctx: &egui::Context, d: &Dialog) {
    let key = egui::Id::new(("floating-dialog", d.id));
    let viewport = crate::native_dialogs::viewport(d.id);
    // A dialog under a newer one (a swatch's Color Picker over Fill) takes no input until that
    // one closes.
    let modal = !crate::update_ui::owns(&d.fields);
    let above = top_window(app).filter(|top| modal && *top != d.id);
    // Ask before writing: the context can't be read while its memory is locked.
    let host = ctx.content_rect().size();
    ctx.data_mut(|m| m.insert_temp(host_size_id(viewport), host));
    let add = |app: &mut PrismApp, child: &egui::Context| {
        let own_window = !child.embed_viewports();
        if own_window && modal {
            route_input(child, d.id, above);
        }
        let area = show_one(app, child, d, own_window);
        if own_window && above.is_some() {
            crate::floating_window::block(child, false);
        }
        area
    };
    if d.kind == DialogKind::LayerStyle || crate::update_ui::owns(&d.fields) {
        // Software Update too: a small window of its own that can sit anywhere on screen while the
        // work goes on behind it (it is not app-modal: see `blocks_host`). Its title is drawn by
        // the contents, so it is centred on macOS whatever the system does with window titles
        // (recent versions put them beside the buttons).
        crate::floating_window::show_with_buttons(app, ctx, key, viewport, display_title(d), add);
    } else if system_window(d) {
        crate::floating_window::show_titled(app, ctx, key, viewport, display_title(d), add);
    } else {
        crate::floating_window::show(app, ctx, key, viewport, display_title(d), add);
    }
}

/// The newest app-modal dialog, when it has a window of its own: the one that takes input.
/// (Software Update is not app-modal.)
fn top_window(app: &PrismApp) -> Option<u64> {
    app.ui.dialogs.iter().rev().find(|d| !crate::update_ui::owns(&d.fields)).filter(|d| floats(d)).map(|d| d.id)
}

fn window_key(id: u64) -> egui::Id {
    egui::Id::new(("floating-dialog-key", id))
}

fn host_size_id(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::new(("dialog-host-size", viewport))
}

/// The room a dialog's contents adapt to: the window the dialog came from, also when the dialog
/// has a window of its own (which is only as large as its contents).
pub(crate) fn room(ctx: &egui::Context) -> egui::Vec2 {
    let id = host_size_id(ctx.viewport_id());
    ctx.data(|m| m.get_temp(id)).unwrap_or_else(|| ctx.content_rect().size())
}

/// Enter and Escape pressed in the window a dialog came from (after clicking the image to pan it
/// or to sample a colour, that window has the keyboard) still answer the dialog, as in Photoshop.
fn forward_keys(app: &PrismApp, ctx: &egui::Context) {
    if ctx.embed_viewports() || app.discard.is_some() || egui::Popup::is_any_open(ctx) {
        return;
    }
    let Some(d) = top_window(app).and_then(|id| app.ui.dialogs.iter().find(|d| d.id == id)) else { return };
    // Not before its window is up: the Enter that opened the dialog must not also confirm it.
    if crate::doc_windows::viewport(d.window) != ctx.viewport_id() || !crate::floating_window::measured(ctx, egui::Id::new(("floating-dialog", d.id))) {
        return;
    }
    for key in [egui::Key::Enter, egui::Key::Escape] {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
            ctx.data_mut(|m| m.insert_temp(window_key(d.id), key));
        }
    }
}

/// Input of dialog `id`'s own window, before its contents are drawn: the keys [`forward_keys`]
/// passed on; or, with a newer dialog `above` it, no keys, no close button and no focus.
fn route_input(child: &egui::Context, id: u64, above: Option<u64>) {
    let forwarded = child.data_mut(|m| {
        let key = m.get_temp::<egui::Key>(window_key(id));
        m.remove::<egui::Key>(window_key(id));
        key
    });
    child.input_mut(|i| {
        if above.is_some() {
            i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_)));
        } else if let Some(key) = forwarded {
            i.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
        }
    });
    let close = egui::Id::new(("dialog-close-enabled", id));
    let enabled = above.is_none();
    if child.data(|m| m.get_temp::<bool>(close)).unwrap_or(true) != enabled {
        child.data_mut(|m| m.insert_temp(close, enabled));
        child.send_viewport_cmd(egui::ViewportCommand::EnableButtons { close: enabled, minimized: false, maximize: false });
    }
    if let Some(top) = above
        && child.input(|i| i.viewport().focused == Some(true))
    {
        child.send_viewport_cmd_to(crate::native_dialogs::viewport(top), egui::ViewportCommand::Focus);
    }
}

/// Dialogs are app-modal, as in Photoshop: while one floats in a window of its own, the window it
/// came from takes no input, though the image still pans, zooms and serves as an eyedropper
/// ([`free_pointer_over`]). (Drawn inside that window, egui's modal layer blocks it instead.)
pub fn blocks_host(app: &PrismApp, ctx: &egui::Context) -> bool {
    !ctx.embed_viewports() && app.ui.dialogs.iter().any(|d| system_window(d) && floats(d) && crate::doc_windows::viewport(d.window) == ctx.viewport_id())
}

/// Draws one dialog in `ctx`'s window. `own_window`: `ctx` is the dialog's own viewport
/// ([`floating`]). Returns the area it covers.
fn show_one(app: &mut PrismApp, ctx: &egui::Context, d: &Dialog, own_window: bool) -> Option<egui::Rect> {
    {
        if let Some(source) = d.source_document.and_then(|id| app.session.documents().iter().position(|s| s.doc.id == id)) {
            crate::doc_windows::activate(app, source, d.window);
        }
        let lang = if crate::prefs_ui::is_preferences(&d.fields) {
            crate::i18n::Lang::from_pref(d.fields.get("values").and_then(|v| v.pointer("/interface/language")).and_then(Value::as_str).unwrap_or("auto"))
        } else {
            crate::i18n::current()
        };
        let _language = crate::i18n::language_scope(lang);
        let mut fields = d.fields.clone();
        let mut outcome: Option<bool> = None; // Some(true)=OK, Some(false)=Cancel
        let mut apply_requested = false;
        let title = display_title(d);
        let id = egui::Id::new(("dialog", d.id));
        // Opens centred, then its top-left stays put (offset from the window's top-left, moved by
        // dragging the title bar; view state only, so egui memory): a dialog whose body grows
        // extends down and right instead of re-centring.
        let pinned: Option<egui::Vec2> = ctx.data(|m| m.get_temp(id));
        let mut drag = egui::Vec2::ZERO;
        let mut drag_started = false;
        let mut sizing = false;
        let mut area = match pinned {
            _ if own_window => crate::floating_window::area(id),
            Some(offset) => egui::Modal::default_area(id).anchor(egui::Align2::LEFT_TOP, offset),
            None => egui::Modal::default_area(id),
        };
        if own_window && system_window(d) && !matches!(d.kind, DialogKind::NewDocument | DialogKind::LayerStyle) {
            // The window takes its size from the contents, so they are laid out against the screen:
            // bound by the window's starting size, scrolling lists would stay small.
            let screen = ctx.input(|i| i.viewport().monitor_size).filter(|s| s.is_finite() && s.x > 200.0 && s.y > 200.0).unwrap_or(egui::vec2(1920.0, 1080.0));
            area = area.constrain_to(egui::Rect::from_min_size(egui::Pos2::ZERO, screen)).default_width(screen.x - 32.0).default_height(screen.y - 80.0);
        }
        let color_picker = crate::color_picker_ui::owns(&fields);
        let about_card = d.kind == DialogKind::About && fields.get("systemInfo").and_then(Value::as_bool) != Some(true);
        let mut modal = egui::Modal::new(id).area(area).backdrop_color(egui::Color32::TRANSPARENT);
        if color_picker {
            modal = modal.frame(egui::Frame::popup(&ctx.global_style()).inner_margin(16));
        }
        if own_window && !color_picker && !about_card {
            // The OS window is the frame's edge: no shadow or rounding to clip.
            modal = modal.frame(crate::floating_window::frame(ctx));
        }
        // The Save window and the setup breathe: wider padding on every side, shared by title,
        // body and buttons.
        let padded = crate::save_ui::owns(&fields) || crate::first_run_ui::owns(&fields);
        if padded {
            let frame = if own_window { crate::floating_window::frame(ctx) } else { egui::Frame::popup(&ctx.global_style()) };
            modal = modal.frame(frame.inner_margin(egui::Margin { left: 22, right: 22, top: 16, bottom: 18 }));
        }
        // A dialog window gets Photoshop's margin round its contents (File › New and Layer Style
        // lay out their own).
        let dialog_window = system_window(d) && !padded && !matches!(d.kind, DialogKind::NewDocument | DialogKind::LayerStyle);
        if dialog_window {
            let frame = if own_window { crate::floating_window::frame(ctx) } else { egui::Frame::popup(&ctx.global_style()) };
            modal = modal.frame(frame.inner_margin(16));
        }
        // Software Update: the app icon and a headline instead of a title row.
        let update_card = crate::update_ui::owns(&fields);
        if update_card {
            let frame = if own_window { crate::floating_window::frame(ctx) } else { egui::Frame::popup(&ctx.global_style()) };
            modal = modal.frame(frame.inner_margin(crate::update_ui::MARGIN));
        }
        // File › New draws its own title row and panes edge to edge, as Photoshop's window does.
        let new_doc = d.kind == DialogKind::NewDocument;
        if new_doc {
            let frame = if own_window { crate::floating_window::frame(ctx) } else { egui::Frame::popup(&ctx.global_style()) };
            modal = modal.frame(frame.inner_margin(0));
        }
        // Layer Style draws Photoshop's title band edge to edge (or sits under the system's title
        // bar) and lays out its own margins.
        let layer_style = d.kind == DialogKind::LayerStyle;
        if layer_style {
            let frame = if own_window { crate::floating_window::frame(ctx) } else { egui::Frame::popup(&ctx.global_style()) };
            modal = modal.frame(frame.inner_margin(0));
        }
        if about_card {
            let t = crate::about_ui::palette();
            let mut card = egui::Frame::popup(&ctx.global_style())
                .fill(t.card)
                .stroke(egui::Stroke::NONE)
                .corner_radius((t.radius_lg * 2.0).round() as u8)
                .inner_margin(crate::about_ui::margins(ctx));
            if own_window {
                card = card.shadow(egui::Shadow::NONE).corner_radius(0);
            }
            modal = modal.frame(card);
        }
        let file_panel_was_open = app.file_dialog_open();
        // Photoshop doesn't dim the window behind dialogs: previews must be judged at true contrast.
        let modal = modal.show(ctx, |ui| {
            sizing = ui.is_sizing_pass();
            let classic_filter = crate::filter_ps_ui::owns(&fields);
            let classic_adjust = crate::adjust_ps_ui::owns(&fields);
            let warp_text = crate::type_warp_ui::owns(&fields);
            ui.set_min_width(if classic_filter {
                crate::filter_ps_ui::WIDTH
            } else if classic_adjust {
                crate::adjust_ps_ui::width(&fields)
            } else if warp_text {
                crate::type_warp_ui::WIDTH
            } else {
                380.0
            });
            let wide = crate::prefs_ui::width(&d.fields);
            if let Some(w) = wide {
                ui.set_min_width(w.min(460.0));
            }
            if new_doc {
                ui.set_min_width(crate::new_doc_ui::WIDTH);
                ui.spacing_mut().item_spacing.y = 0.0;
            }
            // A single studio-branded About card, constrained to the window.
            let about_overview = about_card;
            if about_overview {
                ui.set_min_width(crate::about_ui::width(ctx));
                ui.style_mut().visuals = egui::Visuals::light();
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.style_mut().visuals.override_text_color = Some(crate::about_ui::palette().text);
            }
            if crate::depth_ui::owns(&d.fields) {
                ui.set_min_width(crate::depth_ui::width(&d.fields));
                ui.set_max_width(crate::depth_ui::width(&d.fields));
            }
            ui.set_max_width(wide.unwrap_or(if crate::depth_ui::owns(&d.fields) {
                crate::depth_ui::width(&d.fields)
            } else if d.kind == DialogKind::NewDocument {
                crate::new_doc_ui::WIDTH
            } else if about_overview {
                crate::about_ui::width(ctx)
            } else if d.kind == DialogKind::LayerStyle {
                crate::layer_style::width(ctx)
            } else if classic_filter {
                crate::filter_ps_ui::WIDTH
            } else if classic_adjust {
                crate::adjust_ps_ui::width(&fields)
            } else if warp_text {
                crate::type_warp_ui::WIDTH
            } else if d.fields.contains_key("__export") || crate::color_picker_ui::owns(&d.fields) || crate::new_layer_ui::owns(&d.fields) {
                600.0
            } else {
                440.0
            }));
            if crate::save_ui::owns(&d.fields) {
                ui.set_min_width(crate::save_ui::WIDTH);
                ui.set_max_width(crate::save_ui::WIDTH);
            }
            if crate::first_run_ui::owns(&d.fields) {
                ui.set_min_width(crate::first_run_ui::WIDTH);
                ui.set_max_width(crate::first_run_ui::WIDTH);
            }
            if let Some(w) = crate::file_ui::dialog_width(&d.fields) {
                ui.set_min_width(w);
                ui.set_max_width(w);
            }
            if color_picker {
                ui.set_width(crate::color_picker_ui::CONTENT_WIDTH);
            }
            if about_card {
                let header = crate::about_ui::header(ui);
                let r = ui.interact(header.with_max_x(ui.max_rect().right()), id.with("title"), egui::Sense::drag());
                drag = r.drag_delta();
                drag_started |= r.drag_started_by(egui::PointerButton::Primary);
                ui.add_space(if crate::about_ui::compact(ctx) { 16.0 } else { 42.0 });
            } else if update_card {
                // Prism draws the title bar: the title at the top left with Close at the right
                // on Windows, centred under the system's window buttons on macOS.
                let corner = if own_window { egui::CornerRadius::ZERO } else { ctx.global_style().visuals.menu_corner_radius };
                let (r, close) = crate::update_ui::title_bar(app, ui, &title, id, corner);
                drag += r.drag_delta();
                drag_started |= r.drag_started_by(egui::PointerButton::Primary);
                if close {
                    outcome = Some(false);
                }
                // The headline moves the window too.
                let header = crate::update_ui::header(app, ui);
                let r = ui.interact(header.with_max_x(ui.max_rect().right()), id.with("header"), egui::Sense::drag());
                drag += r.drag_delta();
                drag_started |= r.drag_started_by(egui::PointerButton::Primary);
                ui.add_space(8.0);
            } else if new_doc {
                // On macOS its own window has the system's title bar (as Photoshop's): none here.
                if !crate::floating_window::system_title_bar(own_window) {
                    let (r, close) = crate::new_doc_ui::title_bar(ui, &title, id);
                    drag = r.drag_delta();
                    drag_started |= r.drag_started_by(egui::PointerButton::Primary);
                    if close {
                        outcome = Some(false);
                    }
                }
            } else if layer_style {
                // Its title centred on its own band, as in Photoshop; in its own window on macOS
                // the band is the system's title bar height, under the system's window buttons.
                let corner = if own_window { egui::CornerRadius::ZERO } else { ctx.global_style().visuals.menu_corner_radius };
                let height =
                    if crate::floating_window::system_buttons(own_window) { crate::floating_window::BUTTONS_BAR_H } else { crate::layer_style::title_h(ctx) };
                let (r, close) = crate::layer_style::title_bar(ui, &title, id, corner, height);
                drag = r.drag_delta();
                drag_started |= r.drag_started_by(egui::PointerButton::Primary);
                if close {
                    outcome = Some(false);
                }
            } else if system_window(d) {
                // A window of its own: macOS draws its title bar; elsewhere (and headless) Prism does.
                if !crate::floating_window::system_title_bar(own_window) {
                    let (r, close) = crate::floating_window::title_row(ui, &title, id);
                    drag = r.drag_delta();
                    drag_started |= r.drag_started_by(egui::PointerButton::Primary);
                    if close {
                        outcome = Some(false);
                    }
                }
            } else if classic_filter || classic_adjust || warp_text {
                // Photoshop centres a filter (or classic adjustment) dialog's title over a hairline.
                let label = egui::Label::new(egui::RichText::new(&title).font(crate::theme::semibold(13.0))).selectable(false);
                let t = ui.vertical_centered(|ui| ui.add(label).rect).inner;
                let bar = egui::Rect::from_min_max(egui::pos2(ui.max_rect().left(), t.top()), egui::pos2(ui.max_rect().right(), t.bottom()));
                let r = ui.interact(bar, id.with("title"), egui::Sense::drag());
                drag = r.drag_delta();
                drag_started |= r.drag_started_by(egui::PointerButton::Primary);
                ui.add_space(4.0);
                crate::widgets::hairline(ui);
                ui.add_space(10.0);
            } else {
                let label = egui::Label::new(egui::RichText::new(&title).font(crate::theme::semibold(15.0))).selectable(false);
                let t = if color_picker { ui.add_sized(egui::vec2(ui.available_width(), 22.0), label).rect } else { ui.add(label).rect };
                let bar = egui::Rect::from_min_max(t.min, egui::pos2(ui.max_rect().right(), t.bottom()));
                let r = ui.interact(bar, id.with("title"), egui::Sense::drag());
                drag = r.drag_delta();
                drag_started |= r.drag_started_by(egui::PointerButton::Primary);
                ui.add_space(4.0);
                crate::widgets::hairline(ui);
                ui.add_space(8.0);
            }
            match d.kind {
                // Close / Create sit in Preset Details, as in Photoshop.
                DialogKind::NewDocument => {
                    if let Some(answer) = crate::new_doc_ui::body(app, ui, &mut fields, !own_window) {
                        outcome = Some(answer);
                    }
                }
                DialogKind::About if fields.get("systemInfo").and_then(Value::as_bool) == Some(true) => {
                    let lines = crate::gpu_status::system_info(app);
                    for l in &lines {
                        ui.add(egui::Label::new(egui::RichText::new(l).font(crate::theme::mono(12.0))).selectable(true));
                    }
                    ui.add_space(8.0);
                    if crate::widgets::secondary_button(ui, tl!("Copy"), 84.0).clicked() {
                        ui.ctx().copy_text(lines.join("\n"));
                    }
                }
                DialogKind::About => crate::about_ui::body(ui),
                // Photoshop's New Layer keeps OK / Cancel in its own right-hand column too.
                DialogKind::Command if crate::new_layer_ui::owns(&fields) => outcome = crate::new_layer_ui::body(ui, &mut fields),
                DialogKind::Command if warp_text => outcome = crate::type_warp_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::fill_ui::owns(&fields) => crate::fill_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::rasterize_prompt::owns(&fields) => crate::rasterize_prompt::body(ui, &fields),
                DialogKind::Command if crate::alert_ui::owns(&fields) => crate::alert_ui::body(ui, &mut fields),
                DialogKind::Command if crate::csp_download_ui::owns(&fields) => crate::csp_download_ui::guide_body(ui, &mut fields),
                DialogKind::Command if crate::variables_ui::owns(&fields) => crate::variables_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::file_ui::owns(&fields) => crate::file_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::save_ui::owns(&fields) => crate::save_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::jpeg_options_ui::owns(&fields) => crate::jpeg_options_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::first_run_ui::owns(&fields) => crate::first_run_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::update_ui::owns(&fields) => crate::update_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::color_picker_ui::owns(&fields) => {
                    outcome = crate::color_picker_ui::body(ui, &mut fields);
                    crate::color_picker_ui::after_body(app, &mut fields);
                }
                DialogKind::Command if crate::color_range_ui::owns(&fields) => crate::color_range_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::prefs_ui::owns(&fields) => crate::prefs_ui::body(app, ui, &mut fields),
                DialogKind::Command if fields.contains_key("__export") => crate::export_dialog::body(app, ui, &mut fields),
                DialogKind::Command if fields.contains_key("__sizing") => crate::sizing::body(app, ui, &mut fields),
                DialogKind::Command if crate::depth_ui::owns(&fields) => outcome = crate::depth_ui::body(app, ui, &mut fields),
                // Photoshop's classic adjustment panel (Brightness/Contrast): its own button column.
                DialogKind::Command if crate::adjust_ps_ui::owns(&fields) => outcome = crate::adjust_ps_ui::body(app, ui, &mut fields),
                DialogKind::Command if crate::adjust_dialog::owns(&fields) => crate::adjust_dialog::body(app, ui, &mut fields),
                // Photoshop's classic filter dialog: preview, OK / Cancel / Preview on the right.
                DialogKind::Command if crate::filter_ps_ui::owns(&fields) => outcome = crate::filter_ps_ui::body(app, ui, &mut fields),
                DialogKind::Command if fields.contains_key("__filter") => {
                    // Color Settings: the monitor profile in use can change while it is open.
                    if fields.get("__command").and_then(Value::as_str) == Some("edit.colorSettings") {
                        fields.insert("__note".into(), Value::String(crate::monitor_status::note(app)));
                    }
                    crate::filter_dialog::body(ui, &mut fields)
                }
                DialogKind::Command if fields.contains_key("__actions") => crate::actions::body(ui, &mut fields),
                DialogKind::Command if fields.contains_key("__form") => crate::view_cmds::form_body(ui, &mut fields),
                DialogKind::Command => {}
                // Photoshop puts OK / Cancel in the dialog's own right-hand column.
                DialogKind::LayerStyle => outcome = crate::layer_style::body(app, ui, &mut fields),
                DialogKind::Error => {
                    ui.label(fields.get("message").and_then(Value::as_str).unwrap_or("Error"));
                }
            }
            if new_doc {
                // Its body drew Close / Create and took Enter.
            } else if crate::color_picker_ui::owns(&fields)
                || d.kind == DialogKind::LayerStyle
                || crate::new_layer_ui::owns(&fields)
                || crate::filter_ps_ui::owns(&fields)
                || crate::adjust_ps_ui::owns(&fields)
                || crate::depth_ui::owns(&fields)
                || warp_text
            {
                if outcome.is_none() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    outcome = Some(true);
                }
            } else {
                ui.add_space(if about_card && !crate::about_ui::compact(ctx) {
                    34.0
                } else if update_card {
                    12.0
                } else {
                    8.0
                });
                // Align::Min, not Center: a centred row fills the height left over from last frame's
                // (larger) size, so a dialog whose body gets shorter would never shrink back.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if about_card {
                        if crate::about_ui::ok_button(ui) {
                            outcome = Some(false);
                        }
                    } else if matches!(d.kind, DialogKind::About | DialogKind::Error) {
                        if dialog_buttons(ui, &[DialogButton::new(ButtonRole::Default, tl!("OK"), 84.0)]).is_some() {
                            outcome = Some(false);
                        }
                    } else if crate::alert_ui::owns(&fields) || crate::csp_download_ui::owns(&fields) {
                        let (ok, cancel) =
                            if crate::alert_ui::owns(&fields) { crate::alert_ui::buttons(&fields) } else { crate::csp_download_ui::guide_buttons() };
                        let mut row = vec![DialogButton::new(ButtonRole::Default, ok, 84.0)];
                        row.extend(cancel.map(|label| DialogButton::new(ButtonRole::Cancel, label, 84.0)));
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        match dialog_buttons(ui, &row) {
                            Some(ButtonRole::Cancel) => outcome = Some(false),
                            Some(_) => outcome = Some(true),
                            None if enter => outcome = Some(true),
                            None => {}
                        }
                    } else if crate::update_ui::owns(&fields) {
                        let b = crate::update_ui::buttons(&fields);
                        let mut row = vec![DialogButton::new(ButtonRole::Default, b.ok, 84.0).enabled(b.ok_enabled)];
                        if let Some(cancel) = b.cancel {
                            row.push(DialogButton::new(ButtonRole::Cancel, cancel, 84.0));
                        }
                        let enter = b.ok_enabled && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let clicked = dialog_buttons(ui, &row);
                        crate::update_ui::footer(app, ui);
                        match clicked {
                            Some(ButtonRole::Default) => outcome = Some(true),
                            Some(_) => outcome = Some(false),
                            None if enter => outcome = Some(true),
                            None => {}
                        }
                    } else {
                        let ok_label = if d.fields.contains_key("__export") {
                            tl!("Export")
                        } else {
                            crate::file_ui::ok_label(&d.fields)
                                .or_else(|| (fields.get("__allowContinue").and_then(Value::as_bool) == Some(true)).then(|| tl!("Continue")))
                                .or_else(|| crate::save_ui::owns(&d.fields).then(|| tl!("Save")))
                                .or_else(|| crate::first_run_ui::owns(&fields).then(|| crate::first_run_ui::ok_label(&fields)))
                                .unwrap_or(tl!("OK"))
                        };
                        let ok = DialogButton::new(ButtonRole::Default, ok_label, 84.0);
                        // Photoshop: holding Alt turns Cancel into Reset (the dialog stays open).
                        let reset = ui.input(|i| i.modifiers.alt) && crate::adjust_dialog::resets(&fields);
                        let cancel_label = if reset {
                            tl!("Reset")
                        } else if crate::first_run_ui::owns(&fields) {
                            crate::first_run_ui::cancel_label(&fields)
                        } else {
                            tl!("Cancel")
                        };
                        let cancel = DialogButton::new(ButtonRole::Cancel, cancel_label, 84.0);
                        let clicked = if d.kind == DialogKind::Command && crate::prefs_ui::is_preferences(&fields) {
                            let changed = crate::prefs_ui::preferences_changed(app, &fields);
                            dialog_buttons(ui, &[ok, cancel, DialogButton::new(ButtonRole::Apply, tl!("Apply"), 84.0).enabled(changed)])
                        } else {
                            dialog_buttons(ui, &[ok, cancel])
                        };
                        if crate::save_ui::owns(&fields) {
                            crate::save_ui::footer(ui);
                        }
                        // The setup's two steps: Next and Back move between them in this window.
                        let setup_step = crate::first_run_ui::owns(&fields).then(|| crate::first_run_ui::step(&fields));
                        let enter = clicked.is_none() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        match (setup_step, clicked) {
                            (Some(0), Some(ButtonRole::Default)) => {
                                fields.insert("step".into(), Value::from(1));
                                return;
                            }
                            (Some(0), None) if enter => {
                                fields.insert("step".into(), Value::from(1));
                                return;
                            }
                            (Some(1), Some(ButtonRole::Cancel)) => {
                                fields.insert("step".into(), Value::from(0));
                                return;
                            }
                            _ => {}
                        }
                        match clicked {
                            Some(ButtonRole::Cancel) if reset => crate::adjust_dialog::reset(ui.ctx(), &mut fields),
                            Some(ButtonRole::Cancel) => outcome = Some(false),
                            Some(ButtonRole::Apply) => apply_requested = true,
                            Some(_) => outcome = Some(true),
                            None if ui.input(|i| i.key_pressed(egui::Key::Enter)) => outcome = Some(true),
                            None => {}
                        }
                    }
                });
            }
            // The frame around the content (Frame::popup's margin and stroke).
            ui.min_rect().expand(ui.spacing().menu_margin.sum().max_elem() + 2.0)
        });
        // A file panel asked for from a dialog's own window is that window's sheet.
        if own_window && !file_panel_was_open && app.file_dialog_open() {
            app.file_dialog_on(ctx.viewport_id());
        }
        // The picker has a larger frame margin; include that whole frame in the canvas hit guard.
        let covered = if color_picker || about_card || own_window || padded || update_card || new_doc || layer_style || dialog_window {
            modal.response.rect
        } else {
            modal.inner
        };
        // The system's close button of the dialog's own window (File › New, Layer Style on macOS)
        // cancels it.
        if outcome.is_none() && own_window && ctx.input(|i| i.viewport().close_requested()) {
            outcome = Some(false);
        }
        if own_window && drag_started {
            // The OS moves its own window (egui would see the pointer move with the window).
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        // Pin once laid out at its real size (the first frame is an invisible sizing pass).
        // About stays centred while its font/layout metrics settle; pin only after a drag.
        // Re-clamp dragged About cards on resize so the fixed footer remains onscreen.
        if !own_window
            && !sizing
            && (pinned.is_none() || drag != egui::Vec2::ZERO || about_card)
            && (!about_card || pinned.is_some() || drag != egui::Vec2::ZERO)
        {
            let screen = ctx.content_rect();
            // Keep the whole dialog (and so its title bar) on screen.
            let room = (screen.size() - modal.response.rect.size()).max(egui::Vec2::ZERO);
            let offset = pinned.unwrap_or(modal.response.rect.min - screen.min) + drag;
            ctx.data_mut(|m| m.insert_temp(id, offset.clamp(egui::Vec2::ZERO, room)));
        }
        // Esc cancels (topmost dialog, no popup open). A click outside does nothing: Photoshop keeps
        // the dialog, and the pointer may be panning or zooming the canvas under it.
        if outcome.is_none()
            && (modal.response.should_close()
                || (modal.is_top_modal && !modal.any_popup_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))))
        {
            outcome = Some(false);
        }
        if let Some(dm) = app.ui.dialog_mut(d.id) {
            // The preview is drawn by the window behind this one, which must draw again.
            if own_window && dm.fields != fields {
                ctx.request_repaint_of(crate::doc_windows::viewport(d.window));
            }
            dm.fields = fields;
        }
        if apply_requested && outcome.is_none() {
            let _ = crate::prefs_ui::apply(app, d.id);
        }
        match outcome {
            Some(true) => {
                let _ = confirm(app, d.id);
            }
            Some(false) => {
                if let Some(closed) = app.ui.close_dialog(d.id).filter(|c| crate::type_warp_ui::owns(&c.fields)) {
                    crate::type_warp_ui::cancel(app, &closed.fields);
                }
                app.filter_preview = None;
                app.color_range = None;
                // Skipping (or Esc) also ends the setup: it doesn't come back on its own.
                if crate::first_run_ui::owns(&d.fields) {
                    crate::first_run_ui::finish(app);
                }
                if crate::update_ui::owns(&d.fields) {
                    crate::update_ui::cancel(app);
                }
            }
            None => {}
        }
        // A floating dialog's first frame is an invisible sizing pass: not its real size yet.
        (!(own_window && sizing)).then_some(covered)
    }
}

/// The dialog title as shown: [`title`] in the UI language.
fn display_title(d: &Dialog) -> String {
    match d.kind {
        DialogKind::Command => {
            let label = d.fields.get("__label").and_then(Value::as_str).unwrap_or("Command");
            // Dialog labels are catalogued with their "…" ("Export As…"); some commands omit it.
            let with_dots = format!("{}…", label.trim_end_matches('…'));
            let shown = if crate::i18n::has(crate::i18n::current(), label) { tl!(label) } else { tl!(&with_dots) };
            shown.trim_end_matches('…').to_string()
        }
        _ => tl!(&title(d)).to_string(),
    }
}

pub fn title(d: &Dialog) -> String {
    match d.kind {
        DialogKind::NewDocument => "New Document".into(),
        DialogKind::About if d.fields.get("systemInfo").and_then(Value::as_bool) == Some(true) => "System Info".into(),
        DialogKind::About => "About Prism".into(),
        DialogKind::LayerStyle => "Layer Style".into(),
        DialogKind::Command => d.fields.get("__label").and_then(Value::as_str).unwrap_or("Command").trim_end_matches('…').to_string(),
        DialogKind::Error => "Error".into(),
    }
}

/// Confirm a dialog: run its action and close it. Used by the OK button and by automation.
pub fn confirm(app: &mut PrismApp, id: u64) -> Result<Value, String> {
    // A full path left in the Save window's Name (Enter pressed while typing it) is its location.
    if let Some(dm) = app.ui.dialog_mut(id)
        && crate::save_ui::owns(&dm.fields)
    {
        crate::save_ui::take_typed_path(&mut dm.fields);
    }
    let d = app.ui.dialogs.iter().find(|d| d.id == id).cloned().ok_or_else(|| format!("no dialog {id}"))?;
    // The Save window stays open, showing why, until its fields can be saved.
    if crate::save_ui::owns(&d.fields)
        && let Err(e) = crate::save_ui::validate(&d.fields)
    {
        if let Some(dm) = app.ui.dialog_mut(id) {
            dm.fields.insert("__error".into(), Value::String(e.clone()));
        }
        return Err(e);
    }
    if d.source_document.is_none() && d.presentation != crate::state::DialogPresentation::Native {
        return confirm_inner(app, id);
    }
    let mut result = (|| {
        crate::native_dialogs::source(app, &d)?;
        if d.fields.contains_key("__sizing") {
            crate::sizing::validate(&d.fields)?;
        }
        if d.fields.contains_key("__duplicate") && d.fields.get("name").and_then(Value::as_str).is_none_or(|n| n.trim().is_empty()) {
            return Err("enter a document name".into());
        }
        confirm_inner(app, id)
    })();
    if d.fields.contains_key("__duplicate")
        && let Ok(value) = result
    {
        result = Ok(crate::duplicate_ui::finish(app, &d, value));
    }
    if let Err(ref error) = result {
        if app.ui.dialog_mut(id).is_none() {
            app.ui.dialogs.push(d);
        }
        if let Some(dialog) = app.ui.dialog_mut(id) {
            dialog.fields.insert("__error".into(), json!(error));
        }
    }
    result
}
fn confirm_inner(app: &mut PrismApp, id: u64) -> Result<Value, String> {
    let d = app.ui.close_dialog(id).ok_or_else(|| format!("no dialog {id}"))?;
    match d.kind {
        DialogKind::NewDocument => {
            if !crate::new_doc_ui::can_create(&d.fields) {
                return Err("choose a preset to create".into());
            }
            let r = app.run("file.new", crate::new_doc_ui::command_params(&d.fields));
            if r.is_ok() {
                // File › New › Recent shows it next time. A refused snapshot (say, an unusual
                // background) never stops the document itself.
                let recent = json!({"name": crate::new_doc_ui::recent_name(&d.fields), "settings": crate::new_doc_ui::settings_params(&d.fields)});
                let _ = app.run("document.recent.add", recent);
            }
            if let Some(i) = app.session.active_index() {
                app.update_view(i, |v| v.fit_pending = true);
            }
            r
        }
        DialogKind::Command if d.fields.contains_key("__actions") => crate::actions::confirm(app, &d.fields),
        DialogKind::Command if crate::new_layer_ui::owns(&d.fields) => crate::new_layer_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::type_warp_ui::owns(&d.fields) => crate::type_warp_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::fill_ui::owns(&d.fields) => crate::fill_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::rasterize_prompt::owns(&d.fields) => crate::rasterize_prompt::confirm(app, &d.fields),
        DialogKind::Command if crate::alert_ui::owns(&d.fields) => crate::alert_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::csp_download_ui::owns(&d.fields) => crate::csp_download_ui::guide_confirm(app, &d.fields),
        DialogKind::Command if crate::variables_ui::owns(&d.fields) => crate::variables_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::file_ui::owns(&d.fields) => crate::file_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::save_ui::owns(&d.fields) => crate::save_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::jpeg_options_ui::owns(&d.fields) => crate::jpeg_options_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::first_run_ui::owns(&d.fields) => crate::first_run_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::update_ui::owns(&d.fields) => crate::update_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::color_picker_ui::owns(&d.fields) => crate::color_picker_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::color_range_ui::owns(&d.fields) => crate::color_range_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::depth_ui::owns(&d.fields) => crate::depth_ui::confirm(app, &d.fields),
        DialogKind::Command if crate::prefs_ui::owns(&d.fields) => crate::prefs_ui::confirm(app, &d.fields),
        DialogKind::Command if d.fields.contains_key("__export") => crate::export_dialog::confirm(app, &d.fields),
        DialogKind::Command => {
            app.filter_preview = None;
            let cmd = d.fields.get("__command").and_then(|v| v.as_str().map(str::to_string)).ok_or("dialog has no command")?;
            let (cmd, params) = crate::smart_ui::confirm_command(&d.fields, cmd, crate::filter_dialog::params_of(&d.fields));
            let result = app.run(&cmd, params.clone());
            if result.is_ok() && cmd == "view.newGuideLayout" {
                app.ui.view.guide_layout = params;
            }
            result
        }
        DialogKind::LayerStyle => crate::layer_style::confirm(app, &d.fields),
        DialogKind::About | DialogKind::Error => Ok(Value::Null),
    }
}

/// Open the parameter dialog of `command`: the adjustment editor for `image.adjustments.*`, the
/// schema dialog for filters, the Color Range dialog for `select.colorRange`, otherwise a bare
/// confirm dialog.
pub fn open_command_dialog(app: &mut PrismApp, command: &str, label: &str) -> u64 {
    if command == "image.duplicate"
        && let Ok(id) = crate::duplicate_ui::open(app)
    {
        return id;
    }
    if command == prism_engine::neural_cmds::COMMAND
        && let Ok(id) = crate::neural_ui::open(app)
    {
        return id;
    }
    if crate::sizing::is_sizing(command)
        && let Some(id) = crate::sizing::open(app, command)
    {
        return id;
    }
    if command == crate::color_range_ui::COMMAND {
        return crate::color_range_ui::open(app);
    }
    if let Some(id) = crate::depth_ui::open(app, command) {
        return id;
    }
    if let Some(id) = crate::adjust_dialog::open(app, command) {
        return id;
    }
    if crate::filter_dialog::has_dialog(command)
        && let Some(id) = crate::filter_dialog::open(app, command)
    {
        return id;
    }
    let mut fields = serde_json::Map::new();
    fields.insert("__command".into(), json!(command));
    fields.insert("__label".into(), json!(label));
    app.ui.open_dialog(DialogKind::Command, fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Software Update in its own OS window: pressing on its title bar and moving hands the
    /// window to the OS to drag, and so does the headline under it.
    #[test]
    fn the_update_window_is_dragged_by_its_title_bar_and_headline() {
        for start in [egui::pos2(200.0, 16.0), egui::pos2(220.0, 70.0)] {
            let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
            let ctx = egui::Context::default();
            PrismApp::setup_context(&ctx, crate::theme::ThemeKind::ALL[0]);
            app.ui.update.status = crate::update_ui::Status::UpToDate;
            let mut fields = serde_json::Map::new();
            fields.insert("__update".into(), serde_json::json!(true));
            fields.insert("__label".into(), serde_json::json!("Software Update"));
            let id = app.ui.open_dialog(DialogKind::Command, fields);
            let frame = |app: &mut PrismApp, events: Vec<egui::Event>| {
                let d = app.ui.dialogs.iter().find(|d| d.id == id).cloned().expect("the dialog stays open");
                let input =
                    egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(452.0, 200.0))), events, ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    show_one(app, ui.ctx(), &d, true);
                });
                out.textures_delta.clear();
                out.viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default()
            };
            for _ in 0..3 {
                frame(&mut app, vec![]);
            }
            let press = egui::Event::PointerButton { pos: start, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() };
            let mut cmds = frame(&mut app, vec![egui::Event::PointerMoved(start), press]);
            cmds.extend(frame(&mut app, vec![egui::Event::PointerMoved(start + egui::vec2(12.0, 5.0))]));
            cmds.extend(frame(&mut app, vec![egui::Event::PointerMoved(start + egui::vec2(30.0, 9.0))]));
            assert_eq!(cmds.iter().filter(|c| matches!(c, egui::ViewportCommand::StartDrag)).count(), 1, "from {start:?}: {cmds:?}");
        }
    }

    /// A dialog under a newer one gets no keys; the newest gets the Enter and Escape pressed in
    /// the window it came from.
    #[test]
    fn keys_reach_only_the_newest_dialog_window() {
        let pressed = |above: Option<u64>, forwarded: Option<egui::Key>| {
            let ctx = egui::Context::default();
            if let Some(key) = forwarded {
                ctx.data_mut(|m| m.insert_temp(window_key(1), key));
            }
            let typed = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
            let mut seen = (false, false);
            let mut out = ctx.run_ui(egui::RawInput { events: vec![typed], ..Default::default() }, |ui| {
                route_input(ui.ctx(), 1, above);
                seen = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            });
            out.textures_delta.clear();
            seen
        };
        assert_eq!(pressed(None, None), (false, true));
        assert_eq!(pressed(None, Some(egui::Key::Enter)), (true, true));
        assert_eq!(pressed(Some(2), Some(egui::Key::Enter)), (false, false));
    }

    /// The path a dialog takes into a window of its own (not taken headless with embedded
    /// viewports) runs to the end: asking the context for something while holding its lock
    /// deadlocked it.
    #[test]
    fn a_dialog_window_is_drawn_without_locking_up() {
        let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        let ctx = egui::Context::default();
        PrismApp::setup_context(&ctx, crate::theme::ThemeKind::ALL[0]);
        ctx.set_embed_viewports(false);
        app.ui.open_dialog(DialogKind::NewDocument, serde_json::Map::new());
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(&mut app, ui.ctx());
                room(ui.ctx());
            });
            out.textures_delta.clear();
        }
        assert_eq!(app.ui.dialogs.len(), 1);
    }

    /// A swatch's Color Picker over Layer Style is the one that answers Enter and Escape, not the
    /// dialog under it.
    #[test]
    fn a_floating_color_picker_is_above_the_dialog_that_opened_it() {
        let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        app.ui.open_dialog(DialogKind::LayerStyle, serde_json::Map::new());
        let mut fields = serde_json::Map::new();
        fields.insert("__colorPicker".into(), serde_json::json!("swatch"));
        fields.insert("__floats".into(), serde_json::json!(true));
        let picker = app.ui.open_dialog(DialogKind::Command, fields);
        assert_eq!(top_window(&app), Some(picker));
    }

    #[test]
    fn about_overview_uses_the_prism_product_name() {
        use egui_kittest::{Harness, kittest::Queryable};

        let app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        let mut h = Harness::builder().with_size(egui::vec2(1100.0, 740.0)).build_ui_state(|ui, app| show(app, ui.ctx()), app);
        PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
        h.state_mut().ui.open_dialog(DialogKind::About, serde_json::Map::new());
        h.run_steps(4);
        assert!(h.query_by_label("Prism").is_some());
        assert!(h.query_by_label("NK Studio").is_some());
        assert!(h.query_by_label("© 2026 NK Studio. All rights reserved.").is_some());
        assert!(h.query_by_label(&format!("Version {}", prism_engine::build_info::VERSION)).is_some());
    }

    #[test]
    fn color_picker_has_inset_content_and_actions_at_the_right_edge() {
        use egui_kittest::{Harness, kittest::Queryable};

        for size in [egui::vec2(760.0, 480.0), egui::vec2(960.0, 640.0)] {
            let app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
            let mut h = Harness::builder().with_size(size).build_ui_state(|ui, app| show(app, ui.ctx()), app);
            PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
            crate::color_picker_ui::open(h.state_mut(), "foreground");
            h.run_steps(4);
            let frame = rects(&h.ctx)[0];
            let title = h.get_by_label("Color Picker (Foreground Color)").rect();
            let ok = h.get_by_label("OK").rect();
            let cancel = h.get_by_label("Cancel").rect();
            let web = h.get_by_label("Only Web Colors").rect();
            assert!((ok.right() - title.right()).abs() < 1.0, "OK aligns with the right content edge: {ok:?} vs {title:?}");
            assert!((cancel.right() - ok.right()).abs() < 1.0);
            assert!(frame.right() - ok.right() >= 16.0, "buttons retain the window's padding");
            assert!(web.left() - frame.left() >= 16.0, "checkbox has comfortable left padding");
            assert!(frame.bottom() - web.bottom() >= 16.0, "checkbox has comfortable bottom padding");
            assert!(title.top() - frame.top() >= 16.0, "title has top padding");
            assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(frame), "padded picker fits {size:?}: {frame:?}");
            // A click anywhere inside the added margin must stay out of the canvas eyedropper.
            let margin = egui::pos2(frame.left() + 8.0, web.center().y);
            h.hover_at(margin);
            h.run_steps(1);
            assert!(free_pointer_over(&h.ctx, egui::Rect::from_min_size(egui::Pos2::ZERO, size)).is_none());
        }
    }

    /// Layer Style is a window of its own, as in Photoshop, also opened from the main window: the
    /// system's title bar on macOS, app-modal. Headless (embedded viewports) it stays in the
    /// window as an egui modal.
    #[test]
    fn layer_style_gets_a_window_of_its_own() {
        let mut session = prism_engine::Session::new();
        session.execute("file.new", serde_json::json!({"width": 64, "height": 64})).unwrap();
        session.execute("layer.new.layer", serde_json::json!({})).unwrap();
        let mut app = PrismApp::new(session, crate::Services::default());
        let id = crate::layer_style::open(&mut app, None).unwrap();
        let d = app.ui.dialogs.iter().find(|d| d.id == id).cloned().expect("the dialog");
        assert!(d.window.is_none(), "opened from the main window");
        assert!(floats(&d) && crate::native_dialogs::own_window(&d));
        assert!(system_window(&d));
        assert!(!blocks_host(&app, &egui::Context::default()));
        // So are the ones from before the rule.
        app.ui.open_dialog(DialogKind::About, serde_json::Map::new());
        assert!(system_window(app.ui.dialogs.last().expect("about")));
    }

    /// Photoshop's Layer Style dialog keeps one size whichever page is shown: picking another
    /// effect in the list must not make the window taller or shorter, in English or Korean, and
    /// every page must fit without scrolling.
    #[test]
    fn layer_style_keeps_its_size_on_every_page() {
        use egui_kittest::Harness;

        for code in ["en", "ko"] {
            let lang = crate::i18n::Lang::from_code(code).expect("registered language");
            let _language = crate::i18n::language_scope(lang);
            let mut session = prism_engine::Session::new();
            session.execute("file.new", serde_json::json!({"width": 64, "height": 64})).unwrap();
            session.execute("layer.new.layer", serde_json::json!({})).unwrap();
            let app = PrismApp::new(session, crate::Services::default());
            let mut h = Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_ui_state(|ui, app| show(app, ui.ctx()), app);
            PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
            crate::layer_style::open(h.state_mut(), None).unwrap();
            let pages = crate::layer_style::add_every_page(&mut h.state_mut().ui.dialogs[0].fields);
            assert!(pages.len() >= 14, "Styles, Blending Options, ten effects and the bevel's parts: {pages:?}");

            let mut first: Option<egui::Rect> = None;
            let mut too_tall = Vec::new();
            for page in &pages {
                h.state_mut().ui.dialogs[0].fields.insert("selected".into(), serde_json::json!(page));
                h.run_steps(3);
                let frame = rects(&h.ctx)[0];
                let content = crate::layer_style::page_content_height(&h.ctx).unwrap();
                if content > crate::layer_style::page_h(&h.ctx) + 0.5 {
                    too_tall.push(format!("{code} {page}: {content}"));
                }
                let first = *first.get_or_insert(frame);
                assert!((frame.height() - first.height()).abs() < 0.5, "{code}: page {page} resized the dialog: {frame:?} vs {first:?}");
                assert!((frame.width() - first.width()).abs() < 0.5, "{code}: page {page} resized the dialog: {frame:?} vs {first:?}");
                assert_eq!(frame.min, first.min, "{code}: page {page} moved the dialog");
            }
            assert!(too_tall.is_empty(), "pages taller than {} scroll: {too_tall:?}", crate::layer_style::page_h(&h.ctx));
        }
    }

    #[test]
    fn dragging_the_title_bar_moves_the_dialog() {
        use egui_kittest::{Harness, kittest::Queryable};

        let app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        let mut harness = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_ui_state(|ui, app| show(app, ui.ctx()), app);
        PrismApp::setup_context(&harness.ctx, crate::theme::ThemeKind::ALL[0]);
        harness.state_mut().ui.open_dialog(DialogKind::LayerStyle, serde_json::Map::new());
        harness.run_steps(3);
        let before = harness.get_by_label("Layer Style").rect();

        // Grab the title text itself: it must move the dialog, not select the text.
        let from = before.center();
        harness.hover_at(from);
        harness.drag_at(from);
        harness.run_steps(2);
        for i in 1..=10 {
            harness.hover_at(from + egui::vec2(-12.0, 8.0) * i as f32);
            harness.run_steps(1);
        }
        harness.drop_at(from + egui::vec2(-120.0, 80.0));
        harness.run_steps(3);

        let moved = harness.get_by_label("Layer Style").rect().min - before.min;
        assert!((moved - egui::vec2(-120.0, 80.0)).length() < 1.0, "dialog moved by {moved:?}");
        assert_eq!(harness.state().ui.dialogs.len(), 1, "dragging must not close the dialog");
    }
}
