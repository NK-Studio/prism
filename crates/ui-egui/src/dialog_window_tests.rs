//! The harness for "a dialog is a window" (`doc/Spec.1.7.0.md` WN-01, `AGENTS.md`): new dialogs
//! can't be drawn as an overlay inside the main window.

use crate::PrismApp;
use crate::dialogs::{IN_WINDOW, blocks_host, floats};
use crate::state::{Dialog, DialogKind};
use serde_json::{Value, json};

fn app(layers: usize) -> PrismApp {
    let mut s = prism_engine::Session::new();
    s.execute("file.new", json!({"width": 32, "height": 24, "depth": 32})).unwrap();
    for _ in 1..layers {
        s.execute("layer.new.layer", json!({})).unwrap();
    }
    PrismApp::new(s, crate::Services::default())
}

fn command(fields: Value) -> Dialog {
    let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
    let Value::Object(fields) = fields else { panic!("an object") };
    app.ui.open_dialog(DialogKind::Command, fields);
    app.ui.dialogs.pop().unwrap()
}

#[test]
fn a_new_dialog_is_a_window_of_its_own() {
    // Whatever marks itself in a way the in-window list doesn't know is a window.
    for fields in [
        json!({"__command": "some.command", "__label": "New Thing", "__somethingNew": true}),
        // Borrowing the parameter form's fields (for its canvas preview) doesn't make a dialog one.
        json!({"__command": "some.command", "__somethingNew": true, "__filter": true, "__preview": true}),
    ] {
        let d = command(fields.clone());
        assert!(floats(&d), "{fields}");
    }
}

#[test]
fn the_bit_depth_dialogs_are_app_modal_windows() {
    for layers in [1, 2] {
        let mut app = app(layers);
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        crate::menus::invoke(&mut app, &ctx, "image.mode.bits8", json!({})).unwrap();
        let d = app.ui.dialogs.last().unwrap();
        assert!(floats(d), "{layers} layers: {:?}", d.fields);
        assert!(blocks_host(&app, &ctx), "{layers} layers");
    }
}

/// The dialogs from before the rule, once drawn inside the main window.
#[test]
fn the_old_dialogs_are_app_modal_windows_too() {
    let mut app = app(1);
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let id = crate::filter_dialog::open(&mut app, "filter.blur.gaussianBlur").unwrap();
    let d = app.ui.dialogs.iter().find(|d| d.id == id).unwrap();
    assert!(floats(d) && crate::native_dialogs::own_window(d), "{:?}", d.fields);
    assert!(blocks_host(&app, &ctx));
    for fields in [
        json!({"__command": "layer.flattenImage", "__label": "Flatten Image"}),
        json!({"__command": "edit.fill", "__fill": true}),
        json!({"__export": true}),
        json!({"__colorPicker": "foreground"}),
    ] {
        assert!(floats(&command(fields.clone())), "{fields}");
    }
    for kind in [DialogKind::About, DialogKind::Error] {
        let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        app.ui.open_dialog(kind, serde_json::Map::new());
        assert!(floats(app.ui.dialogs.last().unwrap()));
    }
}

/// The list of dialogs still drawn inside the main window is frozen, and now empty.
#[test]
fn the_in_window_list_only_shrinks() {
    const FROZEN: &[&str] = &[];
    for (name, _) in IN_WINDOW {
        assert!(FROZEN.contains(name), "`{name}`: a new dialog is a window of its own (floating_window); don't add it to IN_WINDOW");
    }
}

/// Drawing an `egui::Window` or `egui::Modal` yourself would get round [`floats`]. These are the
/// ones that predate the rule.
#[test]
fn no_new_overlay_windows_are_drawn_by_hand() {
    const OLD: &[(&str, usize)] = &[
        ("analysis_ui.rs", 2),
        ("brush_panel.rs", 1),
        ("camera_raw_scope_ui.rs", 1),
        ("dialogs.rs", 1),
        ("discard_ui.rs", 1),
        ("floating_window.rs", 1),
        ("gpu_status.rs", 1),
        ("jobs_ui.rs", 1),
        ("lib.rs", 2),
        ("preset_panels.rs", 1),
        ("tiff_options_ui.rs", 1),
        ("tool_sliders.rs", 1),
        ("type_panels_ui.rs", 3),
        ("workspace_ui.rs", 1),
    ];
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, usize)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                walk(&path, root, out);
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") && !name.contains("tests/") {
                let text = std::fs::read_to_string(&path).unwrap();
                let count = ["egui::Window::new(", "egui::Modal::new("].iter().map(|p| text.matches(p).count()).sum::<usize>();
                if count > 0 {
                    out.push((name, count));
                }
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    walk(&root, &root, &mut found);
    for (file, count) in found {
        let old = OLD.iter().find(|o| o.0 == file).map_or(0, |o| o.1);
        assert!(
            count <= old,
            "{file}: {count} hand-drawn egui windows (was {old}). A dialog is a window of its own: open it through `dialogs` / `floating_window`"
        );
    }
}
