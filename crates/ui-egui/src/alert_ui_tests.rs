use egui::Modifiers;
use prism_doc::LayerId;

use super::*;
use crate::canvas::{ToolEvent, tool_event};

/// A 100×100 document: the white Background under a red-filled layer, which is active.
fn app() -> PrismApp {
    let mut app = PrismApp::new(prism_engine::Session::new(), Default::default());
    app.run("file.new", json!({"width": 100, "height": 100})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    app.run("edit.fill", json!({"color": "#ff0000"})).unwrap();
    app.ui.extras.snap = false;
    app.ui.tool_options.move_auto_select = false;
    app
}

fn ellipse() -> PrismApp {
    let mut app = app();
    app.run("shape.create", json!({"kind": "ellipse", "rect": [10, 10, 60, 60], "fill": "#ff0000"})).unwrap();
    app.run("select.rect", json!({"x": 20, "y": 20, "width": 30, "height": 30})).unwrap();
    app
}

fn steps(app: &PrismApp) -> usize {
    app.session.active().unwrap().history.past_len()
}

fn layer(app: &PrismApp) -> LayerId {
    app.session.active().unwrap().active_layer.unwrap()
}

/// The message of the alert on screen; closes it.
fn answer(app: &mut PrismApp) -> Option<String> {
    let d = app.ui.dialogs.iter().find(|d| owns(&d.fields)).cloned()?;
    assert_eq!(app.ui.dialogs.iter().filter(|d| owns(&d.fields)).count(), 1);
    app.ui.close_dialog(d.id);
    d.fields.get("message").and_then(Value::as_str).map(str::to_string)
}

fn click(app: &mut PrismApp, x: f64, y: f64) {
    tool_event(app, ToolEvent::Down { x, y, pressure: 1.0 }, Modifiers::NONE);
    tool_event(app, ToolEvent::Up { x, y }, Modifiers::NONE);
}

fn drag(app: &mut PrismApp, from: [f64; 2], to: [f64; 2]) {
    tool_event(app, ToolEvent::Down { x: from[0], y: from[1], pressure: 1.0 }, Modifiers::NONE);
    tool_event(app, ToolEvent::Move { x: to[0], y: to[1], pressure: 1.0 }, Modifiers::NONE);
    tool_event(app, ToolEvent::Up { x: to[0], y: to[1] }, Modifiers::NONE);
}

const ELLIPSE: &str = "Could not use the ellipse tool because the content of the layer is not directly editable.";

#[test]
fn deleting_part_of_a_shape_alerts_and_changes_nothing() {
    let ctx = egui::Context::default();
    for menu in [false, true] {
        let mut app = ellipse();
        let before = steps(&app);
        if menu {
            let _ = crate::menus::invoke(&mut app, &ctx, "edit.clear", json!({}));
        } else {
            crate::shortcut_dispatch::dispatch(&mut app, &ctx, "edit.clear");
        }
        assert!(app.ui.status_error && app.ui.status == ELLIPSE, "{}", app.ui.status);
        assert_eq!(answer(&mut app).as_deref(), Some(ELLIPSE));
        assert_eq!(steps(&app), before);
    }
}

#[test]
fn a_command_the_menu_greys_out_explains_itself_from_the_keyboard() {
    let mut app = ellipse();
    crate::shortcut_dispatch::dispatch(&mut app, &egui::Context::default(), "edit.cut");
    assert_eq!(answer(&mut app).unwrap(), "Could not complete the command because the content of the layer is not directly editable.");
    // Merely unavailable commands keep to the status bar.
    app.run("select.deselect", json!({})).unwrap();
    crate::shortcut_dispatch::dispatch(&mut app, &egui::Context::default(), "select.inverse");
    assert!(app.ui.status_error);
    assert_eq!(answer(&mut app), None);
}

#[test]
fn the_delete_key_shows_the_alert_and_enter_closes_it() {
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_eframe(|cc| {
        PrismApp::setup_context(&cc.egui_ctx, crate::theme::ThemeKind::ALL[0]);
        ellipse()
    });
    h.run_steps(4);
    let before = steps(h.state());
    h.key_press(egui::Key::Delete);
    h.run_steps(4);
    assert_eq!(h.state().ui.dialogs.iter().filter(|d| owns(&d.fields)).count(), 1);
    assert!(crate::dialogs::title(&h.state().ui.dialogs[0]) == "Prism");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.state().ui.dialogs.is_empty());
    assert_eq!(steps(h.state()), before);
}

#[test]
fn tools_are_refused_at_the_press() {
    const TOOLS: &[(Tool, &str)] = &[
        (Tool::Brush, "the brush tool"),
        (Tool::Pencil, "the pencil"),
        (Tool::Eraser, "the eraser"),
        (Tool::MixerBrush, "the Mixer Brush tool"),
        (Tool::MagicEraser, "the magic eraser"),
        (Tool::BackgroundEraser, "the background eraser"),
        (Tool::PaintBucket, "the paint bucket"),
        (Tool::PatternStamp, "the pattern stamp"),
        (Tool::SpotHealing, "the spot healing brush"),
        (Tool::HistoryBrush, "the history brush"),
        (Tool::RedEye, "the red eye removal tool"),
        (Tool::Blur, "the blur tool"),
        (Tool::Sharpen, "the sharpen tool"),
        (Tool::Smudge, "the smudge tool"),
        (Tool::Dodge, "the dodge tool"),
        (Tool::Burn, "the burn tool"),
        (Tool::Sponge, "the sponge tool"),
    ];
    for &(tool, name) in TOOLS {
        let mut app = app();
        app.ui.tool = tool;
        let id = layer(&app);
        let bg = app.session.active().unwrap().doc.layers[0].id;
        let check = |app: &mut PrismApp, why: &str| {
            let before = steps(app);
            click(app, 30.0, 30.0);
            assert_eq!(answer(app).unwrap_or_default(), format!("Could not use {name} because {why}."), "{tool:?}");
            assert!(app.drag.is_none() && app.live_stroke.is_none() && steps(app) == before, "{tool:?}: nothing painted");
        };
        app.session.execute("layer.setProps", json!({"layer": id.0, "visible": false})).unwrap();
        check(&mut app, "the target layer is hidden");
        app.session.execute("layer.setProps", json!({"layer": id.0, "visible": true, "locks": {"pixels": true}})).unwrap();
        check(&mut app, "the layer is locked");
        app.session.execute("layer.setProps", json!({"layer": id.0, "locks": {"pixels": false}})).unwrap();
        app.session.execute("layer.select", json!({"layer": bg.0, "mode": "add"})).unwrap();
        check(&mut app, "more than one layer is selected");
        app.session.execute("select.deselectLayers", json!({})).unwrap();
        check(&mut app, "no layers are selected");
        app.session.execute("layer.select", json!({"layer": id.0})).unwrap();
        app.session.execute("layer.new.group", json!({})).unwrap();
        check(&mut app, "the pixels in a group cannot be edited without merging the group");
    }
}

/// Photoshop paints an adjustment layer's mask with the paint tools, without the mask being
/// targeted; one without a mask gets one. The live gradient paints the mask too, not a new layer.
#[test]
fn the_paint_tools_paint_an_adjustment_layers_mask() {
    for (tool, classic) in
        [(Tool::Brush, false), (Tool::Pencil, false), (Tool::Eraser, false), (Tool::PaintBucket, false), (Tool::Gradient, false), (Tool::Gradient, true)]
    {
        for masked in [true, false] {
            let mut app = app();
            let id = LayerId(app.run("layer.newAdjustmentLayer.invert", json!({})).unwrap()["layer"].as_u64().unwrap());
            if !masked {
                app.run("layer.layerMask.delete", json!({})).unwrap();
            }
            app.session.tools.foreground = [0.0, 0.0, 0.0, 1.0];
            app.session.tools.background = [0.0, 0.0, 0.0, 1.0];
            app.ui.tool = tool;
            app.ui.tool_options.gradient_classic = classic;
            assert_eq!(crate::canvas::paint_target(&app), json!("mask"));
            assert_eq!(crate::canvas::layer_target(&app), json!("pixels"), "Free Transform moves the whole layer");
            let (before, layers) = (steps(&app), app.session.active().unwrap().doc.layers.len());
            if tool == Tool::PaintBucket {
                click(&mut app, 50.0, 50.0);
            } else {
                drag(&mut app, [10.0, 50.0], [90.0, 50.0]);
            }
            assert_eq!(answer(&mut app), None, "{tool:?}");
            let st = app.session.active().unwrap();
            let mask = st.doc.layer(id).unwrap().mask.as_ref().unwrap_or_else(|| panic!("{tool:?}: no mask"));
            assert!(mask.value(50, 50) < 0.5, "{tool:?} classic {classic} masked {masked}");
            assert_eq!(st.doc.layers.len(), layers, "{tool:?}: no new layer");
            assert_eq!(steps(&app), before + 1, "{tool:?}");
        }
    }
}

/// Lock All keeps the mask from being painted: the press alerts and nothing is painted, on a
/// targeted mask and on an adjustment layer's.
#[test]
fn a_fully_locked_layers_mask_alerts_at_the_press() {
    for (tool, name) in [(Tool::Brush, "the brush tool"), (Tool::PaintBucket, "the paint bucket"), (Tool::Gradient, "the gradient tool")] {
        for adjustment in [false, true] {
            let mut app = app();
            if adjustment {
                app.run("layer.newAdjustmentLayer.invert", json!({})).unwrap();
            } else {
                app.ui.mask_target = true;
            }
            app.run("layer.layerMask.revealAll", json!({})).unwrap();
            let id = layer(&app);
            app.run("layer.setProps", json!({"layer": id.0, "locks": {"all": true}})).unwrap();
            app.ui.tool = tool;
            assert_eq!(crate::canvas::paint_target(&app), json!("mask"));
            let before = steps(&app);
            click(&mut app, 30.0, 30.0);
            assert_eq!(answer(&mut app).unwrap_or_default(), format!("Could not use {name} because the layer is locked."), "{tool:?} {adjustment}");
            assert!(app.drag.is_none() && app.live_stroke.is_none() && steps(&app) == before, "{tool:?}: nothing painted");
        }
    }
}

#[test]
fn reading_tools_need_one_layer_unless_they_sample_them_all() {
    let mut app = app();
    app.session.execute("layer.new.group", json!({})).unwrap();
    for (tool, name) in [(Tool::MagicWand, "the magic wand"), (Tool::QuickSelection, "the Quick Selection")] {
        app.ui.tool = tool;
        app.ui.tool_options.sample_all_layers = false;
        click(&mut app, 30.0, 30.0);
        assert_eq!(answer(&mut app).unwrap_or_default(), format!("Could not use {name} because the target is a group."));
        app.ui.tool_options.sample_all_layers = true;
        click(&mut app, 30.0, 30.0);
        assert_eq!(answer(&mut app), None, "{tool:?}");
    }
}

#[test]
fn a_vector_layer_still_offers_to_rasterize() {
    let mut app = ellipse();
    app.ui.tool = Tool::Brush;
    click(&mut app, 30.0, 30.0);
    assert_eq!(answer(&mut app), None);
    assert!(app.ui.dialogs.iter().any(|d| crate::rasterize_prompt::owns(&d.fields)));
}

#[test]
fn cloning_needs_a_source() {
    let mut app = app();
    app.ui.tool = Tool::CloneStamp;
    click(&mut app, 30.0, 30.0);
    let m = answer(&mut app).unwrap();
    assert!(m.starts_with("Could not use the clone stamp tool because the area to clone has not been defined ("), "{m}");
    app.ui.tool = Tool::Healing;
    click(&mut app, 30.0, 30.0);
    assert!(answer(&mut app).unwrap().ends_with("to define a source point to be used to repair the image."));
    tool_event(&mut app, ToolEvent::Down { x: 10.0, y: 10.0, pressure: 1.0 }, Modifiers::ALT);
    click(&mut app, 30.0, 30.0);
    assert_eq!(answer(&mut app), None);
}

#[test]
fn a_locked_layer_is_not_nudged() {
    let mut app = app();
    let id = layer(&app);
    app.ui.tool = Tool::Move;
    app.run("layer.setProps", json!({"layer": id.0, "locks": {"position": true}})).unwrap();
    let before = steps(&app);
    crate::move_mods::nudge(&mut app, 1.0, 0.0, false);
    assert_eq!(answer(&mut app).unwrap(), "Could not nudge the data because the layer is locked.");
    drag(&mut app, [30.0, 30.0], [50.0, 30.0]);
    assert_eq!(answer(&mut app).unwrap(), "Could not use the move tool because the layer is locked.");
    assert_eq!(steps(&app), before);
}

#[test]
fn dragging_the_background_offers_to_convert_it() {
    let mut app = app();
    let bg = app.session.active().unwrap().doc.layers[0].id;
    app.run("layer.select", json!({"layer": bg.0})).unwrap();
    app.ui.tool = Tool::Move;
    click(&mut app, 30.0, 30.0);
    assert!(app.ui.dialogs.is_empty(), "a click only selects");
    let before = steps(&app);
    drag(&mut app, [30.0, 30.0], [50.0, 30.0]);
    assert_eq!(steps(&app), before);
    let d = app.ui.dialogs.last().cloned().expect("the question");
    assert_eq!(buttons(&d.fields), ("Convert to Normal Layer", Some("Cancel")));
    crate::dialogs::confirm(&mut app, d.id).unwrap();
    let st = app.session.active().unwrap();
    assert!(!prism_engine::extra_cmds::is_background(&st.doc.layers[0]) && app.ui.dialogs.is_empty());
    drag(&mut app, [30.0, 30.0], [50.0, 30.0]);
    assert!(app.ui.dialogs.is_empty(), "now it moves");
}

#[test]
fn an_empty_layer_gives_filters_and_adjustments_nothing() {
    let ctx = egui::Context::default();
    let mut app = app();
    app.run("select.rect", json!({"x": 0, "y": 0, "width": 20, "height": 20})).unwrap();
    app.run("edit.clear", json!({})).unwrap();
    let ask = |app: &mut PrismApp, id: &str, shortcut: bool| {
        if shortcut {
            crate::shortcut_dispatch::dispatch(app, &ctx, id);
        } else {
            let _ = crate::menus::invoke(app, &ctx, id, json!({}));
        }
        let m = answer(app);
        app.ui.dialogs.clear();
        m
    };
    app.run("select.rect", json!({"x": 2, "y": 2, "width": 10, "height": 10})).unwrap();
    assert_eq!(ask(&mut app, "filter.blur.gaussianBlur", false), None, "the rest of the layer has pixels");
    app.run("select.deselect", json!({})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    for shortcut in [false, true] {
        let mut ask = |id: &str| ask(&mut app, id, shortcut).unwrap_or_default();
        assert_eq!(ask("image.adjustments.invert"), "Could not complete the command because the active layer is empty.");
        assert_eq!(ask("image.adjustments.levels"), "Could not complete the command because the active layer is empty.");
        assert_eq!(ask("image.adjustments.equalize"), "Could not complete the Equalize command because the active layer is empty.");
        assert_eq!(ask("filter.blur.gaussianBlur"), "Could not complete the Gaussian Blur command because the selected area is empty.");
        assert_eq!(ask("edit.freeTransform"), "Could not complete the command because the initial bounding rectangle is empty.");
        assert_eq!(ask("edit.copy"), "Could not complete the command because the selected area is empty.");
    }
    assert_eq!(ask(&mut app, "filter.render.clouds", false), None, "Clouds makes pixels");
}

#[test]
fn a_selection_command_that_selects_nothing_warns() {
    let mut app = app();
    app.run("select.all", json!({})).unwrap();
    app.run("select.inverse", json!({})).unwrap();
    assert_eq!(answer(&mut app).as_deref(), Some(NO_PIXELS));
    app.run("select.rect", json!({"x": 10, "y": 10, "width": 20, "height": 20})).unwrap();
    assert_eq!(answer(&mut app), None);
    app.run("select.rect", json!({"x": 50, "y": 50, "width": 20, "height": 20, "mode": "intersect"})).unwrap();
    assert_eq!(answer(&mut app).as_deref(), Some(NO_PIXELS));
    app.run("select.rect", json!({"x": 40, "y": 40, "width": 20, "height": 20})).unwrap();
    app.run("select.modify.feather", json!({"radius": 20})).unwrap();
    assert_eq!(answer(&mut app).as_deref(), Some(FAINT));
    // Don't show again.
    app.run("select.all", json!({})).unwrap();
    app.run("select.inverse", json!({})).unwrap();
    let id = app.ui.dialogs[0].id;
    app.ui.dialog_mut(id).unwrap().fields.insert(DONT_SHOW.into(), json!(true));
    crate::dialogs::confirm(&mut app, id).unwrap();
    app.run("select.all", json!({})).unwrap();
    app.run("select.inverse", json!({})).unwrap();
    assert!(app.ui.dialogs.is_empty());
    // Until Preferences › General resets it.
    assert!(any_silenced(&app));
    reset_silenced(&mut app);
    app.run("select.all", json!({})).unwrap();
    app.run("select.inverse", json!({})).unwrap();
    assert_eq!(answer(&mut app).as_deref(), Some(NO_PIXELS));
}

#[test]
fn automation_gets_the_error_without_a_dialog() {
    let ctx = egui::Context::default();
    let mut app = ellipse();
    let send = |app: &mut PrismApp, method: &str| {
        let (req, _rx) = crate::control::ControlRequest::new(method, json!({"command": "edit.clear"}));
        crate::control::handle(app, &ctx, &req);
    };
    send(&mut app, "engine.execute");
    assert_eq!(app.ui.status, ELLIPSE);
    assert!(app.ui.dialogs.is_empty() && !app.alerts_muted);
    // A menu click by automation behaves like the user's.
    send(&mut app, "ui.menu.invoke");
    assert_eq!(answer(&mut app).as_deref(), Some(ELLIPSE));
}

/// Every alert reads as one Korean sentence: no English part is left in it.
#[test]
fn alerts_are_translated_whole() {
    let ko = crate::i18n::Lang::from_code("ko").unwrap();
    crate::i18n::with_language(ko, || {
        assert_eq!(shown(ELLIPSE), "레이어의 내용을 직접 편집할 수 없으므로 타원 도구를 사용할 수 없습니다.");
        assert_eq!(
            shown("Could not complete the Gaussian Blur command because the selected area is empty."),
            "선택한 영역이 비어 있으므로 가우시안 흐림 효과 명령을 완료할 수 없습니다."
        );
        assert_eq!(shown(&refusal::text("use the pencil", "the layer \"A\" is locked")), "\"A\" 레이어가 잠겨 있으므로 연필 도구를 사용할 수 없습니다.");
        let reasons = [
            refusal::HIDDEN,
            refusal::LOCKED,
            refusal::NO_LAYER,
            refusal::SEVERAL,
            refusal::GROUP,
            refusal::GROUP_TARGET,
            refusal::TYPE,
            refusal::SMART,
            refusal::NOT_EDITABLE,
            refusal::EMPTY_AREA,
            refusal::EMPTY_LAYER,
            refusal::EMPTY_BOUNDS,
        ];
        let english = |s: &str| s.chars().any(|c| c.is_ascii_alphabetic());
        for why in reasons {
            let m = shown(&refusal::text(refusal::COMMAND, why));
            assert!(!english(&m), "{m}");
        }
        let mut app = app();
        app.run("select.deselectLayers", json!({})).unwrap();
        for tool in Tool::ALL {
            if let Some(m) = press(&app, tool) {
                let m = shown(&m).replace("Alt", "").replace("Option", "");
                assert!(!english(&m), "{tool:?}: {m}");
            }
        }
        for m in [NO_PIXELS, FAINT, BACKGROUND, no_source(Tool::Healing), "Convert to Normal Layer"] {
            assert!(crate::i18n::has(ko, m), "{m}");
        }
        for k in crate::rasterize_prompt::Kind::ALL {
            assert!(crate::i18n::has(ko, k.message()), "{k:?}");
        }
        assert_eq!(shown("Saved a.psd"), "Saved a.psd", "other status text is left alone");
    });
}

/// Run explicitly for visual QA: the alerts over the window, in English and Korean.
#[test]
#[ignore = "writes target/alerts/*.png for visual inspection"]
fn write_alert_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/alerts");
    std::fs::create_dir_all(&out).unwrap();
    for (code, theme) in [("ko", crate::theme::ThemeKind::ProMedium), ("en", crate::theme::ThemeKind::ProMedium), ("ko", crate::theme::ThemeKind::StudioLight)]
    {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 760.0)).wgpu().build_eframe(|cc| {
            PrismApp::setup_context(&cc.egui_ctx, theme);
            let mut app = ellipse();
            app.run("prefs.set", json!({"values": {"interface.language": code}})).unwrap();
            app
        });
        let ctx = h.ctx.clone();
        h.state_mut().set_theme(&ctx, theme);
        h.run_steps(8);
        h.key_press(egui::Key::Delete);
        let long = "Could not use the type tool because the pixels in a type layer cannot be edited without first rasterizing the layer.";
        for (name, kind, text) in [
            ("shape", Kind::Refused, ""),
            ("type", Kind::Refused, long),
            ("nopixels", Kind::Warning, NO_PIXELS),
            ("faint", Kind::Warning, FAINT),
            ("background", Kind::Background, BACKGROUND),
        ] {
            if !text.is_empty() {
                h.state_mut().ui.dialogs.clear();
                open(h.state_mut(), kind, text);
            }
            h.run_steps(8);
            h.render().unwrap().save(out.join(format!("{code}-{theme:?}-{name}.png"))).unwrap();
        }
        h.state_mut().ui.dialogs.clear();
        crate::prefs_ui::open_preferences(h.state_mut(), "general");
        h.run_steps(8);
        h.render().unwrap().save(out.join(format!("{code}-{theme:?}-preferences.png"))).unwrap();
    }
}
