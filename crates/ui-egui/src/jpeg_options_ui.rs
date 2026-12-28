//! JPEG Options: the window File › Save As and Save a Copy show after a JPEG is chosen, as
//! Photoshop does. Matte, quality 0–12, format options and the size of the file. The save waits
//! in the dialog's fields until OK; Cancel drops it.

use serde_json::{Map, Value, json};

use crate::state::DialogKind;
use crate::theme::Tokens;
use crate::{ExportSettings, PrismApp};
use prism_codecs::JpegFormat;
use prism_engine::file_cmds::{jpeg_encoder_quality, jpeg_full_color, matte_color};

const MARK: &str = "__jpegOptions";
/// What is remembered for the next save, in `ui.save.options`.
const REMEMBERED: &str = "jpeg";
const KEYS: [&str; 6] = ["matte", "matteColor", "quality", "formatOption", "scans", "preview"];

/// Photoshop's named qualities: (label, the number it sets, the numbers it names).
const LEVELS: [(&str, u8, std::ops::RangeInclusive<u8>); 4] = [("Low", 3, 0..=4), ("Medium", 5, 5..=7), ("High", 8, 8..=9), ("Maximum", 10, 10..=12)];

const MATTES: [(&str, &str); 7] = [
    ("white", "White"),
    ("black", "Black"),
    ("gray", "50% Gray"),
    ("netscape", "Netscape Gray"),
    ("foreground", "Foreground Color"),
    ("background", "Background Color"),
    ("custom", "Custom"),
];

const LABEL: f32 = 72.0;

pub fn owns(f: &Map<String, Value>) -> bool {
    f.contains_key(MARK)
}

fn text<'a>(f: &'a Map<String, Value>, k: &str, default: &'a str) -> &'a str {
    f.get(k).and_then(Value::as_str).unwrap_or(default)
}

fn flag(f: &Map<String, Value>, k: &str) -> bool {
    f.get(k).and_then(Value::as_bool).unwrap_or(true)
}

fn number(f: &Map<String, Value>, k: &str, default: u8, range: std::ops::RangeInclusive<u8>) -> u8 {
    let v = f.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).unwrap_or(f64::from(default));
    v.round().clamp(f64::from(*range.start()), f64::from(*range.end())) as u8
}

fn quality(f: &Map<String, Value>) -> u8 {
    number(f, "quality", 10, 0..=12)
}

/// Opens the window for the active document, to be written to `path` on OK. `icc` and
/// `metadata` are the Save window's Include choices.
pub fn open(app: &mut PrismApp, path: &str, icc: bool, metadata: bool) -> Result<Value, String> {
    let doc = app.active_doc_id()?;
    let mut f = Map::new();
    for (k, v) in [
        ("matte", json!("white")),
        ("matteColor", json!("#ffffff")),
        ("quality", json!(10)),
        ("formatOption", json!("baseline")),
        ("scans", json!(3)),
        ("preview", json!(true)),
    ] {
        let remembered = app.ui.save.options.get(REMEMBERED).and_then(|saved| saved.get(k)).cloned();
        f.insert(k.into(), remembered.unwrap_or(v));
    }
    f.insert(MARK.into(), json!(doc.0));
    f.insert("__label".into(), json!("JPEG Options"));
    f.insert("path".into(), json!(path));
    f.insert("icc".into(), json!(icc));
    f.insert("metadata".into(), json!(metadata));
    let id = app.ui.open_dialog(DialogKind::Command, f);
    Ok(json!({ "dialog": id }))
}

/// The matte colour the fields name.
fn matte(app: &PrismApp, f: &Map<String, Value>) -> Option<[f32; 3]> {
    let rgb = |c: [f32; 4]| [c[0], c[1], c[2]];
    match text(f, "matte", "white") {
        "foreground" => Some(rgb(app.session.tools.foreground)),
        "background" => Some(rgb(app.session.tools.background)),
        "custom" => crate::color_picker_ui::parse_hex(text(f, "matteColor", "#ffffff")),
        name => matte_color(name),
    }
}

/// The export settings the fields describe.
fn settings(app: &PrismApp, f: &Map<String, Value>) -> ExportSettings {
    let q = f64::from(quality(f));
    ExportSettings {
        jpeg_quality: Some(jpeg_encoder_quality(q)),
        jpeg_chroma_444: jpeg_full_color(q),
        jpeg_format: match text(f, "formatOption", "baseline") {
            "optimized" => JpegFormat::Optimized,
            "progressive" => JpegFormat::Progressive(number(f, "scans", 3, 3..=5)),
            _ => JpegFormat::Baseline,
        },
        matte: matte(app, f),
        embed_icc: flag(f, "icc"),
        xmp_all: flag(f, "metadata"),
        ..Default::default()
    }
}

/// OK: remember the options, then write the file beside the document (a JPEG never becomes it).
pub fn confirm(app: &mut PrismApp, f: &Map<String, Value>) -> Result<Value, String> {
    let result = (|| {
        // The document that asked for the save, even if another tab came to the front.
        let doc = f.get(MARK).and_then(Value::as_u64).ok_or("no document")?;
        app.refocus(prism_doc::DocId(doc))?;
        let remembered = KEYS.iter().filter_map(|k| f.get(*k).map(|v| (k.to_string(), v.clone()))).collect();
        app.ui.save.options.insert(REMEMBERED.into(), remembered);
        let settings = settings(app, f);
        app.write_document(text(f, "path", "").to_string(), &settings, true)
    })();
    match result {
        Ok((path, warnings)) => Ok(json!({"path": path, "warnings": warnings})),
        Err(e) => {
            // Keep the window, with its choices, so the save can be retried.
            let mut again = f.clone();
            again.insert("__error".into(), json!(e));
            app.ui.open_dialog(DialogKind::Command, again);
            Err(e)
        }
    }
}

fn row(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(LABEL, 24.0), egui::Sense::hover());
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, title, font, t.text_dim);
        add(ui);
    });
}

fn heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(title).font(crate::theme::semibold(12.5)));
}

pub fn body(app: &PrismApp, ui: &mut egui::Ui, f: &mut Map<String, Value>) {
    let t = Tokens::get(ui.ctx());
    ui.spacing_mut().item_spacing.y = 8.0;
    // Transparency can only show in a document without a Background layer.
    let transparent = app.session.active().is_some_and(|st| st.doc.layers.first().is_none_or(|l| !prism_engine::extra_cmds::is_background(l)));
    ui.add_enabled_ui(transparent, |ui| {
        row(ui, tl!("Matte"), |ui| {
            let mut m = text(f, "matte", "white").to_string();
            let options: Vec<(String, &str)> = MATTES.iter().map(|(k, l)| (k.to_string(), *l)).collect();
            if crate::widgets::dropdown(ui, "jpeg-matte", &mut m, &options, 180.0) {
                f.insert("matte".into(), json!(m));
            }
            let shown = matte(app, f).unwrap_or([1.0; 3]);
            let (rect, r) = ui.allocate_exact_size(egui::vec2(32.0, 20.0), egui::Sense::click());
            let [red, green, blue] = shown.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            ui.painter().rect(rect, 2.0, egui::Color32::from_rgb(red, green, blue), egui::Stroke::new(1.0, t.field_border), egui::StrokeKind::Inside);
            // A colour picked on the swatch is a custom matte.
            if let Some(rgb) = crate::color_picker_ui::swatch(ui, &r, shown, tl!("Matte")) {
                f.insert("matte".into(), json!("custom"));
                f.insert("matteColor".into(), json!(crate::color_picker_ui::hex(rgb)));
            }
        });
    });
    crate::widgets::hairline(ui);
    heading(ui, tl!("Image Options"));
    let q = quality(f);
    let mut picked = None;
    let mut v = f32::from(q);
    if crate::widgets::slider_row(ui, tl!("Quality"), &mut v, 0.0..=12.0, "", None).changed() {
        picked = Some(v.round() as u8);
    }
    row(ui, "", |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (name, sets, names) in LEVELS {
            if crate::widgets::pill_tab(ui, name, names.contains(&q)).clicked() {
                picked = Some(sets);
            }
        }
    });
    if let Some(q) = picked {
        f.insert("quality".into(), json!(q));
    }
    crate::widgets::hairline(ui);
    heading(ui, tl!("Format Options"));
    let format = text(f, "formatOption", "baseline").to_string();
    for (key, name) in [("baseline", tl!("Baseline (\"Standard\")")), ("optimized", tl!("Baseline Optimized")), ("progressive", tl!("Progressive"))] {
        if ui.radio(format == key, name).clicked() {
            f.insert("formatOption".into(), json!(key));
        }
    }
    ui.add_enabled_ui(format == "progressive", |ui| {
        row(ui, tl!("Scans"), |ui| {
            let mut scans = number(f, "scans", 3, 3..=5);
            if crate::widgets::dropdown(ui, "jpeg-scans", &mut scans, &[(3, "3"), (4, "4"), (5, "5")], 64.0) {
                f.insert("scans".into(), json!(scans));
            }
        });
    });
    crate::widgets::hairline(ui);
    ui.horizontal(|ui| {
        let mut on = flag(f, "preview");
        if crate::widgets::checkbox(ui, &mut on, "Preview").changed() {
            f.insert("preview".into(), json!(on));
        }
        if on && let Some(size) = crate::save_ui::estimated_size(app, ui, "jpg", &settings(app, f)) {
            ui.label(egui::RichText::new(size).size(11.5).color(t.text_faint));
        }
    });
    if let Some(e) = f.get("__error").and_then(Value::as_str) {
        ui.add(egui::Label::new(egui::RichText::new(e).color(t.danger)).wrap());
    }
}

#[cfg(test)]
#[path = "jpeg_options_ui/tests.rs"]
mod tests;
