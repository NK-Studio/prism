//! Custom widgets for the Prism look: cards with pill tabs, thin sliders with round knobs,
//! monospace value fields with dimmed units, toggle switches, primary/secondary buttons.

use egui::{Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::theme::{self, Tokens};

/// An accent insertion line on one edge of `r` while a drag hovers it (vertical: on its left or,
/// `after`, right edge; else on its top or bottom).
pub fn drop_line(ui: &Ui, r: Rect, after: bool, vertical: bool, t: &Tokens) {
    let s = Stroke::new(2.0, t.accent);
    if vertical {
        let x = if after { r.right() } else { r.left() };
        ui.painter().line_segment([pos2(x, r.top() + 2.0), pos2(x, r.bottom() - 2.0)], s);
    } else {
        let y = if after { r.bottom() } else { r.top() };
        ui.painter().line_segment([pos2(r.left() + 4.0, y), pos2(r.right() - 4.0, y)], s);
    }
}

/// Draw a bevelled box (Classic theme) or a flat rounded box.
pub fn surface(ui: &Ui, rect: Rect, fill: Color32, raised: bool) {
    let t = Tokens::get(ui.ctx());
    let p = ui.painter();
    p.rect_filled(rect, t.radius_sm, fill);
    if t.bevel {
        let (hi, lo) = if raised { (Color32::WHITE, Color32::from_gray(64)) } else { (Color32::from_gray(64), Color32::WHITE) };
        p.line_segment([rect.left_bottom(), rect.left_top()], Stroke::new(1.0, hi));
        p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0, hi));
        p.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0, lo));
        p.line_segment([rect.right_bottom(), rect.left_bottom()], Stroke::new(1.0, lo));
    }
}

/// A dock card: rounded container with a header of pill tabs and optional trailing actions.
/// Returns the index of the selected tab.
pub fn card(ui: &mut Ui, id: &str, tabs: &[&str], selected: &mut usize, body: impl FnOnce(&mut Ui, usize)) {
    let _ = card_ex(ui, id, tabs, selected, false, 0.0, body);
}

/// What happened on a card's tab strip this frame (see [`card_ex`]).
pub struct CardResponse {
    /// The tab strip background: drag to move the group, double-click to collapse it.
    pub strip: Response,
    /// The panel menu button (hamburger in Pro, ellipsis in Studio).
    pub menu: Response,
    /// A tab was double-clicked (Photoshop collapses the group).
    pub tab_double_clicked: bool,
    /// Rects of the tabs on the strip, `(tab index, rect)`; tabs that don't fit are in the
    /// chevron menu instead (#151).
    pub tabs: Vec<(usize, Rect)>,
    /// The » overflow button, when some tabs didn't fit.
    pub chevron: Option<Rect>,
}

/// [`card`] that can be collapsed to its tab strip and reports strip and menu interactions.
/// `trailing` is room left free on the tab strip just before the menu button.
pub fn card_ex(ui: &mut Ui, id: &str, tabs: &[&str], selected: &mut usize, collapsed: bool, trailing: f32, body: impl FnOnce(&mut Ui, usize)) -> CardResponse {
    let t = Tokens::get(ui.ctx());
    if t.pro {
        return pro_panel(ui, id, tabs, selected, collapsed, trailing, body);
    }
    let frame = egui::Frame::NONE
        .fill(t.card)
        .stroke(Stroke::new(1.0, t.card_border))
        .corner_radius(CornerRadius::same(t.radius as u8))
        .inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: if collapsed { 6 } else { 10 } });
    let out = frame
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Registered before the tabs so they keep their clicks; drags fall through to it.
            let strip_rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 22.0));
            let strip = ui.interact(strip_rect, ui.id().with((id, "strip")), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
            // Pill tabs left of the menu button; they elide or overflow into a chevron (#151).
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            let tip = crate::i18n::fmt(tl!("{name} options"), &[("name", tl!(tabs.get(*selected).copied().unwrap_or(id)))]);
            let menu_rect = Rect::from_min_max(pos2(row.right() - 22.0, row.top() + 1.0), pos2(row.right(), row.bottom() - 1.0));
            let menu = crate::icons::button(&mut ui.new_child(egui::UiBuilder::new().max_rect(menu_rect)), "ellipsis", 22.0, false, &tip);
            let area = Rect::from_min_max(row.min, pos2((menu_rect.left() - 4.0 - trailing).max(row.left()), row.bottom()));
            let tabs_out = crate::tab_strip::pill_tabs(ui, ui.id().with((id, "tabs")), area, tabs, selected);
            if !collapsed {
                ui.add_space(6.0);
                body(ui, *selected);
            }
            CardResponse { strip, menu, tab_double_clicked: tabs_out.double_clicked, tabs: tabs_out.tabs, chevron: tabs_out.chevron }
        })
        .inner;
    ui.add_space(6.0);
    out
}

/// Photoshop-grammar panel group: dark tab strip with flat tabs, flat body, hamburger menu.
fn pro_panel(ui: &mut Ui, id: &str, tabs: &[&str], selected: &mut usize, collapsed: bool, trailing: f32, body: impl FnOnce(&mut Ui, usize)) -> CardResponse {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width();
    // Tab strip. Its background senses drags (move the group) and double-clicks (collapse);
    // the tabs, registered after it, keep their clicks.
    let (strip, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let strip_resp = ui.interact(strip, ui.id().with((id, "strip")), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Grab);
    let rounding = if collapsed { CornerRadius::same(3) } else { CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 } };
    ui.painter().rect_filled(strip, rounding, t.tab_strip);
    // Panel menu (hamburger); the tabs stay left of it, eliding or overflowing (#151).
    let menu = Rect::from_center_size(pos2(strip.right() - 14.0, strip.center().y), vec2(20.0, 18.0));
    let tabs_out = crate::tab_strip::pro_tabs(ui, ui.id().with((id, "tabs")), strip, menu.left() - trailing, tabs, selected, collapsed);
    let mresp = ui.interact(menu, ui.id().with((id, "menu")), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let c = if mresp.hovered() { t.text } else { t.text_faint };
    for k in 0..3 {
        let y = menu.center().y - 3.5 + k as f32 * 3.5;
        ui.painter().line_segment([pos2(menu.center().x - 5.0, y), pos2(menu.center().x + 5.0, y)], Stroke::new(1.0, c));
    }
    // Body.
    if !collapsed {
        egui::Frame::NONE
            .fill(t.card)
            .corner_radius(CornerRadius { nw: 0, ne: 0, sw: 3, se: 3 })
            .inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 8 })
            .show(ui, |ui| {
                ui.set_width(width - 16.0);
                body(ui, *selected);
            });
    }
    ui.add_space(2.0);
    CardResponse { strip: strip_resp, menu: mresp, tab_double_clicked: tabs_out.double_clicked, tabs: tabs_out.tabs, chevron: tabs_out.chevron }
}

pub fn pill_tab(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let font = theme::medium(12.5);
    let galley = ui.painter().layout_no_wrap(tl!(label).to_owned(), font, t.text);
    let size = vec2(galley.size().x + 20.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, ui.is_enabled(), selected, tl!(label)));
    if selected {
        surface(ui, rect, t.hover, true);
        if !t.bevel {
            ui.painter().rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
        }
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, t.radius_sm, t.hover.gamma_multiply(0.6));
    }
    let color = if selected { t.text } else { t.text_dim };
    ui.painter().galley_with_override_text_color(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

/// How far a [`value_field`]'s number is raised to sit centred in its box: the monospace font's
/// line puts the digits a touch above the middle (measured at 6× on the field's render).
const FIELD_LIFT: f32 = -0.25;

/// Space between a [`value_field`]'s box and its number, on the left.
const FIELD_PAD: f32 = 3.0;

/// How a [`value_field`] is drawn: its box height, the number's font, and how far that font's
/// digits are raised to sit centred in the box.
#[derive(Clone, Debug)]
pub struct FieldLook {
    pub height: f32,
    pub font: egui::FontId,
    pub lift: f32,
    /// Always two decimals ("1.00"), as Photoshop shows a gamma; otherwise trailing zeros go.
    pub fixed2: bool,
    /// How the number is written, when a dialog writes it its own way (Exposure's "+1.5").
    pub format: Option<fn(f64) -> String>,
}

impl FieldLook {
    /// Panels and option bars: a 24 pt box with 12 pt monospace digits.
    pub fn compact() -> Self {
        Self { height: 24.0, font: theme::mono(12.0), lift: FIELD_LIFT, fixed2: false, format: None }
    }

    /// Photoshop's larger dialog fields (File › New): a 30 pt box with 14 pt proportional digits.
    pub fn large() -> Self {
        Self { height: 30.0, font: egui::FontId::proportional(14.0), lift: 0.5, fixed2: false, format: None }
    }
}

/// Monospace numeric field with a dimmed unit suffix, Photoshop style. Drag to scrub.
pub fn value_field(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, width: f32) -> Response {
    value_field_in(ui, value, range, suffix, width, 0.0, &FieldLook::compact()).0
}

/// A [`value_field`] drawn with `look` (its height and font).
pub fn value_field_look(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, width: f32, look: &FieldLook) -> Response {
    value_field_in(ui, value, range, suffix, width, 0.0, look).0
}

/// A [`value_field`] that leaves `trailing` points free inside its box, right of the suffix, and
/// returns the box with the number's response.
fn value_field_in(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    width: f32,
    trailing: f32,
    look: &FieldLook,
) -> (Response, Rect) {
    let t = Tokens::get(ui.ctx());
    let (rect, slot) = ui.allocate_exact_size(vec2(width, look.height), Sense::hover());
    surface(ui, rect, t.field, false);
    if !t.bevel {
        ui.painter().rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
    }
    let suffix_w = if suffix.is_empty() { 0.0 } else { 16.0 };
    // The number's line is centred on the box whatever the caller's spacing and the UI font size:
    // a line taller than the box overhangs it evenly instead of growing down out of it. Then it is
    // raised by the look's lift, as a font's digits aren't quite in the middle of its line.
    let line = ui.fonts_mut(|f| f.row_height(&look.font));
    let field_h = line.max(rect.height());
    let field = Rect::from_min_max(rect.min + vec2(4.0, 0.0), rect.max - vec2(4.0 + suffix_w + trailing, 0.0));
    let field = Rect::from_center_size(field.center() - vec2(0.0, look.lift), vec2(field.width(), field_h));
    // Small ranges (gamma 0.01–9.99, 0–1 centres) need two decimals and a finer drag, like Photoshop.
    let fine = range.end() - range.start() <= 10.0;
    let (lo, hi) = (*range.start(), *range.end());
    let (step, grid) = arrow_step(ui, slot.id, if fine { 0.01 } else { 1.0 });
    // new_child (not scope_builder): a scope would move the parent cursor back to the child rect.
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field));
    let mut resp = {
        let ui = &mut child;
        {
            // The box above is the field: the number inside it draws no box of its own, shown or
            // being typed, and keeps the same margins in both states so it doesn't shift.
            let style = ui.style_mut();
            for w in [&mut style.visuals.widgets.inactive, &mut style.visuals.widgets.hovered, &mut style.visuals.widgets.active] {
                w.bg_fill = Color32::TRANSPARENT;
                w.weak_bg_fill = Color32::TRANSPARENT;
                w.bg_stroke = Stroke::NONE;
                w.expansion = 0.0;
            }
            // Only the width: the colour is also the selected text's.
            style.visuals.selection.stroke.width = 0.0;
            style.visuals.text_edit_bg_color = Some(Color32::TRANSPARENT);
            // Exactly as tall as the field in both states: a taller one would push the number down.
            style.spacing.button_padding = vec2(FIELD_PAD, (field_h - line) / 2.0);
            style.spacing.interact_size.y = field_h;
            style.override_font_id = Some(look.font.clone());
            // The same font while typing: the edit box takes the drag value style, not the override.
            style.text_styles.insert(egui::TextStyle::Monospace, look.font.clone());
            style.drag_value_text_style = egui::TextStyle::Monospace;
            // Left-aligned, as in Photoshop: a number that gains a digit grows to the right
            // instead of shifting sideways.
            let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_align(egui::Align::Min).with_main_justify(true);
            ui.allocate_ui_with_layout(field.size(), layout, |ui| number_edit(ui, value, range, fine, look.fixed2, look.format)).inner
        }
    };
    ui.data_mut(|d| d.insert_temp(slot.id, resp.id));
    if resp.has_focus() {
        focus_edge(ui, rect);
    }
    if !suffix.is_empty() {
        // The unit follows the number as Photoshop writes it ("95%", "13 px"), not the box's edge.
        let unit = ui.painter().layout_no_wrap(suffix.to_owned(), theme::mono(11.0), t.text_faint);
        let slot_left = rect.right() - 6.0 - trailing - unit.size().x;
        // Typed arithmetic can be any length: the unit waits at the edge until it's applied.
        let typing = ui.data(|d| d.get_temp(resp.id.with("arithmetic"))).unwrap_or(false);
        let left = if typing {
            slot_left
        } else {
            // What the field shows: the text being typed while it still stands for the value
            // ("5." for 5), otherwise the formatted value.
            let typed = ui.data(|d| d.get_temp::<String>(resp.id.with("typed")));
            let typed = typed.filter(|s| plain(s).is_some_and(|v| (v - f64::from(*value)).abs() < 1e-4));
            let shown = typed.unwrap_or_else(|| {
                if let Some(format) = look.format {
                    format(f64::from(*value))
                } else if look.fixed2 {
                    format!("{:.2}", f64::from(*value))
                } else if fine {
                    fmt_num2(f64::from(*value))
                } else {
                    fmt_num(f64::from(*value))
                }
            });
            let number = ui.painter().layout_no_wrap(shown, look.font.clone(), t.text).size().x;
            let gap = if matches!(suffix, "%" | "°") { 1.0 } else { 4.0 };
            (field.left() + FIELD_PAD + number + gap).min(slot_left)
        };
        ui.painter().galley(pos2(left, rect.center().y - unit.size().y / 2.0), unit, t.text_faint);
    }
    if step != 0.0 {
        // Round to the step before adding it, so whole-number fields drop decimals (55.4 + 1 = 56).
        let v = (*value / grid).round() * grid + step;
        // Round to 4 decimal places, so repeated 0.1 steps don't leave float errors.
        let v = (v * 1e4).round() / 1e4;
        // `f32::clamp` panics on a reversed or NaN range, which `DragValue::range` accepts.
        *value = if lo <= hi { v.clamp(lo, hi) } else { v };
        ui.memory_mut(|m| m.request_focus(resp.id));
        resp.mark_changed();
    }
    (resp, rect)
}

/// What typing in a [`slider_value_field`] did this pass (see [`typed`]), with the number of its
/// session: from the focus to Enter, Tab, Esc or a click elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// The value changed: apply it, as part of the session's one history step.
    Changed(u64),
    /// The session ended on the value it began with (Esc, or the same number typed again) after
    /// changing it: no history step is left.
    Restored(u64),
}

/// The typing session of a focused [`slider_value_field`].
#[derive(Clone, Copy)]
struct TypingSession {
    n: u64,
    /// The last pass that drew the field: a session doesn't outlive its field.
    pass: u64,
    start: f32,
    changed: bool,
}

/// Whether Esc was pressed this pass, even if something else took the key: egui has already taken
/// the focus from the field for it.
fn escape_pressed(ui: &Ui) -> bool {
    ui.input(|i| i.raw.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Escape, pressed: true, .. })))
}

/// The number field that goes with a slider (or edits a layer by itself): a [`value_field`] whose typing is one edit. Esc puts
/// back the value it had when it got the focus. [`typed`] tells the caller about the session.
pub fn slider_value_field(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, width: f32) -> Response {
    slider_value_field_look(ui, value, range, suffix, width, &FieldLook::compact())
}

/// A [`slider_value_field`] drawn with `look`.
pub fn slider_value_field_look(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, width: f32, look: &FieldLook) -> Response {
    slider_value_field_in(ui, value, range, suffix, width, 0.0, look).0
}

fn slider_value_field_in(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    width: f32,
    trailing: f32,
    look: &FieldLook,
) -> (Response, Rect) {
    let before = *value;
    let (mut resp, rect) = value_field_in(ui, value, range, suffix, width, trailing, look);
    let key = resp.id.with("typing-session");
    let pass = ui.ctx().cumulative_pass_nr();
    let running = ui.data(|d| d.get_temp::<TypingSession>(key)).filter(|s| s.pass.saturating_add(1) >= pass);
    let focused = resp.has_focus();
    let session = running.or_else(|| focused.then_some(TypingSession { n: pass, pass, start: before, changed: false }));
    let Some(mut s) = session else { return (resp, rect) };
    s.pass = pass;
    s.changed |= resp.changed();
    let mut did = resp.changed().then_some(Typed::Changed(s.n));
    if focused {
        ui.data_mut(|d| d.insert_temp(key, s));
    } else {
        ui.data_mut(|d| d.remove::<TypingSession>(key));
        if *value != s.start && escape_pressed(ui) {
            *value = s.start;
            resp.mark_changed();
        }
        if s.changed && *value == s.start {
            did = Some(Typed::Restored(s.n));
        }
    }
    if let Some(did) = did {
        set_typed(ui, resp.id, did);
    }
    (resp, rect)
}

fn set_typed(ui: &Ui, id: egui::Id, did: Typed) {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(id.with("typed-edit"), (pass, did)));
}

/// What typing in a [`slider_value_field`] or [`slider_row`] did this pass, from its response.
pub fn typed(r: &Response) -> Option<Typed> {
    let pass = r.ctx.cumulative_pass_nr();
    r.ctx.data(|d| d.get_temp::<(u64, Typed)>(r.id.with("typed-edit"))).filter(|(p, _)| *p == pass).map(|(_, t)| t)
}

/// Width of the ▾ that opens a [`popup_value_field`]'s slider, inside the field's box.
pub const POPUP_ARROW_W: f32 = 14.0;

/// Width of a [`popup_value_field`]'s pop-up slider.
const POPUP_SLIDER_W: f32 = 160.0;

/// What a [`popup_value_field`] did this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PopupFieldResponse {
    /// The value changed (typed, scrubbed, stepped with the arrow keys, or set on the slider).
    pub changed: bool,
    /// While the value is dragged (on the slider, from the ▾, or scrubbing the number): a number
    /// for that drag, the same on every frame of it, for the caller to coalesce the drag's edits
    /// into one history step.
    pub drag: Option<u64>,
    /// What typing in the number did, for the same purpose.
    pub typed: Option<Typed>,
}

/// A [`value_field`] with Photoshop's pop-up slider (the Layers panel's Opacity and Fill): a click
/// on the ▾ inside the field's right edge opens a slider below it, a click outside closes it.
/// Pressing the ▾ and dragging moves the value straight away, as far as the slider would, and
/// closes the slider on release. The number can still be typed, scrubbed and stepped like any
/// value field. `name` (already translated) names the ▾ for its tooltip and for accessibility.
pub fn popup_value_field(ui: &mut Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, width: f32) -> PopupFieldResponse {
    let t = Tokens::get(ui.ctx());
    let (lo, hi) = (*range.start(), *range.end());
    let (field, rect) = slider_value_field_in(ui, value, range.clone(), suffix, width, POPUP_ARROW_W, &FieldLook::compact());
    let arrow = Rect::from_min_max(pos2(rect.right() - POPUP_ARROW_W - 2.0, rect.top() + 2.0), rect.max - vec2(2.0, 2.0));
    let resp = ui.interact(arrow, field.id.with("popup-slider"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let name = name.trim_end_matches([':', '：']).to_string();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &name));
    let resp = resp.on_hover_text(&name);
    let drag_key = resp.id.with("drag");
    // Every drag gets a new number when it starts, even if its first frame changes nothing.
    let gesture = |ui: &Ui, started: bool| {
        if started {
            let n = ui.ctx().cumulative_pass_nr();
            ui.data_mut(|d| d.insert_temp(drag_key, n));
        }
        ui.data(|d| d.get_temp::<u64>(drag_key))
    };
    let mut out = PopupFieldResponse { changed: field.changed(), drag: None, typed: typed(&field) };
    let scrub = gesture(ui, field.drag_started());
    if field.changed() && field.dragged() {
        out.drag = scrub;
    }

    let popup_id = egui::Popup::default_response_id(&resp);
    let start_key = resp.id.with("start");
    if resp.drag_started() {
        egui::Popup::open_id(ui.ctx(), popup_id);
        ui.data_mut(|d| d.insert_temp(start_key, *value));
        gesture(ui, true);
    }
    if resp.dragged()
        && let (Some(start), Some(origin), Some(pos)) =
            (ui.data(|d| d.get_temp::<f32>(start_key)), ui.input(|i| i.pointer.press_origin()), resp.interact_pointer_pos())
    {
        // The pointer moves the value as much as it would move the slider's knob.
        let track = POPUP_SLIDER_W - 14.0;
        let v = start + (pos.x - origin.x) / track * (hi - lo);
        let v = if lo <= hi && v.is_finite() { whole(v, lo, hi) } else { start };
        if v != *value {
            *value = v;
            out.changed = true;
        }
        out.drag = gesture(ui, false);
    }
    if resp.drag_stopped() {
        egui::Popup::close_id(ui.ctx(), popup_id);
    }

    let popup = egui::Popup::from_toggle_button_response(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .anchor(rect)
        .align(egui::RectAlign::BOTTOM_END)
        .align_alternatives(&[egui::RectAlign::TOP_END]);
    let open = popup.is_open();
    if resp.hovered() || resp.dragged() || open {
        ui.painter().rect_filled(arrow, t.radius_sm, t.field_border.gamma_multiply(0.6));
    }
    // Photoshop sets the ▾ apart from the number as a button of its own.
    let x = arrow.left() - 1.0;
    ui.painter().line_segment([pos2(x, rect.top() + 4.0), pos2(x, rect.bottom() - 4.0)], Stroke::new(1.0, t.field_border));
    chevron_icon(ui, arrow, ui.style().interact(&resp), open);
    popup.show(|ui| {
        ui.set_width(POPUP_SLIDER_W);
        let before = *value;
        let mut s = slider(ui, value, range, None);
        if s.changed() && lo <= hi {
            *value = whole(*value, lo, hi);
            s.flags.set(egui::response::Flags::CHANGED, *value != before);
        }
        s.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), f64::from(*value), &name));
        let key = gesture(ui, s.drag_started());
        if s.changed() {
            out.changed = true;
            // A click on the track is one edit of its own; a drag is one edit however long.
            if s.dragged() {
                out.drag = key;
            }
        }
    });
    out
}

/// A [`value_field`] with a list of common values behind a ▾ (Photoshop's font size and tracking).
/// `name` (already translated) names the list. Returns whether the value changed.
pub fn preset_value_field(ui: &mut Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, width: f32, presets: &[f32]) -> bool {
    let (field, rect) = value_field_in(ui, value, range, suffix, width, POPUP_ARROW_W, &FieldLook::compact());
    let mut changed = field.changed();
    let unit = match suffix {
        "" | "%" | "°" => suffix.to_string(),
        s => format!(" {s}"),
    };
    preset_menu(ui, rect, field.id.with("presets"), name, |ui| {
        for p in presets {
            if ui.selectable_label((*p - *value).abs() < 1e-3, format!("{}{unit}", fmt_num(f64::from(*p)))).clicked() {
                changed |= *p != *value;
                *value = *p;
                ui.close();
            }
        }
    });
    changed
}

/// The ▾ at the right edge of a field's box `rect`, and the list it opens below the field.
pub(crate) fn preset_menu(ui: &Ui, rect: Rect, id: egui::Id, name: &str, items: impl FnOnce(&mut Ui)) {
    let t = Tokens::get(ui.ctx());
    let arrow = Rect::from_min_max(pos2(rect.right() - POPUP_ARROW_W - 2.0, rect.top() + 1.0), rect.max - vec2(1.0, 1.0));
    let resp = ui.interact(arrow, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, ui.is_enabled(), name));
    let popup =
        egui::Popup::from_toggle_button_response(&resp).anchor(rect).align(egui::RectAlign::BOTTOM_START).align_alternatives(&[egui::RectAlign::TOP_START]);
    let open = popup.is_open();
    if resp.hovered() || open {
        ui.painter().rect_filled(arrow, t.radius_sm, t.hover);
    }
    // Photoshop sets the ▾ apart from the value as a button of its own.
    let x = arrow.left() - 1.0;
    ui.painter().line_segment([pos2(x, rect.top() + 1.0), pos2(x, rect.bottom() - 1.0)], Stroke::new(1.0, t.field_border));
    chevron_icon(ui, arrow, ui.style().interact(&resp), open);
    popup.show(|ui| {
        // A popup offers 400 pt, just short of Photoshop's longest list; only a small window scrolls.
        let height = (ui.ctx().content_rect().height() - 24.0).clamp(60.0, 480.0);
        ui.set_max_height(height);
        egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
            // As wide as the field, so a scroll bar sits at the list's edge.
            ui.set_min_width(rect.width() - 12.0);
            items(ui);
        });
    });
}

/// `v` within `lo..=hi` (`lo <= hi`), to the whole unit a drag moves in unless the range is a
/// small one that works in hundredths (see [`value_field`]).
fn whole(v: f32, lo: f32, hi: f32) -> f32 {
    let v = if hi - lo <= 10.0 { v } else { v.round() };
    v.clamp(lo, hi)
}

/// The number in a [`value_field`]. A typed number applies as it's typed; arithmetic waits for
/// Enter, Tab or click-away, because per keystroke `5/2` would land first and a caller that
/// rounds it would cut `5/2*2` short. `changed()` means a new value, not just a keystroke.
fn number_edit(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, fine: bool, fixed2: bool, format: Option<fn(f64) -> String>) -> Response {
    let (id, ctx) = (ui.next_auto_id(), ui.ctx().clone());
    let held = id.with("arithmetic");
    let math = ui.memory(|m| m.has_focus(id)) && ui.data(|d| d.get_temp(held)).unwrap_or(false);
    ui.data_mut(|d| d.insert_temp(held, math));
    // The text as typed, for the caller to set the unit after it; forgotten with the focus.
    let typed = id.with("typed");
    if !ui.memory(|m| m.has_focus(id)) {
        ui.data_mut(|d| d.remove::<String>(typed));
    }
    // egui parses the text once more in the pass after the focus is gone: not after Esc.
    let escaped = id.with("escaped");
    let was_escaped = ui.data(|d| d.get_temp::<u64>(escaped)).is_some_and(|p| p.saturating_add(2) >= ui.ctx().cumulative_pass_nr());
    let dropped = !ui.memory(|m| m.has_focus(id)) && (was_escaped || escape_pressed(ui));
    if dropped && !was_escaped {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(escaped, pass));
    }
    let before = *value;
    let mut resp = ui.add(
        egui::DragValue::new(value)
            .range(range)
            .speed(if fine { 0.01 } else { 0.5 })
            // A drag moves a whole-number field in whole units (typing can still give 12.5).
            .max_decimals_opt((!fine).then_some(0))
            .custom_formatter(move |v, _| {
                if let Some(format) = format {
                    format(v)
                } else if fixed2 {
                    format!("{:.2}", (v * 100.0).round() / 100.0)
                } else if fine {
                    fmt_num2(v)
                } else {
                    fmt_num(v)
                }
            })
            .update_while_editing(!math)
            // Focus is read when parsing, not above: Tab hands it on inside `ui.add`.
            .custom_parser(move |s| {
                if dropped {
                    return None;
                }
                ctx.data_mut(|d| d.insert_temp(typed, s.to_owned()));
                // A leading "+" (as Exposure writes positive values) is just the number.
                let s = s.trim_start().strip_prefix('+').unwrap_or(s);
                let v = parse_num(s);
                if ctx.memory(|m| m.has_focus(id)) && plain(s).is_none() {
                    // Still typing arithmetic: hold it, and stop applying keystrokes once it parses.
                    ctx.data_mut(|d| d.insert_temp(held, v.is_some()));
                    return None;
                }
                v
            }),
    );
    resp.flags.set(egui::response::Flags::CHANGED, *value != before);
    resp
}

/// Increments a numerical field with the up/down arrow keys. Increments by 1 by default, 10 with shift, and 0.1 with ctrl/cmd.
/// Returns the amount to add, and what to round the value to first.
fn arrow_step(ui: &mut Ui, slot: egui::Id, step: f32) -> (f32, f32) {
    use egui::{Key, Modifiers};
    // The field's id is only known once it's drawn, so `value_field` saves it under `slot` for the next frame.
    let Some(id) = ui.data(|d| d.get_temp::<egui::Id>(slot)).filter(|id| ui.memory(|m| m.has_focus(*id))) else {
        return (0.0, step);
    };
    let (n, grid) = ui.input_mut(|i| {
        let (mut n, mut grid) = (0.0, step);
        // egui ignores an extra shift when matching, so shift is checked before the plain arrows to get its larger step.
        for (mods, k) in [(Modifiers::COMMAND, (step / 10.0).max(0.01)), (Modifiers::SHIFT, 10.0 * step), (Modifiers::NONE, step)] {
            let presses = i.count_and_consume_key(mods, Key::ArrowUp) as f32 - i.count_and_consume_key(mods, Key::ArrowDown) as f32;
            if presses != 0.0 && mods == Modifiers::COMMAND {
                grid = k;
            }
            n += k * presses;
        }
        (n, grid)
    });
    // If a sum like 5+5 has been typed, unfocus the field so it calculates it (as Enter would) before we step.
    if n != 0.0 && ui.data(|d| d.get_temp(id.with("arithmetic"))).unwrap_or(false) {
        ui.memory_mut(|m| m.surrender_focus(id));
    }
    (n, grid)
}

/// Thin-track slider with a round knob. `gradient` paints the track (e.g. hue spectrum).
pub fn slider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, gradient: Option<&[Color32]>) -> Response {
    slider_with(ui, value, range, gradient, RowGestures::default())
}

/// Photoshop's gestures on a slider row beyond click and drag, as measured on Color Balance in
/// Photoshop 25.4 (Image › Adjustments dialog and the adjustment layer's Properties). Shift, Ctrl
/// and Alt change nothing about clicks, double-clicks or drags; the wheel takes ten steps with
/// Shift. (Up/Down in the field are every value field's, see [`value_field`].)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowGestures {
    /// A double-click on the slider (knob or track; not the label or field) sets this value.
    pub reset: Option<f32>,
    /// Each wheel notch over the slider moves the value by this step (up = higher; ×10 with
    /// Shift). Photoshop does this in dialogs, not in the Properties panel.
    pub wheel_step: Option<f32>,
}

/// Wheel notches this frame while the pointer is over `resp` (Shift ×10). Wheel lines add up in
/// egui memory until they make whole notches (high-resolution wheels report fractions of one);
/// smooth (point) deltas count `line_scroll_speed` points per notch, like the canvas wheel.
fn wheel_notches(ui: &Ui, resp: &Response) -> f32 {
    if !resp.hovered() {
        return 0.0;
    }
    let acc_id = resp.id.with("wheel-acc");
    let mut acc: f32 = ui.data(|d| d.get_temp(acc_id)).unwrap_or(0.0);
    let per_line = ui.ctx().options(|o| o.input_options.line_scroll_speed);
    let per_line = if per_line.is_finite() && per_line > 0.0 { per_line } else { 40.0 };
    let mut notches = 0.0;
    let wheel: Vec<(egui::MouseWheelUnit, Vec2, bool)> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::MouseWheel { unit, delta, modifiers, .. } => Some((*unit, *delta, modifiers.shift)),
                _ => None,
            })
            .collect()
    });
    for (unit, delta, shift) in wheel {
        // Some systems turn Shift+wheel into a horizontal scroll.
        let d = if delta.y != 0.0 { delta.y } else { delta.x };
        acc += match unit {
            egui::MouseWheelUnit::Point => d / per_line,
            _ => d,
        };
        let whole = acc.trunc();
        acc -= whole;
        notches += if shift { whole * 10.0 } else { whole };
    }
    if !acc.is_finite() {
        acc = 0.0;
    }
    ui.data_mut(|d| d.insert_temp(acc_id, acc));
    if notches.is_finite() { notches } else { 0.0 }
}

/// Windows' default double-click time (Photoshop's; egui's own default is 0.3 s).
const DOUBLE_CLICK_S: f64 = 0.5;

/// Whether this click on `resp` completes a double-click, counted the Windows way (Photoshop):
/// a click soon after a lone click at the same spot; the click after a double-click starts over.
/// (egui would call a third quick click a triple-click even when the first two weren't a double.)
fn second_click(ui: &Ui, resp: &Response) -> bool {
    if !resp.clicked() {
        return false;
    }
    let key = resp.id.with("pc-last-click");
    let (time, pos) = ui.input(|i| (i.time, i.pointer.interact_pos()));
    let dist = ui.ctx().options(|o| o.input_options.max_click_dist);
    let last: Option<(f64, Pos2)> = ui.data(|d| d.get_temp(key));
    let double = match (last, pos) {
        (Some((t, p)), Some(q)) => time - t < DOUBLE_CLICK_S && p.distance(q) < dist,
        _ => false,
    };
    ui.data_mut(|d| {
        if let (false, Some(q)) = (double, pos) {
            d.insert_temp(key, (time, q));
        } else {
            d.remove::<(f64, Pos2)>(key);
        }
    });
    double
}

/// Whether a [`slider`] (or [`slider_row`]) response ends an edit: the pointer let go of it, or
/// its value changed with no pointer held on it (typed, wheel, keys). Call it once per pass.
///
/// [`slider_pointer`] moves the value from the press on, before egui calls the gesture a drag
/// (6 points or 0.8 s), so `changed() && !dragged()` committed at the press, on every short move
/// and again at the release. Nor does egui report every release: a press held past 0.8 s that
/// moves less than 6 points is neither a click nor a drag. So the release is found here, from the
/// pointer having been down on the slider in the previous pass.
pub fn slider_commit(r: &Response) -> bool {
    let key = r.id.with("slider-held");
    let pass = r.ctx.cumulative_pass_nr();
    let down = r.is_pointer_button_down_on();
    let held_last: Option<u64> = r.ctx.data(|d| d.get_temp(key));
    r.ctx.data_mut(|d| {
        if down {
            d.insert_temp(key, pass);
        } else {
            d.remove::<u64>(key);
        }
    });
    let released = !down && held_last.is_some_and(|p| p.saturating_add(1) >= pass);
    released || (r.changed() && !down)
}

/// A slider's value under the pointer, from the moment it presses on the slider. Waiting for
/// egui's drag decision (`Response::dragged` of a click-and-drag widget holds a press for 6 points
/// of motion or 0.8 s, then the knob jumps) makes the first move stick. Pressing on the knob
/// (within `knob_half` of `knob_x`) grabs it where it was hit, so it doesn't jump either; a press
/// on the track moves it there, as Photoshop's sliders do. Marks `resp` changed when it moves.
#[allow(clippy::too_many_arguments)]
pub fn slider_pointer(ui: &Ui, resp: &mut Response, track: Rect, knob_x: f32, knob_half: f32, value: &mut f32, lo: f32, hi: f32) {
    let key = resp.id.with("slider-grab");
    let Some(p) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() && hi > lo) else {
        ui.data_mut(|d| d.remove::<f32>(key));
        return;
    };
    let grab = ui.data_mut(|d| {
        *d.get_temp_mut_or_insert_with(key, || {
            let off = p.x - knob_x;
            if off.abs() <= knob_half { off } else { 0.0 }
        })
    });
    let f = ((p.x - grab - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
    let v = lo + f * (hi - lo);
    if (v - *value).abs() > f32::EPSILON {
        *value = v;
        resp.mark_changed();
    }
}

/// A [`slider`] with Photoshop's extra gestures (see [`RowGestures`]).
pub fn slider_with(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, gradient: Option<&[Color32]>, g: RowGestures) -> Response {
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width().max(60.0);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
    let (lo, hi) = (*range.start(), *range.end());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 14.0, if gradient.is_some() { 5.0 } else { 3.0 }));
    if hi > lo {
        let knob_x = track.left() + ((*value - lo) / (hi - lo)).clamp(0.0, 1.0) * track.width();
        slider_pointer(ui, &mut resp, track, knob_x, 6.0, value, lo, hi);
    }
    // The double-click's first click has moved the knob to the pointer; the second resets.
    if let Some(reset) = g.reset
        && second_click(ui, &resp)
    {
        *value = reset;
        resp.mark_changed();
    }
    if let Some(step) = g.wheel_step {
        let n = wheel_notches(ui, &resp);
        if n != 0.0 {
            let nv = (*value + n * step).clamp(lo, hi);
            if nv != *value {
                *value = nv;
                resp.mark_changed();
            }
        }
    }
    let f = ((*value - lo) / (hi - lo)).clamp(0.0, 1.0);
    let knob_x = track.left() + f * track.width();
    let painter = ui.painter();
    match gradient {
        Some(colors) if colors.len() >= 2 => {
            let n = colors.len() - 1;
            for (i, w) in colors.windows(2).enumerate() {
                let x0 = track.left() + track.width() * i as f32 / n as f32;
                let x1 = track.left() + track.width() * (i + 1) as f32 / n as f32;
                let mut mesh = egui::Mesh::default();
                let r = Rect::from_min_max(pos2(x0, track.top()), pos2(x1, track.bottom()));
                mesh.colored_vertex(r.left_top(), w[0]);
                mesh.colored_vertex(r.right_top(), w[1]);
                mesh.colored_vertex(r.right_bottom(), w[1]);
                mesh.colored_vertex(r.left_bottom(), w[0]);
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                painter.add(mesh);
            }
        }
        _ => {
            painter.rect_filled(track, 2.0, t.field_border);
            let filled = Rect::from_min_max(track.min, pos2(knob_x, track.max.y));
            painter.rect_filled(filled, 2.0, if t.bevel { t.accent } else { t.text_dim });
        }
    }
    let knob = pos2(knob_x, rect.center().y);
    if t.bevel {
        let kr = Rect::from_center_size(knob, vec2(10.0, 16.0));
        surface(ui, kr, t.card, true);
    } else {
        let kr = if t.pro { 6.0 } else { 7.0 };
        painter.circle_filled(knob + vec2(0.0, 1.0), kr + 0.5, Color32::from_black_alpha(90));
        painter.circle_filled(knob, kr, if t.pro { Color32::from_gray(236) } else { Color32::WHITE });
        if t.pro {
            painter.circle_stroke(knob, kr, Stroke::new(1.0, Color32::from_gray(40)));
        }
        if resp.hovered() || resp.dragged() {
            painter.circle_stroke(knob, 9.5, Stroke::new(2.0, t.accent_soft));
        }
    }
    resp
}

/// Labelled slider row: `Label ........ [value field]` above a full-width thin slider.
pub fn slider_row(ui: &mut Ui, label: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, suffix: &str, gradient: Option<&[Color32]>) -> Response {
    slider_row_with(ui, label, value, range, suffix, gradient, RowGestures::default())
}

/// [`slider_row`] with Photoshop's extra gestures ([`RowGestures`]).
pub fn slider_row_with(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
    gradient: Option<&[Color32]>,
    g: RowGestures,
) -> Response {
    let t = Tokens::get(ui.ctx());
    let mut changed_resp = None;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tl!(label)).color(t.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed_resp = Some(slider_value_field(ui, value, range.clone(), suffix, 74.0));
        });
    });
    let s = slider_with(ui, value, range, gradient, g);
    // One response for the row (the slider's id): the number field's scrub holds the pointer
    // down and ends a drag like the slider does, so [`slider_commit`] sees one gesture.
    let r = match changed_resp {
        Some(field) => {
            if let Some(did) = typed(&field) {
                set_typed(ui, s.id, did);
            }
            s.union(field)
        }
        None => s,
    };
    ui.add_space(4.0);
    r
}

/// iOS-style toggle switch.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let t = Tokens::get(ui.ctx());
    if t.pro {
        return checkbox(ui, on, label);
    }
    let mut resp = ui
        .horizontal(|ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 17.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let how_on = ui.ctx().animate_bool(resp.id, *on);
            let bg = if *on { t.accent } else { t.field_border };
            if t.bevel {
                surface(ui, rect, if *on { t.accent } else { t.field }, false);
            } else {
                ui.painter().rect_filled(rect, 8.5, bg);
            }
            let x = egui::lerp((rect.left() + 8.5)..=(rect.right() - 8.5), how_on);
            ui.painter().circle_filled(pos2(x, rect.center().y), 6.5, Color32::WHITE);
            ui.label(egui::RichText::new(tl!(label)).color(if *on { t.text } else { t.text_dim }));
            resp
        })
        .inner;
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp
}

/// The default answer's button: filled with the theme's primary colour.
pub fn primary_button(ui: &mut Ui, label: &str, min_width: f32) -> Response {
    button_impl(ui, label, min_width, true)
}

pub fn secondary_button(ui: &mut Ui, label: &str, min_width: f32) -> Response {
    button_impl(ui, label, min_width, false)
}

/// What a dialog button does, which decides where the platform's button order puts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonRole {
    /// The default answer (OK, Save, Yes), drawn as the primary button.
    Default,
    /// Another answer that closes the dialog (Don't Save, No).
    Alternate,
    /// Closes the dialog without acting.
    Cancel,
    /// Acts but keeps the dialog open (Apply).
    Apply,
}

impl ButtonRole {
    /// Position from the left in the platform's order. Windows and Linux put the default action
    /// first (OK Cancel Apply, Yes No Cancel); macOS puts it last, in the corner, with Cancel beside
    /// it and the other answers further left (Don't Save, Cancel, Save).
    fn slot(self, mac: bool) -> u8 {
        match (self, mac) {
            (Self::Default, false) | (Self::Alternate, true) => 0,
            (Self::Alternate, false) | (Self::Cancel, true) => 1,
            (Self::Cancel, false) | (Self::Apply, true) => 2,
            (Self::Apply, false) | (Self::Default, true) => 3,
        }
    }
}

/// One button of a [`dialog_buttons`] row.
#[derive(Clone, Copy)]
pub struct DialogButton<'a> {
    pub role: ButtonRole,
    pub label: &'a str,
    pub min_width: f32,
    pub enabled: bool,
}

impl<'a> DialogButton<'a> {
    pub fn new(role: ButtonRole, label: &'a str, min_width: f32) -> Self {
        Self { role, label, min_width, enabled: true }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }
}

/// A dialog's button row at the cursor, in the platform's order (see [`ButtonRole`]): every modal
/// draws its buttons through this, so they all agree. Inside a right-to-left row it sits at the
/// right edge. The buttons are laid out left to right, so Tab walks them in reading order.
/// Returns the role of the button clicked this frame.
pub fn dialog_buttons(ui: &mut Ui, buttons: &[DialogButton]) -> Option<ButtonRole> {
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let gap = ui.spacing().item_spacing.x;
    let size = buttons.iter().fold(Vec2::ZERO, |acc, b| {
        let s = button_size(ui, b.label, b.min_width);
        vec2(acc.x + s.x, acc.y.max(s.y))
    }) + vec2(gap * buttons.len().saturating_sub(1) as f32, 0.0);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let mut hit = None;
        for slot in 0..4 {
            for b in buttons.iter().filter(|b| b.role.slot(mac) == slot) {
                let r = ui
                    .add_enabled_ui(b.enabled, |ui| {
                        if b.role == ButtonRole::Default { primary_button(ui, b.label, b.min_width) } else { secondary_button(ui, b.label, b.min_width) }
                    })
                    .inner;
                if r.clicked() {
                    hit = Some(b.role);
                }
            }
        }
        hit
    })
    .inner
}

/// A macOS alert's button column: every button `width` wide, stacked top to bottom with the
/// default answer first, then the other answers, then Cancel (Save, Don't Save, Cancel).
/// Tab walks them top to bottom. Returns the role of the button clicked this frame.
pub fn dialog_buttons_stacked(ui: &mut Ui, buttons: &[DialogButton], width: f32) -> Option<ButtonRole> {
    let order = |r: ButtonRole| match r {
        ButtonRole::Default => 0,
        ButtonRole::Alternate => 1,
        ButtonRole::Apply => 2,
        ButtonRole::Cancel => 3,
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let mut hit = None;
        for slot in 0..4 {
            for b in buttons.iter().filter(|b| order(b.role) == slot) {
                let r = ui
                    .add_enabled_ui(b.enabled, |ui| {
                        if b.role == ButtonRole::Default { primary_button(ui, b.label, width) } else { secondary_button(ui, b.label, width) }
                    })
                    .inner;
                if r.clicked() {
                    hit = Some(b.role);
                }
            }
        }
        hit
    })
    .inner
}

/// The caution sign at the top of an alert: a `size`-square amber triangle with an exclamation mark.
pub fn caution_icon(ui: &mut Ui, size: f32) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    // Inset by half the stroke, which rounds the corners, so the sign stays inside its square.
    let inset = rect.shrink(size * 0.05);
    let (top, left, right) =
        (pos2(inset.center().x, inset.top()), pos2(inset.left(), inset.bottom() - size * 0.06), inset.right_bottom() - vec2(0.0, size * 0.06));
    let p = ui.painter();
    p.add(egui::Shape::convex_polygon(vec![top, right, left], t.warning, Stroke::new(size * 0.08, t.warning)));
    // The glyph is a fixed sign, like an icon image: dark ink on amber in every theme.
    let ink = Color32::from_rgb(0x2a, 0x22, 0x10);
    let x = rect.center().x;
    p.line_segment([pos2(x, rect.top() + size * 0.36), pos2(x, rect.top() + size * 0.66)], Stroke::new(size * 0.1, ink));
    p.circle_filled(pos2(x, rect.top() + size * 0.79), size * 0.055, ink);
    resp
}

/// The size of a primary or secondary button: its label plus padding, at least `min_width` wide.
fn button_size(ui: &Ui, label: &str, min_width: f32) -> Vec2 {
    button_layout(ui, label, min_width, Tokens::get(ui.ctx()).text).1
}

/// A button's height: Photoshop's options-bar buttons in the compact layout (measured 25 pt).
pub(crate) fn button_height(t: &Tokens) -> f32 {
    if t.pro { 25.0 } else { 30.0 }
}

fn button_layout(ui: &Ui, label: &str, min_width: f32, fg: Color32) -> (std::sync::Arc<egui::Galley>, Vec2) {
    let t = Tokens::get(ui.ctx());
    let (font, pad) = if t.pro { (theme::medium(12.0), 20.0) } else { (theme::medium(13.0), 28.0) };
    let galley = ui.painter().layout_no_wrap(tl!(label).to_owned(), font, fg);
    let size = vec2((galley.size().x + pad).max(min_width), button_height(&t));
    (galley, size)
}

/// Paint a button's box in `rect`, for its state: Photoshop's squared button, filled like a field
/// with a thin edge, or filled with the primary colour for the default answer. Widgets that lay
/// out their own buttons draw them with this, so every button looks the same.
pub(crate) fn button_face(ui: &Ui, rect: Rect, resp: &Response, primary: bool) {
    let t = Tokens::get(ui.ctx());
    let down = resp.is_pointer_button_down_on();
    let fill = match (primary, down, resp.hovered()) {
        (true, true, _) => t.primary_bg.gamma_multiply(0.8),
        (true, false, true) => t.primary_bg.gamma_multiply(0.9),
        (true, false, false) => t.primary_bg,
        (false, true, _) => t.pressed,
        (false, false, true) => t.hover,
        (false, false, false) => t.field,
    };
    surface(ui, rect, fill, !down);
    if !primary && !t.bevel {
        ui.painter().rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
    }
    if resp.has_focus() {
        // Keyboard focus (Tab); clicks don't focus egui buttons.
        ui.painter().rect_stroke(rect.expand(2.0), t.radius_sm + 2.0, Stroke::new(2.0, t.accent), StrokeKind::Outside);
    }
}

fn button_impl(ui: &mut Ui, label: &str, min_width: f32, primary: bool) -> Response {
    let t = Tokens::get(ui.ctx());
    let fg = if primary { t.primary_text } else { t.text };
    let (galley, size) = button_layout(ui, label, min_width, fg);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    // Painted text: name the button for accessibility (and so tests and agents can find it).
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
    button_face(ui, rect, &resp, primary);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    resp
}

/// Height of a single-line text field: as tall as a [`value_field`], as in Photoshop.
pub const FIELD_H: f32 = 24.0;

/// A widget that takes typed input (a text edit, a bare `DragValue`), with Photoshop's accent edge
/// while it has the focus instead of egui's text-coloured one.
pub fn framed(ui: &mut Ui, widget: impl egui::Widget) -> Response {
    edged(ui, |ui| ui.add(widget))
}

/// A single-line text field: [`FIELD_H`] tall, its text centred, edged like [`framed`].
pub fn text_field(ui: &mut Ui, edit: egui::TextEdit<'_>) -> Response {
    framed(ui, edit.min_size(vec2(0.0, FIELD_H)).vertical_align(egui::Align::Center))
}

/// [`framed`] in a given `rect` (an inline rename).
pub fn text_field_at(ui: &mut Ui, rect: Rect, widget: impl egui::Widget) -> Response {
    edged(ui, |ui| ui.put(rect, widget))
}

fn edged(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    // egui edges a focused text edit with `selection.stroke`, whose colour is also the selected
    // text's: take only its width away, and draw the accent edge instead.
    let width = ui.visuals().selection.stroke.width;
    ui.visuals_mut().selection.stroke.width = 0.0;
    let resp = add(ui);
    ui.visuals_mut().selection.stroke.width = width;
    if resp.has_focus() {
        focus_edge(ui, resp.rect);
    }
    resp
}

/// The accent edge of the field that has the focus.
pub(crate) fn focus_edge(ui: &Ui, rect: Rect) {
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.accent), StrokeKind::Inside);
}

/// Cached RGB data; drawing work is bounded by the 256 display bins, never the image size.
pub fn rgb_histogram(ui: &mut Ui, histogram: &prism_algo::histogram::RgbHistogram, height: f32) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(1.0), height.max(1.0)), egui::Sense::hover());
    ui.painter().rect_filled(rect, t.radius_sm, t.histogram_background());
    let plot = rect.shrink(4.0);
    crate::rgb_histogram::paint(ui.painter(), plot, histogram, &t);
    ui.painter().rect_stroke(rect, t.radius_sm, egui::Stroke::new(1.0, t.field_border), egui::StrokeKind::Inside);
    response
}

/// Small caps section label.
pub fn section_label(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(tl!(text)).font(theme::medium(11.5)).color(t.text_faint));
}

/// Hairline separator.
pub fn hairline(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, t.separator));
}

/// Vertical hairline for horizontal layouts.
pub fn vline(ui: &mut Ui, height: f32) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(9.0, height), Sense::hover());
    ui.painter().line_segment([r.center_top(), r.center_bottom()], Stroke::new(1.0, t.separator));
}

/// Hue spectrum stops for colour sliders.
pub fn hue_stops() -> Vec<Color32> {
    (0..=12)
        .map(|i| {
            let h = i as f32 / 12.0;
            let rgb = egui::ecolor::Hsva::new(h, 0.85, 1.0, 1.0).to_srgb();
            Color32::from_rgb(rgb[0], rgb[1], rgb[2])
        })
        .collect()
}

/// A compact labelled dropdown in the studio style.
pub fn dropdown<T: PartialEq + Clone>(ui: &mut Ui, id: &str, current: &mut T, options: &[(T, &str)], width: f32) -> bool {
    dropdown_hovered(ui, id, current, options, width).0
}

/// [`dropdown`], also returning the option under the pointer in its open list (live previews).
pub fn dropdown_hovered<T: PartialEq + Clone>(ui: &mut Ui, id: &str, current: &mut T, options: &[(T, &str)], width: f32) -> (bool, Option<T>) {
    let label = options.iter().find(|(v, _)| v == current).map(|(_, l)| tl!(l)).unwrap_or("—");
    let (mut changed, mut hovered) = (false, None);
    if crate::native_list::available(ui.ctx()) {
        let selected = options.iter().position(|(v, _)| v == current);
        let items = || options.iter().map(|(_, l)| tl!(l).to_string()).collect();
        let (_, picked) = crate::native_list::dropdown(ui, id, label, width, selected, items);
        if let Some((v, _)) = picked.and_then(|i| options.get(i)) {
            *current = v.clone();
            changed = true;
        }
        return (changed, hovered);
    }
    let response = egui::ComboBox::from_id_salt(id).selected_text(label).width(width).height(420.0).icon(chevron_icon).show_ui(ui, |ui| {
        for (v, l) in options {
            let item = ui.selectable_label(v == current, tl!(l));
            if item.hovered() {
                hovered = Some(v.clone());
            }
            if item.clicked() {
                *current = v.clone();
                changed = true;
            }
        }
    });
    let stepped = combo_box_arrow_keys(ui, &response.response, current, options);
    (changed || stepped, hovered)
}

/// Give a dropdown keyboard focus when it opens, then use the arrow keys to move through its
/// choices. `egui::ComboBox` opens a popup but leaves focus on the canvas by default, which makes
/// controls such as the Layers panel's Blend Mode dropdown unreachable from the keyboard.
fn combo_box_arrow_keys<T: PartialEq + Clone>(ui: &mut Ui, response: &Response, current: &mut T, options: &[(T, &str)]) -> bool {
    if response.clicked() {
        response.request_focus();
    }
    // The popup, rather than its button, becomes the focused egui layer after it opens. While it
    // is open it owns its navigation keys, even though `response.has_focus()` is then false.
    if !egui::ComboBox::is_open(ui.ctx(), response.id) || options.is_empty() {
        return false;
    }
    let step = if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
        1
    } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
        -1
    } else {
        return false;
    };
    let index = options.iter().position(|(value, _)| value == current).unwrap_or(0);
    let next = if step > 0 { (index + 1).min(options.len() - 1) } else { index.saturating_sub(1) };
    match options.get(next) {
        Some((value, _)) if next != index => {
            *current = value.clone();
            true
        }
        _ => false,
    }
}

/// The body of a right-click menu: as tall as its items up to the part of the window that can be
/// seen (clear of a taskbar a too-tall window runs under, #315), scrolling past that, so long
/// context menus (a layer's, the canvas tools') stay reachable on small windows instead of running
/// off the bottom. egui moves a popup up to keep it in the window, so a menu opened low on the
/// screen first shifts up and only scrolls when it is taller than the window.
pub fn menu_scroll<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    // The popup frame's margin and stroke, and a small gap to the window's edges.
    let frame = ui.spacing().menu_margin.sum().y + 2.0 + 2.0 * MENU_EDGE;
    let room = (crate::work_area::visible_rect(ui.ctx()).height() - frame).max(MENU_MIN_HEIGHT);
    // A popup's Ui is only as tall as the popup was last frame (400 pt on the first), so ask for
    // the whole room: the area still shrinks to its rows when they need less.
    egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room).show(ui, add_contents).inner
}

/// Gap kept between a context menu and the window's edges, and the shortest it gets.
const MENU_EDGE: f32 = 4.0;
const MENU_MIN_HEIGHT: f32 = 120.0;

/// The colour picker popup of a colour swatch: a click on `swatch` toggles it, a click outside
/// closes it. While open, its left edge stays where it first showed (at the swatch, or further
/// left when the window edge needs it), below the swatch or above it as room allows. The picker's
/// width follows its value readouts, and placing it anew every frame moved it under the pointer,
/// flipping it from side to side near the right edge of the window (#534).
pub fn swatch_popup(swatch: &Response) -> egui::Popup<'static> {
    // Room for the readouts to widen after the picker opened.
    const SLACK: f32 = 32.0;
    let popup = egui::Popup::from_toggle_button_response(swatch).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let ctx = &swatch.ctx;
    let key = popup.get_id().with("left");
    if !popup.is_open() {
        ctx.data_mut(|d| d.remove::<f32>(key));
        return popup;
    }
    // Its width is known from the frame after it opened (egui sizes it unseen first).
    let left = ctx.data(|d| d.get_temp::<f32>(key)).or_else(|| {
        let width = popup.get_expected_size()?.x;
        let screen = ctx.content_rect();
        let left = swatch.rect.left().min(screen.right() - width - SLACK).max(screen.left());
        ctx.data_mut(|d| d.insert_temp(key, left));
        Some(left)
    });
    let Some(left) = left else { return popup };
    popup
        .anchor(Rect::from_x_y_ranges(left..=left, swatch.rect.y_range()))
        .align(egui::RectAlign::BOTTOM_START)
        .align_alternatives(&[egui::RectAlign::TOP_START])
}

pub fn dropdown_with_tooltips<T: PartialEq + Clone>(ui: &mut Ui, id: &str, current: &mut T, options: &[(T, &str, &str)], width: f32) -> bool {
    let label = options.iter().find(|(v, _, _)| v == current).map(|(_, l, _)| tl!(l)).unwrap_or("—");
    let mut changed = false;
    if crate::native_list::available(ui.ctx()) {
        let selected = options.iter().position(|(v, _, _)| v == current);
        let items = || options.iter().map(|(_, l, _)| tl!(l).to_string()).collect();
        let (response, picked) = crate::native_list::dropdown(ui, id, label, width, selected, items);
        if let Some((v, _, _)) = picked.and_then(|i| options.get(i)) {
            *current = v.clone();
            changed = true;
        }
        if let Some((_, _, tip)) = options.iter().find(|(v, _, _)| v == current) {
            let _ = response.on_hover_text(tl!(tip));
        }
        return changed;
    }
    let response = egui::ComboBox::from_id_salt(id).selected_text(label).width(width).height(420.0).icon(chevron_icon).show_ui(ui, |ui| {
        for (v, l, tip) in options {
            if ui.selectable_label(v == current, tl!(l)).on_hover_text(tl!(tip)).clicked() {
                *current = v.clone();
                changed = true;
            }
        }
    });
    if let Some((_, _, tip)) = options.iter().find(|(v, _, _)| v == current) {
        let _ = response.response.on_hover_text(tl!(tip));
    }
    changed
}

/// Paint a small checkerboard (transparency) in `rect`.
pub fn checker(painter: &egui::Painter, rect: Rect, cell: f32) {
    painter.rect_filled(rect, 0.0, Color32::from_gray(250));
    let nx = (rect.width() / cell).ceil() as i32;
    let ny = (rect.height() / cell).ceil() as i32;
    for j in 0..ny {
        for i in 0..nx {
            if (i + j) % 2 == 1 {
                let r = Rect::from_min_size(Pos2::new(rect.left() + i as f32 * cell, rect.top() + j as f32 * cell), Vec2::splat(cell)).intersect(rect);
                painter.rect_filled(r, 0.0, Color32::from_gray(214));
            }
        }
    }
}

/// An options-bar checkbox as Photoshop draws it: a light box with a dark tick when on, an
/// outlined dark box when off.
pub fn bar_checkbox(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let t = Tokens::get(ui.ctx());
    let mut resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
            let p = ui.painter();
            if *on {
                p.rect_filled(rect, 2.0, t.text);
                let a = rect.left_center() + vec2(3.0, 0.5);
                let b = rect.center_bottom() + vec2(-1.0, -3.5);
                let c = rect.right_top() + vec2(-3.0, 3.5);
                p.line_segment([a, b], Stroke::new(1.8, t.chrome));
                p.line_segment([b, c], Stroke::new(1.8, t.chrome));
            } else {
                p.rect_filled(rect, 2.0, t.field);
                p.rect_stroke(rect, 2.0, Stroke::new(1.0, if resp.hovered() { t.text } else { t.text_faint }), StrokeKind::Inside);
            }
            let l = ui.add(egui::Label::new(egui::RichText::new(tl!(label)).color(t.text_dim)).selectable(false).sense(Sense::click()));
            resp.union(l)
        })
        .inner;
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp
}

/// Spectrum-style checkbox (blue when checked).
pub fn checkbox(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let t = Tokens::get(ui.ctx());
    let mut resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
            let p = ui.painter();
            if *on {
                p.rect_filled(rect, 2.0, t.accent);
                let a = rect.left_center() + vec2(3.0, 0.5);
                let b = rect.center_bottom() + vec2(-1.0, -3.5);
                let c = rect.right_top() + vec2(-3.0, 3.5);
                p.line_segment([a, b], Stroke::new(1.8, Color32::WHITE));
                p.line_segment([b, c], Stroke::new(1.8, Color32::WHITE));
            } else {
                p.rect_filled(rect, 2.0, t.field);
                p.rect_stroke(rect, 2.0, Stroke::new(1.5, if resp.hovered() { t.text_dim } else { t.text_faint }), StrokeKind::Inside);
            }
            let l = ui.add(egui::Label::new(egui::RichText::new(tl!(label)).color(t.text_dim)).sense(Sense::click()));
            resp.union(l).on_hover_cursor(egui::CursorIcon::PointingHand)
        })
        .inner;
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp
}

/// Small chevron for dropdowns (replaces egui's filled triangle).
pub fn chevron_icon(ui: &Ui, rect: Rect, visuals: &egui::style::WidgetVisuals, _open: bool) {
    let c = rect.center();
    let s = 3.2;
    // Greyed, Photoshop's chevron is fainter than the text beside it (a disabled `ui` fades both).
    let color = if ui.is_enabled() { visuals.fg_stroke.color.gamma_multiply(0.8) } else { Tokens::get(ui.ctx()).text_faint.gamma_multiply(0.5) };
    let stroke = Stroke::new(1.3, color);
    ui.painter().line_segment([c + vec2(-s, -s * 0.5), c + vec2(0.0, s * 0.5)], stroke);
    ui.painter().line_segment([c + vec2(0.0, s * 0.5), c + vec2(s, -s * 0.5)], stroke);
}

/// Photoshop-style numbers: "100", "12.5" (never "100.0").
pub fn fmt_num(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 1e-9 { format!("{}", r.round() as i64) } else { format!("{r:.1}") }
}

/// Two-decimal variant of [`fmt_num`] for small ranges: `1.05`, `0.78`, `2`.
pub fn fmt_num2(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    format!("{r:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Parses a typed number or simple arithmetic such as `1280*2` or `20*2+5-2` (`+ - * /`,
/// `*` and `/` first). Like egui's own parser it ignores whitespace and reads `−` as `-`.
/// `None` for anything else, including a division by zero.
pub fn parse_num(text: &str) -> Option<f64> {
    let s = clean(text);
    s.parse().ok().or_else(|| sum(&s)).filter(|v: &f64| v.is_finite())
}

/// A plain typed number, no arithmetic.
fn plain(text: &str) -> Option<f64> {
    clean(text).parse().ok()
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).map(|c| if c == '−' { '-' } else { c }).collect()
}

/// `a+b-c…`: a `+` or `-` right after an operand splits terms; anywhere else it is a sign.
fn sum(s: &str) -> Option<f64> {
    let (mut total, mut sign, mut start, mut prev) = (0.0, 1.0, 0, ' ');
    for (i, c) in s.char_indices() {
        if matches!(c, '+' | '-') && i > start && !matches!(prev, '*' | '/' | 'e' | 'E') {
            total += sign * product(s.get(start..i)?)?;
            sign = if c == '-' { -1.0 } else { 1.0 };
            start = i + 1;
        }
        prev = c;
    }
    Some(total + sign * product(s.get(start..)?)?)
}

/// `a*b/c…`, left to right.
fn product(s: &str) -> Option<f64> {
    let mut factors = s.split(['*', '/']).map(str::parse::<f64>);
    let mut acc = factors.next()?.ok()?;
    for (op, x) in s.matches(['*', '/']).zip(factors) {
        acc = if op == "*" { acc * x.ok()? } else { acc / x.ok()? };
    }
    Some(acc)
}

#[cfg(test)]
mod tests {
    use egui::{Key, Modifiers};
    use egui_kittest::{Harness, kittest::Queryable};

    #[test]
    fn slider_follows_the_pointer_from_the_press_and_grabs_the_knob() {
        // State: value and the slider's rect.
        let mut h = Harness::builder().with_size(egui::vec2(214.0, 40.0)).build_ui_state(
            |ui, s: &mut (f32, egui::Rect)| {
                s.1 = super::slider(ui, &mut s.0, 0.0..=100.0, None).rect;
            },
            (50.0f32, egui::Rect::NOTHING),
        );
        h.run_steps(2);
        let r = h.state().1;
        let track = egui::Rect::from_center_size(r.center(), egui::vec2(r.width() - 14.0, 3.0));
        let at = |v: f32| egui::pos2(track.left() + v / 100.0 * track.width(), r.center().y);
        let px = track.width() / 100.0;
        let ev = |h: &mut Harness<'_, (f32, egui::Rect)>, e: egui::Event| {
            h.event(e);
            h.run_steps(1);
        };
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        // Press on the knob a little right of its centre: grabbed, no jump.
        let grab = at(50.0) + egui::vec2(3.0, 0.0);
        ev(&mut h, egui::Event::PointerMoved(grab));
        ev(&mut h, button(grab, true));
        assert!((h.state().0 - 50.0).abs() < 1e-3, "grabbing the knob moved it to {}", h.state().0);
        // A 3-point move (under egui's 6-point drag decision) already moves the value.
        ev(&mut h, egui::Event::PointerMoved(grab + egui::vec2(3.0, 0.0)));
        assert!((h.state().0 - (50.0 + 3.0 / px)).abs() < 0.05, "small move: {}", h.state().0);
        ev(&mut h, button(grab + egui::vec2(3.0, 0.0), false));
        // A press on the track moves the knob there at once.
        ev(&mut h, egui::Event::PointerMoved(at(20.0)));
        ev(&mut h, button(at(20.0), true));
        assert!((h.state().0 - 20.0).abs() < 0.05, "track press: {}", h.state().0);
        ev(&mut h, button(at(20.0), false));
    }

    /// Sets up a test with one value field. Its state is its value and how many times it changed.
    fn field(value: f32, range: std::ops::RangeInclusive<f32>) -> Harness<'static, (f32, u32)> {
        let mut h = Harness::new_ui_state(
            move |ui, s: &mut (f32, u32)| {
                if super::value_field(ui, &mut s.0, range.clone(), "px", 80.0).changed() {
                    s.1 += 1;
                }
            },
            (value, 0),
        );
        h.run();
        h
    }

    /// The number sits in the middle of its box whatever the row's control height (dialogs set
    /// their own) and the UI font size, shown or being typed: an 18 pt Layer Style field in a page
    /// of 18 pt rows used to push it out through the bottom edge.
    #[test]
    fn a_field_s_number_is_centred_in_its_box() {
        use prism_engine::prefs::UiFontSize;
        let dialog = || super::FieldLook { height: 18.0, font: egui::FontId::proportional(12.5), lift: 0.5, fixed2: false, format: None };
        let mut bad = Vec::new();
        for (name, look) in [("compact", super::FieldLook::compact()), ("large", super::FieldLook::large()), ("dialog", dialog())] {
            for interact in [14.0, 18.0, 24.0, 30.0] {
                for size in [UiFontSize::Tiny, UiFontSize::Small, UiFontSize::Medium, UiFontSize::Large] {
                    for typing in [false, true] {
                        let look = look.clone();
                        let mut h = Harness::builder().with_size(egui::vec2(300.0, 100.0)).with_pixels_per_point(2.0).build_ui_state(
                            move |ui, v: &mut f32| {
                                ui.spacing_mut().interact_size.y = interact;
                                super::value_field_look(ui, v, 0.0..=300.0, "", 60.0, &look);
                            },
                            75.0_f32,
                        );
                        crate::PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ProMedium);
                        crate::theme::set_ui_font_size(&h.ctx, size);
                        h.run_steps(6);
                        if typing {
                            h.get_by_role(egui::accesskit::Role::SpinButton).click();
                            h.run_steps(4);
                        }
                        let (mut number, mut boxed) = (None, None);
                        for s in &h.output().shapes {
                            match &s.shape {
                                // The digits' own outline, without the glyphs' anti-aliasing margin.
                                egui::Shape::Text(t) if t.galley.text() == "75" => number = Some(t.visual_bounding_rect()),
                                egui::Shape::Rect(r) if (r.rect.width() - 60.0).abs() < 0.1 => boxed = Some(r.rect),
                                _ => {}
                            }
                        }
                        let (number, boxed) = (number.expect("the number"), boxed.expect("the box"));
                        let off = number.center().y - boxed.center().y;
                        if off.abs() > 1.0 || !boxed.contains_rect(number) {
                            bad.push(format!("{name}, rows {interact}, {size:?}, typing {typing}: off by {off:.2}"));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} of 96:\n{}", bad.len(), bad.join("\n"));
    }

    fn press(h: &mut Harness<'static, (f32, u32)>, mods: Modifiers, key: Key) -> f32 {
        h.key_press_modifiers(mods, key);
        h.run();
        h.state().0
    }

    fn focused(value: f32, range: std::ops::RangeInclusive<f32>) -> Harness<'static, (f32, u32)> {
        let mut h = field(value, range);
        h.get_by_role(egui::accesskit::Role::SpinButton).click();
        h.run();
        h
    }

    #[test]
    fn arrow_keys_step_a_focused_field_by_one_and_shift_by_ten() {
        let mut h = focused(100.0, 0.0..=1000.0);
        assert_eq!(press(&mut h, Modifiers::NONE, Key::ArrowUp), 101.0);
        assert_eq!(press(&mut h, Modifiers::SHIFT, Key::ArrowUp), 111.0);
        assert_eq!(press(&mut h, Modifiers::NONE, Key::ArrowDown), 110.0);
        assert_eq!(press(&mut h, Modifiers::SHIFT, Key::ArrowDown), 100.0);
        assert_eq!(press(&mut h, Modifiers::COMMAND, Key::ArrowUp), 100.1);
        assert_eq!(press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowDown), 100.0);
        assert_eq!(h.state().1, 6, "every step reports a change, so callers apply it");
    }

    #[test]
    fn arrow_keys_on_a_field_with_a_reversed_range_do_not_panic() {
        let mut h = focused(5.0, 10.0..=0.0);
        let _ = press(&mut h, Modifiers::NONE, Key::ArrowUp);
        let mut h = focused(5.0, f32::NAN..=10.0);
        let _ = press(&mut h, Modifiers::NONE, Key::ArrowDown);
    }

    #[test]
    fn arrow_keys_round_decimals_step_fine_fields_and_clamp() {
        for (start, mods, key, want) in [
            (55.4, Modifiers::NONE, Key::ArrowUp, 56.0),
            (55.6, Modifiers::NONE, Key::ArrowUp, 57.0),
            (55.4, Modifiers::NONE, Key::ArrowDown, 54.0),
            (55.5, Modifiers::NONE, Key::ArrowUp, 57.0),
            (55.5, Modifiers::NONE, Key::ArrowDown, 55.0),
            (55.4, Modifiers::SHIFT, Key::ArrowUp, 65.0),
            (55.47, Modifiers::COMMAND, Key::ArrowUp, 55.6),
        ] {
            assert_eq!(press(&mut focused(start, 0.0..=1000.0), mods, key), want, "{start} {mods:?} {key:?}");
        }
        let mut h = focused(0.5, 0.0..=1.0);
        assert_eq!(press(&mut h, Modifiers::NONE, Key::ArrowUp), 0.51);
        assert_eq!(press(&mut h, Modifiers::SHIFT, Key::ArrowUp), 0.61);
        assert_eq!(press(&mut h, Modifiers::COMMAND, Key::ArrowUp), 0.62);
        let mut h = focused(995.0, 0.0..=1000.0);
        assert_eq!(press(&mut h, Modifiers::SHIFT, Key::ArrowUp), 1000.0);
    }

    #[test]
    fn arrow_keys_work_out_a_typed_sum_then_step_it() {
        let mut h = focused(100.0, 0.0..=1000.0);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(egui::Event::Text("5+5".into()));
        h.run();
        assert_eq!(press(&mut h, Modifiers::NONE, Key::ArrowUp), 11.0);
        assert_eq!(press(&mut h, Modifiers::NONE, Key::ArrowDown), 10.0, "the field keeps focus");
    }

    #[test]
    fn arrow_keys_leave_an_unfocused_field_alone() {
        let mut h = field(100.0, 0.0..=1000.0);
        assert_eq!(press(&mut h, Modifiers::NONE, Key::ArrowUp), 100.0);
        assert_eq!(h.state().1, 0);
    }

    /// A right-aligned OK / Cancel / Apply row as `os` draws it: labels left to right, and the
    /// row's right edge with the window's.
    fn button_row(os: egui::os::OperatingSystem) -> (Vec<String>, f32, f32) {
        use super::{ButtonRole, DialogButton};
        use egui_kittest::{Harness, kittest::Queryable};
        // Drawn from the second frame, once the theme's fonts are bound.
        let mut h = Harness::builder().with_size(egui::vec2(500.0, 80.0)).build_ui_state(
            |ui, ready: &mut bool| {
                if *ready {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        let row = [
                            DialogButton::new(ButtonRole::Default, "OK", 84.0),
                            DialogButton::new(ButtonRole::Cancel, "Cancel", 84.0),
                            DialogButton::new(ButtonRole::Apply, "Apply", 84.0),
                        ];
                        super::dialog_buttons(ui, &row);
                    });
                }
            },
            false,
        );
        crate::PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
        h.ctx.set_os(os);
        *h.state_mut() = true;
        h.run();
        let mut drawn: Vec<(f32, f32, String)> =
            ["OK", "Cancel", "Apply"].iter().map(|l| (h.get_by_label(l).rect().left(), h.get_by_label(l).rect().right(), l.to_string())).collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        let right = drawn.last().map_or(0.0, |d| d.1);
        (drawn.into_iter().map(|d| d.2).collect(), right, h.ctx.content_rect().right())
    }

    #[test]
    fn dialog_buttons_follow_the_platform_order() {
        use egui::os::OperatingSystem as Os;
        for (os, want) in [(Os::Windows, ["OK", "Cancel", "Apply"]), (Os::Nix, ["OK", "Cancel", "Apply"]), (Os::Mac, ["Cancel", "Apply", "OK"])] {
            let (order, right, edge) = button_row(os);
            assert_eq!(order, want, "{os:?}");
            assert!(edge - right < 20.0, "{os:?}: the row hugs the right edge ({right} of {edge})");
        }
    }

    #[test]
    fn two_decimal_numbers_trim_zeros() {
        assert_eq!(super::fmt_num2(1.05), "1.05");
        assert_eq!(super::fmt_num2(0.78), "0.78");
        assert_eq!(super::fmt_num2(0.5), "0.5");
        assert_eq!(super::fmt_num2(2.0), "2");
    }

    #[test]
    fn typed_arithmetic_evaluates() {
        use super::parse_num;
        for (text, want) in [
            ("1280*2", 2560.0),
            ("658 * 1.5", 987.0),
            ("48/3", 16.0),
            ("20*2+5-2", 43.0),
            ("2+3*4", 14.0),
            ("10/4*2", 5.0),
            ("-5+3", -2.0),
            ("5--3", 8.0),
            ("2*-3+1", -5.0),
            ("−4", -4.0),
            ("1 234", 1234.0),
            ("1e3/2", 500.0),
        ] {
            assert_eq!(parse_num(text), Some(want), "{text}");
        }
        for text in ["", "abc", "5+", "*2", "4/0", "0/0", "1+*2", "(2+3)", "1e400"] {
            assert_eq!(parse_num(text), None, "{text}");
        }
    }

    /// Types `text` into a value field holding `start`, then presses `key`. Returns the value an OK
    /// button that also fires on Enter saw, as dialogs read it, else the field's value. `round`
    /// makes the caller round the value every frame, as pixel fields do.
    fn type_and_press(start: f32, text: &str, key: egui::Key, round: bool) -> f32 {
        use egui_kittest::{Harness, kittest::Queryable};
        let mut h = Harness::builder().with_size(egui::vec2(300.0, 100.0)).build_ui_state(
            move |ui, (v, ok): &mut (f32, Option<f32>)| {
                super::value_field(ui, v, 0.0..=300000.0, "px", 90.0);
                if round {
                    *v = v.round();
                }
                if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    *ok = Some(*v);
                }
            },
            (start, None),
        );
        h.get_by_role(egui::accesskit::Role::SpinButton).click();
        h.run();
        for c in text.chars() {
            h.event(egui::Event::Text(c.to_string()));
            h.run();
        }
        h.key_press(key);
        h.run();
        let (v, ok) = *h.state();
        ok.unwrap_or(v)
    }

    /// Plain digits apply as they're typed; arithmetic doesn't report a change until it's committed.
    #[test]
    fn value_field_holds_arithmetic_until_committed() {
        use egui_kittest::{Harness, kittest::Queryable};
        let mut h = Harness::builder().with_size(egui::vec2(300.0, 100.0)).build_ui_state(
            |ui, (v, changes): &mut (f32, u32)| {
                if super::value_field(ui, v, 0.0..=100.0, "%", 90.0).changed() {
                    *changes += 1;
                }
            },
            (100.0, 0),
        );
        h.get_by_role(egui::accesskit::Role::SpinButton).click();
        h.run();
        for (c, want) in [('5', (5.0, 1)), ('0', (50.0, 2)), ('/', (50.0, 2)), ('2', (50.0, 2))] {
            h.event(egui::Event::Text(c.to_string()));
            h.run();
            assert_eq!(*h.state(), want, "after {c}");
        }
        h.key_press(egui::Key::Enter);
        h.run();
        assert_eq!(*h.state(), (25.0, 3));
    }

    #[test]
    fn value_field_applies_typed_arithmetic() {
        use egui::Key::{Enter, Tab};
        assert_eq!(type_and_press(500.0, "1280*2", Tab, false), 2560.0);
        assert_eq!(type_and_press(500.0, "1280*2", Enter, false), 2560.0);
        // `5/2` alone would round to 3 under the caller; the whole expression still applies.
        assert_eq!(type_and_press(1.0, "5/2*2", Tab, true), 5.0);
        assert_eq!(type_and_press(1.0, "1280/3*2", Enter, true), 853.0);
    }

    #[test]
    fn numbers_drop_trailing_zero() {
        assert_eq!(super::fmt_num(100.0), "100");
        assert_eq!(super::fmt_num(12.46), "12.5");
        assert_eq!(super::fmt_num(-3.0), "-3");
    }

    #[test]
    fn dropdown_opens_with_focus_and_arrow_keys_change_the_value() {
        use egui::accesskit::Role;
        use egui_kittest::{Harness, kittest::Queryable};

        let mut h = Harness::builder().with_size(egui::vec2(300.0, 100.0)).build_ui_state(
            |ui, selected: &mut usize| {
                let options = [(0, "Normal"), (1, "Multiply"), (2, "Screen")];
                super::dropdown(ui, "blend-mode", selected, &options, 120.0);
            },
            0,
        );
        h.get_by_role(Role::ComboBox).click();
        h.run();
        h.key_press(egui::Key::ArrowDown);
        h.run();
        assert_eq!(*h.state(), 1);
        h.key_press(egui::Key::ArrowUp);
        h.run();
        assert_eq!(*h.state(), 0);
    }
}

/// A colour swatch that opens Photoshop's Color Picker (`color_picker_ui`), for `Color32`
/// colours. The picker edits the colour live; alpha (and an additive colour's blending) stays.
pub fn color_edit_button_srgba(ui: &mut Ui, color: &mut Color32) -> Response {
    color_edit_button(ui, color, egui::color_picker::Alpha::BlendOrAdditive)
}
fn color_swatch(ui: &mut Ui, color: Color32) -> Response {
    let t = Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(ui.spacing().interact_size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::new(egui::WidgetType::ColorButton));
    // The checker only under a colour it can show through: its square corners would stick out,
    // white, past an opaque colour's rounded ones.
    if color.a() < 255 {
        checker(ui.painter(), rect, 4.0);
    }
    ui.painter().rect_filled(rect, t.radius_sm, color);
    ui.painter().rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
    response
}
fn color_edit_button(ui: &mut Ui, color: &mut Color32, alpha: egui::color_picker::Alpha) -> Response {
    let mut response = color_swatch(ui, *color);
    // An additive colour's channels are its premultiplied ones.
    let rgb = if color.is_additive() || color.a() == 255 {
        [color.r(), color.g(), color.b()]
    } else {
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        [r, g, b]
    };
    if let Some(rgb) = crate::color_picker_ui::swatch(ui, &response, rgb.map(|v| f32::from(v) / 255.0), "Color Picker") {
        *color = sampled_color(rgb, *color, alpha);
        response.mark_changed();
    }
    response
}
fn sampled_color(rgb: [f32; 3], original: Color32, alpha: egui::color_picker::Alpha) -> Color32 {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    if matches!(alpha, egui::color_picker::Alpha::BlendOrAdditive) && original.is_additive() {
        return Color32::from_rgb_additive(byte(rgb[0]), byte(rgb[1]), byte(rgb[2]));
    }
    Color32::from_rgba_unmultiplied(
        byte(rgb[0]),
        byte(rgb[1]),
        byte(rgb[2]),
        if matches!(alpha, egui::color_picker::Alpha::Opaque) { 255 } else { original.a() },
    )
}
/// A colour swatch that opens Photoshop's Color Picker, for `#rrggbb`-style byte colours.
pub fn color_edit_button_srgb(ui: &mut Ui, rgb: &mut [u8; 3]) -> Response {
    let mut color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let response = color_edit_button(ui, &mut color, egui::color_picker::Alpha::Opaque);
    if response.changed() {
        *rgb = [color.r(), color.g(), color.b()];
    }
    response
}
/// Like egui's float RGB widget, this entry point stores linear RGB (not encoded hex values). The
/// picker works on the encoded colour; the value changes only when the picker sets one, so opening
/// it never rounds a float colour to 8 bits.
pub fn color_edit_button_rgb(ui: &mut Ui, rgb: &mut [f32; 3]) -> Response {
    let mut response = color_swatch(ui, Color32::from(egui::Rgba::from_rgb(rgb[0], rgb[1], rgb[2])));
    let encoded = rgb.map(|c| egui::ecolor::gamma_from_linear(c.clamp(0.0, 1.0)));
    if let Some(color) = crate::color_picker_ui::swatch(ui, &response, encoded, "Color Picker") {
        *rgb = color.map(egui::ecolor::linear_from_gamma);
        response.mark_changed();
    }
    response
}

#[cfg(test)]
mod swatch_picker_tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    use serde_json::json;

    fn picker<'a>(h: &'a Harness<'static, (crate::PrismApp, Color32)>) -> Option<&'a crate::state::Dialog> {
        h.state().0.ui.dialogs.iter().find(|d| crate::color_picker_ui::owns(&d.fields))
    }

    fn set_color<T>(h: &mut Harness<'static, (crate::PrismApp, T)>, color: &str) {
        let id = h.state().0.ui.dialogs.last().unwrap().id;
        h.state_mut().0.ui.dialog_mut(id).unwrap().fields.insert("color".into(), json!(color));
        h.run_steps(3);
    }

    #[test]
    fn swatch_opens_photoshops_picker_edits_live_and_cancel_restores() {
        let original = Color32::from_rgba_unmultiplied(40, 50, 60, 128);
        let app = crate::PrismApp::new(prism_engine::Session::new(), Default::default());
        let mut h = Harness::builder().with_size(vec2(900.0, 600.0)).build_ui_state(
            |ui, state: &mut (crate::PrismApp, Color32)| {
                color_edit_button_srgba(ui, &mut state.1);
                crate::dialogs::show(&mut state.0, ui.ctx());
            },
            (app, original),
        );
        crate::PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
        h.run_steps(2);
        h.get_by_role(egui::accesskit::Role::ColorWell).click();
        h.run_steps(3);
        let d = picker(&h).expect("the swatch opens the Color Picker dialog");
        assert_eq!(d.fields["__colorPicker"], "swatch");
        assert_eq!(d.fields["color"], "#28323c");
        assert_eq!(h.state().1, original, "opening changes nothing");
        set_color(&mut h, "#ff0000");
        assert_eq!(h.state().1, Color32::from_rgba_unmultiplied(255, 0, 0, 128), "live, alpha kept");
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert!(picker(&h).is_none());
        assert_eq!(h.state().1, original, "Cancel restores the swatch");

        // OK keeps the picked colour, and a second click opens a fresh picker.
        h.get_by_role(egui::accesskit::Role::ColorWell).click();
        h.run_steps(3);
        set_color(&mut h, "#00ff80");
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert!(picker(&h).is_none());
        assert_eq!(h.state().1, Color32::from_rgba_unmultiplied(0, 255, 128, 128));
        assert_eq!(h.state().0.ui.swatch_pickers.len(), 0);
    }

    #[test]
    fn float_swatch_keeps_precision_until_the_picker_sets_a_colour() {
        let original = [0.123456, 0.234567, 0.345678];
        let app = crate::PrismApp::new(prism_engine::Session::new(), Default::default());
        let mut h = Harness::builder().with_size(vec2(900.0, 600.0)).build_ui_state(
            |ui, state: &mut (crate::PrismApp, [f32; 3])| {
                color_edit_button_rgb(ui, &mut state.1);
                crate::dialogs::show(&mut state.0, ui.ctx());
            },
            (app, original),
        );
        crate::PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
        h.run_steps(2);
        h.get_by_role(egui::accesskit::Role::ColorWell).click();
        h.run_steps(3);
        assert_eq!(h.state().1, original, "opening the picker must not quantize to 8 bits");
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert_eq!(h.state().1, original, "OK without an edit leaves the float colour");
        h.get_by_role(egui::accesskit::Role::ColorWell).click();
        h.run_steps(3);
        set_color(&mut h, "#8040ff");
        let want = [128.0f32, 64.0, 255.0].map(|v| egui::ecolor::linear_from_gamma(v / 255.0));
        for (a, b) in h.state().1.iter().zip(want) {
            assert!((a - b).abs() < 1e-6, "the swatch stores linear RGB");
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        for (a, b) in h.state().1.iter().zip(original) {
            assert!((a - b).abs() < 1e-6, "Cancel restores the float colour");
        }
    }

    /// A greyed dropdown greys its chevron too, as in Photoshop's Layers panel.
    #[test]
    fn a_disabled_dropdown_dims_its_chevron() {
        fn lines(shape: &egui::Shape, out: &mut Vec<Color32>) {
            match shape {
                egui::Shape::LineSegment { stroke, .. } => out.push(stroke.color),
                egui::Shape::Vec(v) => v.iter().for_each(|s| lines(s, out)),
                _ => {}
            }
        }
        for theme in crate::theme::ThemeKind::ALL {
            let chevron = |enabled: bool| {
                let mut h = Harness::builder().build_ui(move |ui| {
                    ui.add_enabled_ui(enabled, |ui| dropdown(ui, "dd", &mut 0, &[(0, "Normal")], 120.0));
                });
                crate::PrismApp::setup_context(&h.ctx, theme);
                h.run_steps(3);
                let mut colors = Vec::new();
                h.output().shapes.iter().for_each(|s| lines(&s.shape, &mut colors));
                // Over the chrome it is drawn on.
                let (c, under) = (*colors.last().expect("a chevron"), Tokens::get(&h.ctx).field);
                let k = 1.0 - f32::from(c.a()) / 255.0;
                (f32::from(c.r()) + f32::from(under.r()) * k - f32::from(under.r())).abs()
            };
            let (on, off) = (chevron(true), chevron(false));
            assert!(off < on * 0.35, "{theme:?}: contrast {off} greyed, {on} live");
            assert!(off > 5.0, "{theme:?}: still visible, {off}");
        }
    }
}
