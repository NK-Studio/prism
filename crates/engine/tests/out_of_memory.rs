//! Out of memory is an error, never a crash (#212): with an allocation limit lower than an
//! operation needs, every command that makes large buffers returns `Err` and leaves the document
//! exactly as it was, without a history step.
#![allow(clippy::unwrap_used)]

use prism_engine::Session;
use prism_raster::memory::with_limit;
use serde_json::{Value, json};

/// Less than one tile: nothing that writes pixels fits.
const TINY: u64 = 1000;

/// An unaligned 600×600 document at `depth`: a white Background and a pixel layer with a masked
/// red square on it, and a selection, with the square on the clipboard.
fn session(depth: u32) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 600, "height": 600, "depth": depth, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("select.rect", json!({"x": 30, "y": 40, "width": 300, "height": 300})).unwrap();
    s.execute("edit.fill", json!({"contents": "color", "color": "#ff0000"})).unwrap();
    s.execute("edit.copy", json!({})).unwrap();
    s
}

/// Runs `id` out of memory and checks that only an error comes of it; then that it works with
/// memory to spare.
fn check(s: &mut Session, id: &str, params: Value) {
    let before = s.active().unwrap().clone();
    let docs = s.documents().len();
    let err = with_limit(TINY, || s.execute(id, params.clone())).expect_err(&format!("{id} {params} ran without memory")).to_string();
    assert!(err.contains("not enough memory"), "{id} {params}: {err}");
    let after = s.active().unwrap();
    assert_eq!(s.documents().len(), docs, "{id}");
    assert!(*after.doc == *before.doc, "{id} {params} changed the document");
    assert_eq!((after.history.past_len(), after.revision, after.active_layer), (before.history.past_len(), before.revision, before.active_layer), "{id}");
    s.execute(id, params.clone()).unwrap_or_else(|e| panic!("{id} {params} with memory: {e}"));
}

#[test]
fn every_large_edit_is_refused_without_a_trace() {
    let quad = json!([[10, 10], [500, 20], [480, 500], [0, 490]]);
    let cases = [
        ("edit.paste", json!({"center": [301, 299]})),
        ("edit.pasteSpecial.pasteInto", json!({"center": [301, 299]})),
        ("edit.pasteSpecial.pasteOutside", json!({"center": [301, 299]})),
        ("edit.clear", json!({})),
        ("edit.cut", json!({})),
        ("edit.fill", json!({"contents": "white"})),
        ("edit.fill", json!({"contents": "history", "state": 2})),
        ("edit.fill", json!({"contents": "contentAware"})),
        ("edit.transform", json!({"quad": quad})),
        ("edit.transform", json!({"matrix": [3, 0, 0, 3, 1, 1]})),
        ("image.canvasSize", json!({"width": 801, "height": 701})),
        ("image.imageSize", json!({"width": 900})),
        ("image.imageSize", json!({"width": 1200, "resample": "preserveDetails"})),
        ("image.crop", json!({"x": 5, "y": 5, "width": 400, "height": 400})),
        ("image.trim", json!({"basedOn": "topLeft"})),
        ("paint.stroke", json!({"points": [[50, 50], [300, 300]], "size": 40, "erase": true})),
        ("paint.stroke", json!({"points": [[50, 50], [300, 300]], "size": 40})),
        ("paint.magicEraser", json!({"x": 100, "y": 100})),
        ("paint.backgroundEraser", json!({"points": [[50, 50], [300, 300]], "size": 40})),
        ("paint.bucket", json!({"x": 100, "y": 100, "color": "#00ff00"})),
        ("paint.gradient", json!({"from": [50, 50], "to": [300, 300]})),
    ];
    for depth in [8, 32] {
        for (id, params) in cases.clone() {
            check(&mut session(depth), id, params);
        }
    }
}

/// Masks and channels go through paths of their own.
#[test]
fn a_targeted_mask_is_refused_too() {
    for (id, params) in [
        ("edit.paste", json!({"target": "mask"})),
        ("edit.fill", json!({"contents": "black", "target": "mask"})),
        ("edit.clear", json!({"target": "mask"})),
        ("edit.transform", json!({"matrix": [1, 0, 0, 1, 7, 7], "target": "mask"})),
    ] {
        let mut s = session(8);
        s.execute("layer.layerMask.revealSelection", json!({})).unwrap();
        s.execute("select.rect", json!({"x": 30, "y": 40, "width": 300, "height": 300})).unwrap();
        s.execute("layer.layerMask.linked", json!({"linked": false})).unwrap();
        check(&mut s, id, params);
    }
}

#[test]
fn a_new_document_from_the_clipboard_is_refused() {
    let mut s = session(8);
    s.execute("file.close", json!({"force": true})).unwrap();
    assert!(s.documents().is_empty());
    let e = with_limit(TINY, || s.execute("edit.paste", json!({}))).unwrap_err().to_string();
    assert!(e.contains("not enough memory"), "{e}");
    assert!(s.documents().is_empty());
}

/// Saving leaves the file already there alone; opening adds no document.
#[test]
fn save_and_import_are_refused() {
    let dir = std::env::temp_dir().join(format!("prism-oom-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for depth in [8, 32] {
        for ext in ["prism", "psd", "psb", "png", "tif", "jpg", "exr"] {
            let mut s = session(depth);
            let path = dir.join(format!("a{depth}.{ext}")).to_string_lossy().into_owned();
            std::fs::write(&path, b"before").unwrap();
            check_save(&mut s, &path);
            s.execute("file.saveACopy", json!({"path": path})).unwrap();
            let before = s.active().unwrap().clone();
            let e = with_limit(TINY, || open(&mut s, &path)).expect_err(ext).to_string();
            assert!(e.contains("not enough memory"), "open {ext}: {e}");
            assert_eq!(s.documents().len(), 1);
            assert!(*s.active().unwrap().doc == *before.doc);
            open(&mut s, &path).unwrap_or_else(|e| panic!("open {ext}: {e}"));
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// File › Open, as the shell runs it.
fn open(s: &mut Session, path: &str) -> prism_engine::Result<Value> {
    prism_engine::file_cmds::open_bytes_as(s, path, &std::fs::read(path).unwrap(), None, Some(path.to_string()))
}

fn check_save(s: &mut Session, path: &str) {
    let before = s.active().unwrap().clone();
    let e = with_limit(TINY, || s.execute("file.saveACopy", json!({"path": path}))).expect_err(path).to_string();
    assert!(e.contains("not enough memory"), "save {path}: {e}");
    assert_eq!(std::fs::read(path).unwrap(), b"before", "the old file stays");
    let after = s.active().unwrap();
    assert!(*after.doc == *before.doc);
    assert_eq!(after.history.past_len(), before.history.past_len());
}
