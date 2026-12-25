//! The Character and Paragraph panels and the Type options bar, driven through their widgets.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use prism_doc::text::{CharPosition, ListKind, TextAlign};
use prism_doc::{LayerId, TextLayer};
use serde_json::json;

use super::*;
use crate::state::Tool;

fn new_app() -> PrismApp {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 600, "height": 400})).unwrap();
    app.sync_views();
    app.ui.tool = Tool::Type;
    app
}

fn with_text(params: serde_json::Value) -> (PrismApp, u64) {
    let mut app = new_app();
    let id = app.run("type.create", params).unwrap()["layer"].as_u64().unwrap();
    (app, id)
}

fn text(app: &PrismApp, id: u64) -> TextLayer {
    let doc = &app.session.active().unwrap().doc;
    match &doc.layer(LayerId(id)).unwrap().content {
        prism_doc::LayerContent::Text(t) => t.clone(),
        _ => panic!("not type"),
    }
}

fn first(t: &TextLayer) -> CharStyle {
    t.char_runs()[0].style.clone()
}

fn para(t: &TextLayer) -> prism_doc::text::ParagraphStyle {
    t.paragraph_runs()[0].style.clone()
}

type Draw = fn(&mut PrismApp, &mut egui::Ui);

fn harness(app: PrismApp, size: egui::Vec2, draw: Draw) -> Harness<'static, PrismApp> {
    let mut h = Harness::builder().with_size(size).build_ui_state(
        move |ui, app: &mut PrismApp| {
            if ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                draw(app, ui);
                let height = ui.min_rect().height();
                ui.data_mut(|d| d.insert_temp(egui::Id::new("content-height"), height));
            }
        },
        app,
    );
    PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::Pro);
    h.run_steps(4);
    h
}

fn character_harness(app: PrismApp) -> Harness<'static, PrismApp> {
    harness(app, vec2(280.0, 420.0), character)
}

fn paragraph_harness(app: PrismApp) -> Harness<'static, PrismApp> {
    harness(app, vec2(280.0, 420.0), paragraph)
}

fn bar_harness(app: PrismApp) -> Harness<'static, PrismApp> {
    harness(app, vec2(1100.0, 60.0), |app, ui| {
        ui.horizontal(|ui| type_tool::options_bar(app, ui));
    })
}

fn click(h: &mut Harness<'static, PrismApp>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

#[test]
fn style_buttons_set_and_clear_their_attribute() {
    let (app, id) = with_text(json!({"text": "Sample", "size": 24}));
    let mut h = character_harness(app);
    click(&mut h, "Faux Bold");
    click(&mut h, "Superscript");
    let c = first(&text(h.state(), id));
    assert!(c.faux_bold);
    assert_eq!(c.position, CharPosition::Superscript);
    // Subscript replaces superscript; a second click returns to normal.
    click(&mut h, "Subscript");
    assert_eq!(first(&text(h.state(), id)).position, CharPosition::Subscript);
    click(&mut h, "Subscript");
    assert_eq!(first(&text(h.state(), id)).position, CharPosition::Normal);
}

#[test]
fn opentype_buttons_follow_the_font() {
    // Inter has contextual alternates and no swashes.
    let (app, id) = with_text(json!({"text": "Sample", "font": "Inter", "size": 24}));
    let mut h = character_harness(app);
    assert!(!prism_engine::type_extra_cmds::feature_on(&first(&text(h.state(), id)), "swsh"));
    click(&mut h, "Swash");
    assert!(!prism_engine::type_extra_cmds::feature_on(&first(&text(h.state(), id)), "swsh"), "dim: the font has none");
    click(&mut h, "Contextual Alternates");
    assert!(!prism_engine::type_extra_cmds::feature_on(&first(&text(h.state(), id)), "calt"), "on until clicked");
    click(&mut h, "Fractions");
    assert!(prism_engine::type_extra_cmds::feature_on(&first(&text(h.state(), id)), "frac"));
}

#[test]
fn paragraph_buttons_align_and_make_lists() {
    let (app, id) = with_text(json!({"text": "One\nTwo", "size": 24}));
    let mut h = paragraph_harness(app);
    click(&mut h, "Center text");
    click(&mut h, "Numbered list");
    let p = para(&text(h.state(), id));
    assert_eq!((p.align, p.list), (TextAlign::Center, ListKind::Number));
    // Point text has no box to justify against.
    click(&mut h, "Justify all");
    assert_eq!(para(&text(h.state(), id)).align, TextAlign::Center);
}

#[test]
fn box_text_can_be_justified() {
    let (app, id) = with_text(json!({"text": "One two three", "size": 24, "box": [10, 10, 200, 100]}));
    let mut h = paragraph_harness(app);
    click(&mut h, "Justify all");
    assert_eq!(para(&text(h.state(), id)).align, TextAlign::JustifyAll);
}

#[test]
fn settings_without_a_type_layer_start_new_text() {
    let app = new_app();
    let steps = app.session.active().unwrap().history.entries().len();
    let mut h = character_harness(app);
    click(&mut h, "Faux Bold");
    click(&mut h, "Fractions");
    apply(h.state_mut(), &egui::Context::default(), json!({"size": 40.0, "tracking": 50.0, "align": "right"}));
    assert_eq!(h.state().session.active().unwrap().history.entries().len(), steps, "nothing to undo");
    let app = h.state_mut();
    type_tool::pointer_up(app, [50.0, 100.0], [50.0, 100.0]);
    let id = app.ui.text_edit.as_ref().unwrap().layer;
    let t = text(app, id);
    let c = first(&t);
    assert_eq!((c.faux_bold, c.size_pt, c.tracking), (true, 40.0, 50.0));
    assert!(prism_engine::type_extra_cmds::feature_on(&c, "frac"));
    assert_eq!(para(&t).align, TextAlign::Right);
}

#[test]
fn settings_the_engine_refuses_do_not_stop_new_text() {
    let mut app = new_app();
    app.ui.tool_options.type_props.insert("position".into(), json!("sideways"));
    type_tool::pointer_up(&mut app, [50.0, 100.0], [50.0, 100.0]);
    assert!(app.ui.text_edit.is_some());
    assert!(app.ui.tool_options.type_props.is_empty());
}

#[test]
fn leading_reads_auto_and_points() {
    assert_eq!(parse_leading("(Auto)", 1.0), Some(json!("auto")));
    assert_eq!(parse_leading("24 pt", 2.0), Some(json!(12.0)));
    for bad in ["", "x", "0", "-4", "1e9", "NaN"] {
        assert_eq!(parse_leading(bad, 1.0), None, "{bad}");
    }
}

#[test]
fn options_bar_offers_cancel_and_ok_only_while_editing() {
    let (app, _) = with_text(json!({"text": "Sample", "size": 24}));
    let mut h = bar_harness(app);
    assert!(h.query_by_label("OK").is_none() && h.query_by_label("Cancel").is_none());
    let steps = h.state().session.active().unwrap().history.entries().len();
    let layers = h.state().session.active().unwrap().doc.layers.len();
    type_tool::pointer_up(h.state_mut(), [50.0, 300.0], [50.0, 300.0]);
    h.run_steps(3);
    click(&mut h, "Cancel");
    assert!(h.state().ui.text_edit.is_none());
    assert_eq!(h.state().session.active().unwrap().doc.layers.len(), layers, "the new text is gone");
    type_tool::pointer_up(h.state_mut(), [50.0, 300.0], [50.0, 300.0]);
    h.run_steps(3);
    click(&mut h, "OK");
    assert!(h.state().ui.text_edit.is_none());
    assert_eq!(h.state().session.active().unwrap().history.entries().len(), steps + 1);
}

#[test]
fn options_bar_toggles_orientation_and_the_panels() {
    let mut h = bar_harness(new_app());
    click(&mut h, "Toggle text orientation");
    assert_eq!(h.state().ui.tool, Tool::VerticalType, "no text: the next text's direction");
    let showing = |h: &Harness<'static, PrismApp>| {
        [crate::dock_model::PanelId::Character, crate::dock_model::PanelId::Paragraph].map(|p| crate::dock_model::panel_showing(&h.state().ui, p, true))
    };
    assert_eq!(showing(&h), [false, false]);
    click(&mut h, "Toggle the Character and Paragraph panels");
    assert!(showing(&h).contains(&true));
    click(&mut h, "Toggle the Character and Paragraph panels");
    assert_eq!(showing(&h), [false, false]);
}

#[test]
fn dynamic_text_button_is_a_toggle() {
    let (app, id) = with_text(json!({"text": "Sample text", "size": 24}));
    let mut h = bar_harness(app);
    click(&mut h, "Dynamic Text");
    assert!(text(h.state(), id).dynamic);
    click(&mut h, "Dynamic Text");
    assert!(!text(h.state(), id).dynamic);
}

/// Both panels tear off at a height that shows every control, and dock again.
#[test]
fn panels_tear_off_whole_and_dock_again() {
    use crate::dock_model::{DropTarget, PanelId, Payload, toggle_panel};
    for (panel, draw) in [(PanelId::Character, character as Draw), (PanelId::Paragraph, paragraph as Draw)] {
        let mut app = new_app();
        toggle_panel(&mut app.ui, panel, true, Some(true));
        let from = app.ui.dock.find_panel(panel, true).unwrap();
        let mut tabs = app.ui.dock_tabs;
        app.ui.dock.apply_drop(Payload::Tab { group: from, panel }, DropTarget::Float { pos: [100.0, 100.0] }, &mut tabs, true).unwrap();
        let size = app.ui.dock.floats[0].size;
        let h = harness(new_app(), vec2(size[0] - 16.0, 600.0), draw);
        let height = h.ctx.data(|d| d.get_temp::<f32>(egui::Id::new("content-height"))).unwrap();
        assert!(height > 200.0, "{height}");
        // The window's bars, the tab strip and the panel's own margins.
        assert!(height + 22.0 + 26.0 + 12.0 <= size[1], "{panel:?}: controls are {height} tall, window is {size:?}");
        let group = app.ui.dock.find_panel(panel, true).unwrap();
        app.ui.dock.apply_drop(Payload::Tab { group, panel }, DropTarget::Tabs { group: crate::dock::Group::Layers, index: 0 }, &mut tabs, true).unwrap();
        assert!(app.ui.dock.floats.is_empty());
        assert_eq!(app.ui.dock.find_panel(panel, true), Some(crate::dock::Group::Layers));
    }
}

/// In vertical type the alignments are Top, Center and Bottom with upright icons, and give the
/// same values; without a type layer the tool decides.
#[test]
fn vertical_type_shows_vertical_alignments() {
    let mut app = new_app();
    app.ui.tool = crate::state::Tool::Type;
    assert!(!type_tool::shows_vertical(&app));
    app.ui.tool = crate::state::Tool::VerticalType;
    assert!(type_tool::shows_vertical(&app));
    app.ui.tool = crate::state::Tool::Type;
    let id = app.run("type.create", json!({"text": "ABC", "orientation": "vertical"})).unwrap()["layer"].as_u64().unwrap();
    let mut h = bar_harness(app);
    assert!(h.query_by_label("Left align text").is_none());
    click(&mut h, "Bottom align text");
    assert_eq!(para(&text(h.state(), id)).align, TextAlign::Right);
    click(&mut h, "Top align text");
    assert_eq!(para(&text(h.state(), id)).align, TextAlign::Left);
    for align in ALIGNS {
        let (level, upright) = (align_look(align, false), align_look(align, true));
        assert_eq!(level.0, upright.0);
        for icon in [level.1, upright.1] {
            assert!(crate::icon_data::ICONS.iter().any(|(name, _)| *name == icon), "{icon}");
        }
    }
}
