//! Type › Warp Text: Photoshop's dialog. The canvas follows every change while it is open; OK keeps
//! the result as one history step, Cancel puts the layer back as it was.

use egui::{Stroke, StrokeKind, pos2, vec2};
use serde_json::{Map, Value, json};

use crate::state::DialogKind;
use crate::theme::Tokens;
use crate::{PrismApp, widgets};

const COMMAND: &str = "type.warpText";
pub const WIDTH: f32 = 330.0;
const GROUP_W: f32 = 240.0;
const BUTTON_W: f32 = 76.0;

/// The styles with Photoshop's names.
const STYLES: [(&str, &str); 16] = [
    ("none", "None"),
    ("arc", "Arc"),
    ("arcLower", "Arc Lower"),
    ("arcUpper", "Arc Upper"),
    ("arch", "Arch"),
    ("bulge", "Bulge"),
    ("shellLower", "Shell Lower"),
    ("shellUpper", "Shell Upper"),
    ("flag", "Flag"),
    ("wave", "Wave"),
    ("fish", "Fish"),
    ("rise", "Rise"),
    ("fisheye", "Fisheye"),
    ("inflate", "Inflate"),
    ("squeeze", "Squeeze"),
    ("twist", "Twist"),
];

pub fn owns(f: &Map<String, Value>) -> bool {
    f.contains_key("__warpText")
}

/// The command's parameters that describe the layer's present warp.
fn settings(t: &prism_doc::TextLayer) -> Value {
    match &t.warp {
        Some(w) => json!({
            "style": prism_text::warp::STYLES.iter().find(|(psd, _)| *psd == w.style).map_or("none", |(_, id)| id),
            "orientation": if w.horizontal { "horizontal" } else { "vertical" },
            "bend": w.value,
            "horizontalDistortion": w.horizontal_distortion,
            "verticalDistortion": w.vertical_distortion,
        }),
        None => json!({"style": "none", "orientation": "horizontal", "bend": 0.0, "horizontalDistortion": 0.0, "verticalDistortion": 0.0}),
    }
}

pub fn open(app: &mut PrismApp) -> Result<u64, String> {
    let (layer, session) = crate::type_tool::warp_target(app).ok_or("no type layer selected")?;
    let original = crate::type_tool::target_text(app).map(|t| settings(&t)).ok_or("no type layer selected")?;
    let mut f = original.as_object().cloned().unwrap_or_default();
    // In a typing session the warp joins its history step; otherwise it makes one of its own.
    let own_step = session.is_none();
    let key = session.unwrap_or_else(|| format!("type-warp-{}", app.ui.alloc_id()));
    f.extend([
        ("__command".to_string(), json!(COMMAND)),
        ("__label".to_string(), json!("Warp Text")),
        ("__warpText".to_string(), json!(true)),
        ("__original".to_string(), original.clone()),
        ("__shown".to_string(), original),
        ("__ownStep".to_string(), json!(own_step)),
        ("layer".to_string(), json!(layer)),
        ("coalesce".to_string(), json!(key)),
    ]);
    Ok(app.ui.open_dialog(DialogKind::Command, f))
}

/// The dialog's warp settings alone.
fn chosen(f: &Map<String, Value>) -> Value {
    let keys = ["style", "orientation", "bend", "horizontalDistortion", "verticalDistortion"];
    Value::Object(keys.iter().filter_map(|k| Some(((*k).to_string(), f.get(*k)?.clone()))).collect())
}

fn run(app: &mut PrismApp, f: &Map<String, Value>, mut p: Value) -> Result<Value, String> {
    p["layer"] = f.get("layer").cloned().unwrap_or(Value::Null);
    p["coalesce"] = f.get("coalesce").cloned().unwrap_or(Value::Null);
    app.run(COMMAND, p)
}

/// Shows the dialog's settings on the canvas.
fn preview(app: &mut PrismApp, f: &mut Map<String, Value>) {
    let now = chosen(f);
    if f.get("__shown") == Some(&now) {
        return;
    }
    if run(app, f, now.clone()).is_ok() {
        f.insert("__touched".into(), json!(true));
    }
    f.insert("__shown".into(), now);
}

/// The dialog body with its OK / Cancel column: `Some(true)` for OK, `Some(false)` for Cancel.
pub fn body(app: &mut PrismApp, ui: &mut egui::Ui, f: &mut Map<String, Value>) -> Option<bool> {
    let mut outcome = None;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(GROUP_W);
            group(ui, f);
        });
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.set_width(BUTTON_W);
            ui.spacing_mut().item_spacing.y = 8.0;
            if widgets::primary_button(ui, tl!("OK"), BUTTON_W).clicked() {
                outcome = Some(true);
            }
            if widgets::secondary_button(ui, tl!("Cancel"), BUTTON_W).clicked() {
                outcome = Some(false);
            }
        });
    });
    preview(app, f);
    outcome
}

/// A word of this dialog (the styles' names mean shapes here) in the UI language.
fn warp_word(s: &'static str) -> &'static str {
    crate::i18n::tr_ctx(crate::i18n::current(), "warp", s)
}

/// The framed options, with the style list set into the frame's top edge.
fn group(ui: &mut egui::Ui, f: &mut Map<String, Value>) {
    let t = Tokens::get(ui.ctx());
    let top = ui.cursor().top() + 12.0;
    let left = ui.cursor().left();
    // The frame first, so the style row covers its edge.
    let frame = ui.painter().add(egui::Shape::Noop);
    let mask = ui.painter().add(egui::Shape::Noop);
    ui.spacing_mut().item_spacing.y = 6.0;
    let mut style = f.get("style").and_then(Value::as_str).unwrap_or("none").to_string();
    let heading = ui
        .horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(tl!("Style:"));
            let options: Vec<(String, &str)> = STYLES.iter().map(|(id, name)| ((*id).to_string(), warp_word(name))).collect();
            let was = style.clone();
            if widgets::dropdown(ui, "warp-style", &mut style, &options, 116.0) {
                // Photoshop starts a new warp bent by half.
                if was == "none" {
                    f.insert("bend".into(), json!(50.0));
                }
                f.insert("style".into(), json!(style));
            }
        })
        .response
        .rect;
    let on = style != "none";
    ui.add_enabled_ui(on, |ui| {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(44.0);
            for (key, name) in [("horizontal", tl!("Horizontal")), ("vertical", tl!("Vertical"))] {
                let picked = f.get("orientation").and_then(Value::as_str).unwrap_or("horizontal") == key;
                if crate::adjust_ps_ui::radio(ui, picked, name) {
                    f.insert("orientation".into(), json!(key));
                }
                ui.add_space(24.0);
            }
        });
        ui.add_space(8.0);
        for (key, name) in
            [("bend", warp_word("Bend:")), ("horizontalDistortion", tl!("Horizontal Distortion:")), ("verticalDistortion", tl!("Vertical Distortion:"))]
        {
            slider_row(ui, f, key, name, on);
        }
    });
    let bottom = ui.min_rect().bottom() + 6.0;
    ui.add_space(8.0);
    let rect = egui::Rect::from_min_max(pos2(left, top), pos2(left + GROUP_W, bottom));
    ui.painter().set(frame, egui::Shape::Rect(egui::epaint::RectShape::stroke(rect, t.radius_sm, Stroke::new(1.0, t.field_border), StrokeKind::Inside)));
    let gap = egui::Rect::from_min_max(pos2(left + 8.0, top - 1.0), pos2(heading.right() + 4.0, top + 2.0));
    ui.painter().set(mask, egui::Shape::rect_filled(gap, 0.0, ui.visuals().window_fill()));
}

/// One percentage: its label and number, then the slider under them. Off, both are blank, as in
/// Photoshop.
fn slider_row(ui: &mut egui::Ui, f: &mut Map<String, Value>, key: &str, name: &str, on: bool) {
    let t = Tokens::get(ui.ctx());
    let inner = GROUP_W - 28.0;
    let mut v = f.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-100.0, 100.0) as f32;
    let before = v;
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(vec2(inner, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(inner);
            ui.label(egui::RichText::new(name).color(if on { t.text } else { t.text_faint }));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new("%").color(if on { t.text_dim } else { t.text_faint }));
                if on {
                    widgets::value_field(ui, &mut v, -100.0..=100.0, "", 52.0);
                } else {
                    let (r, _) = ui.allocate_exact_size(vec2(52.0, 24.0), egui::Sense::hover());
                    ui.painter().rect_stroke(r, t.radius_sm, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
                }
            });
        });
    });
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        if on {
            ui.scope(|ui| {
                ui.set_width(inner);
                widgets::slider(ui, &mut v, -100.0..=100.0, None);
            });
        } else {
            let (r, _) = ui.allocate_exact_size(vec2(inner, 16.0), egui::Sense::hover());
            ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(2.0, t.field_border));
        }
    });
    let v = v.round();
    if v != before {
        f.insert(key.into(), json!(v));
    }
}

/// OK: the settings as they stand (automation can set them without the dialog being drawn).
pub fn confirm(app: &mut PrismApp, f: &Map<String, Value>) -> Result<Value, String> {
    let now = chosen(f);
    if f.get("__original") == Some(&now) && !f.contains_key("__touched") {
        return Ok(json!({"changed": false}));
    }
    run(app, f, now)
}

/// Cancel: the layer as it was when the dialog opened.
pub fn cancel(app: &mut PrismApp, f: &Map<String, Value>) {
    if !f.contains_key("__touched") {
        return;
    }
    let key = f.get("coalesce").and_then(Value::as_str);
    let ours = app.session.active().is_some_and(|s| key.is_some() && s.coalesce.as_deref() == key);
    if ours && f.get("__ownStep").and_then(Value::as_bool) == Some(true) {
        let _ = app.run("edit.undo", json!({}));
    } else if let Some(original) = f.get("__original") {
        let _ = run(app, f, original.clone());
    }
}

#[cfg(test)]
#[path = "type_warp_ui_tests.rs"]
mod tests;
