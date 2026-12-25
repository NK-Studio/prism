//! Window › Brush Settings (F5) and Window › Brushes: Photoshop's brush panels, two tabs of one
//! dock group (`Group::Brush`) that docks, floats and collapses to icons like any other.
//!
//! Brush Settings: the section list with enable boxes on the left (clicking a name shows and turns
//! on that section), the selected section's controls on the right (see [`crate::brush_sections`]),
//! and a live stroke preview strip below, rendered with the real brush engine and cached on the
//! settings (it re-renders only when they change). A narrow panel stacks the list above the
//! controls. Brushes: the presets in collapsible groups with tip thumbnails and stroke previews, a
//! size slider and a search field.
//!
//! The panel never writes the session brush itself: each frame's edits become one
//! `tools.setBrush` call carrying only the changed fields (Rule 1), so the journal, the control
//! channel and the MCP server see exactly what the panel did and can do the same. A drag's calls
//! share a `coalesce` key, so a whole gesture is one journal entry ([`commit_gesture`]).
//!
//! The lock beside a section name keeps that section's settings when another preset is picked
//! (`locks` in the brush, applied by the engine). The Brushes tab lives in [`crate::brushes_tab`].

use egui::{Color32, CornerRadius, RichText, Sense, Stroke, vec2};
use prism_engine::BrushSettings;
use prism_engine::paint;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::brush_picker::named;
use crate::brush_preview;
use crate::dock_model::{self, PanelId};
use crate::theme::{self, Tokens};
use crate::{PrismApp, icons, widgets};

pub use crate::brush_preview::{preview_pixels, preview_sig};
pub use crate::brush_sections::section_body;
pub use prism_engine::brush_cmds::brush_patch;

/// Sections in Photoshop's order. The bool says whether the section has an enable box.
pub const SECTIONS: [(&str, bool); 13] = [
    ("Brush Tip Shape", false),
    ("Shape Dynamics", true),
    ("Scattering", true),
    ("Texture", true),
    ("Dual Brush", true),
    ("Color Dynamics", true),
    ("Transfer", true),
    ("Brush Pose", true),
    ("Noise", true),
    ("Wet Edges", true),
    ("Build-up", true),
    ("Smoothing", true),
    ("Protect Texture", true),
];

/// From this width Brush Settings shows the section list beside the section's controls.
const SIDE_BY_SIDE_W: f32 = 420.0;
/// The section list's width beside the controls, and a section row's height.
const LIST_W: f32 = 150.0;
const ROW_H: f32 = 23.0;
/// Height of the stroke preview strip, and of the strip with the gap and rule above it.
const STRIP_H: f32 = 76.0;
const FOOTER_H: f32 = STRIP_H + 16.0;

/// How the Brushes tab lists presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrushesView {
    /// Rows: tip, size, stroke preview, name.
    #[default]
    List,
    /// Tip thumbnails with their sizes.
    Grid,
}

/// A rename in progress in the Brushes tab (a preset, or a group when `group` is set).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Renaming {
    pub group: bool,
    /// The preset (or group) being renamed.
    pub name: String,
    /// The text typed so far.
    pub text: String,
}

/// Brushes panel view state (serde, so the control channel can read and drive it).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BrushesPanelState {
    /// Names of collapsed groups.
    pub collapsed: Vec<String>,
    /// Case-insensitive name filter.
    pub filter: String,
    pub view: BrushesView,
    pub renaming: Option<Renaming>,
}

/// The enable flag behind section `i` (None for Brush Tip Shape).
pub fn section_flag(b: &mut BrushSettings, i: usize) -> Option<&mut bool> {
    Some(match i {
        1 => &mut b.shape_dynamics.enabled,
        2 => &mut b.scattering.enabled,
        3 => &mut b.texture.enabled,
        4 => &mut b.dual_brush.enabled,
        5 => &mut b.color_dynamics.enabled,
        6 => &mut b.transfer.enabled,
        7 => &mut b.pose.enabled,
        8 => &mut b.noise,
        9 => &mut b.wet_edges,
        10 => &mut b.build_up,
        11 => &mut b.smoothing.enabled,
        12 => &mut b.protect_texture,
        _ => return None,
    })
}

/// The lock behind section `i` (every section but Brush Tip Shape has one, as in Photoshop).
pub fn section_lock(b: &mut BrushSettings, i: usize) -> Option<&mut bool> {
    let l = &mut b.locks;
    Some(match i {
        1 => &mut l.shape_dynamics,
        2 => &mut l.scattering,
        3 => &mut l.texture,
        4 => &mut l.dual_brush,
        5 => &mut l.color_dynamics,
        6 => &mut l.transfer,
        7 => &mut l.pose,
        8 => &mut l.noise,
        9 => &mut l.wet_edges,
        10 => &mut l.build_up,
        11 => &mut l.smoothing,
        12 => &mut l.protect_texture,
        _ => return None,
    })
}

/// Send the panel's edits (`before` → `after`) through `tools.setBrush`.
pub fn commit(app: &mut PrismApp, before: &BrushSettings, after: &BrushSettings) {
    send(app, before, after, None);
}

fn send(app: &mut PrismApp, before: &BrushSettings, after: &BrushSettings, key: Option<String>) -> bool {
    if before == after {
        return false;
    }
    let patch = brush_patch(before, after);
    if patch.as_object().is_some_and(Map::is_empty) {
        return false;
    }
    let mut p = json!({ "brush": patch });
    if let Some(k) = key {
        p["coalesce"] = json!(k);
    }
    if let Err(e) = app.run("tools.setBrush", p) {
        app.ui.status = e;
    }
    true
}

const GESTURE: &str = "brush-set-gesture";

/// The current brush-edit gesture number. A pointer press starts a new gesture (once per frame);
/// [`commit_gesture`] ends one after an edit made with the pointer up (a click, a typed value).
fn gesture(ctx: &egui::Context) -> u64 {
    let frame = ctx.cumulative_pass_nr();
    let pressed = ctx.input(|i| i.pointer.any_pressed());
    ctx.data_mut(|d| {
        let g = d.get_temp_mut_or_default::<(u64, u64)>(egui::Id::new(GESTURE));
        if pressed && g.1 != frame {
            g.0 += 1;
            g.1 = frame;
        }
        g.0
    })
}

/// [`commit`] as part of a gesture: every call of one drag carries the same `coalesce` key, so
/// the engine journals the drag as a single `tools.setBrush` (Rule 1: one command per gesture).
/// Call it every frame (it tracks presses even when nothing changed).
pub fn commit_gesture(app: &mut PrismApp, ctx: &egui::Context, before: &BrushSettings, after: &BrushSettings) {
    let g = gesture(ctx);
    if send(app, before, after, Some(format!("brush-ui:{g}"))) && !ctx.input(|i| i.pointer.any_down()) {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<(u64, u64)>(egui::Id::new(GESTURE)).0 += 1);
    }
}

/// Group label for presets saved without a group.
pub const UNGROUPED: &str = "My Brushes";

/// Preset indices in panel order: groups in order of first appearance. Imported Clip Studio
/// sub-tools that are not brushes (fill, selection, text…) belong to the Clip Studio workspace and
/// are left out of the brush library.
pub fn grouped_presets(presets: &[paint::BrushPreset]) -> Vec<(String, Vec<usize>)> {
    let mut out: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, p) in presets.iter().enumerate() {
        if p.sut.as_ref().is_some_and(|m| !m.kind().is_brush()) {
            continue;
        }
        let g = if p.group.is_empty() { UNGROUPED } else { p.group.as_str() };
        match out.iter_mut().find(|(n, _)| n == g) {
            Some((_, v)) => v.push(i),
            None => out.push((g.to_string(), vec![i])),
        }
    }
    out
}

/// Does the current brush match `preset` (everything but colour, size and the tool state that
/// picking a preset keeps: smoothing and the section locks)? Cheap fields first: the full
/// comparison clones the preset and its tip.
pub fn is_current(preset: &BrushSettings, brush: &BrushSettings) -> bool {
    preset.hardness == brush.hardness
        && preset.spacing == brush.spacing
        && preset.tip == brush.tip
        && BrushSettings {
            color: brush.color,
            size: brush.size,
            background: brush.background,
            smoothing: brush.smoothing.clone(),
            locks: brush.locks.clone(),
            ..preset.clone()
        } == *brush
}

/// The index of the preset the current brush was picked from: the session's selected preset
/// (`ToolState::brush_preset`) while it is still listed, else the first preset whose settings
/// match. Presets that differ only in size or colour (CLIP STUDIO's 茂み1–3 bushes) all pass
/// [`is_current`], so the picked name decides which single one is highlighted.
pub fn current_index(presets: &[paint::BrushPreset], picked: Option<&str>, brush: &BrushSettings) -> Option<usize> {
    if let Some(found) = picked.and_then(|name| paint::presets::find(presets, name))
        && let Some(i) = presets.iter().position(|p| std::ptr::eq(p, found))
    {
        return Some(i);
    }
    presets.iter().position(|p| is_current(&p.brush, brush))
}

/// A fresh "Brush N" name.
pub(crate) fn new_preset_name(presets: &[paint::BrushPreset]) -> String {
    (1..).map(|n| format!("Brush {n}")).find(|n| !presets.iter().any(|p| &p.name == n)).unwrap_or_else(|| "Brush".into())
}

pub(crate) fn run_or_status(app: &mut PrismApp, id: &str, p: Value) {
    if let Err(e) = app.run(id, p) {
        app.ui.status = e;
    }
}

pub(crate) fn full_uv() -> egui::Rect {
    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0))
}

/// The section list: enable boxes, names, locks, the selection. Clicking a name shows the section
/// and turns it on (Photoshop); clicking a box only toggles it; the lock on the right keeps the
/// section when another preset is picked.
fn section_list(app: &mut PrismApp, ui: &mut egui::Ui, b: &mut BrushSettings, width: f32) {
    let t = Tokens::get(ui.ctx());
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 1.0;
        for (i, (name, has_box)) in SECTIONS.iter().enumerate() {
            let sel = app.ui.brush_section == i;
            let (r, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
            // Named for accessibility and for tests and agents that look sections up by name.
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, sel, tl!(*name)));
            if sel {
                ui.painter().rect_filled(r, t.radius_sm, t.accent_soft);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, t.radius_sm, t.hover);
            }
            let mut x = r.left() + 6.0;
            if *has_box && let Some(flag) = section_flag(b, i) {
                let br = egui::Rect::from_center_size(egui::pos2(x + 6.0, r.center().y), vec2(13.0, 13.0));
                let box_resp = ui.interact(br, ui.id().with(("brush-sec-box", i)), Sense::click());
                let checked = *flag;
                box_resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, checked, crate::i18n::fmt(tl!("Enable {name}"), &[("name", tl!(*name))]))
                });
                if *flag {
                    ui.painter().rect_filled(br, 2.0, t.accent);
                    let (a, m, c) = (br.left_center() + vec2(3.0, 0.5), br.center_bottom() + vec2(-1.0, -3.5), br.right_top() + vec2(-3.0, 3.5));
                    ui.painter().line_segment([a, m], Stroke::new(1.6, Color32::WHITE));
                    ui.painter().line_segment([m, c], Stroke::new(1.6, Color32::WHITE));
                } else {
                    ui.painter().rect_stroke(br, 2.0, Stroke::new(1.2, t.text_faint), egui::StrokeKind::Inside);
                }
                let on_lock = resp.interact_pointer_pos().is_some_and(|p| p.x > r.right() - 22.0);
                if box_resp.clicked() {
                    *flag = !*flag;
                } else if resp.clicked() && !on_lock {
                    *flag = true;
                }
                x += 20.0;
            } else if i > 0 {
                x += 20.0;
            }
            let color = if sel { t.text } else { t.text_dim };
            let font = if i == 0 { theme::semibold(12.0) } else { theme::medium(12.0) };
            let mut job = egui::text::LayoutJob::simple_singleline(tl!(name).to_string(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width((r.right() - 22.0 - x).max(0.0));
            let galley = ui.painter().layout_job(job);
            let elided = galley.elided;
            ui.painter().galley(egui::pos2(x, r.center().y - galley.size().y / 2.0), galley, color);
            let resp = if elided { resp.on_hover_text(tl!(name)) } else { resp };
            let mut lock_clicked = false;
            if let Some(lock) = section_lock(b, i) {
                let lr = egui::Rect::from_center_size(egui::pos2(r.right() - 11.0, r.center().y), vec2(18.0, 18.0));
                let lresp = ui.interact(lr, ui.id().with(("brush-sec-lock", i)), Sense::click());
                // Like Photoshop: the lock shows only when set or hovered.
                if *lock || resp.hovered() || lresp.hovered() {
                    let tint = if *lock { t.text } else { t.text_faint };
                    icons::paint(ui, lr, if *lock { "lock" } else { "lock-open" }, 12.0, tint);
                }
                let tip =
                    if *lock { tl!("Unlock: picking a preset replaces these settings") } else { tl!("Lock: keep these settings when picking another preset") };
                if lresp.on_hover_text(tip).clicked() {
                    *lock = !*lock;
                    lock_clicked = true;
                }
            }
            if resp.clicked() && !lock_clicked {
                app.ui.brush_section = i;
            }
            if i == 0 {
                ui.add_space(4.0);
            }
        }
    });
}

/// The selected section's heading and controls, `width` wide and scrolling within `height`.
fn section_controls(app: &PrismApp, ui: &mut egui::Ui, b: &mut BrushSettings, section: usize, width: f32, height: f32) {
    let t = Tokens::get(ui.ctx());
    ui.set_width(width);
    let name = SECTIONS.get(section).map_or("Brush Tip Shape", |entry| entry.0);
    ui.label(RichText::new(tl!(name)).font(theme::semibold(12.5)).color(t.text));
    ui.add_space(6.0);
    let on = section_flag(b, section).is_none_or(|f| *f);
    egui::ScrollArea::vertical().id_salt(("brush-section", section)).max_height((height - 26.0).max(80.0)).auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width((width - 14.0).max(120.0));
        // A section that's off shows its options greyed out (Photoshop).
        ui.add_enabled_ui(on, |ui| section_body(ui, b, section, &app.session.tools.presets));
    });
}

/// The Brush Settings panel's body.
pub fn settings_body(app: &mut PrismApp, ui: &mut egui::Ui) {
    if crate::sut_panel::active(app).is_some() {
        crate::sut_panel::show(app, ui);
        return;
    }
    let t = Tokens::get(ui.ctx());
    let before = app.session.tools.brush.clone();
    let mut b = before.clone();
    let section = app.ui.brush_section.min(SECTIONS.len() - 1);
    ui.spacing_mut().item_spacing.y = 4.0;
    let width = ui.available_width().max(160.0);
    let height = (ui.available_height() - FOOTER_H).max(260.0);
    if width >= SIDE_BY_SIDE_W {
        ui.horizontal_top(|ui| {
            ui.allocate_ui(vec2(LIST_W, height), |ui| {
                egui::ScrollArea::vertical().id_salt("brush-sections").max_height(height).show(ui, |ui| section_list(app, ui, &mut b, LIST_W));
            });
            widgets::vline(ui, height);
            let rest = width - LIST_W - 2.0 * ui.spacing().item_spacing.x - 1.0;
            ui.vertical(|ui| section_controls(app, ui, &mut b, section, rest, height));
        });
    } else {
        let list = (SECTIONS.len() as f32 * (ROW_H + 1.0) + 4.0).min(height * 0.45);
        egui::ScrollArea::vertical()
            .id_salt("brush-sections")
            .max_height(list)
            .auto_shrink([false, true])
            .show(ui, |ui| section_list(app, ui, &mut b, (ui.available_width() - 8.0).max(120.0)));
        widgets::hairline(ui);
        section_controls(app, ui, &mut b, section, width, height - list);
    }
    ui.add_space(4.0);
    widgets::hairline(ui);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let strip = vec2((width - 24.0 - ui.spacing().item_spacing.x).floor().max(60.0), STRIP_H);
        let (r, _) = ui.allocate_exact_size(strip, Sense::hover());
        ui.painter().rect_filled(r, t.radius_sm, t.field);
        let tex = brush_preview::stroke_texture(ui.ctx(), "settings-strip", &b, strip.x as u32, strip.y as u32, t.text);
        ui.painter().image(tex.id(), r, full_uv(), Color32::WHITE);
        ui.vertical(|ui| {
            let create = icons::button(ui, "square-plus", 24.0, false, tl!("Create new brush from these settings"));
            if named(create, "Create new brush from these settings").clicked() {
                let name = new_preset_name(&app.session.tools.presets);
                run_or_status(app, "brush.presets.save", json!({ "name": name, "brush": serde_json::to_value(&b).unwrap_or(Value::Null) }));
            }
            if icons::button(ui, "undo-2", 24.0, false, tl!("Reset the brush to the defaults")).clicked() {
                b = BrushSettings { color: b.color, background: b.background, smoothing: b.smoothing.clone(), locks: b.locks.clone(), ..Default::default() };
            }
        });
    });
    commit_gesture(app, ui.ctx(), &before, &b);
}

/// Whether the shell draws the Photoshop (compact) layout, which decides a group's default tabs.
fn compact(app: &PrismApp) -> bool {
    crate::prefs_ui::layout(app) == crate::theme::Layout::Compact
}

/// Is the brush panel `panel` on screen: the selected tab of a shown, expanded group, or of the
/// open flyout of its icon column?
pub fn showing(app: &PrismApp, ctx: &egui::Context, panel: PanelId) -> bool {
    let pro = compact(app);
    let Some(g) = app.ui.dock.find_panel(panel, pro) else { return false };
    if !app.ui.panels.dock {
        return false;
    }
    if !crate::dock_float::in_iconic(app, g) {
        return dock_model::panel_showing(&app.ui, panel, pro);
    }
    let tabs = app.ui.dock.tabs_of(g, pro);
    crate::dock_float::open_flyout(ctx).is_some_and(|f| f.group == g)
        && dock_model::group_visible(&app.ui, g, pro)
        && app.ui.dock.active_panel(g, &tabs, &app.ui.dock_tabs, pro) == Some(panel)
}

/// Show the brush panel `panel` after something put brushes into it (an import). Its icon
/// column's flyout opens on the next frame (see [`crate::PrismApp`]'s `reveal_flyout`).
pub fn reveal(app: &mut PrismApp, panel: PanelId) {
    let pro = compact(app);
    app.ui.panels.dock = true;
    dock_model::toggle_panel(&mut app.ui, panel, pro, Some(true));
    app.reveal_flyout = Some(panel);
    if app.ui.view.hides_chrome() {
        app.full_screen_brush = Some(panel);
    }
}

/// Full Screen Mode draws no dock, so there F5 and Window › Brush Settings / Brushes open this
/// window over the canvas instead. It is temporary: the saved layout stays as it is, and leaving
/// the mode closes it.
pub fn full_screen_window(app: &mut PrismApp, ctx: &egui::Context) {
    if !app.ui.view.hides_chrome() {
        app.full_screen_brush = None;
    }
    let Some(mut panel) = app.full_screen_brush else { return };
    let t = Tokens::get(ctx);
    let frame = egui::Frame::NONE
        .fill(t.card)
        .stroke(Stroke::new(1.0, t.card_border))
        .corner_radius(CornerRadius::same(t.radius_lg as u8))
        .shadow(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: t.shadow })
        .inner_margin(egui::Margin::same(10));
    let screen = ctx.content_rect();
    let [w, h] = PanelId::BrushSettings.flyout_size().unwrap_or([480.0, 600.0]);
    let (w, h) = (w.min(screen.width() - 40.0).max(240.0), h.min(screen.height() - 100.0).max(200.0));
    let canvas = app.last_canvas_rect;
    let mut open = true;
    egui::Window::new(tl!("Brush Settings"))
        .id(egui::Id::new("brush-full-screen"))
        .title_bar(false)
        .resizable(false)
        .frame(frame)
        .default_pos(egui::pos2((canvas.right() - w - 30.0).max(canvas.left() + 8.0), canvas.top() + 24.0))
        .show(ctx, |ui| {
            ui.set_width(w);
            ui.horizontal(|ui| {
                for (p, name) in [(PanelId::BrushSettings, tl!("Brush Settings")), (PanelId::Brushes, tl!("Brushes"))] {
                    if widgets::pill_tab(ui, name, panel == p).clicked() {
                        panel = p;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::button(ui, "x", 20.0, false, tl!("Close")).clicked() {
                        open = false;
                    }
                });
            });
            ui.add_space(6.0);
            widgets::hairline(ui);
            ui.add_space(6.0);
            // `allocate_ui` gives the body its full height; a window that sizes itself to its
            // content would otherwise stop at egui's default.
            ui.allocate_ui(vec2(w, h), |ui| {
                egui::ScrollArea::vertical().id_salt(("brush-full-screen", panel.key())).max_height(h).auto_shrink([false, false]).show(ui, |ui| {
                    if panel == PanelId::Brushes {
                        crate::brushes_tab::show(app, ui);
                    } else {
                        settings_body(app, ui);
                    }
                });
            });
        });
    app.full_screen_brush = open.then_some(panel);
}

/// `ui.set {brushTab}`: select Brush Settings (0) or Brushes (1) in whichever group holds it,
/// without showing or hiding anything.
pub fn select_tab(app: &mut PrismApp, tab: usize) {
    let pro = compact(app);
    let tab = tab.min(1);
    let panel = if tab == 0 { PanelId::BrushSettings } else { PanelId::Brushes };
    if app.full_screen_brush.is_some() {
        app.full_screen_brush = Some(panel);
    }
    match app.ui.dock.find_panel(panel, pro) {
        Some(g) => {
            let mut dt = app.ui.dock_tabs;
            app.ui.dock.set_active(g, panel, &mut dt, pro);
            app.ui.dock_tabs = dt;
        }
        // Closed: its home group comes back on it.
        None => app.ui.dock_tabs.brush = tab,
    }
}

#[cfg(test)]
#[path = "brush_panel_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "brush_dock_tests.rs"]
mod dock_tests;
