//! Window › Extensions › CLIP STUDIO Materials: a dockable extension panel (`PanelId::ClipStudio`)
//! for bringing CLIP STUDIO materials into Prism. It lists the sub-tools downloaded into the
//! installed CLIP STUDIO PAINT (`brush.cspLibrary.list`) by collection, with CLIP STUDIO's own
//! previews, and imports the checked ones (`brush.cspLibrary.import`) without a SUT export.
//! Layer materials (images, special rulers) are listed too and go into the open document as
//! layers (`layer.cspMaterial.import`); auto-action sets go into the Actions panel
//! (`actions.importLaf`).
//! Laid out like PAINT's Material palette: a folder tree (CLIP STUDIO's own folders, [`tree`])
//! beside the materials when the panel is wide, a folder menu above them when it is narrow.
//! A ready material can be dragged onto any document's canvas: a layer material lands centred
//! on the drop point, a brush or sub-tool is imported and selected. Double-click does the same.
//! Materials narrow by kind, search text and CLIP STUDIO's user tags, and show as a one-column
//! list or a two-column grid of larger previews.
//! Exported files (`.sut`, `.tool`, `.laf`) come in through Open Files…. Materials that are not
//! ready say why; the licence caveat stays visible. Nothing in CLIP STUDIO is changed.
use crate::{PrismApp, csp_download_ui::BUTTONS_W, dock_model::PanelId, icons, notices, theme::Tokens, widgets};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Which kinds of material the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KindFilter {
    #[default]
    All,
    /// Brushes, pens, erasers…: they show in the Brushes panel.
    Brushes,
    /// Fill, selection and other sub-tools: they import for the Clip Studio workspace.
    SubTools,
    /// Images and special rulers: they are added to the open document as layers.
    Layers,
    /// Auto-action sets: they import into the Actions panel.
    Actions,
    /// Gradients and gradient sets: they import into the Gradients panel.
    Gradients,
    /// Colour sets: they import into the Swatches panel.
    ColorSets,
    /// 3D figure poses: they become 3D figure layers.
    Poses,
}

/// How the materials are laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum View {
    /// One column of rows: preview, name, status.
    #[default]
    List,
    /// Two columns of cards with larger previews.
    Grid,
}

/// Panel state, readable and drivable through the control channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CspLibraryState {
    /// Checked material ids.
    pub selected: Vec<String>,
    /// The last `brush.cspLibrary.list` result.
    pub listing: Option<Value>,
    /// Why the last listing failed.
    pub error: Option<String>,
    /// Name filter (matches material and collection names).
    pub search: String,
    pub filter: KindFilter,
    /// User tags a material must all carry (its own or its collection's).
    pub tags: Vec<String>,
    /// The tag list is expanded.
    pub tags_open: bool,
    pub view: View,
    /// A CLIP STUDIO user data folder chosen by the user; the platform default otherwise.
    pub root: Option<String>,
    /// The folder shown: a CLIP STUDIO folder path, [`tree::FAVORITE`], or `None` for all.
    pub folder: Option<String>,
    /// Folders opened in the tree.
    pub expanded: Vec<String>,
    /// Width of the folder tree column (points; 0 = default).
    pub tree_width: f32,
    /// The licence notice is expanded.
    pub license_open: bool,
    /// Materials handed to CLIP STUDIO to download ([`crate::csp_download_ui`]).
    pub waiting: Vec<crate::csp_download_ui::Waiting>,
    #[serde(skip)]
    pub poll: crate::csp_download_ui::Poll,
    #[serde(skip)]
    pub asking: Option<crate::csp_download_ui::Asking>,
    /// Materials to open CLIP STUDIO for in the next frame.
    #[serde(skip)]
    pub go: Option<Vec<String>>,
}

/// Show the panel (Window › Extensions › CLIP STUDIO Materials) with a fresh listing.
pub fn open(app: &mut PrismApp) {
    let pro = crate::prefs_ui::layout(app) == crate::theme::Layout::Compact;
    crate::dock_model::toggle_panel(&mut app.ui, PanelId::ClipStudio, pro, Some(true));
    refresh(app);
}

/// Hide the panel's group.
pub fn close(app: &mut PrismApp) {
    let pro = crate::prefs_ui::layout(app) == crate::theme::Layout::Compact;
    crate::dock_model::toggle_panel(&mut app.ui, PanelId::ClipStudio, pro, Some(false));
}

pub fn refresh(app: &mut PrismApp) {
    let params = match &app.ui.csp_library.root {
        Some(root) => json!({ "root": root }),
        None => json!({}),
    };
    let result = app.session.execute("brush.cspLibrary.list", params);
    let state = &mut app.ui.csp_library;
    match result {
        Ok(listing) => {
            let pickable: Vec<&str> = materials(&listing).filter(|b| is_ready(b) || is_downloadable(b)).filter_map(|b| b["uuid"].as_str()).collect();
            state.selected.retain(|id| pickable.contains(&id.as_str()));
            state.listing = Some(listing);
            state.error = None;
        }
        Err(e) => {
            state.listing = None;
            state.selected.clear();
            state.error = Some(e.to_string());
        }
    }
}

/// Ask for a CLIP STUDIO user data folder, then list it.
fn choose_folder(app: &mut PrismApp) {
    let r = app.pick_folder(|app, dir| {
        app.ui.csp_library.root = Some(dir);
        app.ui.csp_library.selected.clear();
        crate::csp_download_ui::stop(app, |_| true);
        refresh(app);
        Ok(Value::Null)
    });
    report(app, r);
}

/// Exported CLIP STUDIO files (`.sut`, `.tool`, `.laf`) open like File › Open would.
fn open_files(app: &mut PrismApp) {
    let r = app.open_dialog_file();
    report(app, r);
}

fn report(app: &mut PrismApp, r: Result<Value, String>) {
    if let Err(e) = r.as_ref()
        && e != crate::file_dialog::CANCELLED
    {
        notices::error(app, format!("{}: {e}", tl!("CLIP STUDIO Materials")));
    }
}

pub(crate) mod tree;

/// A material being dragged out of the panel.
#[derive(Clone, Debug)]
struct MaterialDrag {
    uuid: String,
    name: String,
    layer: bool,
    action: bool,
    gradient: bool,
    color_set: bool,
    pose: bool,
}

pub(crate) fn materials(listing: &Value) -> impl Iterator<Item = &Value> {
    ["brushes", "layers", "actions", "gradients", "colorSets", "poses"].into_iter().flat_map(|k| listing[k].as_array().into_iter().flatten())
}

pub(crate) fn is_ready(b: &Value) -> bool {
    b["status"] == "ready"
}

/// Comes with PAINT and is still in the cloud: CLIP STUDIO can download it.
pub(crate) fn is_downloadable(b: &Value) -> bool {
    b["status"] == "inCloud"
}

fn is_sub_tool(b: &Value) -> bool {
    b["kind"] == "other_tool"
}

/// A layer material (image or special ruler), added to the document rather than the library.
fn is_layer(b: &Value) -> bool {
    b["kind"] == "image"
}

/// An auto-action set, imported into the Actions panel.
fn is_action(b: &Value) -> bool {
    b["kind"] == "auto_action"
}

/// A gradient sub-tool or gradient set, imported into the Gradients panel.
fn is_gradient(b: &Value) -> bool {
    b["kind"] == "gradation" || b["kind"] == "gradation_set"
}

/// A colour set, imported into the Swatches panel.
fn is_color_set(b: &Value) -> bool {
    b["kind"] == "color_set"
}

/// A 3D figure pose, added to the document as a 3D figure layer.
fn is_pose(b: &Value) -> bool {
    b["kind"] == "pose"
}

/// A hand pose: it poses the hands of a 3D figure.
fn is_hand_pose(b: &Value) -> bool {
    is_pose(b) && b["hand"].is_string()
}

fn is_ruler(b: &Value) -> bool {
    is_layer(b) && b["ruler"] == true
}

/// The brush group an import lands in (the collection name, as `brush.cspLibrary.import` picks).
fn group_of(b: &Value) -> &str {
    b["catalog"].as_str().map(str::trim).filter(|c| !c.is_empty()).unwrap_or("CLIP STUDIO")
}

/// Is a material of this name already in the brush library, in its collection's group?
fn in_library(app: &PrismApp, b: &Value) -> bool {
    if is_layer(b) || is_action(b) || is_gradient(b) || is_color_set(b) || is_pose(b) {
        return false;
    }
    let (Some(name), group) = (b["name"].as_str(), group_of(b)) else { return false };
    app.session.tools.presets.iter().any(|p| !p.builtin && p.name == name && p.group == group)
}

/// `b`'s user tags: its own, then its collection's (materials in a collection often have none).
fn tags_of<'a>(listing: &'a Value, b: &'a Value) -> Vec<&'a str> {
    let catalog = b["catalog"].as_str().unwrap_or_default();
    let collection = listing["catalogs"].as_array().into_iter().flatten().find(|c| !catalog.is_empty() && c["name"] == catalog);
    let mut tags: Vec<&str> = Vec::new();
    for tag in [Some(b), collection].into_iter().flatten().flat_map(|v| v["tags"].as_array().into_iter().flatten()).filter_map(Value::as_str) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags
}

/// Does `b` pass kind `filter`, the search text (name, collection or tag) and every chosen tag?
fn passes(state: &CspLibraryState, filter: KindFilter, listing: &Value, b: &Value) -> bool {
    let kind_ok = match filter {
        KindFilter::All => true,
        KindFilter::Brushes => !is_sub_tool(b) && !is_layer(b) && !is_action(b) && !is_gradient(b) && !is_color_set(b) && !is_pose(b),
        KindFilter::SubTools => is_sub_tool(b),
        KindFilter::Layers => is_layer(b),
        KindFilter::Actions => is_action(b),
        KindFilter::Gradients => is_gradient(b),
        KindFilter::ColorSets => is_color_set(b),
        KindFilter::Poses => is_pose(b),
    };
    if !kind_ok || !tree::contains(state.folder.as_deref(), b) {
        return false;
    }
    let tags = tags_of(listing, b);
    let needle = state.search.trim().to_lowercase();
    let text_ok = needle.is_empty()
        || [b["name"].as_str(), b["catalog"].as_str()].into_iter().flatten().chain(tags.iter().copied()).any(|s| s.to_lowercase().contains(&needle));
    text_ok && state.tags.iter().all(|t| tags.contains(&t.as_str()))
}

/// Does `b` pass every filter?
fn shown(state: &CspLibraryState, listing: &Value, b: &Value) -> bool {
    passes(state, state.filter, listing, b)
}

/// The tags of the materials the filters leave, most used first, with their counts. Chosen
/// tags always appear, so they can be cleared.
fn tag_counts(state: &CspLibraryState, listing: &Value) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = state.tags.iter().map(|t| (t.clone(), 0)).collect();
    for b in materials(listing).filter(|b| shown(state, listing, b)) {
        for tag in tags_of(listing, b) {
            match counts.iter_mut().find(|(t, _)| t == tag) {
                Some((_, n)) => *n += 1,
                None => counts.push((tag.to_string(), 1)),
            }
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    counts
}

/// Any material or collection in the listing carries a tag.
fn has_tags(listing: &Value) -> bool {
    let tagged = |v: &Value| v["tags"].as_array().is_some_and(|a| !a.is_empty());
    materials(listing).any(tagged) || listing["catalogs"].as_array().into_iter().flatten().any(tagged)
}

/// Add `tag` to the chosen tags, or remove it.
fn toggle_tag(state: &mut CspLibraryState, tag: &str) {
    if state.tags.iter().any(|t| t == tag) {
        state.tags.retain(|t| t != tag);
    } else {
        state.tags.push(tag.to_string());
    }
}

/// Report a finished import (synchronously or from its background job).
pub fn imported(app: &mut PrismApp, v: &Value) {
    let n = v["count"].as_u64().unwrap_or(0);
    let brushes = v["brushes"].as_u64().unwrap_or(0).min(n);
    // Sub-tools (fill, …) are not brushes: say where they went.
    app.ui.status = if brushes == n {
        crate::i18n::fmt(tl!("Imported {n} brushes from CLIP STUDIO"), &[("n", &n.to_string())])
    } else {
        crate::i18n::fmt(
            tl!("Imported {brushes} brushes and {tools} sub-tools from CLIP STUDIO; sub-tools are in the Clip Studio workspace"),
            &[("brushes", &brushes.to_string()), ("tools", &(n - brushes).to_string())],
        )
    };
    app.ui.status_error = false;
    if v["brushes"].as_u64().unwrap_or(0) > 0 {
        crate::brush_panel::reveal(app, crate::dock_model::PanelId::Brushes);
    }
    let mut warnings: Vec<String> = v["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect();
    for f in v["failed"].as_array().into_iter().flatten() {
        warnings.push(format!("{}: {}", tl!("Not imported"), f["error"].as_str().unwrap_or_default()));
    }
    notices::io_warnings(app, tl!("Imported from CLIP STUDIO"), &warnings);
    // Materials checked for download stay checked.
    let downloads = crate::csp_download_ui::checked(app);
    app.ui.csp_library.selected = downloads;
}

/// The listed materials `keep` accepts, by id.
pub(crate) fn ids_of(app: &PrismApp, keep: fn(&Value) -> bool) -> Vec<String> {
    app.ui
        .csp_library
        .listing
        .as_ref()
        .map(|l| materials(l).filter(|b| keep(b)).filter_map(|b| b["uuid"].as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// The checked materials that can be imported now.
fn checked_ready(app: &PrismApp) -> Vec<String> {
    let ready = ids_of(app, is_ready);
    app.ui.csp_library.selected.iter().filter(|id| ready.contains(id)).cloned().collect()
}

fn import_selected(app: &mut PrismApp) {
    let selected = checked_ready(app);
    if selected.is_empty() {
        return;
    }
    let (layer_ids, action_ids, gradient_ids, color_set_ids) =
        (ids_of(app, is_layer), ids_of(app, is_action), ids_of(app, is_gradient), ids_of(app, is_color_set));
    let pose_ids = ids_of(app, is_pose);
    let (poses, selected): (Vec<String>, Vec<String>) = selected.into_iter().partition(|id| pose_ids.contains(id));
    if !poses.is_empty() {
        add_poses(app, &poses, None);
    }
    let (color_sets, selected): (Vec<String>, Vec<String>) = selected.into_iter().partition(|id| color_set_ids.contains(id));
    if !color_sets.is_empty() {
        import_color_sets(app, &color_sets);
    }
    let (gradients, selected): (Vec<String>, Vec<String>) = selected.into_iter().partition(|id| gradient_ids.contains(id));
    let (actions, selected): (Vec<String>, Vec<String>) = selected.into_iter().partition(|id| action_ids.contains(id));
    if !gradients.is_empty() {
        import_gradients(app, &gradients);
    }
    let (layers, uuids): (Vec<String>, Vec<String>) = selected.into_iter().partition(|id| layer_ids.contains(id));
    if !actions.is_empty() {
        import_actions(app, &actions);
    }
    if !layers.is_empty() {
        add_layers(app, &layers);
    }
    if uuids.is_empty() {
        return;
    }
    let mut p = json!({ "uuids": uuids, "select": true });
    if let Some(root) = &app.ui.csp_library.root {
        p["root"] = json!(root);
    }
    match app.run("brush.cspLibrary.import", p) {
        Ok(v) if v.get("pending").is_none() => imported(app, &v),
        Ok(_) => {}
        Err(e) => notices::error(app, format!("{}: {e}", tl!("Import from CLIP STUDIO"))),
    }
}

/// Use one material where it was dropped (`target`), or on the active document: a layer
/// material is added centred on the drop point, a brush or sub-tool is imported and selected.
fn use_material(app: &mut PrismApp, ctx: &egui::Context, drag: &MaterialDrag, target: Option<crate::layer_transfer::CanvasDrop>) {
    if let Some(d) = &target {
        crate::layer_transfer::activate(app, ctx, d);
    }
    if drag.action {
        import_actions(app, std::slice::from_ref(&drag.uuid));
        return;
    }
    if drag.gradient {
        import_gradients(app, std::slice::from_ref(&drag.uuid));
        return;
    }
    if drag.color_set {
        import_color_sets(app, std::slice::from_ref(&drag.uuid));
        return;
    }
    if drag.pose {
        add_poses(app, std::slice::from_ref(&drag.uuid), target.map(|d| [d.at[0].round(), d.at[1].round()]));
        return;
    }
    let root = app.ui.csp_library.root.clone();
    let mut p = if drag.layer { json!({ "uuid": drag.uuid }) } else { json!({ "uuids": [drag.uuid], "select": true }) };
    if let Some(root) = root {
        p["root"] = json!(root);
    }
    if !drag.layer {
        match app.run("brush.cspLibrary.import", p) {
            Ok(v) if v.get("pending").is_none() => imported(app, &v),
            Ok(_) => {}
            Err(e) => notices::error(app, format!("{}: {e}", tl!("Import from CLIP STUDIO"))),
        }
        return;
    }
    if app.session.active().is_none() {
        notices::error(app, tl!("Open or create a document first: layer materials are added to it as layers").to_string());
        return;
    }
    if let Some(d) = target {
        p["at"] = json!([d.at[0].round(), d.at[1].round()]);
    }
    match app.run("layer.cspMaterial.import", p) {
        Ok(v) => {
            let n = v["rulers"].as_u64().unwrap_or(0);
            app.ui.status = if n > 0 {
                crate::i18n::fmt(tl!("Added {name} with its special ruler; strokes snap to it"), &[("name", &drag.name)])
            } else {
                crate::i18n::fmt(tl!("Added {name}"), &[("name", &drag.name)])
            };
            app.ui.status_error = false;
            let warnings: Vec<String> = v["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect();
            notices::io_warnings(app, tl!("Added from CLIP STUDIO"), &warnings);
        }
        Err(e) => notices::error(app, format!("{}: {e}", tl!("Not added"))),
    }
}

/// While a material is dragged: its name follows the pointer and the canvas under it is
/// outlined; released over a canvas, it is used there.
fn drag_and_drop(app: &mut PrismApp, ctx: &egui::Context) {
    let Some(drag) = egui::DragAndDrop::payload::<MaterialDrag>(ctx) else { return };
    let target = crate::layer_transfer::canvas_under_pointer(app, ctx);
    if let Some(p) = ctx.pointer_latest_pos() {
        crate::layer_transfer::ghost(ctx, p, &drag.name);
    }
    if let Some(d) = &target {
        crate::layer_transfer::outline(ctx, d);
        ctx.set_cursor_icon(egui::CursorIcon::Copy);
    }
    if ctx.input(|i| i.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(ctx);
        if target.is_some() {
            use_material(app, ctx, &drag, target);
        }
    }
}

/// Add layer materials to the open document, each as its own history step.
fn add_layers(app: &mut PrismApp, uuids: &[String]) {
    if app.session.active().is_none() {
        notices::error(app, tl!("Open or create a document first: layer materials are added to it as layers").to_string());
        return;
    }
    let root = app.ui.csp_library.root.clone();
    let (mut added, mut rulers, mut warnings) = (0, 0, Vec::new());
    for uuid in uuids {
        let mut p = json!({ "uuid": uuid });
        if let Some(root) = &root {
            p["root"] = json!(root);
        }
        match app.run("layer.cspMaterial.import", p) {
            Ok(v) => {
                added += 1;
                rulers += v["rulers"].as_u64().unwrap_or(0);
                let name = v["name"].as_str().unwrap_or_default().to_string();
                warnings.extend(v["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|w| format!("{name}: {w}")));
            }
            Err(e) => warnings.push(format!("{}: {e}", tl!("Not added"))),
        }
    }
    app.ui.status = if rulers > 0 {
        crate::i18n::fmt(
            tl!("Added {n} CLIP STUDIO materials with {rulers} special rulers; strokes snap to them"),
            &[("n", &added.to_string()), ("rulers", &rulers.to_string())],
        )
    } else {
        crate::i18n::fmt(tl!("Added {n} CLIP STUDIO materials to the document"), &[("n", &added.to_string())])
    };
    app.ui.status_error = added == 0;
    notices::io_warnings(app, tl!("Added from CLIP STUDIO"), &warnings);
    app.ui.csp_library.selected.retain(|id| !uuids.contains(id));
}

/// Add poses to the document as 3D figure layers: poses of one collection together become one
/// layer (CLIP STUDIO's paired poses keep their places), centred on `at` or the canvas. Hand
/// poses pose the hands of the active 3D figure layer (the figure nearest `at` when dropped),
/// as in CLIP STUDIO; without one each adds a hand by itself.
fn add_poses(app: &mut PrismApp, uuids: &[String], at: Option<[f64; 2]>) {
    if app.session.active().is_none() {
        notices::error(app, tl!("Open or create a document first: poses are added to it as 3D figure layers").to_string());
        return;
    }
    let hand_ids = ids_of(app, is_hand_pose);
    let (hands, uuids): (Vec<String>, Vec<String>) = uuids.iter().cloned().partition(|id| hand_ids.contains(id));
    if !hands.is_empty() {
        apply_hand_poses(app, &hands, at);
    }
    if uuids.is_empty() {
        return;
    }
    // One pose with a figure picked on the active layer: that figure takes it, as in CLIP STUDIO.
    if let Some((cmd, p)) = pose_on_pick_command(app, &uuids) {
        match app.run(cmd, p) {
            Ok(_) => {
                app.ui.status = tl!("Posed the picked figure").to_string();
                app.ui.status_error = false;
                app.ui.csp_library.selected.retain(|id| !uuids.contains(id));
            }
            Err(e) => notices::error(app, format!("{}: {e}", tl!("Not added"))),
        }
        return;
    }
    let catalog_of = |app: &PrismApp, id: &str| -> String {
        app.ui.csp_library.listing.as_ref().and_then(|l| materials(l).find(|b| b["uuid"] == id).map(|b| group_of(b).to_string())).unwrap_or_default()
    };
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for id in &uuids {
        let c = catalog_of(app, id);
        match groups.iter_mut().find(|(g, _)| *g == c) {
            Some((_, v)) => v.push(id.clone()),
            None => groups.push((c, vec![id.clone()])),
        }
    }
    let root = app.ui.csp_library.root.clone();
    let (mut layers, mut warnings, mut done) = (0, Vec::new(), Vec::new());
    for (_, ids) in groups {
        let mut p = json!({ "uuids": ids });
        if let Some(root) = &root {
            p["root"] = json!(root);
        }
        if let Some(at) = at {
            p["at"] = json!(at);
        }
        match app.run("layer.figure.new", p) {
            Ok(_) => {
                layers += 1;
                done.extend(ids);
            }
            Err(e) => warnings.push(format!("{}: {e}", tl!("Not added"))),
        }
    }
    app.ui.status = crate::i18n::fmt(tl!("Added {n} 3D figure layers; pose them with the Move tool"), &[("n", &layers.to_string())]);
    app.ui.status_error = layers == 0;
    notices::io_warnings(app, tl!("Imported from CLIP STUDIO"), &warnings);
    app.ui.csp_library.selected.retain(|id| !done.contains(id));
}

/// Hand poses onto the active 3D figure layer, or a new one with a hand by itself in each.
fn apply_hand_poses(app: &mut PrismApp, uuids: &[String], at: Option<[f64; 2]>) {
    let (cmd, p) = hand_pose_command(app, uuids, at);
    let on_figure = cmd == "layer.figure.applyHandPose";
    match app.run(cmd, p) {
        Ok(_) => {
            app.ui.status = if on_figure {
                tl!("Posed the hands; refine fingers with the Move tool").to_string()
            } else {
                tl!("Added a 3D hand in this pose; pose it with the Move tool").to_string()
            };
            app.ui.status_error = false;
            app.ui.csp_library.selected.retain(|id| !uuids.contains(id));
        }
        Err(e) => notices::error(app, format!("{}: {e}", tl!("Not added"))),
    }
}

/// `layer.figure.applyPose` for a single whole-figure pose when a figure of the active layer is
/// picked; `None` otherwise (the poses make a new figure layer).
fn pose_on_pick_command(app: &PrismApp, uuids: &[String]) -> Option<(&'static str, Value)> {
    let [uuid] = uuids else { return None };
    let pick = app.session.active().and_then(|st| st.active_layer).and_then(|l| crate::figure_ui::picked(app, l))?;
    // A hand by itself takes no whole pose.
    let scene = app.session.active().and_then(|st| st.doc.layer(pick.layer)).and_then(|l| l.figure.as_ref())?;
    if scene.figures.get(pick.figure).is_none_or(crate::figure_ui::is_hand_model) {
        return None;
    }
    let mut p = json!({ "uuid": uuid, "layer": pick.layer.0, "figure": pick.figure });
    if let Some(root) = &app.ui.csp_library.root {
        p["root"] = json!(root);
    }
    Some(("layer.figure.applyPose", p))
}

/// The command that puts hand poses `uuids` on the document, and its params: onto the active 3D
/// figure layer's hand picked on the canvas, else the figure nearest `at` (both hands), else a
/// new figure layer.
fn hand_pose_command(app: &PrismApp, uuids: &[String], at: Option<[f64; 2]>) -> (&'static str, Value) {
    let on_figure = app.session.active().and_then(|st| st.active_layer.and_then(|l| crate::figure_ui::figure_layer(&st.doc, l))).is_some();
    let mut p = json!({ "uuids": uuids });
    if let Some(root) = &app.ui.csp_library.root {
        p["root"] = json!(root);
    }
    if let Some(at) = at {
        p["at"] = json!(at);
    }
    // A figure or hand picked on the canvas takes the pose alone, as in CLIP STUDIO.
    let pick = app.session.active().and_then(|st| st.active_layer).and_then(|l| crate::figure_ui::picked(app, l));
    if on_figure && let Some(pick) = pick {
        p["figure"] = json!(pick.figure);
        if let Some(side) = pick.side() {
            p["side"] = json!(side);
        }
        if let Some(o) = p.as_object_mut() {
            o.remove("at");
        }
    }
    (if on_figure { "layer.figure.applyHandPose" } else { "layer.figure.new" }, p)
}

/// Import colour sets into the Swatches panel, one group each, and show it.
fn import_color_sets(app: &mut PrismApp, uuids: &[String]) {
    let root = app.ui.csp_library.root.clone();
    let (mut count, mut warnings, mut done) = (0, Vec::new(), Vec::new());
    for uuid in uuids {
        let mut p = json!({ "uuid": uuid });
        if let Some(root) = &root {
            p["root"] = json!(root);
        }
        match app.run("swatches.importCsp", p) {
            Ok(v) => {
                done.push(uuid.clone());
                count += v["count"].as_u64().unwrap_or(0);
                warnings.extend(v["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(tl_dyn));
            }
            Err(e) => warnings.push(format!("{}: {e}", tl!("Not imported"))),
        }
    }
    app.ui.status = crate::i18n::fmt(tl!("Imported {n} colors from CLIP STUDIO"), &[("n", &count.to_string())]);
    app.ui.status_error = count == 0;
    notices::io_warnings(app, tl!("Imported from CLIP STUDIO"), &warnings);
    if count > 0 {
        let pro = crate::prefs_ui::layout(app) == crate::theme::Layout::Compact;
        crate::dock_model::toggle_panel(&mut app.ui, PanelId::Swatches, pro, Some(true));
    }
    // Failed ones stay checked for a second try.
    app.ui.csp_library.selected.retain(|id| !done.contains(id));
}

/// Import gradients and gradient sets into the Gradients panel (a same-named gradient in its
/// group is replaced) and show it.
fn import_gradients(app: &mut PrismApp, uuids: &[String]) {
    let root = app.ui.csp_library.root.clone();
    let (mut count, mut warnings, mut done) = (0, Vec::new(), Vec::new());
    for uuid in uuids {
        let mut p = json!({ "uuid": uuid });
        if let Some(root) = &root {
            p["root"] = json!(root);
        }
        match app.run("gradient.presets.importCsp", p) {
            Ok(v) => {
                done.push(uuid.clone());
                count += v["count"].as_u64().unwrap_or(0);
                warnings.extend(v["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(tl_dyn));
            }
            Err(e) => warnings.push(format!("{}: {e}", tl!("Not imported"))),
        }
    }
    app.ui.status = crate::i18n::fmt(tl!("Imported {n} gradients from CLIP STUDIO"), &[("n", &count.to_string())]);
    app.ui.status_error = count == 0;
    notices::io_warnings(app, tl!("Imported from CLIP STUDIO"), &warnings);
    if count > 0 {
        let pro = crate::prefs_ui::layout(app) == crate::theme::Layout::Compact;
        crate::dock_model::toggle_panel(&mut app.ui, PanelId::Gradients, pro, Some(true));
    }
    // Failed ones stay checked for a second try.
    app.ui.csp_library.selected.retain(|id| !done.contains(id));
}

/// Import auto-action sets into the Actions panel (same-named actions are replaced) and show it.
/// Steps Prism cannot run yet stay in their actions; those actions say so and refuse to play.
fn import_actions(app: &mut PrismApp, uuids: &[String]) {
    let root = app.ui.csp_library.root.clone();
    let (mut actions, mut ready, mut warnings, mut done) = (0, 0, Vec::new(), Vec::new());
    for uuid in uuids {
        let mut p = json!({ "uuid": uuid, "replace": true });
        if let Some(root) = &root {
            p["root"] = json!(root);
        }
        match app.run("actions.importLaf", p) {
            Ok(v) => {
                done.push(uuid.clone());
                for a in v["imported"].as_array().into_iter().flatten() {
                    actions += 1;
                    ready += usize::from(a["ready"] == true);
                }
                warnings.extend(v["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(tl_dyn));
            }
            Err(e) => warnings.push(format!("{}: {e}", tl!("Not imported"))),
        }
    }
    app.ui.status = crate::i18n::fmt(
        tl!("Imported {n} auto actions from CLIP STUDIO; {ready} can play now"),
        &[("n", &actions.to_string()), ("ready", &ready.to_string())],
    );
    app.ui.status_error = actions == 0;
    notices::io_warnings(app, tl!("Imported from CLIP STUDIO"), &warnings);
    if actions > 0 {
        let pro = crate::prefs_ui::layout(app) == crate::theme::Layout::Compact;
        crate::dock_model::toggle_panel(&mut app.ui, PanelId::Actions, pro, Some(true));
    }
    // Failed ones stay checked for a second try.
    app.ui.csp_library.selected.retain(|id| !done.contains(id));
}

fn status_label(status: &str) -> &'static str {
    match status {
        "ready" => tl!("Ready"),
        "downloading" => tl!("Downloading"),
        "noCache" => tl!("Not prepared"),
        "inCloud" => tl!("Not downloaded"),
        _ => tl!("Unavailable"),
    }
}

/// Engine messages are English; translate the known ones.
fn tl_dyn(s: &str) -> String {
    crate::i18n::t(s).to_string()
}

/// Why the listing failed, in the user's words and language: the command's own messages are
/// English and address agents (`root`).
fn error_detail(error: &str) -> String {
    if let Some(path) = error.strip_prefix("CLIP STUDIO user data folder not found: ") {
        return crate::i18n::fmt(tl!("The chosen folder does not exist: {path}"), &[("path", path)]);
    }
    if error.starts_with("CLIP STUDIO user data folder not found") {
        return tl!("The CLIP STUDIO data folder was not found. Install CLIP STUDIO and start it once, then refresh, or choose the folder yourself.")
            .to_string();
    }
    if let Some(path) = error.strip_prefix("no CLIP STUDIO material catalog in ").and_then(|rest| rest.rsplit_once("; ")).map(|(path, _)| path) {
        return crate::i18n::fmt(
            tl!("This folder has no CLIP STUDIO material catalog: {path}. Start CLIP STUDIO once and download a material, then refresh."),
            &[("path", path)],
        );
    }
    if let Some(reason) = error.strip_prefix("CLIP STUDIO material catalog: ") {
        return crate::i18n::fmt(tl!("The CLIP STUDIO material catalog could not be read: {error}"), &[("error", reason)]);
    }
    tl_dyn(error)
}

/// CLIP STUDIO's preview images, decoded once per context and path (`None`: unreadable).
#[derive(Clone, Default)]
struct Thumbs(HashMap<String, Option<egui::TextureHandle>>);

/// Previews decoded per frame; the rest come on the next frames, so a long list stays smooth.
const DECODES_PER_FRAME: usize = 4;
/// Largest preview decoded (pixels); CLIP STUDIO's are a few hundred pixels square.
const MAX_THUMB_PIXELS: usize = 1 << 22;

pub(crate) fn thumbnail(ui: &egui::Ui, path: Option<&str>, budget: &mut usize) -> Option<egui::TextureHandle> {
    let path = path?;
    let id = egui::Id::new("csp-library-thumbs");
    let ctx = ui.ctx();
    if let Some(hit) = ctx.data(|d| d.get_temp::<Thumbs>(id).and_then(|t| t.0.get(path).cloned())) {
        return hit;
    }
    if *budget == 0 {
        ctx.request_repaint();
        return None;
    }
    *budget -= 1;
    let texture = decode(ctx, path);
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Thumbs>(id).0.insert(path.to_string(), texture.clone()));
    texture
}

fn decode(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    let bytes = prism_io::sut::library::thumbnail_bytes(std::path::Path::new(path)).ok()?;
    let icon = eframe::icon_data::from_png_bytes(&bytes).ok()?;
    let size = [usize::try_from(icon.width).ok()?, usize::try_from(icon.height).ok()?];
    let pixels = size[0].checked_mul(size[1]).filter(|n| *n > 0 && *n <= MAX_THUMB_PIXELS)?;
    if pixels.checked_mul(4) != Some(icon.rgba.len()) {
        return None;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    Some(ctx.load_texture(format!("csp-thumb:{path}"), image, egui::TextureOptions::LINEAR))
}

/// A preview in `rect`, letterboxed on a checkerboard; a kind glyph while there is none.
pub(crate) fn paint_thumb(ui: &egui::Ui, rect: Rect, texture: Option<&egui::TextureHandle>, glyph: &str, t: &Tokens) {
    let p = ui.painter();
    p.rect_filled(rect, t.radius_sm, t.field);
    match texture {
        Some(tex) => {
            let [w, h] = tex.size().map(|v| v as f32);
            let scale = (rect.width() / w.max(1.0)).min(rect.height() / h.max(1.0));
            let img = Rect::from_center_size(rect.center(), vec2(w * scale, h * scale));
            widgets::checker(p, img, 4.0);
            p.image(tex.id(), img, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => icons::paint(ui, Rect::from_center_size(rect.center(), vec2(18.0, 18.0)), glyph, 18.0, t.text_faint),
    }
    p.rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.card_border), StrokeKind::Inside);
}

const ROW_H: f32 = 52.0;
const FOOTER_H: f32 = 40.0;
/// Grid cards: gap between the two columns, text block under the preview, largest preview height.
const GRID_GAP: f32 = 6.0;
const CARD_TEXT_H: f32 = 40.0;
const CARD_THUMB_MAX: f32 = 160.0;
/// Card previews are wider than tall, like CLIP STUDIO's stroke previews.
const CARD_ASPECT: f32 = 0.75;
/// The expanded tag list scrolls past this height.
const TAG_CLOUD_H: f32 = 96.0;

/// The panel: search and kind filter, notices, the collections, and the import footer.
pub fn body(app: &mut PrismApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    // First showing (and after a restart, when no listing was kept): read the library.
    if app.ui.csp_library.listing.is_none() && app.ui.csp_library.error.is_none() {
        refresh(app);
    }
    let mut action = Action::None;
    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
    header(app, ui, &t, &mut action);

    let full = ui.available_rect_before_wrap();
    let strip_h = if app.ui.csp_library.waiting.is_empty() { 0.0 } else { crate::csp_download_ui::STRIP_H };
    let list_h = (full.height() - FOOTER_H - strip_h).max(60.0);
    let list_rect = Rect::from_min_size(full.min, vec2(full.width(), list_h));
    let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect).layout(egui::Layout::top_down(egui::Align::Min)));
    match (app.ui.csp_library.listing.clone(), app.ui.csp_library.error.clone()) {
        (Some(listing), _) if materials(&listing).next().is_some() => browse(app, &mut list_ui, &listing, &t),
        (Some(_), _) => empty(
            &mut list_ui,
            &t,
            tl!("No downloaded materials yet"),
            tl!("Download brushes or sub-tools in CLIP STUDIO, then refresh. Exported .sut, .tool and .laf files can be opened directly."),
            &mut action,
        ),
        (None, Some(error)) => empty(&mut list_ui, &t, tl!("CLIP STUDIO was not found"), &error_detail(&error), &mut action),
        (None, None) => {}
    }
    let footer_rect = Rect::from_min_max(egui::pos2(full.left(), full.bottom() - FOOTER_H), full.max);
    ui.allocate_rect(full, Sense::hover());
    if strip_h > 0.0 {
        let top = footer_rect.top() - strip_h;
        crate::csp_download_ui::strip(app, ui, Rect::from_min_max(egui::pos2(full.left(), top), egui::pos2(full.right(), footer_rect.top() - 6.0)));
    }
    let mut footer_ui = ui.new_child(egui::UiBuilder::new().max_rect(footer_rect).layout(egui::Layout::top_down(egui::Align::Min)));
    footer(app, &mut footer_ui, &t, &mut action);

    drag_and_drop(app, &ui.ctx().clone());

    match action {
        Action::None => {}
        Action::Refresh => refresh(app),
        Action::ChooseFolder => choose_folder(app),
        Action::OpenFiles => open_files(app),
        Action::Import => import_selected(app),
        Action::Download => {
            let ids = crate::csp_download_ui::checked(app);
            crate::csp_download_ui::request(app, ids);
            ui.ctx().request_repaint();
        }
    }
}

enum Action {
    None,
    Refresh,
    ChooseFolder,
    OpenFiles,
    Import,
    Download,
}

fn header(app: &mut PrismApp, ui: &mut egui::Ui, t: &Tokens, action: &mut Action) {
    let state = &mut app.ui.csp_library;
    ui.horizontal(|ui| {
        // Search, then refresh, data folder and the one- or two-column view on the right.
        let search_w = (ui.available_width() - 4.0 * 30.0).max(80.0);
        crate::widgets::text_field(ui, egui::TextEdit::singleline(&mut state.search).hint_text(tl!("Search materials")).desired_width(search_w));
        if icons::button(ui, "rotate-cw", 24.0, false, tl!("Refresh")).clicked() {
            *action = Action::Refresh;
        }
        let folder_tip = match &state.root {
            Some(root) => format!("{}\n{root}", tl!("Choose CLIP STUDIO data folder…")),
            None => tl!("Choose CLIP STUDIO data folder…").to_string(),
        };
        if icons::button(ui, "folder-open", 24.0, state.root.is_some(), &folder_tip).clicked() {
            *action = Action::ChooseFolder;
        }
        for (view, icon, tip) in [(View::List, "list", tl!("List view")), (View::Grid, "grid-2x2", tl!("Grid view"))] {
            if icons::button(ui, icon, 24.0, state.view == view, tip).clicked() {
                state.view = view;
            }
        }
    });
    // The kind tabs wrap onto a second line in a narrow panel.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        let count = |f: KindFilter| state.listing.as_ref().map_or(0, |l| materials(l).filter(|b| passes(state, f, l, b)).count());
        let counts = [
            KindFilter::All,
            KindFilter::Brushes,
            KindFilter::SubTools,
            KindFilter::Layers,
            KindFilter::Actions,
            KindFilter::Gradients,
            KindFilter::ColorSets,
            KindFilter::Poses,
        ]
        .map(count);
        let kinds = [
            (KindFilter::All, tl!("All")),
            (KindFilter::Brushes, tl!("Brushes")),
            (KindFilter::SubTools, tl!("Sub tools")),
            (KindFilter::Layers, tl!("Layers")),
            (KindFilter::Actions, tl!("Auto actions")),
            (KindFilter::Gradients, tl!("Gradients")),
            (KindFilter::ColorSets, tl!("Color sets")),
            (KindFilter::Poses, tl!("Poses")),
        ];
        for ((f, label), n) in kinds.into_iter().zip(counts) {
            if widgets::pill_tab(ui, &format!("{label} {n}"), state.filter == f).clicked() {
                state.filter = f;
            }
        }
    });
    if state.listing.as_ref().is_some_and(has_tags) || !state.tags.is_empty() {
        tag_bar(state, ui, t);
    }
    // The licence caveat stays in view, folded to one line; other notices are warnings.
    if let Some(listing) = &state.listing {
        let license = prism_io::sut::library::LICENSE_NOTICE;
        for notice in listing["notices"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if notice == license {
                let open = state.license_open;
                let resp = ui
                    .horizontal(|ui| {
                        icons::paint(ui, Rect::from_min_size(ui.cursor().min + vec2(0.0, 1.0), vec2(14.0, 14.0)), "info", 14.0, t.text_faint);
                        ui.add_space(18.0);
                        let text = if open { tl_dyn(notice) } else { tl!("Check each material's licence before using it in Prism").to_string() };
                        ui.add(egui::Label::new(egui::RichText::new(text).small().color(t.text_faint)).wrap().sense(Sense::click()))
                    })
                    .inner;
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    state.license_open = !open;
                }
            } else {
                ui.add(egui::Label::new(egui::RichText::new(format!("⚠ {}", tl_dyn(notice))).small().color(t.warning)).wrap());
            }
        }
    }
    widgets::hairline(ui);
}

/// A tag chip; `count` follows the name, a chosen chip ends in a remove mark.
fn tag_chip(ui: &mut egui::Ui, tag: &str, count: Option<usize>, on: bool, t: &Tokens) -> egui::Response {
    let font = egui::FontId::proportional(11.5);
    let name = ui.painter().layout_no_wrap(tag.to_string(), font.clone(), if on { t.text } else { t.text_dim });
    let extra = count.map(|n| ui.painter().layout_no_wrap(n.to_string(), font, t.text_faint));
    let close = if on { 12.0 } else { 0.0 };
    let natural = name.size().x + extra.as_ref().map_or(0.0, |g| g.size().x + 5.0) + close + 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(natural.min(ui.available_width().max(40.0)), 20.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let (fill, stroke) = match (on, resp.hovered()) {
        (true, _) => (t.accent_soft, t.accent),
        (false, true) => (t.hover, t.field_border),
        (false, false) => (t.field, t.field_border),
    };
    p.rect_filled(rect, t.radius_sm, fill);
    p.rect_stroke(rect, t.radius_sm, Stroke::new(1.0, stroke), StrokeKind::Inside);
    let clip = p.with_clip_rect(rect.shrink2(vec2(6.0, 0.0)));
    let name_w = name.size().x;
    clip.galley(egui::pos2(rect.left() + 8.0, rect.center().y - name.size().y / 2.0), name, t.text);
    if let Some(g) = extra {
        clip.galley(egui::pos2(rect.left() + 13.0 + name_w, rect.center().y - g.size().y / 2.0), g, t.text_faint);
    }
    if on {
        icons::paint(ui, Rect::from_center_size(egui::pos2(rect.right() - 11.0, rect.center().y), vec2(10.0, 10.0)), "x", 10.0, t.text_dim);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, tag));
    resp
}

/// The tag filter: a fold toggle with the chosen tags beside it, then (open) every tag of the
/// materials the filters leave, most used first.
fn tag_bar(state: &mut CspLibraryState, ui: &mut egui::Ui, t: &Tokens) {
    let mut toggle: Option<String> = None;
    let mut clear = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let open = state.tags_open;
        let label = tl!("Tags");
        let galley = ui.painter().layout_no_wrap(label.to_string(), crate::theme::medium(12.0), t.text_dim);
        let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 34.0, 20.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tl!("Filter by CLIP STUDIO user tags"));
        if resp.hovered() {
            ui.painter().rect_filled(rect, t.radius_sm, t.hover.gamma_multiply(0.6));
        }
        icons::paint(ui, Rect::from_center_size(rect.left_center() + vec2(8.0, 0.0), vec2(12.0, 12.0)), "tag", 12.0, t.text_dim);
        ui.painter().galley(egui::pos2(rect.left() + 18.0, rect.center().y - galley.size().y / 2.0), galley, t.text_dim);
        let chevron = if open { "chevron-down" } else { "chevron-right" };
        icons::paint(ui, Rect::from_center_size(rect.right_center() - vec2(7.0, 0.0), vec2(10.0, 10.0)), chevron, 10.0, t.text_faint);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, open, label));
        if resp.clicked() {
            state.tags_open = !open;
        }
        for tag in &state.tags {
            if tag_chip(ui, tag, None, true, t).on_hover_text(tl!("Remove this tag from the filter")).clicked() {
                toggle = Some(tag.clone());
            }
        }
        if !state.tags.is_empty() && ui.add(egui::Button::new(egui::RichText::new(tl!("Clear tags")).small()).frame(false)).clicked() {
            clear = true;
        }
    });
    if state.tags_open
        && let Some(listing) = &state.listing
    {
        let counts = tag_counts(state, listing);
        if counts.iter().all(|(tag, _)| state.tags.contains(tag)) {
            ui.label(egui::RichText::new(tl!("No other tags among these materials")).small().color(t.text_faint));
        } else {
            egui::ScrollArea::vertical().id_salt("csp-library-tags").max_height(TAG_CLOUD_H).auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for (tag, n) in counts.iter().filter(|(tag, _)| !state.tags.contains(tag)) {
                        if tag_chip(ui, tag, Some(*n), false, t).clicked() {
                            toggle = Some(tag.clone());
                        }
                    }
                });
            });
        }
    }
    if clear {
        state.tags.clear();
    }
    if let Some(tag) = toggle {
        toggle_tag(state, &tag);
    }
}

/// Narrowest grid tile (points); the grid fits as many columns as it can.
const TILE_MIN: f32 = 104.0;
/// Panels at least this wide show the folder tree beside the materials.
const WIDE: f32 = 520.0;
const TREE_DEFAULT: f32 = 180.0;
const TREE_ROW: f32 = 22.0;

/// What a folder is called in the panel: system folders translated, the rest as stored.
fn folder_label(listing: &Value, folder: Option<&str>) -> String {
    match folder {
        None => tl!("All materials").to_string(),
        Some(tree::FAVORITE) => tl!("Favorite").to_string(),
        Some(f) => {
            let segs: Vec<&str> = f.split(':').collect();
            let label = tree::find(&tree::build(materials(listing)), f).map_or_else(|| tree::label(&segs), |n| n.label.clone());
            if tree::is_system(&segs) { tl_dyn(&label) } else { label }
        }
    }
}

/// The materials the filters leave, under a line naming the folder with "Select all".
fn list(app: &mut PrismApp, ui: &mut egui::Ui, listing: &Value, t: &Tokens) {
    let items: Vec<&Value> = materials(listing).filter(|b| shown(&app.ui.csp_library, listing, b)).collect();
    folder_header(app, ui, listing, &items, t);
    if items.is_empty() {
        ui.add_space(12.0);
        ui.vertical_centered(|ui| ui.label(egui::RichText::new(tl!("No materials match the filter")).color(t.text_faint)));
        return;
    }
    let mut budget = DECODES_PER_FRAME;
    let grid = app.ui.csp_library.view == View::Grid;
    // Only the rows in view are laid out: a library of hundreds of materials must not cost a
    // frame (all 444 rows used to be built every frame, about half of a 50 ms debug frame).
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = if grid { GRID_GAP } else { 2.0 };
        let area = egui::ScrollArea::vertical().id_salt("csp-library-list").auto_shrink([false, false]);
        if grid {
            // The columns come from the width inside the scroll area (beside its bar).
            let width = (ui.available_width() - ui.spacing().scroll.allocated_width()).max(TILE_MIN);
            let cols = (((width + GRID_GAP) / (TILE_MIN + GRID_GAP)).floor() as usize).max(2);
            let cell_w = ((width - GRID_GAP * (cols - 1) as f32) / cols as f32).max(40.0);
            let card_h = ((cell_w - 12.0) * CARD_ASPECT).clamp(28.0, CARD_THUMB_MAX) + 12.0 + CARD_TEXT_H;
            let rows: Vec<&[&Value]> = items.chunks(cols).collect();
            area.show_rows(ui, card_h, rows.len(), |ui, range| {
                for row in rows.get(range).into_iter().flatten() {
                    let (line, _) = ui.allocate_exact_size(vec2(width, card_h), Sense::hover());
                    for (i, b) in row.iter().enumerate() {
                        let left = line.left() + i as f32 * (cell_w + GRID_GAP);
                        let cell = Rect::from_min_size(egui::pos2(left, line.top()), vec2(cell_w, card_h));
                        material(app, ui, cell, b, listing, t, &mut budget, true);
                    }
                }
            });
        } else {
            area.show_rows(ui, ROW_H, items.len(), |ui, range| {
                for b in items.get(range).into_iter().flatten() {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                    material(app, ui, rect, b, listing, t, &mut budget, false);
                }
            });
        }
    });
}

fn folder_header(app: &mut PrismApp, ui: &mut egui::Ui, listing: &Value, items: &[&Value], t: &Tokens) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let ready: Vec<String> = items.iter().filter(|b| is_ready(b)).filter_map(|b| b["uuid"].as_str().map(str::to_string)).collect();
    let title = folder_label(listing, app.ui.csp_library.folder.as_deref());
    let state = &mut app.ui.csp_library;
    let all_on = !ready.is_empty() && ready.iter().all(|id| state.selected.contains(id));
    let pick_rect = Rect::from_min_size(egui::pos2(rect.right() - 74.0, rect.top() + 3.0), vec2(70.0, 20.0));
    let pick = ui.put(pick_rect, egui::Button::new(egui::RichText::new(if all_on { tl!("Clear selection") } else { tl!("Select all") }).small()).frame(false));
    let pick = pick.on_hover_text(tl!("Check every ready material in this folder"));
    paint_line(
        ui.painter(),
        format!("{title}  ·  {}", items.len()),
        crate::theme::medium(12.5),
        t.text,
        rect.left() + 4.0,
        rect.center().y,
        pick_rect.left() - rect.left() - 8.0,
    );
    if pick.clicked() {
        state.selected.retain(|id| !ready.contains(id));
        if !all_on {
            state.selected.extend(ready);
        }
    }
}

/// One folder row of the tree; returns its response and whether its chevron was clicked.
#[allow(clippy::too_many_arguments)]
fn tree_row(ui: &mut egui::Ui, depth: usize, label: &str, count: usize, icon: &str, selected: bool, open: Option<bool>, t: &Tokens) -> (egui::Response, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), TREE_ROW), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, t.radius_sm, t.accent_soft);
    } else if resp.hovered() {
        p.rect_filled(rect, t.radius_sm, t.hover.gamma_multiply(0.6));
    }
    let x = rect.left() + 4.0 + depth as f32 * 14.0;
    let chevron = Rect::from_center_size(egui::pos2(x + 6.0, rect.center().y), vec2(12.0, 12.0));
    if let Some(open) = open {
        icons::paint(ui, chevron, if open { "chevron-down" } else { "chevron-right" }, 11.0, t.text_dim);
    }
    icons::paint(ui, Rect::from_center_size(egui::pos2(x + 21.0, rect.center().y), vec2(14.0, 14.0)), icon, 13.0, if selected { t.text } else { t.text_dim });
    let color = if selected { t.text } else { t.text_dim };
    paint_line(ui.painter(), format!("{label}  {count}"), egui::FontId::proportional(12.0), color, x + 32.0, rect.center().y, rect.right() - x - 36.0);
    let toggled = open.is_some() && resp.clicked() && resp.interact_pointer_pos().is_some_and(|q| chevron.expand(4.0).contains(q));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label));
    (resp, toggled)
}

fn tree_nodes(app: &mut PrismApp, ui: &mut egui::Ui, nodes: &[tree::Node], depth: usize, t: &Tokens) {
    for n in nodes {
        let state = &app.ui.csp_library;
        let open = state.expanded.contains(&n.path);
        let selected = state.folder.as_deref() == Some(n.path.as_str());
        let segs: Vec<&str> = n.path.split(':').collect();
        let label = if tree::is_system(&segs) { tl_dyn(&n.label) } else { n.label.clone() };
        let (resp, toggled) =
            tree_row(ui, depth, &label, n.count, if open { "folder-open" } else { "folder" }, selected, (!n.children.is_empty()).then_some(open), t);
        let state = &mut app.ui.csp_library;
        if toggled {
            if open {
                state.expanded.retain(|e| *e != n.path);
            } else {
                state.expanded.push(n.path.clone());
            }
        } else if resp.clicked() {
            state.folder = Some(n.path.clone());
            if !open && !n.children.is_empty() {
                state.expanded.push(n.path.clone());
            }
        }
        if open {
            tree_nodes(app, ui, &n.children, depth + 1, t);
        }
    }
}

/// The folder tree: All materials, CLIP STUDIO's folders, Favorite.
fn folder_tree(app: &mut PrismApp, ui: &mut egui::Ui, listing: &Value, t: &Tokens) {
    let nodes = tree::build(materials(listing));
    let total = materials(listing).count();
    let favorites = materials(listing).filter(|b| tree::contains(Some(tree::FAVORITE), b)).count();
    egui::ScrollArea::vertical().id_salt("csp-library-tree").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let all = app.ui.csp_library.folder.is_none();
        if tree_row(ui, 0, tl!("All materials"), total, "layers", all, None, t).0.clicked() {
            app.ui.csp_library.folder = None;
        }
        tree_nodes(app, ui, &nodes, 0, t);
        if favorites > 0 {
            let on = app.ui.csp_library.folder.as_deref() == Some(tree::FAVORITE);
            if tree_row(ui, 0, tl!("Favorite"), favorites, "heart", on, None, t).0.clicked() {
                app.ui.csp_library.folder = Some(tree::FAVORITE.to_string());
            }
        }
    });
}

/// The tree flattened and indented, for the narrow panel's folder menu.
fn flat_folders(nodes: &[tree::Node], depth: usize, out: &mut Vec<(String, String)>) {
    for n in nodes {
        let segs: Vec<&str> = n.path.split(':').collect();
        let label = if tree::is_system(&segs) { tl_dyn(&n.label) } else { n.label.clone() };
        out.push((n.path.clone(), format!("{}{label}  {}", "    ".repeat(depth), n.count)));
        flat_folders(&n.children, depth + 1, out);
    }
}

/// A narrow panel's folder menu.
fn folder_menu(app: &mut PrismApp, ui: &mut egui::Ui, listing: &Value) {
    let mut entries = Vec::new();
    flat_folders(&tree::build(materials(listing)), 0, &mut entries);
    let current = folder_label(listing, app.ui.csp_library.folder.as_deref());
    let favorites = materials(listing).any(|b| tree::contains(Some(tree::FAVORITE), b));
    let state = &mut app.ui.csp_library;
    egui::ComboBox::from_id_salt("csp-library-folder").width((ui.available_width() - 8.0).max(80.0)).selected_text(current).show_ui(ui, |ui| {
        ui.selectable_value(&mut state.folder, None, tl!("All materials"));
        for (path, label) in entries {
            ui.selectable_value(&mut state.folder, Some(path), label);
        }
        if favorites {
            ui.selectable_value(&mut state.folder, Some(tree::FAVORITE.to_string()), tl!("Favorite"));
        }
    });
}

/// The materials area: the tree beside the list when wide, the folder menu above it when not.
fn browse(app: &mut PrismApp, ui: &mut egui::Ui, listing: &Value, t: &Tokens) {
    let full = ui.available_rect_before_wrap();
    if full.width() < WIDE {
        folder_menu(app, ui, listing);
        list(app, ui, listing, t);
        return;
    }
    let tree_w = if app.ui.csp_library.tree_width > 0.0 { app.ui.csp_library.tree_width } else { TREE_DEFAULT }.clamp(120.0, full.width() * 0.5);
    let tree_rect = Rect::from_min_size(full.min, vec2(tree_w, full.height()));
    let split = Rect::from_min_size(egui::pos2(tree_rect.right(), full.top()), vec2(6.0, full.height()));
    let list_rect = Rect::from_min_max(egui::pos2(split.right(), full.top()), full.max);
    let mut tree_ui = ui.new_child(egui::UiBuilder::new().max_rect(tree_rect).layout(egui::Layout::top_down(egui::Align::Min)));
    folder_tree(app, &mut tree_ui, listing, t);
    let resp = ui.interact(split, ui.id().with("csp-library-split"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if resp.dragged() {
        app.ui.csp_library.tree_width = (tree_w + resp.drag_delta().x).clamp(120.0, full.width() * 0.5);
    }
    ui.painter().vline(split.center().x, full.y_range(), egui::Stroke::new(1.0, t.separator));
    let mut list_ui = ui.new_child(egui::UiBuilder::new().max_rect(list_rect).layout(egui::Layout::top_down(egui::Align::Min)));
    list(app, &mut list_ui, listing, t);
}

/// A check box in `check`; dimmed when the material cannot be checked.
fn paint_check(p: &egui::Painter, check: Rect, on: bool, ready: bool, t: &Tokens) {
    if on {
        p.rect_filled(check, 2.0, t.accent);
        let (a, m, c) = (check.left_center() + vec2(3.0, 0.5), check.center_bottom() + vec2(-1.0, -3.5), check.right_top() + vec2(-3.0, 3.5));
        p.line_segment([a, m], Stroke::new(1.8, Color32::WHITE));
        p.line_segment([m, c], Stroke::new(1.8, Color32::WHITE));
    } else {
        p.rect_filled(check, 2.0, t.field);
        p.rect_stroke(check, 2.0, Stroke::new(1.5, if ready { t.text_faint } else { t.separator }), StrokeKind::Inside);
    }
}

/// The "In library" badge, its right edge at `right` and centred on `y`; returns its rect.
fn paint_badge(p: &egui::Painter, right: f32, y: f32, fill: Option<Color32>, t: &Tokens) -> Rect {
    let galley = p.layout_no_wrap(tl!("In library").to_string(), egui::FontId::proportional(10.5), t.text_dim);
    let badge = Rect::from_min_size(egui::pos2(right - galley.size().x - 10.0, y - 9.0), vec2(galley.size().x + 10.0, 18.0));
    if let Some(fill) = fill {
        p.rect_filled(badge, t.radius_sm, fill);
    }
    p.rect_stroke(badge, t.radius_sm, Stroke::new(1.0, t.field_border), StrokeKind::Inside);
    p.galley(badge.center() - galley.size() / 2.0, galley, t.text_dim);
    badge
}

/// One line of text from `left`, at most `width` wide (truncated), its middle at `y`.
fn paint_line(p: &egui::Painter, text: String, font: egui::FontId, color: Color32, left: f32, y: f32, width: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let galley = p.layout_job(job);
    p.galley(egui::pos2(left, y - galley.size().y / 2.0), galley, color);
}

/// One material in `rect`: a list row, or (`grid`) a card with a large preview. Clicking a
/// ready one checks it.
#[allow(clippy::too_many_arguments)]
fn material(app: &mut PrismApp, ui: &mut egui::Ui, rect: Rect, b: &Value, listing: &Value, t: &Tokens, budget: &mut usize, grid: bool) {
    let (Some(uuid), Some(name)) = (b["uuid"].as_str(), b["name"].as_str()) else { return };
    let ready = is_ready(b);
    let waiting = crate::csp_download_ui::is_waiting(app, uuid);
    let pickable = !waiting && (ready || is_downloadable(b));
    let owned = in_library(app, b);
    let tags = tags_of(listing, b);
    let resp = ui.interact(
        rect,
        ui.id().with(("csp-material", uuid)),
        if pickable && ready {
            Sense::click_and_drag()
        } else if pickable {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let state = &mut app.ui.csp_library;
    let on = state.selected.iter().any(|s| s == uuid);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, t.radius_sm, t.accent_soft);
    } else if resp.hovered() && pickable {
        p.rect_filled(rect, t.radius_sm, t.hover.gamma_multiply(0.6));
    }
    let (glyph, kind) = if is_ruler(b) {
        ("ruler", tl!("Special ruler"))
    } else if is_layer(b) {
        ("image", tl!("Image"))
    } else if is_sub_tool(b) {
        ("paint-bucket", tl!("Sub tool"))
    } else if is_action(b) {
        ("play", tl!("Auto action"))
    } else if b["kind"] == "gradation_set" {
        ("blend", tl!("Gradient set"))
    } else if is_gradient(b) {
        ("blend", tl!("Gradient"))
    } else if is_color_set(b) {
        ("swatch-book", tl!("Color set"))
    } else if is_hand_pose(b) {
        ("figure", tl!("Hand pose"))
    } else if is_pose(b) {
        ("figure", tl!("Pose"))
    } else {
        ("brush", tl!("Brush"))
    };
    let status = if waiting { tl!("Waiting for CLIP STUDIO") } else { status_label(b["status"].as_str().unwrap_or_default()) };
    let detail = format!("{status}  ·  {kind}");
    let name_color = if ready { t.text } else { t.text_dim };
    let dot_color = if waiting {
        t.accent
    } else if ready {
        Color32::from_rgb(0x4c, 0xaf, 0x50)
    } else {
        t.warning
    };
    if grid {
        // Card: the preview with the check box over its corner, then the name and status.
        let thumb_h = ((rect.width() - 12.0) * CARD_ASPECT).min(rect.height() - 12.0 - CARD_TEXT_H).clamp(20.0, CARD_THUMB_MAX);
        let thumb_rect = Rect::from_min_size(rect.left_top() + vec2(6.0, 6.0), vec2(rect.width() - 12.0, thumb_h));
        paint_thumb(ui, thumb_rect, thumbnail(ui, b["thumbnail"].as_str(), budget).as_ref(), glyph, t);
        let p = ui.painter();
        if !ready {
            p.rect_filled(thumb_rect, t.radius_sm, t.dock.gamma_multiply(0.55));
        }
        let check = Rect::from_min_size(thumb_rect.left_top() + vec2(5.0, 5.0), vec2(14.0, 14.0));
        p.rect_filled(check.expand(2.0), 3.0, t.dock.gamma_multiply(0.7));
        paint_check(p, check, on, pickable, t);
        if owned {
            paint_badge(p, thumb_rect.right() - 5.0, thumb_rect.top() + 14.0, Some(t.dock.gamma_multiply(0.85)), t);
        }
        let (left, width, top) = (rect.left() + 6.0, rect.width() - 12.0, thumb_rect.bottom() + 4.0);
        paint_line(p, name.to_string(), crate::theme::medium(12.5), name_color, left, top + 9.0, width);
        let dot = egui::pos2(left + 3.0, top + 27.0);
        p.circle_filled(dot, 3.0, dot_color);
        paint_line(p, detail, egui::FontId::proportional(11.0), t.text_faint, left + 10.0, dot.y, width - 10.0);
        if waiting {
            let plate = Rect::from_min_size(egui::pos2(thumb_rect.right() - 5.0 - BUTTONS_W, thumb_rect.top() + 4.0), vec2(BUTTONS_W, 22.0));
            p.rect_filled(plate, t.radius_sm, t.dock.gamma_multiply(0.85));
            crate::csp_download_ui::buttons(app, ui, uuid, name, plate.right(), plate.center().y);
        }
    } else {
        // Row: check box, preview, the name over status · kind · own tags, "In library" on the right.
        paint_check(p, Rect::from_center_size(rect.left_center() + vec2(12.0, 0.0), vec2(14.0, 14.0)), on, pickable, t);
        let thumb_rect = Rect::from_min_size(rect.left_top() + vec2(26.0, 4.0), vec2(ROW_H - 8.0, ROW_H - 8.0));
        paint_thumb(ui, thumb_rect, thumbnail(ui, b["thumbnail"].as_str(), budget).as_ref(), glyph, t);
        let p = ui.painter();
        if !ready {
            p.rect_filled(thumb_rect, t.radius_sm, t.dock.gamma_multiply(0.55));
        }
        let text_right = if owned { paint_badge(p, rect.right() - 6.0, rect.center().y, None, t).left() - 6.0 } else { rect.right() - 6.0 };
        let text_right = if waiting { text_right - BUTTONS_W - 4.0 } else { text_right };
        let text_left = thumb_rect.right() + 10.0;
        let width = (text_right - text_left).max(10.0);
        paint_line(p, name.to_string(), crate::theme::medium(13.0), name_color, text_left, rect.center().y - 9.0, width);
        let dot = egui::pos2(text_left + 3.0, rect.center().y + 9.0);
        p.circle_filled(dot, 3.0, dot_color);
        let own: Vec<&str> = b["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let detail = if own.is_empty() { detail } else { format!("{detail}  ·  {}", own.join(", ")) };
        paint_line(p, detail, egui::FontId::proportional(11.0), t.text_faint, text_left + 10.0, dot.y, width - 10.0);
        if waiting {
            crate::csp_download_ui::buttons(app, ui, uuid, name, text_right + BUTTONS_W + 4.0, rect.center().y);
        }
    }

    let resp = resp.on_hover_ui(|ui| {
        ui.label(egui::RichText::new(name).strong());
        if waiting && crate::csp_download_ui::is_asking(app) {
            ui.label(tl!("CLIP STUDIO is downloading it; it is checked here once it has arrived"));
        } else if waiting {
            ui.label(tl!("Search for its name in CLIP STUDIO's Manage materials and click its cloud button; it is checked here once it arrives"));
        } else if is_downloadable(b) {
            ui.label(tl!("Comes with CLIP STUDIO PAINT but is not downloaded yet; check it, then choose Download to get it through CLIP STUDIO"));
        } else if let Some(guidance) = b["guidance"].as_str() {
            ui.label(tl_dyn(guidance));
        } else if b["source"] == "toolLibrary" {
            ui.label(tl!("Read from CLIP STUDIO PAINT's current sub-tool library; edits made there are included"));
        }
        if is_sub_tool(b) {
            ui.label(tl!("Not a brush: it imports for the Clip Studio workspace (Window › Workspace › Clip Studio)"));
        }
        if is_ruler(b) {
            ui.label(tl!("Adds a layer carrying its special ruler to the open document; brush strokes snap to it (View › Snap To › Special Ruler)"));
        } else if is_layer(b) {
            ui.label(tl!("Adds a layer to the open document"));
        } else if is_action(b) {
            ui.label(tl!("Imports into the Actions panel; steps Prism cannot run yet stay in the action and must be disabled before it plays"));
        } else if is_gradient(b) {
            ui.label(tl!("Imports into the Gradients panel, for the Gradient tool and gradient maps"));
        } else if is_color_set(b) {
            ui.label(tl!("Imports into the Swatches panel as one group"));
        } else if is_hand_pose(b) {
            ui.label(tl!("Poses the hands of the active 3D figure layer; without one, adds a 3D figure with these hands"));
        } else if is_pose(b) {
            ui.label(tl!("Adds a 3D figure layer in this pose; poses of one collection selected together share a layer"));
            ui.label(tl!("With a figure picked on the canvas (click it with the Move tool), poses that figure instead"));
        }
        if owned {
            ui.label(tl!("Already in the brush library; importing again replaces it"));
        }
        if !tags.is_empty() {
            ui.label(egui::RichText::new(crate::i18n::fmt(tl!("Tags: {tags}"), &[("tags", &tags.join(", "))])).small());
        }
    });
    if pickable {
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, name));
    }
    let state = &mut app.ui.csp_library;
    if resp.clicked() {
        state.selected.retain(|s| s != uuid);
        if !on {
            state.selected.push(uuid.to_string());
        }
    }
    // Drag onto a canvas, or double-click: use it (see `use_material`).
    let drag = MaterialDrag {
        uuid: uuid.to_string(),
        name: name.to_string(),
        layer: is_layer(b),
        action: is_action(b),
        gradient: is_gradient(b),
        color_set: is_color_set(b),
        pose: is_pose(b),
    };
    if ready && resp.dragged() {
        resp.dnd_set_drag_payload(drag.clone());
    }
    if ready && resp.double_clicked() {
        // The double-click's two clicks left the check as it was.
        let ctx = ui.ctx().clone();
        use_material(app, &ctx, &drag, None);
    }
}

fn empty(ui: &mut egui::Ui, t: &Tokens, title: &str, detail: &str, action: &mut Action) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        icons::paint(ui, rect, "puzzle", 32.0, t.text_faint);
        ui.label(egui::RichText::new(title).strong());
        ui.add(egui::Label::new(egui::RichText::new(detail).color(t.text_faint)).wrap());
        ui.add_space(8.0);
        if widgets::secondary_button(ui, tl!("Choose CLIP STUDIO data folder…"), 180.0).clicked() {
            *action = Action::ChooseFolder;
        }
    });
}

fn footer(app: &mut PrismApp, ui: &mut egui::Ui, t: &Tokens, action: &mut Action) {
    widgets::hairline(ui);
    let n = app.ui.csp_library.selected.len();
    ui.horizontal(|ui| {
        let label = if n == 0 { tl!("Nothing selected").to_string() } else { crate::i18n::fmt(tl!("{n} selected"), &[("n", &n.to_string())]) };
        ui.label(egui::RichText::new(label).color(t.text_faint));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // The primary button only once there is something to import or download.
            let (imports, downloads) = (checked_ready(app).len(), crate::csp_download_ui::checked(app).len());
            if imports > 0 && widgets::primary_button(ui, &crate::i18n::fmt(tl!("Import {n}"), &[("n", &imports.to_string())]), 72.0).clicked() {
                *action = Action::Import;
            }
            if downloads > 0
                && widgets::primary_button(ui, &crate::i18n::fmt(tl!("Download {n}"), &[("n", &downloads.to_string())]), 72.0)
                    .on_hover_text(if crate::csp_download_ui::can_ask(app) {
                        tl!("CLIP STUDIO downloads them; it opens if it is closed")
                    } else {
                        tl!("Shows what to do in CLIP STUDIO, then opens it")
                    })
                    .clicked()
            {
                *action = Action::Download;
            }
            if imports + downloads == 0 {
                ui.add_enabled_ui(false, |ui| widgets::secondary_button(ui, tl!("Import"), 72.0));
            }
            if widgets::secondary_button(ui, tl!("Open Files…"), 0.0).on_hover_text(tl!("Import exported CLIP STUDIO files (.sut, .tool, .laf)")).clicked() {
                *action = Action::OpenFiles;
            }
        });
    });
}

#[cfg(test)]
#[path = "csp_library_ui_tests.rs"]
mod tests;
