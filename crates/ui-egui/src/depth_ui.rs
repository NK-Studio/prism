//! Image › Mode › 8 / 16 Bits/Channel on a 32-bit document, as Photoshop asks it: "merge the
//! layers?" first when there is more than one, then the HDR Toning window with its four methods.
//! Both are ordinary dialogs in the UI state, so `ui.dialog.set` / `ui.dialog.confirm` drive them.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use serde_json::{Map, Value, json};

use crate::PrismApp;
use crate::adjust_ps_more::{classic_row, hdr_toning_groups};
use crate::adjust_ps_ui::{BUTTON_W, label, preview_checkbox};
use crate::state::DialogKind;
use crate::widgets;

/// Which of the two dialogs this is: `"merge"` or `"toning"`.
const MARK: &str = "__depth";
const METHODS: [(&str, &str); 4] = [
    ("exposureGamma", "Exposure and Gamma"),
    ("highlightCompression", "Highlight Compression"),
    ("equalizeHistogram", "Equalize Histogram"),
    ("localAdaptation", "Local Adaptation"),
];
const OPTIONS_W: f32 = 320.0;
const GAP: f32 = 14.0;

const PROMPT_W: f32 = 380.0;

/// The width of the dialog's contents.
pub fn width(f: &Map<String, Value>) -> f32 {
    if f.get(MARK).and_then(Value::as_str) == Some("merge") { PROMPT_W } else { OPTIONS_W + GAP + BUTTON_W }
}

pub fn owns(f: &Map<String, Value>) -> bool {
    f.contains_key(MARK)
}

/// Opens the question (or the HDR Toning window) `command` needs on the active document. `None`
/// when it can run as it is.
pub fn open(app: &mut PrismApp, command: &str) -> Option<u64> {
    if !matches!(command, "image.mode.bits8" | "image.mode.bits16") {
        return None;
    }
    let st = app.session.active()?;
    if !prism_engine::depth_cmds::is_linear(&st.doc) {
        return None;
    }
    let flat = matches!(st.doc.layers.as_slice(), [l] if matches!(l.content, prism_doc::LayerContent::Raster(_)));
    Some(if flat { open_toning(app, command) } else { open_merge(app, command) })
}

fn open_merge(app: &mut PrismApp, command: &str) -> u64 {
    let mut f = Map::new();
    f.insert(MARK.into(), json!("merge"));
    f.insert("__command".into(), json!(command));
    f.insert("__label".into(), json!("Merge Layers"));
    f.insert("merge".into(), json!(true));
    app.ui.open_dialog(DialogKind::Command, f)
}

/// Photoshop's HDR Toning defaults (Local Adaptation).
fn defaults() -> Value {
    json!({"method": "localAdaptation", "merge": true, "exposure": 0.0, "gamma": 1.0, "radius": 23.0, "strength": 0.52, "smoothEdges": false,
        "detail": 30.0, "shadow": 0.0, "highlight": 0.0, "vibrance": 0.0, "saturation": 20.0, "curve": [[0, 0], [255, 255]]})
}

fn open_toning(app: &mut PrismApp, command: &str) -> u64 {
    let mut f = Map::new();
    f.insert(MARK.into(), json!("toning"));
    f.insert("__command".into(), json!(command));
    f.insert("__label".into(), json!("HDR Toning"));
    // The canvas previews the conversion on a proxy (`canvas::ensure_filter_preview`).
    f.insert("__filter".into(), json!(true));
    f.insert("__preview".into(), json!(true));
    if let Value::Object(d) = defaults() {
        f.extend(d);
    }
    app.ui.open_dialog(DialogKind::Command, f)
}

/// The dialog body with its own buttons. `Some(true)` for OK, `Some(false)` for Cancel.
pub fn body(app: &mut PrismApp, ui: &mut egui::Ui, f: &mut Map<String, Value>) -> Option<bool> {
    if f.get(MARK).and_then(Value::as_str) == Some("merge") { merge_body(ui, f) } else { toning_body(app, ui, f) }
}

fn merge_body(ui: &mut egui::Ui, f: &mut Map<String, Value>) -> Option<bool> {
    let mut outcome = None;
    ui.set_width(PROMPT_W);
    ui.add(egui::Label::new(tl!("Changing to fewer bits can change how blend modes and layers look. Merge the layers first?")).wrap());
    ui.add_space(14.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if widgets::primary_button(ui, tl!("Merge"), 96.0).clicked() {
            f.insert("merge".into(), json!(true));
            outcome = Some(true);
        }
        if widgets::secondary_button(ui, tl!("Don't Merge"), 112.0).clicked() {
            f.insert("merge".into(), json!(false));
            outcome = Some(true);
        }
        if widgets::secondary_button(ui, tl!("Cancel"), 84.0).clicked() {
            outcome = Some(false);
        }
    });
    outcome
}

fn toning_body(app: &mut PrismApp, ui: &mut egui::Ui, f: &mut Map<String, Value>) -> Option<bool> {
    let mut outcome = None;
    let mut values = crate::filter_dialog::params_of(f);
    let alt = ui.input(|i| i.modifiers.alt);
    ui.set_width(OPTIONS_W + GAP + BUTTON_W);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(OPTIONS_W);
            options(app, ui, &mut values);
        });
        ui.add_space(GAP);
        ui.vertical(|ui| {
            ui.set_width(BUTTON_W);
            ui.spacing_mut().item_spacing.y = 8.0;
            if widgets::primary_button(ui, tl!("OK"), BUTTON_W).clicked() {
                outcome = Some(true);
            }
            if widgets::secondary_button(ui, if alt { tl!("Reset") } else { tl!("Cancel") }, BUTTON_W).clicked() {
                if alt {
                    values = defaults();
                } else {
                    outcome = Some(false);
                }
            }
            ui.add_space(4.0);
            preview_checkbox(ui, f, false);
        });
    });
    if let Value::Object(v) = values {
        f.retain(|k, _| k.starts_with("__"));
        f.extend(v);
    }
    outcome
}

/// Preset, Method and the chosen method's settings.
fn options(app: &mut PrismApp, ui: &mut egui::Ui, values: &mut Value) {
    ui.horizontal(|ui| {
        ui.label(label("Preset:"));
        // The method is part of a preset's choice, not of whether the settings are the default ones.
        let mut plain = defaults();
        plain["method"] = values["method"].clone();
        let mut preset = usize::from(*values != plain);
        widgets::dropdown(ui, "depth-preset", &mut preset, &[(0usize, tl!("Default")), (1, tl!("Custom"))], 160.0);
        if preset == 0 && *values != plain {
            *values = plain;
        }
    });
    ui.horizontal(|ui| {
        ui.label(format!("{}:", label("Method")));
        let current = values.get("method").and_then(Value::as_str).unwrap_or("localAdaptation");
        let mut m = METHODS.iter().position(|(k, _)| *k == current).unwrap_or(3);
        let choices: Vec<(usize, &str)> = METHODS.iter().enumerate().map(|(i, (_, name))| (i, label(name))).collect();
        widgets::dropdown(ui, "depth-method", &mut m, &choices, 200.0);
        if let Some((key, _)) = METHODS.get(m) {
            values["method"] = json!(key);
        }
    });
    ui.add_space(6.0);
    match values.get("method").and_then(Value::as_str).unwrap_or_default() {
        "exposureGamma" => {
            for (key, text, default, lo, hi) in [("exposure", "Exposure:", 0.0, -5.0, 5.0), ("gamma", "Gamma:", 1.0, 0.1, 2.0)] {
                let mut x = values.get(key).and_then(Value::as_f64).map_or(default, |v| v as f32).clamp(lo, hi);
                if classic_row(ui, label(text), &mut x, lo..=hi, 0.01, "") {
                    values[key] = json!(x);
                }
            }
        }
        "localAdaptation" => {
            hdr_toning_groups(app, ui, values);
        }
        _ => {}
    }
}

/// The merge question's answer, or the conversion itself.
pub fn confirm(app: &mut PrismApp, f: &Map<String, Value>) -> Result<Value, String> {
    let command = f.get("__command").and_then(Value::as_str).ok_or("dialog has no command")?.to_string();
    if f.get(MARK).and_then(Value::as_str) == Some("merge") {
        return if f.get("merge").and_then(Value::as_bool) == Some(false) {
            app.run(&command, json!({"method": "exposureGamma", "merge": false}))
        } else {
            Ok(json!({"dialog": open_toning(app, &command)}))
        };
    }
    app.filter_preview = None;
    app.run(&command, crate::filter_dialog::params_of(f))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use prism_color::SampleType;

    fn app(layers: usize) -> PrismApp {
        let mut s = prism_engine::Session::new();
        s.execute("file.new", json!({"width": 32, "height": 24, "depth": 32})).unwrap();
        s.execute("edit.fill", json!({"color": "#808080"})).unwrap();
        for _ in 1..layers {
            s.execute("layer.new.layer", json!({})).unwrap();
        }
        PrismApp::new(s, crate::Services::default())
    }

    fn invoke(app: &mut PrismApp, id: &str) -> Value {
        crate::menus::invoke(app, &egui::Context::default(), id, json!({})).unwrap()
    }

    fn doc(app: &PrismApp) -> (SampleType, usize) {
        let d = &app.session.active().unwrap().doc;
        (d.depth, d.layers.len())
    }

    fn field(app: &PrismApp, key: &str) -> Value {
        app.ui.dialogs.last().and_then(|d| d.fields.get(key)).cloned().unwrap_or(Value::Null)
    }

    #[test]
    fn one_layer_goes_straight_to_hdr_toning_with_local_adaptation() {
        let mut app = app(1);
        let id = invoke(&mut app, "image.mode.bits8")["dialog"].as_u64().unwrap();
        assert_eq!(field(&app, "method"), "localAdaptation");
        assert_eq!((field(&app, "radius"), field(&app, "strength")), (json!(23.0), json!(0.52)));
        assert_eq!(doc(&app), (SampleType::F32, 1), "nothing changes until OK");
        crate::dialogs::confirm(&mut app, id).unwrap();
        assert_eq!(doc(&app), (SampleType::U8, 1));
    }

    #[test]
    fn several_layers_ask_about_merging_first() {
        let mut app = app(2);
        let id = invoke(&mut app, "image.mode.bits16")["dialog"].as_u64().unwrap();
        assert_eq!(field(&app, "merge"), true);
        let next = crate::dialogs::confirm(&mut app, id).unwrap()["dialog"].as_u64().unwrap();
        assert_eq!(field(&app, "method"), "localAdaptation");
        crate::dialogs::confirm(&mut app, next).unwrap();
        assert_eq!(doc(&app), (SampleType::U16, 1));
    }

    #[test]
    fn dont_merge_keeps_the_layers_without_the_toning_window() {
        let mut app = app(2);
        let id = invoke(&mut app, "image.mode.bits16")["dialog"].as_u64().unwrap();
        app.ui.dialog_mut(id).unwrap().fields.insert("merge".into(), json!(false));
        crate::dialogs::confirm(&mut app, id).unwrap();
        assert!(app.ui.dialogs.is_empty());
        assert_eq!(doc(&app), (SampleType::U16, 2));
    }

    #[test]
    fn other_depth_changes_run_without_a_question() {
        let mut s = prism_engine::Session::new();
        s.execute("file.new", json!({"width": 8, "height": 8})).unwrap();
        let mut app = PrismApp::new(s, crate::Services::default());
        for (id, depth) in [("image.mode.bits16", SampleType::U16), ("image.mode.bits32", SampleType::F32), ("image.mode.bits32", SampleType::F32)] {
            invoke(&mut app, id);
            assert!(app.ui.dialogs.is_empty(), "{id}");
            assert_eq!(doc(&app).0, depth);
        }
    }

    /// The window draws every method without losing the settings, and OK runs the chosen one.
    #[test]
    fn every_method_draws_and_converts() {
        for method in ["exposureGamma", "highlightCompression", "equalizeHistogram", "localAdaptation"] {
            let mut app = app(1);
            let id = invoke(&mut app, "image.mode.bits8")["dialog"].as_u64().unwrap();
            app.ui.dialog_mut(id).unwrap().fields.insert("method".into(), json!(method));
            let mut fields = app.ui.dialogs.last().unwrap().fields.clone();
            let ctx = egui::Context::default();
            PrismApp::setup_context(&ctx, crate::theme::ThemeKind::ALL[0]);
            let mut outcome = None;
            ctx.run_ui(Default::default(), |ui| outcome = body(&mut app, ui, &mut fields)).textures_delta.clear();
            assert_eq!(outcome, None, "{method}");
            assert_eq!(fields.get("method").and_then(Value::as_str), Some(method));
            crate::dialogs::confirm(&mut app, id).unwrap();
            assert_eq!(doc(&app).0, SampleType::U8, "{method}");
        }
    }

    fn linear_app() -> PrismApp {
        let mut app = app(1);
        app.session.execute("layer.new.layer", json!({})).unwrap();
        app.sync_views();
        app
    }

    fn json_of<T: std::fmt::Debug>(v: &T) -> String {
        format!("{v:?}")
    }

    fn active_layer(app: &PrismApp) -> prism_doc::Layer {
        let st = app.session.active().unwrap();
        st.doc.layer(st.active_layer.unwrap()).unwrap().clone()
    }

    fn top_field(app: &PrismApp) -> Value {
        field(app, "color")
    }

    /// A layer colour is shown as a screen colour, and OK without a change leaves it alone.
    #[test]
    fn the_shape_colour_picker_shows_screen_colours_in_a_linear_document() {
        let mut app = linear_app();
        app.run("shape.create", json!({"kind": "rect", "rect": [4, 4, 20, 16], "fill": "#808080"})).unwrap();
        let before = json_of(&active_layer(&app).content);
        let id = crate::shape_color_ui::open(&mut app).unwrap();
        assert_eq!(top_field(&app), "#808080");
        crate::dialogs::confirm(&mut app, id).unwrap();
        assert_eq!(json_of(&active_layer(&app).content), before);
    }

    #[test]
    fn the_gradient_stop_picker_shows_screen_colours_in_a_linear_document() {
        let mut app = linear_app();
        app.run("gradient.fill.create", json!({"from": [0, 0], "to": [31, 0], "stops": [[0, "#808080"], [1, "#ffffff"]]})).unwrap();
        let layer = active_layer(&app);
        crate::gradient_ui::edit_stop_color(&mut app, layer.id, 0);
        assert_eq!(top_field(&app), "#808080");
        let id = app.ui.dialogs.last().unwrap().id;
        crate::dialogs::confirm(&mut app, id).unwrap();
        let prism_doc::LayerContent::Fill(prism_doc::Fill::Gradient { stops, .. }) = active_layer(&app).content else { panic!("not a gradient") };
        assert!((stops[0].1.to_rgb()[0] - 0.21586).abs() < 1e-3, "{stops:?}");
    }

    #[test]
    fn the_text_colour_picker_shows_screen_colours_in_a_linear_document() {
        let mut app = linear_app();
        app.run("type.create", json!({"text": "Ab", "size": 12, "x": 4, "y": 16, "color": "#808080"})).unwrap();
        let prism_doc::LayerContent::Text(text) = active_layer(&app).content else { panic!("not text") };
        crate::type_tool::open_color_picker(&mut app, text.runs.first().map(|r| r.style.color.to_rgb()).unwrap_or_default());
        assert_eq!(top_field(&app), "#808080");
    }

    /// The Layer Style dialog shows screen colours, and OK writes them back unchanged.
    #[test]
    fn layer_style_keeps_effect_colours_in_a_linear_document() {
        let mut app = linear_app();
        app.run("edit.fill", json!({"color": "#404040"})).unwrap();
        app.run("layer.layerStyle.colorOverlay", json!({"color": "#808080"})).unwrap();
        let before = json_of(&active_layer(&app).effects);
        let id = crate::layer_style::open(&mut app, Some("colorOverlay")).unwrap();
        let shown = field(&app, "effects")[0]["params"]["color"].clone();
        assert_eq!(shown, "#808080");
        crate::dialogs::confirm(&mut app, id).unwrap();
        assert_eq!(json_of(&active_layer(&app).effects), before);
    }

    /// Layers-panel and Channels-panel thumbnails are screen pixels.
    #[test]
    fn layer_thumbnails_of_a_linear_document_are_screen_pixels() {
        let mut app = app(1);
        app.sync_views();
        let st = app.session.active().unwrap();
        let img = crate::layer_thumb_image(&st.doc, &st.doc.layers[0]);
        let centre = img.pixels[32 * 64 + 32];
        assert!(centre.r().abs_diff(128) <= 1, "{centre:?}");
    }
}
