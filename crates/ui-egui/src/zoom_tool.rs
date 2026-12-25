//! Zoom tool drags (#171).
//!
//! With Scrubby Zoom on (the default, as in Photoshop) press-and-drag zooms continuously: right
//! zooms in, left zooms out, anchored at the point where the button went down. With it off, the
//! drag draws a rectangle and the release zooms to fit it. A click (no drag) still steps the zoom
//! in, or out with ⌥ (handled by the canvas).

use egui::{Pos2, Rect, Vec2, ViewportId, vec2};
use prism_doc::DocId;

use crate::PrismApp;
use crate::canvas::ViewXform;
use crate::paint_mouse::Buttons;
use crate::state::View;
use crate::{icons, widgets};

/// Zoom limits of the canvas (1 % … 6400 %).
pub const MIN_ZOOM: f32 = 0.01;
pub const MAX_ZOOM: f32 = 64.0;
/// Horizontal drag (screen points) that doubles, or halves, the zoom.
pub const DOUBLING: f32 = 100.0;

/// The smallest floating window Resize Windows to Fit leaves.
const MIN_WINDOW: Vec2 = vec2(320.0, 240.0);
/// Room Resize Windows to Fit keeps free of the display's edges.
const SCREEN_MARGIN: f32 = 80.0;

/// The Zoom tool's options bar, in Photoshop's order: zoom in / out, Resize Windows to Fit, Zoom
/// All Windows, Scrubby Zoom, the zoom percentage, Fit Screen and Fill Screen.
pub fn options_bar(app: &mut PrismApp, ui: &mut egui::Ui) {
    let out = app.ui.tool_options.zoom_out;
    for (icon, label, is_out) in [("zoom-in", "Zoom In", false), ("zoom-out", "Zoom Out", true)] {
        let selected = out == is_out;
        let resp = icons::button(ui, icon, 26.0, selected, label);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, tl!(label)));
        if resp.clicked() {
            app.ui.tool_options.zoom_out = is_out;
        }
    }
    widgets::vline(ui, 20.0);
    let o = &mut app.ui.tool_options;
    widgets::checkbox(ui, &mut o.zoom_resize_windows, tl!("Resize Windows to Fit"));
    widgets::checkbox(ui, &mut o.zoom_all_windows, tl!("Zoom All Windows"));
    widgets::checkbox(ui, &mut o.zoom_scrubby, tl!("Scrubby Zoom"));
    let index = app.session.active_index();
    ui.add_enabled_ui(index.is_some(), |ui| {
        percent_field(app, ui, index);
        if widgets::secondary_button(ui, tl!("Fit Screen"), 0.0).clicked()
            && let Some(i) = index
        {
            app.update_view(i, |v| (v.fit_pending, v.fill_pending) = (true, false));
        }
        if widgets::secondary_button(ui, tl!("Fill Screen"), 0.0).clicked()
            && let Some(i) = index
        {
            app.update_view(i, |v| (v.fit_pending, v.fill_pending) = (false, true));
        }
    });
}

/// The zoom percentage. A drag zooms as it goes; a typed number applies on Enter or on leaving
/// the field, so "200" doesn't pass through 2% and 20% on the way.
fn percent_field(app: &mut PrismApp, ui: &mut egui::Ui, index: Option<usize>) {
    let current = index.map_or(100.0, |i| app.camera(i).zoom * 100.0);
    let held = egui::Id::new("pc-zoom-percent");
    // A number still being typed belongs to one document, and only while the field is on screen:
    // after another tab or tool takes over, it is dropped rather than applied out of place.
    let doc = app.session.active().map(|s| s.doc.id);
    let pass = ui.ctx().cumulative_pass_nr();
    let pending = ui
        .data(|d| d.get_temp::<(Option<DocId>, u64, f32)>(held))
        .filter(|(of, at, _)| *of == doc && at.saturating_add(1) >= pass)
        .map(|(_, _, percent)| percent);
    let mut percent = pending.unwrap_or(current);
    // Read before the field: it consumes the arrow keys it steps with.
    let (apply_key, cancel) = ui.input(|i| {
        let key = |k| i.key_pressed(k);
        (key(egui::Key::Enter) || key(egui::Key::ArrowUp) || key(egui::Key::ArrowDown), key(egui::Key::Escape))
    });
    let look = widgets::FieldLook { format: Some(widgets::fmt_num2), ..widgets::FieldLook::compact() };
    // Another document's field is another widget, so a half-typed number doesn't move with it.
    let resp = ui.push_id(doc, |ui| widgets::value_field_look(ui, &mut percent, MIN_ZOOM * 100.0..=MAX_ZOOM * 100.0, "%", 72.0, &look)).inner;
    if resp.has_focus() && !resp.dragged() && !apply_key && !cancel {
        if percent != current {
            ui.data_mut(|d| d.insert_temp(held, (doc, pass, percent)));
        }
        return;
    }
    ui.data_mut(|d| d.remove::<(Option<DocId>, u64, f32)>(held));
    if !cancel
        && (resp.changed() || pending.is_some())
        && percent != current
        && percent.is_finite()
        && let Some(i) = index
    {
        app.update_view(i, |v| {
            v.zoom = (percent / 100.0).clamp(MIN_ZOOM, MAX_ZOOM);
            (v.fit_pending, v.fill_pending) = (false, false);
        });
    }
}

/// What the Zoom tool's options do after a click or drag took `view` from zoom `before`: the other
/// views follow (Zoom All Windows) and a floating window resizes (Resize Windows to Fit). `canvas`
/// is the image area, `doc` the document's size in pixels.
pub(crate) fn follow(app: &mut PrismApp, ctx: &egui::Context, view: &mut View, before: f32, canvas: Rect, doc: [u32; 2]) {
    if view.zoom == before || !(before.is_finite() && before > 0.0) {
        return;
    }
    if app.ui.tool_options.zoom_all_windows {
        // The view being drawn is stored again by the caller, so it isn't scaled twice. One still
        // waiting to be fitted has no zoom of its own yet.
        let ratio = view.zoom / before;
        let others = app.ui.views.iter_mut().chain(app.ui.windows.iter_mut().map(|w| &mut w.view));
        for other in others.filter(|v| !v.fit_pending) {
            other.zoom = (other.zoom * ratio).clamp(MIN_ZOOM, MAX_ZOOM);
            other.fill_pending = false;
        }
    }
    // Only a floating document window is Prism's to resize, not the main one with its panels.
    if !app.ui.tool_options.zoom_resize_windows || ctx.viewport_id() == ViewportId::ROOT {
        return;
    }
    let (inner, monitor) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().monitor_size));
    let Some(inner) = inner else { return };
    let chrome = (inner.size() - canvas.size()).max(Vec2::ZERO);
    let max = monitor.map_or(vec2(1920.0, 1080.0), |m| m - Vec2::splat(SCREEN_MARGIN));
    let image = image_size(doc, view.zoom, view.rotation);
    let size = window_size(image, chrome, max);
    if (size - inner.size()).length() > 0.5 {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        if image.x <= size.x - chrome.x && image.y <= size.y - chrome.y {
            view.center = [doc[0] as f32 / 2.0, doc[1] as f32 / 2.0];
        }
    }
}

/// The points a `doc`-pixel image covers on screen at `zoom`, turned by `rotation` degrees.
fn image_size(doc: [u32; 2], zoom: f32, rotation: f32) -> Vec2 {
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (w, h) = (doc[0] as f32, doc[1] as f32);
    vec2(w * cos.abs() + h * sin.abs(), w * sin.abs() + h * cos.abs()) * zoom
}

/// The window size that fits `image` plus the window's `chrome`, within [`MIN_WINDOW`] and `max`.
fn window_size(image: Vec2, chrome: Vec2, max: Vec2) -> Vec2 {
    (image + chrome).max(MIN_WINDOW).min(max.max(MIN_WINDOW)).round()
}

/// A Zoom-tool drag in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ZoomDrag {
    /// Screen point where the button went down.
    anchor: Pos2,
    /// The document point under it when the drag began (it stays under the anchor).
    doc: [f64; 2],
    zoom0: f32,
    /// Scrubby Zoom off: a zoom rectangle, its current corner.
    rect_to: Option<Pos2>,
}

fn id() -> egui::Id {
    egui::Id::new("pc-zoom-tool-drag")
}

/// The scrubby zoom for a horizontal drag of `dx` points from a press at zoom `zoom0`.
pub fn scrub_zoom(zoom0: f32, dx: f32) -> f32 {
    // ±40 doublings already span far more than the zoom range; it keeps the power finite.
    let e = if dx.is_finite() { (dx / DOUBLING).clamp(-40.0, 40.0) } else { 0.0 };
    let z = zoom0 * e.exp2();
    if z.is_finite() { z.clamp(MIN_ZOOM, MAX_ZOOM) } else { 1.0 }
}

/// Set `view` to `zoom` with document point `doc` shown at screen point `screen`.
pub fn anchor_view(view: &mut View, xf: &ViewXform, screen: Pos2, doc: [f64; 2], zoom: f32) {
    view.zoom = zoom;
    let d = (screen - xf.rect.center()) / zoom;
    let dx = if xf.flip { -d.x } else { d.x };
    view.center = [doc[0] as f32 - dx, doc[1] as f32 - d.y];
}

/// Route the canvas buttons for the Zoom tool. Returns true when it consumed the drag (the
/// canvas then handles only the click).
/// `out`: a click or a tiny rectangle zooms out.
pub fn drag(app: &PrismApp, ctx: &egui::Context, view: &mut View, xf: &ViewXform, b: &Buttons, pointer: Option<Pos2>, out: bool) -> bool {
    let scrubby = app.ui.tool_options.zoom_scrubby;
    if b.started {
        let anchor = ctx.input(|i| i.pointer.press_origin()).filter(|p| xf.rect.contains(*p)).or(pointer);
        if let Some(anchor) = anchor {
            let z = ZoomDrag { anchor, doc: xf.to_doc(anchor), zoom0: view.zoom, rect_to: (!scrubby).then_some(anchor) };
            ctx.data_mut(|d| d.insert_temp(id(), z));
        }
    }
    let Some(mut z) = ctx.data(|d| d.get_temp::<ZoomDrag>(id())) else { return b.started || b.dragged || b.stopped };
    if let Some(p) = pointer.filter(|_| b.dragged || b.stopped) {
        match z.rect_to.as_mut() {
            Some(to) => *to = p,
            None => anchor_view(view, xf, z.anchor, z.doc, scrub_zoom(z.zoom0, p.x - z.anchor.x)),
        }
        ctx.data_mut(|d| d.insert_temp(id(), z));
    }
    if b.stopped {
        ctx.data_mut(|d| d.remove::<ZoomDrag>(id()));
        if let Some(to) = z.rect_to {
            zoom_to_rect(view, xf, Rect::from_two_pos(z.anchor, to), z.anchor, out);
        }
    }
    true
}

/// Scrubby Zoom off: zoom so the dragged rectangle fills the canvas (a tiny one steps the zoom
/// at the press point; `out` steps out).
fn zoom_to_rect(view: &mut View, xf: &ViewXform, r: Rect, anchor: Pos2, out: bool) {
    if out || r.width() < 4.0 || r.height() < 4.0 {
        let doc = xf.to_doc(anchor);
        anchor_view(view, xf, anchor, doc, crate::canvas::zoom_step(view.zoom, if out { -1 } else { 1 }).clamp(MIN_ZOOM, MAX_ZOOM));
        return;
    }
    let k = (xf.rect.width() / r.width()).min(xf.rect.height() / r.height());
    let zoom = (view.zoom * k).clamp(MIN_ZOOM, MAX_ZOOM);
    let c = xf.to_doc(r.center());
    anchor_view(view, xf, xf.rect.center(), c, zoom);
}

/// Scrubby Zoom off: the zoom rectangle being dragged, as marching ants.
pub fn draw(ctx: &egui::Context, painter: &egui::Painter) {
    let Some(z) = ctx.data(|d| d.get_temp::<ZoomDrag>(id())) else { return };
    let Some(to) = z.rect_to else { return };
    let r = Rect::from_two_pos(z.anchor, to);
    let r = Rect::from_min_max(r.min.round() + vec2(0.5, 0.5), r.max.round() + vec2(0.5, 0.5));
    crate::tool_feedback::draw_ants(painter, &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton};
    use egui_kittest::Harness;
    use serde_json::json;

    #[test]
    fn scrub_zoom_is_continuous_and_clamped() {
        assert_eq!(scrub_zoom(1.0, 0.0), 1.0);
        assert!((scrub_zoom(1.0, DOUBLING) - 2.0).abs() < 1e-5);
        assert!((scrub_zoom(1.0, -DOUBLING) - 0.5).abs() < 1e-5);
        // Monotone: every point of drag to the right zooms in a little more.
        let zs: Vec<f32> = (0..50).map(|i| scrub_zoom(0.7, i as f32 * 3.0)).collect();
        assert!(zs.windows(2).all(|w| w[1] > w[0]));
        assert_eq!(scrub_zoom(1.0, 1e6), MAX_ZOOM);
        assert_eq!(scrub_zoom(1.0, -1e6), MIN_ZOOM);
        assert_eq!(scrub_zoom(2.0, f32::NAN), 2.0);
    }

    fn harness(scrubby: bool) -> Harness<'static, PrismApp> {
        let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        app.run("file.new", json!({"width": 400, "height": 300})).unwrap();
        app.sync_views();
        app.ui.extras.rulers = false;
        app.ui.tool = crate::state::Tool::Zoom;
        app.ui.tool_options.zoom_scrubby = scrubby;
        let mut h = Harness::builder().with_size(vec2(1000.0, 700.0)).build_ui_state(
            |ui, app: &mut PrismApp| {
                // Fonts set up after the first frame only apply from the next one.
                if !ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                    return;
                }
                egui::CentralPanel::default().show(ui, |ui| crate::canvas::document_area(app, ui));
            },
            app,
        );
        PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
        h.run_steps(4);
        h
    }

    fn view_xf(h: &Harness<'static, PrismApp>) -> ViewXform {
        let app = h.state();
        let v = &app.ui.views[0];
        ViewXform { rect: app.last_canvas_rect, zoom: v.zoom, center: v.center, flip: false, rotation: v.rotation }
    }

    fn press(h: &mut Harness<'static, PrismApp>, p: Pos2, pressed: bool) {
        h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }

    #[test]
    fn scrubby_zoom_drags_continuously_about_the_press_point() {
        let mut h = harness(true);
        let r = h.state().last_canvas_rect;
        let p0 = r.center() + vec2(-150.0, 60.0);
        let doc0 = view_xf(&h).to_doc(p0);
        let z0 = h.state().current_zoom();
        h.event(Event::PointerMoved(p0));
        h.step();
        press(&mut h, p0, true);
        // Right: zooms in a little more each frame, the pressed document point stays put.
        let mut last = z0;
        for i in 1..=8 {
            h.event(Event::PointerMoved(p0 + vec2(i as f32 * 15.0, (i % 3) as f32)));
            h.step();
            let z = h.state().current_zoom();
            assert!(z > last, "frame {i}: {last} -> {z}");
            last = z;
            let s = view_xf(&h).to_screen(doc0[0] as f32, doc0[1] as f32);
            assert!(s.distance(p0) < 0.5, "anchor drifted to {s:?} (pressed at {p0:?})");
        }
        // Back left past the press point: zooms out below the start.
        h.event(Event::PointerMoved(p0 - vec2(60.0, 0.0)));
        h.step();
        let z = h.state().current_zoom();
        assert!(z < z0 && (z - scrub_zoom(z0, -60.0)).abs() < 1e-4, "{z0} -> {z}");
        press(&mut h, p0 - vec2(60.0, 0.0), false);
        h.run_steps(2);
        // Release keeps the zoom; nothing was painted or recorded.
        assert!((h.state().current_zoom() - z).abs() < 1e-5);
        assert_eq!(h.state().session.documents()[0].history.past_len(), 0);
        // A plain click still steps in.
        let zc = h.state().current_zoom();
        h.event(Event::PointerMoved(p0));
        h.step();
        press(&mut h, p0, true);
        press(&mut h, p0, false);
        h.run_steps(2);
        assert_eq!(h.state().current_zoom(), crate::canvas::zoom_step(zc, 1));
    }

    #[test]
    fn zoom_rectangle_without_scrubby_zoom() {
        let mut h = harness(false);
        let r = h.state().last_canvas_rect;
        let z0 = h.state().current_zoom();
        let a = r.center() - vec2(60.0, 40.0);
        let b = r.center() + vec2(60.0, 40.0);
        let mid = view_xf(&h).to_doc(r.center());
        h.event(Event::PointerMoved(a));
        h.step();
        press(&mut h, a, true);
        for t in [0.3, 0.7, 1.0] {
            h.event(Event::PointerMoved(a + (b - a) * t));
            h.step();
        }
        assert_eq!(h.state().current_zoom(), z0, "no zoom while the rectangle is drawn");
        press(&mut h, b, false);
        h.run_steps(2);
        let z = h.state().current_zoom();
        let k = (r.width() / 120.0).min(r.height() / 80.0);
        assert!((z - z0 * k).abs() < z0 * k * 0.02, "{z0} * {k} vs {z}");
        // The rectangle's centre is now the view centre.
        let c = h.state().ui.views[0].center;
        assert!((c[0] as f64 - mid[0]).abs() < 1.0 && (c[1] as f64 - mid[1]).abs() < 1.0, "{c:?} vs {mid:?}");
    }
}

#[cfg(test)]
mod options_tests {
    use egui::{Pos2, Rect, accesskit::Role, vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;

    use super::{MIN_WINDOW, image_size, window_size};
    use crate::PrismApp;

    fn harness(documents: usize) -> Harness<'static, PrismApp> {
        let mut session = prism_engine::Session::new();
        for _ in 0..documents {
            session.execute("file.new", json!({"width": 400, "height": 300})).unwrap();
        }
        let mut h = Harness::builder().with_size(vec2(1440.0, 900.0)).with_max_steps(64).build_eframe(move |cc| {
            PrismApp::setup_context(&cc.egui_ctx, Default::default());
            PrismApp::new(session, crate::Services::default())
        });
        h.state_mut().ui.tool = crate::state::Tool::Zoom;
        h.run_steps(8);
        h
    }

    /// The topmost node with this role and label (the options bar sits above every panel).
    fn node(h: &Harness<'_, PrismApp>, label: &str, role: Role) -> Rect {
        h.query_all_by_role(role)
            // egui publishes a plain label's text as its value, a button's as its name.
            .filter(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()).is_some_and(|l| l == label))
            .map(|n| n.rect())
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap_or_else(|| panic!("no {role:?} {label}"))
    }

    fn click(h: &mut Harness<'_, PrismApp>, at: Pos2) {
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(3);
    }

    #[test]
    fn options_bar_follows_photoshops_order() {
        let h = harness(1);
        let field = h.query_all_by_role(Role::SpinButton).map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        let order = [
            node(&h, "Zoom In", Role::Button),
            node(&h, "Zoom Out", Role::Button),
            node(&h, "Resize Windows to Fit", Role::Label),
            node(&h, "Zoom All Windows", Role::Label),
            node(&h, "Scrubby Zoom", Role::Label),
            field,
            node(&h, "Fit Screen", Role::Button),
            node(&h, "Fill Screen", Role::Button),
        ];
        for pair in order.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{pair:?}");
            assert!((pair[0].center().y - pair[1].center().y).abs() < 4.0, "one row: {pair:?}");
        }
    }

    #[test]
    fn the_minus_button_makes_a_click_zoom_out() {
        let mut h = harness(1);
        let z0 = h.state().current_zoom();
        let minus = node(&h, "Zoom Out", Role::Button).center();
        click(&mut h, minus);
        assert!(h.state().ui.tool_options.zoom_out);
        let canvas = h.state().last_canvas_rect.center();
        click(&mut h, canvas);
        assert_eq!(h.state().current_zoom(), crate::canvas::zoom_step(z0, -1));
        let plus = node(&h, "Zoom In", Role::Button).center();
        click(&mut h, plus);
        let z1 = h.state().current_zoom();
        click(&mut h, canvas);
        assert_eq!(h.state().current_zoom(), crate::canvas::zoom_step(z1, 1));
    }

    #[test]
    fn zoom_all_windows_scales_the_other_documents_once() {
        let mut h = harness(2);
        // Show the other tab once, so it has a zoom of its own.
        h.state_mut().run("document.activate", json!({"document": 0})).unwrap();
        h.run_steps(4);
        h.state_mut().run("document.activate", json!({"document": 1})).unwrap();
        h.run_steps(4);
        h.state_mut().ui.tool_options.zoom_all_windows = true;
        let (other, active) = (h.state().ui.views[0].zoom, h.state().ui.views[1].zoom);
        let canvas = h.state().last_canvas_rect.center();
        click(&mut h, canvas);
        let zoomed = h.state().ui.views[1].zoom;
        assert_eq!(zoomed, crate::canvas::zoom_step(active, 1));
        let ratio = zoomed / active;
        assert!((h.state().ui.views[0].zoom - other * ratio).abs() < 1e-4);
    }

    #[test]
    fn a_typed_percentage_applies_on_enter() {
        let mut h = harness(1);
        let z0 = h.state().current_zoom();
        let field = h.query_all_by_role(Role::SpinButton).map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        click(&mut h, field.center());
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        for digit in ["2", "0", "0"] {
            h.event(egui::Event::Text(digit.into()));
            h.run_steps(1);
            assert_eq!(h.state().current_zoom(), z0, "nothing applies while typing");
        }
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert!((h.state().current_zoom() - 2.0).abs() < 1e-4, "{}", h.state().current_zoom());
    }

    #[test]
    fn a_half_typed_percentage_does_not_follow_to_another_document() {
        let mut h = harness(2);
        let field = h.query_all_by_role(Role::SpinButton).map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        click(&mut h, field.center());
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(1);
        h.event(egui::Event::Text("7".into()));
        h.run_steps(1);
        h.state_mut().run("document.activate", json!({"document": 0})).unwrap();
        h.run_steps(6);
        assert!((h.state().current_zoom() - 0.07).abs() > 1e-3, "{}", h.state().current_zoom());
    }

    #[test]
    fn resized_windows_fit_the_image_within_the_display() {
        let chrome = vec2(10.0, 30.0);
        let max = vec2(1000.0, 800.0);
        assert_eq!(window_size(image_size([400, 300], 2.0, 0.0), chrome, max), vec2(810.0, 630.0));
        assert_eq!(window_size(image_size([400, 300], 0.1, 0.0), chrome, max), MIN_WINDOW);
        assert_eq!(window_size(image_size([4000, 3000], 4.0, 0.0), chrome, max), max);
        let turned = image_size([400, 300], 1.0, 90.0);
        assert!((turned - vec2(300.0, 400.0)).length() < 1e-3, "{turned:?}");
        // A display smaller than the minimum (or a bogus reading) doesn't invert the bounds.
        assert_eq!(window_size(vec2(100.0, 100.0), chrome, vec2(-5.0, -5.0)), MIN_WINDOW);
    }
}
