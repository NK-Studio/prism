use std::cell::RefCell;
use std::rc::Rc;

use egui_kittest::kittest::Queryable;

use super::*;
use crate::Services;

type Written = Rc<RefCell<Vec<(String, ExportSettings)>>>;

/// An app with one 8×8 document without a Background layer, an exporter that records what it was
/// asked for, and a writer that fails while `fail` is set.
fn app() -> (PrismApp, Written, Rc<RefCell<bool>>) {
    let (written, fail): (Written, Rc<RefCell<bool>>) = Default::default();
    let (w, broken) = (written.clone(), fail.clone());
    let services = Services {
        export: Some(Box::new(move |_doc: &prism_doc::Document, path: &str, s: &ExportSettings| {
            if !path.starts_with("estimate.") {
                w.borrow_mut().push((path.to_string(), s.clone()));
            }
            Ok((b"out".to_vec(), Vec::new()))
        })),
        write: Some(Box::new(move |_p: &str, _b: &[u8]| if *broken.borrow() { Err("the disk is full".into()) } else { Ok(()) })),
        ..Default::default()
    };
    let mut app = PrismApp::new(prism_engine::Session::new(), services);
    app.run("file.new", json!({"width": 8, "height": 8, "background": "transparent"})).unwrap();
    app.sync_views();
    (app, written, fail)
}

/// Saves as JPEG from the Save window; returns the JPEG Options dialog it opens.
fn save_jpeg(app: &mut PrismApp, extra: Value) -> u64 {
    crate::save_ui::open(app, false).unwrap();
    let d = app.ui.dialogs.last_mut().unwrap();
    for (k, v) in json!({"dir": "/work", "name": "logo", "format": "jpg"}).as_object().unwrap().iter().chain(extra.as_object().unwrap()) {
        d.fields.insert(k.clone(), v.clone());
    }
    let id = d.id;
    crate::dialogs::confirm(app, id).unwrap()["dialog"].as_u64().unwrap()
}

fn set(app: &mut PrismApp, id: u64, fields: Value) {
    app.ui.dialog_mut(id).unwrap().fields.extend(fields.as_object().unwrap().clone());
}

/// NV-8: Save As with JPEG opens JPEG Options in a window of its own; OK writes with its options,
/// beside the document, and the next JPEG starts on them.
#[test]
fn saving_a_jpeg_asks_for_its_options() {
    let (mut app, written, _) = app();
    let id = save_jpeg(&mut app, json!({"icc": false, "metadata": false}));
    assert!(written.borrow().is_empty(), "nothing is written before OK");
    let d = app.ui.dialogs.last().unwrap();
    assert!(owns(&d.fields) && crate::dialogs::floats(d));
    assert_eq!(crate::dialogs::title(d), "JPEG Options");
    set(&mut app, id, json!({"quality": 5, "matte": "black", "formatOption": "progressive", "scans": 4}));
    crate::dialogs::confirm(&mut app, id).unwrap();
    let (path, s) = written.borrow().last().cloned().unwrap();
    assert_eq!(path, "/work/logo.jpg");
    assert_eq!((s.jpeg_quality, s.jpeg_chroma_444, s.jpeg_format), (Some(42), false, JpegFormat::Progressive(4)));
    assert_eq!((s.matte, s.embed_icc, s.xmp_all), (Some([0.0; 3]), false, false));
    let st = app.session.active().unwrap();
    assert!(st.path.is_none(), "a JPEG never becomes the document's file");
    assert!(app.ui.dialogs.is_empty());
    let id = save_jpeg(&mut app, json!({}));
    let f = &app.ui.dialogs.last().unwrap().fields;
    assert_eq!((quality(f), text(f, "matte", ""), text(f, "formatOption", ""), number(f, "scans", 3, 3..=5)), (5, "black", "progressive", 4));
    // Cancel saves nothing.
    app.ui.close_dialog(id);
    assert_eq!(written.borrow().len(), 1);
}

#[test]
fn the_quality_scale_maps_onto_the_encoder() {
    let (app, ..) = app();
    let of = |fields: Value| settings(&app, fields.as_object().unwrap());
    for (q, encoder, full) in [(0, 1, false), (6, 51, false), (7, 59, true), (12, 100, true)] {
        let s = of(json!({"quality": q}));
        assert_eq!((s.jpeg_quality, s.jpeg_chroma_444), (Some(encoder), full), "{q}");
    }
    assert_eq!(of(json!({"quality": 1e9})).jpeg_quality, Some(100));
    assert_eq!(of(json!({"quality": "x", "scans": null, "formatOption": 3, "matte": "custom", "matteColor": "#é1234"})).matte, None);
    // Every number has exactly one name, and each name's number is one of its own.
    for q in 0..=12 {
        assert_eq!(LEVELS.iter().filter(|l| l.2.contains(&q)).count(), 1, "{q}");
    }
    assert!(LEVELS.iter().all(|l| l.2.contains(&l.1)));
}

/// A failed write keeps one window, with its choices and the reason, and OK can be pressed again.
#[test]
fn a_failed_save_can_be_retried() {
    let (mut app, written, fail) = app();
    let id = save_jpeg(&mut app, json!({}));
    set(&mut app, id, json!({"quality": 3}));
    *fail.borrow_mut() = true;
    assert!(crate::dialogs::confirm(&mut app, id).is_err());
    assert_eq!(app.ui.dialogs.len(), 1);
    let d = app.ui.dialogs.last().unwrap();
    assert_eq!((quality(&d.fields), text(&d.fields, "__error", "")), (3, "the disk is full"));
    let id = d.id;
    *fail.borrow_mut() = false;
    crate::dialogs::confirm(&mut app, id).unwrap();
    assert_eq!(written.borrow().len(), 2);
    assert!(app.ui.dialogs.is_empty());
}

/// The save goes to the document that asked, whatever tab is in front by then.
#[test]
fn the_save_stays_with_its_document() {
    let (mut app, written, _) = app();
    let asked = app.active_doc_id().unwrap();
    let id = save_jpeg(&mut app, json!({}));
    app.run("file.new", json!({"width": 4, "height": 4})).unwrap();
    crate::dialogs::confirm(&mut app, id).unwrap();
    assert_eq!(app.active_doc_id().unwrap(), asked);
    assert_eq!(written.borrow().len(), 1);
}

#[test]
fn the_controls_set_the_options() {
    let (app, ..) = app();
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(700.0, 700.0)).build_ui_state(|ui, app| crate::dialogs::show(app, ui.ctx()), app);
    PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
    h.run_steps(2);
    save_jpeg(h.state_mut(), json!({}));
    h.run_steps(3);
    h.get_by_label("Medium").click();
    h.run_steps(2);
    h.get_by_label("Progressive").click();
    h.run_steps(2);
    let f = h.state().ui.dialogs.last().unwrap().fields.clone();
    assert_eq!((quality(&f), text(&f, "formatOption", "")), (5, "progressive"));
    assert!(h.query_by_label_contains("Estimated size").is_some());
    h.get_by_label("OK").click();
    h.run_steps(2);
    assert!(h.state().ui.dialogs.is_empty());
}
