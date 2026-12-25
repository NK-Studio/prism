//! Window › Character and Paragraph, laid out as Photoshop's panels: icon-labelled fields with
//! preset lists, the two rows of style and OpenType buttons, language and anti-aliasing; alignment,
//! indents, spacing, Kinsoku, Mojikumi, hyphenation and lists. Both always show their controls:
//! with no type layer they edit what the Type tool starts new text with.

use std::sync::{Arc, Mutex, OnceLock};

use egui::{Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use prism_doc::text::{Caps, CharPosition, CharStyle, Kinsoku, ListKind, Mojikumi, TextAlign, TextShape};
use serde_json::{Value, json};

use crate::theme::{self, Tokens};
use crate::type_tool::{self, apply};
use crate::{PrismApp, icons, widgets};

const ICON_W: f32 = 22.0;
const ICON_GAP: f32 = 3.0;
const COL_GAP: f32 = 8.0;
const ROW_GAP: f32 = 4.0;
/// The short fields without a list (scales, baseline shift, indents).
const SHORT_W: f32 = 62.0;

/// Photoshop's font size and leading lists, in points.
pub(crate) const SIZES: [f32; 14] = [6.0, 8.0, 9.0, 10.0, 11.0, 12.0, 14.0, 18.0, 24.0, 30.0, 36.0, 48.0, 60.0, 72.0];
const TRACKING: [f32; 14] = [-100.0, -75.0, -50.0, -25.0, -10.0, -5.0, 0.0, 5.0, 10.0, 25.0, 50.0, 75.0, 100.0, 200.0];
const TSUME: [f32; 11] = [0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0];
const KERNING: [&str; 16] = ["Metrics", "Optical", "0", "-100", "-75", "-50", "-25", "-10", "-5", "5", "10", "25", "50", "75", "100", "200"];

/// Languages of the Character panel's list, by BCP 47 tag.
const LANGUAGES: [(&str, &str); 27] = [
    ("en-US", "English: USA"),
    ("en-GB", "English: UK"),
    ("en-CA", "English: Canada"),
    ("ko-KR", "Korean"),
    ("ja-JP", "Japanese"),
    ("zh-CN", "Chinese: Simplified"),
    ("zh-TW", "Chinese: Traditional"),
    ("bg-BG", "Bulgarian"),
    ("ca-ES", "Catalan"),
    ("hr-HR", "Croatian"),
    ("cs-CZ", "Czech"),
    ("da-DK", "Danish"),
    ("nl-NL", "Dutch"),
    ("fi-FI", "Finnish"),
    ("fr-FR", "French"),
    ("de-DE", "German"),
    ("el-GR", "Greek"),
    ("hu-HU", "Hungarian"),
    ("it-IT", "Italian"),
    ("nb-NO", "Norwegian"),
    ("pl-PL", "Polish"),
    ("pt-BR", "Portuguese: Brazil"),
    ("ru-RU", "Russian"),
    ("es-ES", "Spanish"),
    ("sv-SE", "Swedish"),
    ("tr-TR", "Turkish"),
    ("uk-UA", "Ukrainian"),
];

/// OpenType features the current face substitutes, cached: reading them parses the font file.
fn face_features(c: &CharStyle) -> Arc<Vec<String>> {
    type Key = (String, u16, bool);
    type Cache = (u64, Vec<(Key, Arc<Vec<String>>)>);
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let revision = prism_engine::type_font_cmds::revision();
    if cache.0 != revision || cache.1.len() > 64 {
        *cache = (revision, Vec::new());
    }
    let key = (c.font_family.clone(), c.weight, c.italic);
    if let Some((_, tags)) = cache.1.iter().find(|(k, _)| *k == key) {
        return tags.clone();
    }
    let tags = Arc::new(prism_text::shared().lock().unwrap_or_else(|e| e.into_inner()).fonts.face_features(&key.0, key.1, key.2));
    cache.1.push((key, tags.clone()));
    tags
}

/// One of the panels' buttons. The pressed ones sit on a dark field, as in Photoshop.
pub(crate) fn toggle(ui: &mut egui::Ui, icon: &str, size: f32, on: bool, enabled: bool, tip: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        let resp = icons::mode_button(ui, icon, size, on, tip);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, tip));
        resp.clicked()
    })
    .inner
}

/// A row of controls with the panels' gaps.
fn row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = ICON_GAP;
        add(ui);
    });
}

/// A numeric field behind its icon, which scrubs the value. Returns the new value when it changes.
struct Num<'a> {
    icon: &'a str,
    tip: &'a str,
    unit: &'a str,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
    presets: &'a [f32],
}

impl Num<'_> {
    fn show(&self, ui: &mut egui::Ui, value: f32) -> Option<f32> {
        let mut v = value;
        let mut changed = type_tool::scrub_icon(ui, self.icon, self.tip, &mut v, ICON_W, self.range.clone());
        changed |= if self.presets.is_empty() {
            widgets::value_field(ui, &mut v, self.range.clone(), self.unit, self.width).changed()
        } else {
            widgets::preset_value_field(ui, tl!(self.tip), &mut v, self.range.clone(), self.unit, self.width, self.presets)
        };
        changed.then_some(v)
    }
}

/// Leading typed into its field: "Auto" (in any language) or points.
fn parse_leading(s: &str, k: f32) -> Option<Value> {
    let s = s.trim().trim_matches(['(', ')']);
    if s.eq_ignore_ascii_case("auto") || s == tl!("Auto") {
        return Some(json!("auto"));
    }
    let v = widgets::parse_num(s.trim_end_matches("pt").trim())?;
    (v.is_finite() && (0.01..=5000.0).contains(&v)).then(|| json!(v / f64::from(k)))
}

/// The Character panel.
pub fn character(app: &mut PrismApp, ui: &mut egui::Ui) {
    let (c, _) = type_tool::shown_styles(app);
    let t = Tokens::get(ui.ctx());
    let scale = type_tool::shown_scale(app);
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = ROW_GAP;
    let full = ui.available_width();
    // Half the panel: an icon and its field.
    let half = ((full - COL_GAP) / 2.0).max(ICON_W + ICON_GAP + 40.0);
    let field = half - ICON_W - ICON_GAP;

    row(ui, |ui| {
        ui.spacing_mut().item_spacing.x = COL_GAP;
        type_tool::font_fields(app, ui, "char-panel", &c, ((full - COL_GAP) * 0.58).floor(), ((full - COL_GAP) * 0.42).floor());
    });
    row(ui, |ui| {
        if let Some(v) =
            (Num { icon: "opt-type-size", tip: "Font size", unit: "pt", range: 0.1..=1296.0, width: field, presets: &SIZES }).show(ui, c.size_pt * scale)
        {
            apply(app, ui.ctx(), json!({"size": v / scale}));
        }
        ui.add_space(COL_GAP - ICON_GAP);
        let auto = format!("({})", tl!("Auto"));
        let shown = c.leading_pt.map_or_else(|| auto.clone(), |l| format!("{} pt", widgets::fmt_num2(f64::from(l * scale))));
        let mut points = c.leading_pt.unwrap_or(c.size_pt * 1.2) * scale;
        if type_tool::scrub_icon(ui, "opt-type-leading", "Leading", &mut points, ICON_W, 0.1..=5000.0) {
            apply(app, ui.ctx(), json!({"leading": points / scale}));
        }
        let presets: Vec<String> = std::iter::once(auto).chain(SIZES.iter().map(|s| format!("{} pt", widgets::fmt_num(f64::from(*s))))).collect();
        if let Some(v) = text_combo(ui, "char-leading", "Leading", &shown, points, &presets, field).and_then(|s| parse_leading(&s, scale)) {
            apply(app, ui.ctx(), json!({ "leading": v }));
        }
    });
    row(ui, |ui| {
        let kern = type_tool::kerning_at(app).unwrap_or((c.kerning, c.kern));
        let mut units = if kern.1.is_finite() { kern.1 } else { 0.0 };
        if type_tool::scrub_icon(ui, "opt-type-kerning", "Kerning", &mut units, ICON_W, -1000.0..=10000.0) {
            type_tool::apply_kerning(app, ui.ctx(), json!(units.round()));
        }
        let presets: Vec<String> = KERNING.iter().map(|k| tl!(k).to_string()).collect();
        let shown = tl!(&type_tool::kerning_label(kern)).to_string();
        if let Some(v) = text_combo(ui, "char-kerning", "Kerning", &shown, units, &presets, field).and_then(|s| {
            // The words are shown in the UI language; the parser knows the English ones.
            let word = KERNING.iter().take(2).find(|k| tl!(k) == s.trim());
            type_tool::parse_kerning(word.copied().unwrap_or(&s))
        }) {
            type_tool::apply_kerning(app, ui.ctx(), v);
        }
        ui.add_space(COL_GAP - ICON_GAP);
        if let Some(v) =
            (Num { icon: "opt-type-tracking", tip: "Tracking", unit: "", range: -1000.0..=10000.0, width: field, presets: &TRACKING }).show(ui, c.tracking)
        {
            apply(app, ui.ctx(), json!({"tracking": v}));
        }
    });
    row(ui, |ui| {
        if let Some(v) = (Num { icon: "opt-type-tsume", tip: "Tsume", unit: "%", range: 0.0..=100.0, width: field, presets: &TSUME }).show(ui, c.tsume * 100.0)
        {
            apply(app, ui.ctx(), json!({"tsume": v}));
        }
    });
    // The short fields: one at each edge of the panel.
    let short = SHORT_W.min(field);
    let gap = (full - 2.0 * (ICON_W + ICON_GAP + short) - 2.0 * ICON_GAP).max(0.0);
    row(ui, |ui| {
        if let Some(v) = (Num { icon: "opt-type-vertical-scale", tip: "Vertical scale", unit: "%", range: 0.0..=1000.0, width: short, presets: &[] })
            .show(ui, c.vertical_scale * 100.0)
        {
            apply(app, ui.ctx(), json!({"verticalScale": v}));
        }
        ui.add_space(gap);
        if let Some(v) = (Num { icon: "opt-type-horizontal-scale", tip: "Horizontal scale", unit: "%", range: 0.0..=1000.0, width: short, presets: &[] })
            .show(ui, c.horizontal_scale * 100.0)
        {
            apply(app, ui.ctx(), json!({"horizontalScale": v}));
        }
    });
    row(ui, |ui| {
        if let Some(v) = (Num { icon: "opt-type-baseline", tip: "Baseline shift", unit: "pt", range: -1296.0..=1296.0, width: short, presets: &[] })
            .show(ui, c.baseline_shift_pt * scale)
        {
            apply(app, ui.ctx(), json!({"baselineShift": v / scale}));
        }
        let label = ui.painter().layout_no_wrap(tl!("Color:").to_owned(), egui::FontId::proportional(12.0), t.text_dim);
        let room = (ui.available_width() - short - label.size().x - 2.0 * ICON_GAP).max(0.0);
        ui.add_space(room);
        let (r, _) = ui.allocate_exact_size(vec2(label.size().x, 24.0), Sense::hover());
        ui.painter().galley(pos2(r.left(), r.center().y - label.size().y / 2.0), label, t.text_dim);
        type_tool::color_swatch(app, ui, &c, vec2(short, 24.0));
    });

    ui.add_space(4.0);
    let caps = |on: bool, name: &str| json!({"caps": if on { "normal" } else { name }});
    let position = |on: bool, name: &str| json!({"position": if on { "normal" } else { name }});
    let (all, small) = (c.caps == Caps::AllCaps, c.caps == Caps::SmallCaps);
    let (sup, sub) = (c.position == CharPosition::Superscript, c.position == CharPosition::Subscript);
    button_row(
        app,
        ui,
        &[
            ("opt-type-bold", "Faux Bold", c.faux_bold, true, json!({"fauxBold": !c.faux_bold})),
            ("opt-type-italic", "Faux Italic", c.faux_italic, true, json!({"fauxItalic": !c.faux_italic})),
            ("opt-type-all-caps", "All Caps", all, true, caps(all, "allCaps")),
            ("opt-type-small-caps", "Small Caps", small, true, caps(small, "smallCaps")),
            ("opt-type-superscript", "Superscript", sup, true, position(sup, "superscript")),
            ("opt-type-subscript", "Subscript", sub, true, position(sub, "subscript")),
            ("opt-type-underline", "Underline", c.underline, true, json!({"underline": !c.underline})),
            ("opt-type-strikethrough", "Strikethrough", c.strikethrough, true, json!({"strikethrough": !c.strikethrough})),
        ],
    );
    let tags = face_features(&c);
    let feature = |icon: &'static str, tip: &'static str, tag: &str| {
        let has = tags.iter().any(|x| x == tag);
        let on = prism_engine::type_extra_cmds::feature_on(&c, tag);
        let props = match tag {
            "liga" => json!({"ligatures": !on}),
            "dlig" => json!({"discretionaryLigatures": !on}),
            _ => json!({"features": {tag: u8::from(!on)}}),
        };
        (icon, tip, on && has, has, props)
    };
    button_row(
        app,
        ui,
        &[
            feature("opt-type-liga", "Standard Ligatures", "liga"),
            feature("opt-type-calt", "Contextual Alternates", "calt"),
            feature("opt-type-dlig", "Discretionary Ligatures", "dlig"),
            feature("opt-type-swash", "Swash", "swsh"),
            feature("opt-type-salt", "Stylistic Alternates", "salt"),
            feature("opt-type-titl", "Titling Alternates", "titl"),
            feature("opt-type-ordn", "Ordinals", "ordn"),
            feature("opt-type-frac", "Fractions", "frac"),
        ],
    );
    ui.add_space(4.0);
    row(ui, |ui| {
        let current = c.language.clone().unwrap_or_else(|| "en-US".into());
        // A file can name a language in short ("ko") or one that isn't listed.
        let mut lang = LANGUAGES
            .iter()
            .find(|(tag, _)| tag.eq_ignore_ascii_case(&current))
            .or_else(|| LANGUAGES.iter().find(|(tag, _)| tag.split('-').next().is_some_and(|l| l.eq_ignore_ascii_case(&current))))
            .map_or(current.clone(), |(tag, _)| (*tag).to_string());
        let mut options: Vec<(String, &str)> = LANGUAGES.iter().map(|(tag, name)| ((*tag).to_string(), *name)).collect();
        if !options.iter().any(|(tag, _)| *tag == lang) {
            options.push((lang.clone(), &current));
        }
        let room = (full - ICON_W - 2.0 * ICON_GAP).max(80.0);
        if widgets::dropdown(ui, "char-language", &mut lang, &options, (room * 0.6).floor()) {
            apply(app, ui.ctx(), json!({ "language": lang }));
        }
        let (r, resp) = ui.allocate_exact_size(vec2(ICON_W, 24.0), Sense::hover());
        icons::paint(ui, r, "opt-type-antialias", 18.0, t.icon);
        resp.on_hover_text(tl!("Anti-aliasing method"));
        type_tool::anti_alias_field(app, ui, "char-aa", (room * 0.4).floor());
    });
    ui.add_space(4.0);
}

type Toggle = (&'static str, &'static str, bool, bool, Value);

/// Eight buttons sharing the panel's width.
fn button_row(app: &mut PrismApp, ui: &mut egui::Ui, buttons: &[Toggle]) {
    let full = ui.available_width();
    let n = buttons.len().max(1) as f32;
    let size = ((full - 2.0 * (n - 1.0)) / n).floor().clamp(16.0, 26.0);
    let gap = ((full - size * n) / n).clamp(0.0, 6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(((full - size * n - gap * (n - 1.0)) / 2.0).max(0.0));
        for (i, (icon, tip, on, enabled, props)) in buttons.iter().enumerate() {
            if i > 0 {
                ui.add_space(gap);
            }
            if toggle(ui, icon, size, *on, *enabled, tip) {
                apply(app, ui.ctx(), props.clone());
            }
        }
    });
}

/// The alignments in Photoshop's order.
const ALIGNS: [TextAlign; 7] =
    [TextAlign::Left, TextAlign::Center, TextAlign::Right, TextAlign::JustifyLeft, TextAlign::JustifyCenter, TextAlign::JustifyRight, TextAlign::JustifyAll];

/// An alignment's `type.edit` value, icon and tooltip. In vertical type the lines are columns,
/// so left is the top.
pub(crate) fn align_look(align: TextAlign, vertical: bool) -> (&'static str, &'static str, &'static str) {
    match (align, vertical) {
        (TextAlign::Left, false) => ("left", "opt-type-align-left", "Left align text"),
        (TextAlign::Center, false) => ("center", "opt-type-align-center", "Center text"),
        (TextAlign::Right, false) => ("right", "opt-type-align-right", "Right align text"),
        (TextAlign::JustifyLeft, false) => ("justifyLeft", "opt-type-align-justify-left", "Justify last left"),
        (TextAlign::JustifyCenter, false) => ("justifyCenter", "opt-type-align-justify-center", "Justify last centered"),
        (TextAlign::JustifyRight, false) => ("justifyRight", "opt-type-align-justify-right", "Justify last right"),
        (TextAlign::JustifyAll, false) => ("justifyAll", "opt-type-align-justify-all", "Justify all"),
        (TextAlign::Left, true) => ("left", "opt-type-valign-left", "Top align text"),
        (TextAlign::Center, true) => ("center", "opt-type-valign-center", "Center text"),
        (TextAlign::Right, true) => ("right", "opt-type-valign-right", "Bottom align text"),
        (TextAlign::JustifyLeft, true) => ("justifyLeft", "opt-type-valign-justify-left", "Justify last top"),
        (TextAlign::JustifyCenter, true) => ("justifyCenter", "opt-type-valign-justify-center", "Justify last centered"),
        (TextAlign::JustifyRight, true) => ("justifyRight", "opt-type-valign-justify-right", "Justify last bottom"),
        (TextAlign::JustifyAll, true) => ("justifyAll", "opt-type-valign-justify-all", "Justify all"),
    }
}

/// The Paragraph panel.
pub fn paragraph(app: &mut PrismApp, ui: &mut egui::Ui) {
    let (_, p) = type_tool::shown_styles(app);
    let t = Tokens::get(ui.ctx());
    let scale = type_tool::shown_scale(app);
    // Point text has no box to justify against.
    let point = type_tool::target_text(app).is_some_and(|x| x.shape == TextShape::Point);
    let vertical = type_tool::shows_vertical(app);
    ui.add_space(6.0);
    ui.spacing_mut().item_spacing.y = ROW_GAP;
    let full = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let size = ((full - 24.0) / 7.0).floor().clamp(16.0, 26.0);
        let gap = ((full - 7.0 * size) / 2.0).clamp(4.0, 14.0);
        ui.add_space(((full - 7.0 * size - 2.0 * gap) / 2.0).max(0.0));
        for (i, align) in ALIGNS.into_iter().enumerate() {
            let (key, icon, tip) = align_look(align, vertical);
            if i == 3 || i == 6 {
                ui.add_space(gap);
            }
            if toggle(ui, icon, size, p.align == align, i < 3 || !point, tip) {
                apply(app, ui.ctx(), json!({ "align": key }));
            }
        }
    });
    ui.add_space(4.0);
    let half = ((full - COL_GAP) / 2.0).floor();
    let field = SHORT_W.min(half - ICON_W - ICON_GAP).max(40.0);
    let mut fields = |ui: &mut egui::Ui, items: &[(&str, &str, &str, f32, f32)]| {
        let left = ui.cursor().left();
        row(ui, |ui| {
            for (i, (icon, tip, key, value, min)) in items.iter().enumerate() {
                if i == 1 {
                    let at = left + half + COL_GAP;
                    ui.add_space((at - ui.cursor().left()).max(0.0));
                }
                if let Some(v) = (Num { icon, tip, unit: "pt", range: *min..=1296.0, width: field, presets: &[] }).show(ui, value * scale) {
                    apply(app, ui.ctx(), json!({ *key: v / scale }));
                }
            }
        });
    };
    fields(
        ui,
        &[
            ("opt-type-indent-left", "Indent left margin", "startIndent", p.start_indent_pt, -1296.0),
            ("opt-type-indent-right", "Indent right margin", "endIndent", p.end_indent_pt, -1296.0),
        ],
    );
    fields(ui, &[("opt-type-indent-first", "Indent first line", "firstLineIndent", p.first_line_indent_pt, -1296.0)]);
    ui.add_space(4.0);
    fields(
        ui,
        &[
            ("opt-type-space-before", "Add space before paragraph", "spaceBefore", p.space_before_pt, 0.0),
            ("opt-type-space-after", "Add space after paragraph", "spaceAfter", p.space_after_pt, 0.0),
        ],
    );
    ui.add_space(4.0);

    let labels = [tl!("Kinsoku:"), tl!("Mojikumi:")];
    let font = egui::FontId::proportional(12.0);
    let label_w = labels.iter().map(|l| ui.painter().layout_no_wrap((*l).to_owned(), font.clone(), t.text_dim).size().x).fold(0.0, f32::max).ceil();
    let labelled = |ui: &mut egui::Ui, text: &str| {
        let (r, _) = ui.allocate_exact_size(vec2(label_w, 24.0), Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, text, font.clone(), t.text_dim);
        ui.add_space(4.0);
    };
    let menu_w = (full - label_w - 4.0 - 2.0 * ICON_GAP).max(60.0);
    row(ui, |ui| {
        labelled(ui, labels[0]);
        let mut k = p.kinsoku;
        if widgets::dropdown(ui, "para-kinsoku", &mut k, &[(Kinsoku::None, "None"), (Kinsoku::Weak, "JIS Weak"), (Kinsoku::Maximum, "JIS Maximum")], menu_w) {
            let key = match k {
                Kinsoku::None => "none",
                Kinsoku::Weak => "weak",
                Kinsoku::Maximum => "maximum",
            };
            apply(app, ui.ctx(), json!({ "kinsoku": key }));
        }
    });
    row(ui, |ui| {
        labelled(ui, labels[1]);
        let sets = [
            (Mojikumi::None, "None", "none"),
            (Mojikumi::Set1, "Spacing Set 1", "set1"),
            (Mojikumi::Set2, "Spacing Set 2", "set2"),
            (Mojikumi::Set3, "Spacing Set 3", "set3"),
            (Mojikumi::Set4, "Spacing Set 4", "set4"),
        ];
        let mut m = p.mojikumi;
        if widgets::dropdown(ui, "para-mojikumi", &mut m, &sets.map(|(v, name, _)| (v, name)), menu_w)
            && let Some((_, _, key)) = sets.iter().find(|(v, ..)| *v == m)
        {
            apply(app, ui.ctx(), json!({ "mojikumi": key }));
        }
    });
    ui.add_space(6.0);
    let mut hyphenate = p.hyphenate;
    if widgets::bar_checkbox(ui, &mut hyphenate, "Hyphenate").changed() {
        apply(app, ui.ctx(), json!({ "hyphenate": hyphenate }));
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new(tl!("Bullets and Numbering")).size(12.0).color(t.text_dim));
    row(ui, |ui| {
        for (icon, tip, kind, key) in
            [("opt-type-list-bullet", "Bulleted list", ListKind::Bullet, "bullet"), ("opt-type-list-number", "Numbered list", ListKind::Number, "number")]
        {
            let on = p.list == kind;
            if toggle(ui, icon, 26.0, on, true, tip) {
                apply(app, ui.ctx(), json!({"list": if on { "none" } else { key }}));
            }
        }
    });
    ui.add_space(4.0);
}

/// A field for a value that can be a word (Leading's Auto, Kerning's Metrics), with a list behind
/// a ▾. `number` is what the ↑ and ↓ keys step from. Returns what was typed or picked.
fn text_combo(ui: &mut egui::Ui, id: &str, name: &str, shown: &str, number: f32, presets: &[String], width: f32) -> Option<String> {
    let t = Tokens::get(ui.ctx());
    let id = ui.make_persistent_id(id);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    widgets::surface(ui, rect, t.field, false);
    if !t.bevel {
        ui.painter().rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
    }
    let mut out = None;
    let edit_rect = Rect::from_min_max(rect.min + vec2(7.0, 0.0), pos2(rect.right() - widgets::POPUP_ARROW_W - 4.0, rect.bottom()));
    let edit_id = id.with("edit");
    let mut buf = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| shown.to_string());
    if ui.memory(|m| m.has_focus(edit_id)) {
        let step = ui.input_mut(|i| {
            let mut n = 0.0;
            for (mods, by) in [(egui::Modifiers::SHIFT, 10.0), (egui::Modifiers::NONE, 1.0)] {
                n += by * (i.count_and_consume_key(mods, egui::Key::ArrowUp) as f32 - i.count_and_consume_key(mods, egui::Key::ArrowDown) as f32);
            }
            n
        });
        if step != 0.0 {
            buf = widgets::fmt_num2(f64::from(number.round() + step));
            out = Some(buf.clone());
        }
    }
    let edit = egui::TextEdit::singleline(&mut buf)
        .id(edit_id)
        .font(theme::mono(12.0))
        .text_color(if ui.is_enabled() { t.text } else { t.text_faint })
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .vertical_align(egui::Align::Center)
        .char_limit(16)
        .desired_width(edit_rect.width());
    // A child, not `put`: the row's next control follows the whole field, not the text.
    let resp = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect)).add_sized(edit_rect.size(), edit);
    let label = tl!(name);
    if resp.gained_focus() {
        // Typing replaces the value, as in any of Photoshop's fields.
        let mut state = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
        let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(buf.chars().count()));
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), edit_id);
    }
    if resp.has_focus() {
        widgets::focus_edge(ui, rect);
        ui.data_mut(|d| d.insert_temp(id, buf.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    if resp.lost_focus() && buf.trim() != shown && !ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        out = Some(buf);
    }
    resp.on_hover_text(label);
    widgets::preset_menu(ui, rect, id.with("presets"), label, |ui| {
        for p in presets {
            if ui.selectable_label(p == shown, p).clicked() {
                out = Some(p.clone());
                ui.close();
            }
        }
    });
    out
}

#[cfg(test)]
#[path = "type_panel_ui_tests.rs"]
mod tests;
