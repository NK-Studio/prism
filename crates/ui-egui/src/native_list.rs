//! Dialog windows: a dropdown opens the platform's own popup menu, as Photoshop's do. A dialog is
//! a window only as large as its contents and egui can't draw past it, so a long list (the blend
//! modes) would be squeezed inside; a native menu floats past the window's edges, which keeps its
//! size, and brings the platform's keyboard handling.
//!
//! Pure and platform-free, like [`crate::native_popup`]: the desktop app supplies the menu
//! ([`crate::Services::popup_list`]). Without one, in the main window, and for automation input
//! (which a menu must never block) the dropdown is `egui::ComboBox`.

use egui::{Context, Id, Rect, Response, Sense, StrokeKind, TextStyle, Ui, Vec2, ViewportId, WidgetInfo, WidgetText, WidgetType, pos2, vec2};

/// What the platform is asked to show.
#[derive(Clone, Debug)]
pub struct Request {
    pub items: Vec<String>,
    /// The current item, checked (and on macOS shown over the box).
    pub selected: Option<usize>,
    /// The closed box on the desktop, in egui points from the desktop's top left.
    pub at: Rect,
    /// Native points per egui point (macOS places menus in native points).
    pub zoom: f32,
    /// Desktop pixels per egui point (Windows places menus in pixels).
    pub pixels_per_point: f32,
    /// Prism wears a dark theme.
    pub dark: bool,
}

/// Takes the chosen item, or `None` for a menu closed without a choice.
pub type Reply = Box<dyn FnOnce(Option<usize>) + Send>;

/// Shows a popup menu and replies once it closes, before returning or later.
pub type PopupListFn = Box<dyn FnMut(Request, Reply)>;

#[derive(Clone)]
struct Pending {
    widget: Id,
    viewport: ViewportId,
    request: Request,
}

#[derive(Clone, Copy)]
struct Answer(Option<usize>);

fn allowed_key(viewport: ViewportId) -> Id {
    Id::new(("native-list-allowed", viewport))
}

fn open_key(viewport: ViewportId) -> Id {
    Id::new(("native-list-open", viewport))
}

fn pending_key() -> Id {
    Id::new("native-list-pending")
}

fn answer_key(widget: Id) -> Id {
    widget.with("native-list-answer")
}

/// Says whether the window `ctx` is drawing may open native menus for its dropdowns.
pub(crate) fn allow(ctx: &Context, on: bool) {
    let key = allowed_key(ctx.viewport_id());
    ctx.data_mut(|m| m.insert_temp(key, on));
}

/// Do the dropdowns of the window `ctx` is drawing open native menus now?
pub(crate) fn available(ctx: &Context) -> bool {
    let key = allowed_key(ctx.viewport_id());
    ctx.data(|m| m.get_temp(key)).unwrap_or(false) && !crate::doc_windows::automated(ctx)
}

/// The closed box showing `label`, at least `width` wide; a click asks for the menu of `items`
/// (with `selected` checked). Returns the box and the item chosen since the last pass.
pub(crate) fn dropdown(
    ui: &mut Ui,
    id: &str,
    label: &str,
    width: f32,
    selected: Option<usize>,
    items: impl FnOnce() -> Vec<String>,
) -> (Response, Option<usize>) {
    let id = ui.make_persistent_id(Id::new(id));
    let viewport = ui.ctx().viewport_id();
    let open = ui.data(|m| m.get_temp::<Id>(open_key(viewport))) == Some(id);
    let response = closed_box(ui, id, label, width, open);
    if response.clicked() {
        let ctx = ui.ctx();
        let origin = ctx.input(|i| i.viewport().inner_rect.map_or(Vec2::ZERO, |r| r.min.to_vec2()));
        // In a dialog's own window the box's layer isn't moved or scaled, so this is its place.
        let request = Request {
            items: items(),
            selected,
            at: response.rect.translate(origin),
            zoom: ctx.zoom_factor(),
            pixels_per_point: ctx.pixels_per_point(),
            dark: crate::theme::Tokens::get(ctx).dark(),
        };
        ctx.data_mut(|m| m.insert_temp(pending_key(), Pending { widget: id, viewport, request }));
        // The main window shows the menu at the start of its next frame.
        ctx.request_repaint_of(ViewportId::ROOT);
    }
    let answer: Option<Answer> = take(ui.ctx(), answer_key(id));
    (response, answer.and_then(|a| a.0))
}

/// At the start of a frame: show the menu a dropdown asked for. Its answer goes to that dropdown
/// on its window's next pass.
pub fn perform(show: Option<&mut PopupListFn>, ctx: &Context) {
    let Some(p) = take::<Pending>(ctx, pending_key()) else { return };
    let Some(show) = show else { return };
    ctx.data_mut(|m| m.insert_temp(open_key(p.viewport), p.widget));
    let (ctx, widget, viewport) = (ctx.clone(), p.widget, p.viewport);
    show(
        p.request,
        Box::new(move |chosen| {
            ctx.data_mut(|m| {
                m.remove::<Id>(open_key(viewport));
                m.insert_temp(answer_key(widget), Answer(chosen));
            });
            ctx.request_repaint_of(viewport);
            ctx.request_repaint();
        }),
    );
}

/// Reads and forgets the value under `id`.
fn take<T: Clone + Send + Sync + 'static>(ctx: &Context, id: Id) -> Option<T> {
    ctx.data_mut(|m| {
        let value = m.get_temp::<T>(id);
        if value.is_some() {
            m.remove::<T>(id);
        }
        value
    })
}

/// The closed box, drawn as `egui::ComboBox` draws its own.
fn closed_box(ui: &mut Ui, id: Id, label: &str, width: f32, open: bool) -> Response {
    let pad = ui.spacing().button_padding;
    let gap = ui.spacing().icon_spacing;
    let icon = Vec2::splat(ui.spacing().icon_width);
    let wrap = ui.wrap_mode();
    let galley = WidgetText::from(label).into_galley(ui, Some(wrap), ui.available_width() - 2.0 * pad.x - gap - icon.x, TextStyle::Button);
    let inner = vec2((galley.size().x + gap + icon.x).max(width - 2.0 * pad.x), galley.size().y.max(icon.y));
    let mut size = inner + 2.0 * pad;
    size.y = size.y.max(ui.spacing().interact_size.y);
    let (_, rect) = ui.allocate_space(size);
    let response = ui.interact(rect, id, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| {
        let mut info = WidgetInfo::new(WidgetType::ComboBox);
        info.enabled = enabled;
        info.current_text_value = Some(label.to_owned());
        info
    });
    if ui.is_rect_visible(rect) {
        let visuals = if open { ui.visuals().widgets.open } else { *ui.style().interact(&response) };
        ui.painter().rect(rect.expand(visuals.expansion), visuals.corner_radius, visuals.weak_bg_fill, visuals.bg_stroke, StrokeKind::Inside);
        let inner = rect.shrink2(pad);
        let icon_rect = Rect::from_min_size(pos2(inner.right() - icon.x, inner.center().y - icon.y / 2.0), icon);
        crate::widgets::chevron_icon(ui, icon_rect.expand(visuals.expansion), &visuals, open);
        ui.painter().galley(pos2(inner.left(), inner.center().y - galley.size().y / 2.0), galley, visuals.text_color());
    }
    response
}
