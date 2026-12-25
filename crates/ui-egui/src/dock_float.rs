//! Extra dock columns, floating panel windows and columns collapsed to icons, as in Photoshop
//! (see `docs/dock-analysis.md`).
//!
//! - An extra column (`dock_model::Column`) sits at the left of the work area (inside the
//!   Tools panel), at the right (inside the main dock) or at the bottom (a row whose groups sit
//!   side by side). Its edge resizes it; the bar on top holds « / », which collapses it to icons.
//! - A floating window (`dock_model::Float`) has a small title bar (drag it to move the window
//!   or dock it; « / » collapses it to icons; × closes its panels) and a grip at the bottom that
//!   resizes it (its right edge resizes the width).
//! - A column or window collapsed to icons shows one icon per panel, each group under its own
//!   grip (drag it to move the group); widened, a column shows the names too, and it scrolls
//!   when the icons don't fit. A click opens the panel's group in a flyout beside it, which stays
//!   until its icon or » is clicked (or, with Auto-Collapse Icon Panels, until a click elsewhere).

use egui::{Rect, Sense, Stroke, pos2, vec2};
use serde_json::{Value, json};

use crate::PrismApp;
use crate::dock::{COLUMN_HEADER, Group, StackOpts, show_stack};
use crate::dock_drag;
use crate::dock_model::{self, DropTarget, FLOAT_H, FLOAT_W, PanelId, Payload, Side, Slot};
use crate::theme::{self, Tokens};

/// Width of a column or window collapsed to icons.
pub const ICONIC_W: f32 = 36.0;
/// The widest an icon column can be dragged.
pub const ICONIC_W_MAX: f32 = 200.0;
/// From this width an icon column shows the panel names.
const LABEL_W: f32 = 60.0;
/// Height of a floating window's title bar.
pub const TITLE_H: f32 = 14.0;
/// Height of a floating window's bottom resize grip.
pub const GRIP_H: f32 = 8.0;
/// Height of one panel's icon in an icon list.
pub const CELL_H: f32 = 28.0;
/// Height of the grip above each group of an icon list.
pub const GRIP_ROW: f32 = 10.0;
/// Gap between the groups of an icon list.
const GROUP_GAP: f32 = 3.0;
/// A flyout's width, and the height it opens at until it is resized (unless one of its panels
/// asks for more, see [`PanelId::flyout_size`]).
const FLYOUT_W: f32 = 257.0;
const FLYOUT_H: f32 = 390.0;

fn body(app: &mut PrismApp, ui: &mut egui::Ui, panel: PanelId) {
    crate::panels::panel_body(app, ui, panel);
}

fn sane(v: f32, range: std::ops::RangeInclusive<f32>, fallback: f32) -> f32 {
    if v.is_finite() { v.clamp(*range.start(), *range.end()) } else { fallback }
}

/// The bar on top of a dock column with its « / » button. `toward_left`: the column grows
/// toward the left when expanded (a right-hand column). Returns whether the button was clicked.
pub fn header(ui: &mut egui::Ui, rect: Rect, iconic: bool, toward_left: bool, id: impl std::hash::Hash + std::fmt::Debug) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_filled(rect, 0.0, t.tab_strip.gamma_multiply(0.7));
    let b = Rect::from_min_size(pos2(rect.right() - 18.0, rect.top()), vec2(16.0, rect.height()));
    let b = if toward_left { b } else { Rect::from_min_size(rect.min + vec2(2.0, 0.0), b.size()) };
    let resp = ui.interact(b, egui::Id::new(("dock-column-iconic", id)), Sense::click());
    let label = if iconic { tl!("Expand Panels") } else { tl!("Collapse to Icons") };
    let resp = resp.on_hover_text(label);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    // « expands a right-hand column toward the canvas; » collapses it.
    let icon = if iconic == toward_left { "chevrons-left" } else { "chevrons-right" };
    crate::icons::paint(ui, b, icon, 10.0, if resp.hovered() { t.text } else { t.text_faint });
    resp.clicked()
}

/// A panel's group opened from an icon list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flyout {
    pub group: Group,
    /// The icon row it opened from (screen points).
    pub anchor: Rect,
    /// Open to the left of the anchor.
    pub to_left: bool,
}

fn flyout_id() -> egui::Id {
    egui::Id::new("dock-flyout")
}

/// The flyout open now, if any.
pub fn open_flyout(ctx: &egui::Context) -> Option<Flyout> {
    ctx.data(|d| d.get_temp::<Flyout>(flyout_id()))
}

pub fn close_flyout(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Flyout>(flyout_id()));
}

/// Rects of the icon rows drawn last frame: `(group, panel, rect)`.
pub fn last_icons(ctx: &egui::Context) -> Vec<(Group, PanelId, Rect)> {
    dock_drag::frame_items(ctx, icons_id())
}

fn icons_id() -> egui::Id {
    egui::Id::new("dock-icon-rows")
}

/// Height an icon list of `groups` needs.
pub fn iconic_height(app: &PrismApp, groups: &[Group], pro: bool) -> f32 {
    let blocks: f32 = groups.iter().map(|g| GRIP_ROW + app.ui.dock.tabs_of(*g, pro).len() as f32 * CELL_H + 4.0).sum();
    blocks + groups.len().saturating_sub(1) as f32 * GROUP_GAP
}

/// What an icon list asked for this frame.
enum IconAct {
    Open(Group, PanelId, Rect),
    Close(Group, PanelId),
    CloseGroup(Group),
    Expand,
}

/// Is `panel` the selected tab of `g`?
fn selected(app: &PrismApp, g: Group, panel: PanelId, pro: bool) -> bool {
    let tabs = app.ui.dock.tabs_of(g, pro);
    app.ui.dock.active_panel(g, &tabs, &app.ui.dock_tabs, pro) == Some(panel)
}

/// Make an icon column's panel follow its stored width: egui remembers the panel's own size, so
/// a width set from outside (a workspace, `ui.set {dock}`) is forced for one frame.
pub(crate) fn follow_width(ctx: &egui::Context, panel: egui::Panel, id: egui::Id, width: f32) -> egui::Panel {
    let drawn = ctx.data(|d| d.get_temp::<f32>(id.with("drawn-width")));
    if drawn.is_some_and(|w| (w - width).abs() > 0.5) { panel.exact_size(width) } else { panel }
}

/// Note the width an icon column was drawn at (see [`follow_width`]).
pub(crate) fn drew_width(ctx: &egui::Context, id: egui::Id, width: f32) {
    ctx.data_mut(|d| d.insert_temp(id.with("drawn-width"), width));
}

/// Draw `groups` as an icon list in `area`, scrolling when they don't fit. `to_left`: flyouts
/// open to the left.
pub fn iconic_list(app: &mut PrismApp, ui: &mut egui::Ui, area: Rect, groups: &[Group], to_left: bool, float: Option<u32>) {
    let salt = groups.first().map(|g| g.key()).unwrap_or_default();
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("dock-icons", salt.as_str())).max_rect(area));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing = vec2(0.0, 0.0);
    child.spacing_mut().scroll = egui::style::ScrollStyle::floating();
    let mut acts = Vec::new();
    egui::ScrollArea::vertical().id_salt(("dock-icon-scroll", salt.as_str())).auto_shrink([false, false]).show(&mut child, |ui| {
        let width = ui.available_width();
        let mut end = ui.cursor().top();
        for (i, g) in groups.iter().copied().enumerate() {
            if i > 0 {
                ui.add_space(GROUP_GAP);
            }
            end = icon_group(app, ui, width, g, groups.len(), float, &mut acts);
        }
        // Below the last group a drop starts a new one there.
        if float.is_none()
            && let Some(g) = groups.last().copied()
            && end < area.bottom()
        {
            let rest = Rect::from_min_max(pos2(area.left(), end), area.max);
            dock_drag::add_zone(ui.ctx(), dock_drag::Zone { rect: rest, kind: dock_drag::ZoneKind::IconsEnd { group: g, y: end }, float });
        }
    });
    let pro = Tokens::get(ui.ctx()).pro;
    for act in acts {
        match act {
            IconAct::Open(g, p, anchor) => {
                if open_flyout(ui.ctx()).is_some_and(|f| f.group == g) && selected(app, g, p, pro) {
                    close_flyout(ui.ctx());
                } else {
                    show_in_flyout(app, ui.ctx(), g, p, pro, anchor, to_left);
                }
            }
            IconAct::Close(g, p) => dock_model::close_panel(&mut app.ui, g, p, pro),
            IconAct::CloseGroup(g) => dock_model::set_group_visible(&mut app.ui, g, false),
            IconAct::Expand => expand(app, groups.first().copied()),
        }
    }
}

/// One group of an icon list: its grip and one icon per tab. Returns the block's bottom.
fn icon_group(app: &mut PrismApp, ui: &mut egui::Ui, width: f32, g: Group, siblings: usize, float: Option<u32>, acts: &mut Vec<IconAct>) -> f32 {
    let t = Tokens::get(ui.ctx());
    let pro = t.pro;
    let locked = app.session.prefs().workspace_locked;
    let tabs = app.ui.dock.tabs_of(g, pro);
    let open = open_flyout(ui.ctx()).is_some_and(|f| f.group == g);
    let (block, _) = ui.allocate_exact_size(vec2(width, GRIP_ROW + tabs.len() as f32 * CELL_H + 4.0), Sense::hover());
    ui.painter().rect_filled(block, 0.0, t.card);
    let grip = Rect::from_min_size(block.min, vec2(width, GRIP_ROW));
    for k in -4..4 {
        let x = grip.center().x + k as f32 * 2.0 + 1.0;
        ui.painter().line_segment([pos2(x, grip.center().y - 2.5), pos2(x, grip.center().y + 2.5)], Stroke::new(1.0, t.text_faint.gamma_multiply(0.6)));
    }
    let names: Vec<&str> = tabs.iter().map(|p| tl!(p.label())).collect();
    let icons: Vec<&'static str> = tabs.iter().map(|p| p.icon()).collect();
    let gresp = ui.interact(grip, egui::Id::new(("dock-icon-grip", g.key())), Sense::click_and_drag());
    gresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, names.join(", ")));
    let gresp = if locked { gresp } else { gresp.on_hover_cursor(egui::CursorIcon::Grab) };
    if !locked
        && gresp.drag_started_by(egui::PointerButton::Primary)
        && let Some(o) = ui.input(|i| i.pointer.press_origin())
    {
        close_flyout(ui.ctx());
        // The only group of a floating window moves the window.
        let payload = match float {
            Some(id) if siblings == 1 => Payload::Float(id),
            _ => Payload::Group(g),
        };
        dock_drag::begin_icons(app, ui.ctx(), payload, o - block.min, names.join(" | "), icons.clone());
    }
    let mut rows = Vec::with_capacity(tabs.len());
    let mut y = grip.bottom();
    for (p, (name, icon)) in tabs.iter().copied().zip(names.iter().copied().zip(icons.iter().copied())) {
        let r = Rect::from_min_size(pos2(block.left() + 2.0, y), vec2((width - 4.0).max(0.0), CELL_H));
        y += CELL_H;
        rows.push(r);
        let resp = ui.interact(r, egui::Id::new(("dock-icon", g.key(), p.key())), Sense::click_and_drag());
        let resp = if width < LABEL_W { resp.on_hover_text(name) } else { resp };
        let on = open && selected(app, g, p, pro);
        if on || resp.hovered() {
            ui.painter().rect_filled(r.shrink(1.0), t.radius_sm, if on { t.tab_strip } else { t.hover });
        }
        let labelled = width >= LABEL_W;
        let ix = if labelled { r.left() + 14.0 } else { r.center().x };
        let cell = Rect::from_center_size(pos2(ix, r.center().y), egui::Vec2::splat(18.0));
        crate::icons::paint(ui, cell, icon, 16.0, if on { t.text } else { t.icon });
        if labelled {
            let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            painter.text(pos2(cell.right() + 6.0, r.center().y), egui::Align2::LEFT_CENTER, name, theme::semibold(11.5), t.text);
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        dock_drag::frame_push(ui.ctx(), icons_id(), (g, p, r));
        if resp.clicked() {
            acts.push(IconAct::Open(g, p, r));
        }
        resp.context_menu(|ui| {
            if ui.button(tl!("Close")).clicked() {
                acts.push(IconAct::Close(g, p));
                ui.close();
            }
            if ui.button(tl!("Close Tab Group")).clicked() {
                acts.push(IconAct::CloseGroup(g));
                ui.close();
            }
            if ui.button(tl!("Expand Panels")).clicked() {
                acts.push(IconAct::Expand);
                ui.close();
            }
        });
        if !locked
            && resp.drag_started_by(egui::PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            close_flyout(ui.ctx());
            dock_drag::begin_icons(app, ui.ctx(), Payload::Tab { group: g, panel: p }, o - r.min + vec2(2.0, GRIP_ROW), name.to_string(), vec![icon]);
        }
    }
    let shown = block.intersect(ui.clip_rect());
    dock_drag::add_zone(ui.ctx(), dock_drag::Zone { rect: shown, kind: dock_drag::ZoneKind::Icons { group: g, rows }, float });
    block.bottom()
}

/// Select `panel` in `g` and open the group's flyout.
fn show_in_flyout(app: &mut PrismApp, ctx: &egui::Context, g: Group, panel: PanelId, pro: bool, anchor: Rect, to_left: bool) {
    let mut dt = app.ui.dock_tabs;
    app.ui.dock.set_active(g, panel, &mut dt, pro);
    app.ui.dock_tabs = dt;
    app.ui.dock.set_collapsed(g, false);
    ctx.data_mut(|d| d.insert_temp(flyout_id(), Flyout { group: g, anchor, to_left }));
    ctx.request_repaint();
}

/// Expand the icon list holding `g` back to panels.
fn expand(app: &mut PrismApp, g: Option<Group>) {
    match g.and_then(|g| app.ui.dock.slot_of(g)) {
        Some((Slot::Main, _)) => app.ui.dock.main_iconic = false,
        Some((Slot::Column(i), _)) => {
            if let Some(c) = app.ui.dock.columns.get_mut(i) {
                c.iconic = false;
            }
        }
        Some((Slot::Float(i), _)) => {
            if let Some(f) = app.ui.dock.floats.get_mut(i) {
                f.iconic = false;
            }
        }
        None => {}
    }
}

/// Window › <panel> for a panel in an icon list: its flyout opens (or closes, when it shows this
/// panel), as in Photoshop. `None` when the panel isn't in an icon list.
pub fn menu_panel(app: &mut PrismApp, ctx: &egui::Context, panel: PanelId, pro: bool, show: Option<bool>) -> Option<bool> {
    let g = app.ui.dock.find_panel(panel, pro)?;
    if !in_iconic(app, g) {
        return None;
    }
    let open = open_flyout(ctx).is_some_and(|f| f.group == g) && selected(app, g, panel, pro) && dock_model::group_visible(&app.ui, g, pro);
    if !show.unwrap_or(!open) {
        if open {
            close_flyout(ctx);
        }
        return Some(false);
    }
    dock_model::set_group_visible(&mut app.ui, g, true);
    // Its icon places the flyout; one not drawn yet is placed once it is.
    let anchor = last_icons(ctx).into_iter().find(|(x, p, _)| *x == g && *p == panel).map_or(Rect::NOTHING, |(_, _, r)| r);
    let to_left = !anchor.is_positive() || anchor.center().x > ctx.content_rect().center().x;
    show_in_flyout(app, ctx, g, panel, pro, anchor, to_left);
    Some(true)
}

/// A new dock column beside the icon column at `rect`, `at` places from the outer edge of `side`.
fn column_edges(ctx: &egui::Context, rect: Rect, side: Side, at: usize) {
    let (outer, inner) = match side {
        Side::Left => (rect.left(), rect.right()),
        _ => (rect.right(), rect.left()),
    };
    for (x, index) in [(outer, at), (inner, at + 1)] {
        let edge = Rect::from_min_max(pos2(x - 4.0, rect.top()), pos2(x + 4.0, rect.bottom()));
        dock_drag::add_zone(ctx, dock_drag::Zone { rect: edge, kind: dock_drag::ZoneKind::Edge { side, index }, float: None });
    }
}

/// The extra dock columns at `side`, as egui side panels (call where that side's panels go).
pub fn columns(app: &mut PrismApp, ui: &mut egui::Ui, side: Side) {
    if !app.ui.panels.dock {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let pro = t.pro;
    let locked = app.session.prefs().workspace_locked;
    let idxs: Vec<usize> = app.ui.dock.columns.iter().enumerate().filter(|(_, c)| c.side == side).map(|(i, _)| i).collect();
    for (at, i) in idxs.into_iter().enumerate() {
        let Some(col) = app.ui.dock.columns.get(i).cloned() else { continue };
        let groups = dock_model::visible_groups(&app.ui, Slot::Column(i), pro);
        if groups.is_empty() {
            continue;
        }
        let range = side.size_range();
        let size = sane(col.size, range.clone(), side.default_size());
        let iconic = col.iconic && side != Side::Bottom;
        // The icon and expanded widths are remembered apart.
        let id = if iconic { egui::Id::new(("dock-column-icons", col.id)) } else { egui::Id::new(("dock-column", col.id)) };
        let icon_w = sane(col.icon_width, ICONIC_W..=ICONIC_W_MAX, ICONIC_W);
        let panel = match side {
            Side::Left => egui::Panel::left(id),
            Side::Right => egui::Panel::right(id),
            Side::Bottom => egui::Panel::bottom(id),
        };
        let panel = if iconic {
            follow_width(ui.ctx(), panel.resizable(!locked).default_size(icon_w).size_range(ICONIC_W..=ICONIC_W_MAX), id, icon_w)
        } else {
            panel.resizable(!locked).default_size(size).size_range(range)
        };
        let mut toggle = false;
        let margin = if iconic { 0 } else { 2 };
        let resp = panel.frame(egui::Frame::NONE.fill(t.dock).inner_margin(egui::Margin::same(margin))).show(ui, |ui| {
            let full = ui.max_rect();
            let head = Rect::from_min_size(full.min, vec2(full.width(), COLUMN_HEADER));
            if side == Side::Bottom {
                ui.painter().rect_filled(head, 0.0, t.tab_strip.gamma_multiply(0.7));
            } else {
                toggle = header(ui, head, iconic, side == Side::Right, ("column", col.id));
            }
            let area = Rect::from_min_max(pos2(full.left(), head.bottom() + 2.0), full.max);
            if iconic {
                iconic_list(app, ui, area, &groups, side == Side::Right, None);
            } else {
                show_stack(app, ui, area, &groups, StackOpts { horizontal: side == Side::Bottom, ..Default::default() }, &mut body);
            }
            ui.advance_cursor_after_rect(full);
        });
        let r = resp.response.rect;
        if iconic && r.is_finite() {
            drew_width(ui.ctx(), id, r.width());
        }
        if let Some(c) = app.ui.dock.columns.get_mut(i) {
            if toggle {
                c.iconic = !c.iconic;
                close_flyout(ui.ctx());
            }
            if r.is_finite() {
                if !iconic {
                    c.size = if side == Side::Bottom { r.height() } else { r.width() };
                } else if !toggle {
                    c.icon_width = r.width();
                }
            }
        }
        if iconic {
            column_edges(ui.ctx(), r, side, at);
        }
    }
}

/// What a floating window's chrome asked for this frame.
#[derive(Default)]
struct FloatActions {
    close: bool,
    iconic: bool,
    grow: egui::Vec2,
}

/// The floating panel windows.
pub fn floats(app: &mut PrismApp, ctx: &egui::Context) {
    if !app.ui.panels.dock {
        return;
    }
    let t = Tokens::get(ctx);
    let pro = t.pro;
    let screen = ctx.content_rect();
    let locked = app.session.prefs().workspace_locked;
    for i in 0..app.ui.dock.floats.len() {
        let Some(f) = app.ui.dock.floats.get(i).cloned() else { continue };
        let groups = dock_model::visible_groups(&app.ui, Slot::Float(i), pro);
        if groups.is_empty() {
            continue;
        }
        let w = if f.iconic { ICONIC_W } else { sane(f.size[0], FLOAT_W, 280.0) };
        let h = if f.iconic { TITLE_H + iconic_height(app, &groups, pro) } else { sane(f.size[1], FLOAT_H, 400.0) };
        let pos = crate::tools_window::sane_pos(f.pos, w, screen);
        let frame = egui::Frame::NONE.fill(t.dock).stroke(Stroke::new(1.0, t.card_border)).shadow(egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: t.shadow,
        });
        let mut act = FloatActions::default();
        egui::Area::new(egui::Id::new(("dock-float", f.id))).order(egui::Order::Middle).current_pos(pos).movable(false).constrain(false).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let (strip, grip) = ui.allocate_exact_size(vec2(w, TITLE_H), Sense::click_and_drag());
                ui.painter().rect_filled(strip, 0.0, t.tab_strip);
                let title = groups.iter().flat_map(|g| app.ui.dock.tabs_of(*g, pro)).map(|p| tl!(p.label())).collect::<Vec<_>>().join(", ");
                grip.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &title));
                let grip = if locked { grip } else { grip.on_hover_cursor(egui::CursorIcon::Grab) };
                if !locked
                    && grip.drag_started_by(egui::PointerButton::Primary)
                    && let Some(o) = ui.input(|i| i.pointer.press_origin())
                {
                    if f.iconic {
                        let icons = groups.iter().flat_map(|g| app.ui.dock.tabs_of(*g, pro)).map(PanelId::icon).collect();
                        dock_drag::begin_icons(app, ui.ctx(), Payload::Float(f.id), o - strip.min, title.clone(), icons);
                    } else {
                        dock_drag::begin(app, ui.ctx(), Payload::Float(f.id), o - strip.min, title.clone(), vec2(w, h));
                    }
                }
                act.iconic |= grip.double_clicked();
                // × closes the window's panels; « collapses to icons (» expands).
                let cell = vec2(TITLE_H, TITLE_H);
                let x_rect = Rect::from_min_size(pos2(strip.left() + 2.0, strip.top()), cell);
                let c_rect = Rect::from_min_size(pos2(strip.right() - TITLE_H - 2.0, strip.top()), cell);
                let chev_label = if f.iconic { tl!("Expand Panels") } else { tl!("Collapse to Icons") };
                let chev = ui.interact(c_rect, egui::Id::new(("dock-float-iconic", f.id)), Sense::click()).on_hover_text(chev_label);
                chev.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, chev_label));
                let shut = ui.interact(x_rect, egui::Id::new(("dock-float-close", f.id)), Sense::click()).on_hover_text(tl!("Close"));
                shut.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tl!("Close")));
                let tint = |r: &egui::Response| if r.hovered() { t.text } else { t.text_faint };
                crate::icons::paint(ui, c_rect, if f.iconic { "chevrons-right" } else { "chevrons-left" }, 10.0, tint(&chev));
                crate::icons::paint(ui, x_rect, "x", 10.0, tint(&shut));
                act.iconic |= chev.clicked();
                act.close = shut.clicked();
                let body_h = if f.iconic { (h - TITLE_H).max(0.0) } else { (h - TITLE_H - GRIP_H).max(0.0) };
                let (area, _) = ui.allocate_exact_size(vec2(w, body_h), Sense::hover());
                if f.iconic {
                    let to_left = pos.x + w / 2.0 > screen.center().x;
                    iconic_list(app, ui, area, &groups, to_left, Some(f.id));
                    return;
                }
                show_stack(app, ui, area.shrink(2.0), &groups, StackOpts { float: Some(f.id), ..Default::default() }, &mut body);
                let (g, gresp) = ui.allocate_exact_size(vec2(w, GRIP_H), Sense::drag());
                let gresp = gresp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
                gresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, tl!("Resize")));
                ui.painter().rect_filled(g, 0.0, t.tab_strip.gamma_multiply(0.6));
                for k in -3..=3 {
                    let x = g.center().x + k as f32 * 3.0;
                    ui.painter().line_segment([pos2(x, g.center().y - 1.5), pos2(x, g.center().y + 1.5)], Stroke::new(1.0, t.text_faint));
                }
                if gresp.dragged() {
                    act.grow.y += gresp.drag_delta().y;
                }
                let edge = Rect::from_min_max(pos2(strip.right() - 3.0, strip.bottom()), pos2(strip.right() + 3.0, g.top()));
                let eresp = ui.interact(edge, egui::Id::new(("dock-float-width", f.id)), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if eresp.dragged() {
                    act.grow.x += eresp.drag_delta().x;
                }
            });
        });
        if act.close {
            for g in &groups {
                dock_model::set_group_visible(&mut app.ui, *g, false);
            }
        }
        if let Some(fm) = app.ui.dock.floats.get_mut(i) {
            if act.iconic {
                fm.iconic = !fm.iconic;
                close_flyout(ctx);
            }
            if act.grow != egui::Vec2::ZERO && act.grow.is_finite() {
                fm.size = [sane(w + act.grow.x, FLOAT_W, w), sane(h + act.grow.y, FLOAT_H, h)];
            }
        }
    }
}

/// Is `g` in a column or window collapsed to icons (where a flyout shows it)?
pub fn in_iconic(app: &PrismApp, g: Group) -> bool {
    match app.ui.dock.slot_of(g) {
        Some((Slot::Main, _)) => app.ui.dock.main_iconic,
        Some((Slot::Column(i), _)) => app.ui.dock.columns.get(i).is_some_and(|c| c.iconic),
        Some((Slot::Float(i), _)) => app.ui.dock.floats.get(i).is_some_and(|f| f.iconic),
        None => false,
    }
}

/// The flyout of a group opened from an icon list, beside its icon. It stays until its icon or
/// » is clicked; with Auto-Collapse Icon Panels a click elsewhere or Escape closes it too. A
/// drag closes it.
pub fn flyout(app: &mut PrismApp, ctx: &egui::Context) {
    let Some(mut fl) = open_flyout(ctx) else { return };
    let pro = Tokens::get(ctx).pro;
    let auto = app.session.prefs().workspace.auto_collapse_icon_panels;
    if dock_drag::current(ctx).is_some()
        || !app.ui.panels.dock
        || !in_iconic(app, fl.group)
        || !dock_model::group_visible(&app.ui, fl.group, pro)
        || (auto && ctx.input(|i| i.key_pressed(egui::Key::Escape)))
    {
        close_flyout(ctx);
        return;
    }
    // Follow the selected tab's icon (the column may have been resized or scrolled).
    let icons = last_icons(ctx);
    let own = icons.iter().find(|(g, p, _)| *g == fl.group && selected(app, *g, *p, pro)).or_else(|| icons.iter().find(|(g, _, _)| *g == fl.group));
    if let Some((_, _, r)) = own {
        fl.anchor = *r;
        ctx.data_mut(|d| d.insert_temp(flyout_id(), fl));
    }
    if !fl.anchor.is_positive() {
        return;
    }
    let t = Tokens::get(ctx);
    let screen = ctx.content_rect();
    let room = (screen.height() - 40.0).max(160.0);
    let [w, default_h] = app.ui.dock.tabs_of(fl.group, pro).into_iter().find_map(PanelId::flyout_size).unwrap_or([FLYOUT_W, FLYOUT_H]);
    let w = w.min(screen.width() - 40.0).max(FLYOUT_W);
    let h = app.ui.dock.heights.get(&fl.group).copied().filter(|h| h.is_finite()).unwrap_or(default_h).clamp(160.0, room);
    let x = if fl.to_left { fl.anchor.left() - w - 3.0 } else { fl.anchor.right() + 3.0 };
    let y = (fl.anchor.top() - GRIP_ROW).min(screen.bottom() - h - GRIP_H - 8.0).max(screen.top());
    let pos = pos2(x, y);
    let frame = egui::Frame::NONE.fill(t.dock).stroke(Stroke::new(1.0, t.card_border)).inner_margin(egui::Margin::same(2)).shadow(egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: t.shadow,
    });
    let mut grow = 0.0;
    let resp = egui::Area::new(flyout_id()).order(egui::Order::Foreground).fixed_pos(pos).constrain(true).show(ctx, |ui| {
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let (area, _) = ui.allocate_exact_size(vec2(w - 4.0, h - 4.0), Sense::hover());
            show_stack(app, ui, area, &[fl.group], StackOpts { flyout: true, ..Default::default() }, &mut body);
            let (g, gresp) = ui.allocate_exact_size(vec2(w - 4.0, GRIP_H), Sense::drag());
            let gresp = gresp.on_hover_cursor(egui::CursorIcon::ResizeVertical);
            gresp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, tl!("Resize")));
            for k in -3..=3 {
                let x = g.center().x + k as f32 * 3.0;
                ui.painter().line_segment([pos2(x, g.center().y - 1.5), pos2(x, g.center().y + 1.5)], Stroke::new(1.0, t.text_faint));
            }
            if gresp.dragged() {
                grow = gresp.drag_delta().y;
            }
        });
    });
    if grow != 0.0 && grow.is_finite() {
        app.ui.dock.heights.insert(fl.group, (h + grow).clamp(160.0, room));
    }
    let shown = resp.response.rect;
    let pressed_outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| !shown.contains(p) && !fl.anchor.contains(p)));
    // Menus and popups opened from the flyout sit outside it but belong to it.
    if auto && pressed_outside && !egui::Popup::is_any_open(ctx) {
        close_flyout(ctx);
    }
}

/// Rects of what agents can drag: groups (with their tab strips), icon rows, floating windows.
fn layout_rects(app: &PrismApp, ctx: &egui::Context) -> Value {
    let r = |r: Rect| json!([r.left(), r.top(), r.width(), r.height()]);
    let groups: Vec<Value> = crate::dock::last_rects(ctx).into_iter().map(|(g, rect)| json!({"group": g, "rect": r(rect)})).collect();
    let strips: Vec<Value> = crate::dock::last_strips(ctx)
        .into_iter()
        .map(|s| {
            let tabs = app.ui.dock.tabs_of(s.group, Tokens::get(ctx).pro);
            let tabs: Vec<Value> = s.tabs.iter().filter_map(|(i, rect)| tabs.get(*i).map(|p| json!({"panel": p, "rect": r(*rect)}))).collect();
            json!({"group": s.group, "tabs": tabs})
        })
        .collect();
    let icons: Vec<Value> = last_icons(ctx).into_iter().map(|(g, p, rect)| json!({"group": g, "panel": p, "rect": r(rect)})).collect();
    json!({"groups": groups, "strips": strips, "icons": icons})
}

/// `ui.dock`: read the dock layout and drive it.
///
/// - `{}`: the layout (`dock`) and last frame's rects (`rects`: groups, tab strips, icon rows)
/// - `{drop: {payload, target}}`: apply a drop (see `dock_model::Payload` / `DropTarget`), e.g.
///   `{"payload": {"tab": {"group": "layers", "panel": "paths"}}, "target": {"float": {"pos": [400, 200]}}}`
/// - `{toggle: <panel>, show?}`: Window › <panel> (`"toolSliders"` included)
/// - `{iconic: {main?: bool, column?: id, float?: id, on: bool}}`: collapse to icons or expand
/// - `{close: <panel>}`: close one tab
pub fn control(app: &mut PrismApp, ctx: &egui::Context, p: &Value) -> Result<Value, String> {
    let pro = Tokens::get(ctx).pro;
    let known = ["drop", "toggle", "show", "iconic", "close"];
    if let Some(k) = p.as_object().and_then(|o| o.keys().find(|k| !known.contains(&k.as_str()))) {
        return Err(format!("unknown field `{k}` (fields: {})", known.join(", ")));
    }
    let mut changed = false;
    if let Some(d) = p.get("drop") {
        let payload: Payload = serde_json::from_value(d.get("payload").cloned().unwrap_or(Value::Null)).map_err(|e| format!("drop.payload: {e}"))?;
        let target: DropTarget = serde_json::from_value(d.get("target").cloned().unwrap_or(Value::Null)).map_err(|e| format!("drop.target: {e}"))?;
        let mut dt = app.ui.dock_tabs;
        changed |= app.ui.dock.apply_drop(payload, target, &mut dt, pro)?;
        app.ui.dock_tabs = dt;
    }
    if let Some(v) = p.get("toggle") {
        let panel = v.as_str().and_then(PanelId::from_key).ok_or("toggle must be a panel name")?;
        let show = match p.get("show") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_bool().ok_or("show must be a boolean")?),
        };
        dock_model::toggle_panel(&mut app.ui, panel, pro, show);
        changed = true;
    }
    if let Some(v) = p.get("close") {
        let panel = v.as_str().and_then(PanelId::from_key).ok_or("close must be a panel name")?;
        let g = app.ui.dock.find_panel(panel, pro).ok_or_else(|| format!("{} is not in a group", panel.key()))?;
        dock_model::close_panel(&mut app.ui, g, panel, pro);
        changed = true;
    }
    if let Some(v) = p.get("iconic") {
        let on = v.get("on").and_then(Value::as_bool).ok_or("iconic.on must be a boolean")?;
        if v.get("main").is_some() {
            app.ui.dock.main_iconic = on;
        } else if let Some(id) = v.get("column").and_then(Value::as_u64) {
            let c = app.ui.dock.columns.iter_mut().find(|c| u64::from(c.id) == id).ok_or_else(|| format!("no dock column {id}"))?;
            c.iconic = on;
        } else if let Some(id) = v.get("float").and_then(Value::as_u64) {
            let f = app.ui.dock.floats.iter_mut().find(|f| u64::from(f.id) == id).ok_or_else(|| format!("no floating window {id}"))?;
            f.iconic = on;
        } else {
            return Err("iconic needs main, column or float".into());
        }
        changed = true;
    }
    Ok(json!({"changed": changed, "dock": app.ui.dock, "dockTabs": app.ui.dock_tabs, "rects": layout_rects(app, ctx)}))
}

#[cfg(test)]
#[path = "dock_float_tests.rs"]
mod tests;
