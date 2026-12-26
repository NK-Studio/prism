//! Type tool: click to add point text, drag to add paragraph text, edit inline with a caret.
//!
//! Every edit is an engine `type.*` command carrying the session's `coalesce` key, so a whole
//! typing session is one "Edit Type" history step and automation sees exactly what the user does.
//! Offsets in [`TextEdit`] are character indices (the engine's unit); the layout works in bytes.

use std::sync::{Arc, PoisonError};

use egui::{Color32, Pos2, Stroke};
use prism_doc::{Document, LayerContent, LayerId, TextLayer};
use prism_geom::{Affine, Point};
use prism_text::TextLayout;
use serde_json::json;

use crate::PrismApp;
use crate::canvas::ViewXform;
use crate::state::TextEdit;

pub const PLACEHOLDER: &str = "Lorem Ipsum";

fn text_layer(doc: &Document, id: LayerId) -> Option<&TextLayer> {
    match &doc.layer(id)?.content {
        LayerContent::Text(t) => Some(t),
        _ => None,
    }
}

fn byte_of(text: &str, ci: usize) -> usize {
    prism_text::byte_index(text, ci)
}

/// Layout of a type layer (cached per document revision) and its text → document transform.
pub fn layout(app: &mut PrismApp, id: LayerId) -> Option<(Arc<TextLayout>, Affine, String)> {
    let st = app.session.active()?;
    let (doc, rev) = (st.doc.clone(), st.revision);
    let t = text_layer(&doc, id)?;
    let transform = crate::type_transform::current_transform(app, id).unwrap_or(t.transform);
    let key = (doc.id.0, rev, id.0);
    if let Some((k, l)) = &app.type_layout
        && *k == key
    {
        return Some((l.clone(), transform, t.text.clone()));
    }
    let l = Arc::new(prism_text::shared().lock().ok()?.layout(t, doc.resolution_dpi));
    app.type_layout = Some((key, l.clone()));
    Some((l, transform, t.text.clone()))
}

fn to_text(aff: &Affine, x: f64, y: f64) -> (f32, f32) {
    let p = aff.inverse().unwrap_or(Affine::IDENTITY).apply(Point::new(x, y));
    (p.x as f32, p.y as f32)
}

/// Where a type layer takes the Type tool's pointer.
#[derive(Clone)]
pub(crate) struct TypeHit {
    id: LayerId,
    vertical: bool,
    /// The laid-out lines and, for paragraph text, its box, in text space.
    text: Option<[f32; 4]>,
    /// The pixels shown, in document space. They count too: a PSD's type keeps Photoshop's
    /// rendering until edited, which can sit off our layout when fonts are substituted (#123).
    shown: Option<[f64; 4]>,
    transform: Affine,
}

impl TypeHit {
    fn new(doc: &Document, id: LayerId) -> Option<TypeHit> {
        let t = text_layer(doc, id)?;
        let lines = prism_text::shared().lock().unwrap_or_else(PoisonError::into_inner).layout(t, doc.resolution_dpi).bounds();
        Self::with_lines(t, id, lines)
    }

    /// `lines`: the bounds of the layer's laid-out lines.
    fn with_lines(t: &TextLayer, id: LayerId, lines: Option<[f32; 4]>) -> Option<TypeHit> {
        let area = match t.shape {
            prism_doc::text::TextShape::Box { x, y, width, height } => Some([x, y, x + width, y + height]),
            _ => None,
        };
        let text = match (lines, area) {
            (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
            (a, b) => a.or(b),
        };
        let shown = t.cache.as_ref().map(|c| c.content_bounds()).filter(|r| !r.is_empty()).map(|r| [r.x0, r.y0, r.x1, r.y1].map(f64::from));
        Some(TypeHit { id, vertical: t.orientation == prism_doc::text::Orientation::Vertical, text, shown, transform: t.transform })
    }

    /// Whether the document point is on the text, or within `slop` px of it.
    fn contains(&self, app: &PrismApp, x: f64, y: f64, slop: f64) -> bool {
        let within = |b: [f64; 4], x: f64, y: f64| x >= b[0] - slop && x <= b[2] + slop && y >= b[1] - slop && y <= b[3] + slop;
        let transform = crate::type_transform::current_transform(app, self.id).unwrap_or(self.transform);
        let (tx, ty) = to_text(&transform, x, y);
        self.shown.is_some_and(|b| within(b, x, y)) || self.text.is_some_and(|b| within(b.map(f64::from), f64::from(tx), f64::from(ty)))
    }
}

/// The type layer a press at the document point edits: the text being edited, a few points
/// around it included, else the topmost visible one. Only its own area counts there, as in
/// Photoshop: a press beside it starts new text.
fn hit_layer(app: &mut PrismApp, x: f64, y: f64) -> Option<LayerId> {
    hit(app, x, y).map(|h| h.id)
}

/// The text being edited, if the document point is on it or a few points around it.
fn hit_edited(app: &mut PrismApp, x: f64, y: f64) -> Option<TypeHit> {
    let id = LayerId(app.ui.text_edit.as_ref()?.layer);
    let lines = layout(app, id)?.0.bounds();
    let slop = f64::from(6.0 / app.current_zoom().max(0.01));
    let t = text_layer(&app.session.active()?.doc, id)?;
    TypeHit::with_lines(t, id, lines).filter(|h| h.contains(app, x, y, slop))
}

fn hit(app: &mut PrismApp, x: f64, y: f64) -> Option<TypeHit> {
    if let Some(edited) = hit_edited(app, x, y) {
        return Some(edited);
    }
    let st = app.session.active()?;
    let key = (st.doc.id.0, st.revision);
    // The pointer asks on every move: the layouts are kept until the document changes.
    if app.type_hits.as_ref().is_none_or(|(k, _)| *k != key) {
        let shown = |path: &[usize]| (1..=path.len()).all(|n| path.get(..n).and_then(|p| st.doc.layer_at(p)).is_some_and(|l| l.visible));
        // walk() is bottom-up: the topmost first.
        let hits: Vec<TypeHit> = st.doc.walk().iter().rev().filter(|(path, _, _)| shown(path)).filter_map(|(_, _, l)| TypeHit::new(&st.doc, l.id)).collect();
        app.type_hits = Some((key, hits));
    }
    let (_, hits) = app.type_hits.as_ref()?;
    hits.iter().find(|h| h.contains(app, x, y, 0.0)).cloned()
}

/// What the Type tools' cursor says about a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hover {
    /// It starts new text.
    New,
    /// It puts the caret into text that runs this way.
    Text { vertical: bool },
    /// It ends the editing session.
    Leave,
}

/// The [`Hover`] at a document point (Photoshop 2026, observed on macOS).
pub(crate) fn hover(app: &mut PrismApp, x: f64, y: f64) -> Hover {
    let editing = app.ui.text_edit.as_ref().map(|ed| (ed.layer, ed.dragging));
    let vertical = |app: &PrismApp, id: u64| {
        let text = app.session.active().and_then(|st| text_layer(&st.doc, LayerId(id)));
        text.is_some_and(|t| t.orientation == prism_doc::text::Orientation::Vertical)
    };
    match editing {
        // Selecting text keeps the I-beam wherever the pointer goes.
        Some((id, true)) => Hover::Text { vertical: vertical(app, id) },
        // A press on other text only ends the session.
        Some((_, false)) => match hit_edited(app, x, y) {
            Some(h) => Hover::Text { vertical: h.vertical },
            None => Hover::Leave,
        },
        // Dragging out a new box.
        None if app.drag.is_some() => Hover::New,
        None => hit(app, x, y).map_or(Hover::New, |h| Hover::Text { vertical: h.vertical }),
    }
}

/// True when the layer's pixels are what our engine draws for it. A PSD's type layer keeps
/// Photoshop's pixels until it is edited, and with substituted fonts or a different line layout
/// they sit somewhere else than the glyphs the caret and selection are placed on.
fn shows_own_layout(doc: &Document, t: &TextLayer) -> bool {
    let Some(cache) = &t.cache else { return false };
    let mut eng = prism_text::shared().lock().unwrap_or_else(PoisonError::into_inner);
    let ours = eng.render(t, doc.resolution_dpi, doc.pixel_format()).1.surface.content_bounds();
    let have = cache.content_bounds();
    [(ours.x0, have.x0), (ours.y0, have.y0), (ours.x1, have.x1), (ours.y1, have.y1)].iter().all(|(a, b)| (a - b).abs() <= 1)
}

/// Start editing an existing type layer. Like Photoshop, editing shows the text as the type
/// engine lays it out, so a PSD layer is re-rendered first (inside the edit session's history
/// step, so Cancel brings Photoshop's pixels back).
fn begin_edit(app: &mut PrismApp, id: LayerId, key: &str) -> Result<(), String> {
    let st = app.session.active().ok_or("no document open")?;
    let doc = st.doc.clone();
    if let Some(t) = text_layer(&doc, id)
        && !shows_own_layout(&doc, t)
    {
        app.run("type.edit", json!({"layer": id.0, "coalesce": key}))?;
    }
    Ok(())
}

/// Edit the active type layer from its thumbnail, selecting all text like Photoshop. Reuse the
/// current session when already editing it, so Cancel and undo still cover the whole edit.
pub fn edit_active(app: &mut PrismApp) -> Result<(), String> {
    let st = app.session.active().ok_or("no document open")?;
    let id = st.active_layer.ok_or("no active layer")?;
    let n = text_layer(&st.doc, id).ok_or("active layer is not a type layer")?.text.chars().count();
    if app.ui.text_edit.as_ref().is_none_or(|ed| ed.layer != id.0) {
        commit(app);
        let key = session_key(app);
        begin_edit(app, id, &key)?;
        app.ui.text_edit = Some(TextEdit { layer: id.0, caret: n, anchor: 0, session: key, created: false, dragging: false, resize: None, preedit: None });
    } else if let Some(ed) = app.ui.text_edit.as_mut() {
        ed.anchor = 0;
        ed.caret = n;
    }
    let vertical = app.session.active().and_then(|st| text_layer(&st.doc, id)).is_some_and(|t| t.orientation == prism_doc::text::Orientation::Vertical);
    app.ui.tool = if vertical { crate::state::Tool::VerticalType } else { crate::state::Tool::Type };
    app.ui.mask_target = false;
    app.ui.vector_mask_target = false;
    Ok(())
}

/// Move-tool double click enters the clicked type layer, even with Auto-Select off.
/// Text gaps are hittable, but opaque layers above the type and hidden ancestors block it.
pub(crate) fn edit_from_move(app: &mut PrismApp, x: f64, y: f64) -> bool {
    let Some(id) = hit_layer(app, x, y) else { return false };
    let Some(st) = app.session.active() else { return false };
    let rows = st.doc.walk();
    let Some(index) = rows.iter().position(|(_, _, layer)| layer.id == id) else { return false };
    let Some((path, _, _)) = rows.get(index) else { return false };
    if st.doc.effective_locks(id).all
        || !(1..=path.len()).all(|n| path.get(..n).and_then(|p| st.doc.layer_at(p)).is_some_and(|l| l.visible))
        || prism_engine::pick_cmds::layers_at(&st.doc, x.floor() as i32, y.floor() as i32)
            .first()
            .is_some_and(|top| rows.iter().position(|(_, _, l)| l.id == *top).is_some_and(|i| i > index))
    {
        return false;
    }
    match app.run("layer.select", json!({"layer": id.0})).and_then(|_| edit_active(app)) {
        Ok(_) => true,
        Err(error) => {
            app.ui.status = error;
            app.ui.status_error = true;
            true
        }
    }
}

fn hit_offset(app: &mut PrismApp, id: LayerId, x: f64, y: f64) -> usize {
    let Some((l, aff, text)) = layout(app, id) else { return 0 };
    let (tx, ty) = to_text(&aff, x, y);
    prism_text::hit_char(&l, &text, tx, ty).0
}

fn hex(c: [f32; 4]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// Smallest paragraph box a handle drag leaves, in text-space px.
const MIN_BOX: f32 = 4.0;

/// Which box edges handle `i` moves: (left, right, top, bottom). The order matches the overlay.
fn handle_sides(i: u8) -> (bool, bool, bool, bool) {
    match i {
        0 => (true, false, true, false),
        1 => (false, true, true, false),
        2 => (false, true, false, true),
        3 => (true, false, false, true),
        4 => (false, false, true, false),
        5 => (false, true, false, false),
        6 => (false, false, false, true),
        _ => (true, false, false, false),
    }
}

pub(crate) fn box_shape(app: &PrismApp, id: LayerId) -> Option<(f32, f32, f32, f32)> {
    match app.session.active().and_then(|s| text_layer(&s.doc, id).map(|t| t.shape))? {
        prism_doc::text::TextShape::Box { x, y, width, height } => Some((x, y, width, height)),
        _ => None,
    }
}

/// The paragraph-box handle under the document point, if the layer is paragraph text.
pub(crate) fn box_handle_at(app: &mut PrismApp, id: LayerId, x: f64, y: f64) -> Option<u8> {
    let (bx, by, w, h) = box_shape(app, id)?;
    let (_, aff, _) = layout(app, id)?;
    let (r, b) = (bx + w, by + h);
    let (mx, my) = (bx + w / 2.0, by + h / 2.0);
    let spots = [(bx, by), (r, by), (r, b), (bx, b), (mx, by), (r, my), (mx, b), (bx, my)];
    let tol = f64::from(6.0 / app.current_zoom().max(0.01));
    spots
        .iter()
        .position(|&(sx, sy)| {
            let p = aff.apply(Point::new(f64::from(sx), f64::from(sy)));
            (p.x - x).abs() <= tol && (p.y - y).abs() <= tol
        })
        .map(|i| i as u8)
}

/// Drag handle `i` to the document point: the dragged edges follow it, the others stay put.
fn resize_box(app: &mut PrismApp, ed: &TextEdit, i: u8, x: f64, y: f64) {
    let id = LayerId(ed.layer);
    let Some((bx, by, w, h)) = box_shape(app, id) else { return };
    let Some((_, aff, _)) = layout(app, id) else { return };
    let (px, py) = to_text(&aff, x, y);
    let (l, r, t, b) = handle_sides(i);
    let (mut x0, mut y0, mut x1, mut y1) = (bx, by, bx + w, by + h);
    if l {
        x0 = px.min(x1 - MIN_BOX);
    }
    if r {
        x1 = px.max(x0 + MIN_BOX);
    }
    if t {
        y0 = py.min(y1 - MIN_BOX);
    }
    if b {
        y1 = py.max(y0 + MIN_BOX);
    }
    // type.edit places the box's top-left at the given document point.
    let o = aff.apply(Point::new(f64::from(x0), f64::from(y0)));
    let _ = app.run("type.edit", json!({"layer": ed.layer, "box": [o.x, o.y, x1 - x0, y1 - y0], "coalesce": ed.session}));
}

/// Pointer down with the Type tool. Returns true when the press was consumed (no box drag).
pub fn pointer_down(app: &mut PrismApp, x: f64, y: f64, shift: bool) -> bool {
    if let Some(ed) = app.ui.text_edit.clone() {
        let id = LayerId(ed.layer);
        if let Some(i) = box_handle_at(app, id, x, y) {
            if let Some(e) = app.ui.text_edit.as_mut() {
                e.resize = Some(i);
            }
            return true;
        }
        if hit_layer(app, x, y) == Some(id) {
            let off = hit_offset(app, id, x, y);
            if let Some(e) = app.ui.text_edit.as_mut() {
                e.caret = off;
                if !shift {
                    e.anchor = off;
                }
                e.dragging = true;
            }
            return true;
        }
        commit(app);
        return true; // Photoshop: a click outside commits without starting new text
    }
    if let Some(id) = hit_layer(app, x, y) {
        let _ = app.session.select_layer(id);
        let key = session_key(app);
        if begin_edit(app, id, &key).is_err() {
            return true;
        }
        let off = hit_offset(app, id, x, y);
        app.ui.text_edit = Some(TextEdit { layer: id.0, caret: off, anchor: off, session: key, created: false, dragging: true, resize: None, preedit: None });
        return true;
    }
    false
}

pub fn pointer_move(app: &mut PrismApp, x: f64, y: f64) {
    let Some(ed) = app.ui.text_edit.clone() else { return };
    if let Some(i) = ed.resize {
        resize_box(app, &ed, i, x, y);
        return;
    }
    if ed.dragging {
        let off = hit_offset(app, LayerId(ed.layer), x, y);
        if let Some(e) = app.ui.text_edit.as_mut() {
            e.caret = off;
        }
    }
}

/// Pointer up. `rect` is the dragged box (document px) when no edit session consumed the press.
pub fn pointer_up(app: &mut PrismApp, start: [f64; 2], end: [f64; 2]) {
    if let Some(e) = app.ui.text_edit.as_mut() {
        e.dragging = false;
        e.resize = None;
        return;
    }
    let (w, h) = ((end[0] - start[0]).abs(), (end[1] - start[1]).abs());
    let min = 4.0 / app.current_zoom().max(0.01) as f64;
    let o = app.ui.tool_options.clone();
    let mut p = new_text_props(app);
    p["text"] = json!(PLACEHOLDER);
    p["orientation"] = json!(if app.ui.tool == crate::state::Tool::VerticalType { "vertical" } else { "horizontal" });
    if w >= min && h >= min {
        p["box"] = json!([start[0].min(end[0]).round(), start[1].min(end[1]).round(), w.round(), h.round()]);
    } else {
        p["x"] = json!(start[0].round());
        p["y"] = json!(start[1].round());
    }
    let key = session_key(app);
    p["coalesce"] = json!(key);
    let created = app.run("type.create", p.clone()).or_else(|_| {
        // Settings the engine refuses (an edited preferences file) must not disable the tool.
        for (key, _) in std::mem::take(&mut app.ui.tool_options.type_props) {
            if let Some(m) = p.as_object_mut() {
                m.remove(&key);
            }
        }
        app.run("type.create", p)
    });
    if let Ok(v) = created
        && let Some(id) = v.get("layer").and_then(serde_json::Value::as_u64)
    {
        if o.type_aa != "sharp" {
            let _ = app.run("type.edit", json!({"layer": id, "antialias": o.type_aa, "coalesce": key}));
        }
        // Like Photoshop: the placeholder is selected, so typing replaces it.
        let n = PLACEHOLDER.chars().count();
        app.ui.text_edit = Some(TextEdit { layer: id, caret: n, anchor: 0, session: key, created: true, dragging: false, resize: None, preedit: None });
    }
}

fn session_key(app: &mut PrismApp) -> String {
    format!("type-{}", app.ui.alloc_id())
}

fn current_text(app: &PrismApp, id: LayerId) -> Option<String> {
    Some(text_layer(&app.session.active()?.doc, id)?.text.clone())
}

/// Replace the selection with `s`.
pub(crate) fn insert(app: &mut PrismApp, s: &str) {
    let Some(ed) = app.ui.text_edit.clone() else { return };
    let (a, b) = (ed.caret.min(ed.anchor), ed.caret.max(ed.anchor));
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    if a == b && s.is_empty() {
        return;
    }
    crate::type_transform::finish(app);
    if app.run("type.edit", json!({"layer": ed.layer, "replace": {"start": a, "end": b, "text": s}, "coalesce": ed.session})).is_ok()
        && let Some(e) = app.ui.text_edit.as_mut()
    {
        e.caret = a + s.chars().count();
        e.anchor = e.caret;
    }
}

/// Alt+←/→: kern the pair before the caret by `by` (1/1000 em). No pair (caret at a text or line
/// edge): nothing happens, like Photoshop. Not coalesced: one history step per press.
fn kern_pair(app: &mut PrismApp, id: LayerId, caret: usize, by: f32) {
    let Some(text) = current_text(app, id) else { return };
    let before = caret.checked_sub(1).and_then(|i| text.chars().nth(i));
    let after = text.chars().nth(caret);
    if before.is_none_or(|c| c == '\n') || after.is_none_or(|c| c == '\n') {
        return;
    }
    crate::type_transform::finish(app);
    let _ = app.run("type.edit", json!({"layer": id.0, "kernPair": {"at": caret, "by": by}}));
}

/// IME composition. The preedit text is written into the layer (so it lays out and reflows like
/// typed text) and replaced by every update; `commit` makes the result final.
fn ime_update(app: &mut PrismApp, s: &str, commit: bool) {
    let Some(ed) = app.ui.text_edit.clone() else { return };
    let Some(text) = current_text(app, LayerId(ed.layer)) else { return };
    let n = text.chars().count();
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    // An empty preedit or commit while nothing is being composed changes nothing. Wayland input
    // methods send one on every state change (the caret rectangle moving as a selection grows),
    // and it used to replace the selection, deleting the text as it was selected (#1381).
    if s.is_empty() && ed.preedit.is_none() {
        return;
    }
    let (start, end) = match ed.preedit {
        Some((p, l)) if p.saturating_add(l) <= n => (p, p + l),
        _ => (ed.caret.min(ed.anchor).min(n), ed.caret.max(ed.anchor).min(n)),
    };
    if start == end && s.is_empty() {
        if let Some(e) = app.ui.text_edit.as_mut() {
            e.preedit = None;
        }
        return;
    }
    let len = s.chars().count();
    crate::type_transform::finish(app);
    if app.run("type.edit", json!({"layer": ed.layer, "replace": {"start": start, "end": end, "text": s}, "coalesce": ed.session})).is_ok()
        && let Some(e) = app.ui.text_edit.as_mut()
    {
        e.caret = start + len;
        e.anchor = e.caret;
        e.preedit = if commit || len == 0 { None } else { Some((start, len)) };
    }
}

/// Character index of the previous / next word boundary (shared with `type.navigate`).
fn word_boundary(text: &str, from: usize, forward: bool) -> usize {
    prism_text::word_boundary(text, from, forward)
}

/// Double-click: select the word under the caret.
pub fn select_word(app: &mut PrismApp) {
    let Some(ed) = app.ui.text_edit.clone() else { return };
    let Some(text) = current_text(app, LayerId(ed.layer)) else { return };
    let chars: Vec<char> = text.chars().collect();
    let (mut a, mut b) = (ed.caret.min(chars.len()), ed.caret.min(chars.len()));
    while a > 0 && chars[a - 1].is_alphanumeric() {
        a -= 1;
    }
    while b < chars.len() && chars[b].is_alphanumeric() {
        b += 1;
    }
    if let Some(e) = app.ui.text_edit.as_mut() {
        (e.anchor, e.caret) = (a, b);
    }
}

/// Caret on the neighbouring line (±1; a column in vertical type), keeping the position
/// along the line. Works in line space, so it serves both orientations.
fn line_step(app: &mut PrismApp, id: LayerId, caret: usize, dir: i32) -> usize {
    let Some((l, _, text)) = layout(app, id) else { return caret };
    let x = l.caret(byte_of(&text, caret)).0;
    prism_text::line_step(&l, &text, caret, x, dir)
}

fn is_vertical(app: &PrismApp, id: LayerId) -> bool {
    app.session.active().and_then(|s| text_layer(&s.doc, id)).is_some_and(|t| t.orientation == prism_doc::text::Orientation::Vertical)
}

/// Whether the bar and the panels are about vertical type: the text they edit, else the tool's.
pub(crate) fn shows_vertical(app: &PrismApp) -> bool {
    target_text(app).map_or(app.ui.tool == crate::state::Tool::VerticalType, |t| t.orientation == prism_doc::text::Orientation::Vertical)
}

/// Arrow keys follow the text flow: in vertical type ↑/↓ move along the column (previous/next
/// character) and ←/→ move to the next/previous column (columns advance right to left). Returns
/// the horizontal-type key with the same meaning.
pub(crate) fn flow_key(key: egui::Key, vertical: bool) -> egui::Key {
    use egui::Key;
    if !vertical {
        return key;
    }
    match key {
        Key::ArrowUp => Key::ArrowLeft,
        Key::ArrowDown => Key::ArrowRight,
        Key::ArrowLeft => Key::ArrowDown,
        Key::ArrowRight => Key::ArrowUp,
        k => k,
    }
}

/// Line start / end for the caret's line.
fn line_edge(app: &mut PrismApp, id: LayerId, caret: usize, end: bool) -> usize {
    let Some((l, _, text)) = layout(app, id) else { return caret };
    prism_text::line_edge(&l, &text, caret, end)
}

/// Keyboard input while editing. Returns true when a type edit session is active (single-key
/// tool shortcuts must then be skipped). Handled events are removed from the frame's input.
pub fn handle_keys(app: &mut PrismApp, ctx: &egui::Context) -> bool {
    crate::type_transform::cancel_stale(app);
    if !ctx.input(|i| i.focused) {
        crate::type_transform::cancel_drag(app);
    }
    let Some(ed) = app.ui.text_edit.clone() else { return false };
    let id = LayerId(ed.layer);
    let Some(text) = current_text(app, id) else {
        app.ui.text_edit = None;
        return false;
    };
    // Undo/redo can shorten the text under us.
    let n = text.chars().count();
    if let Some(e) = app.ui.text_edit.as_mut() {
        e.caret = e.caret.min(n);
        e.anchor = e.anchor.min(n);
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(530)); // caret blink
    let events = ctx.input(|i| i.events.clone());
    let vertical_flow = is_vertical(app, id);
    let mut handled = vec![false; events.len()];
    for (k, ev) in events.iter().enumerate() {
        let Some(ed) = app.ui.text_edit.clone() else { break };
        let (a, b) = (ed.caret.min(ed.anchor), ed.caret.max(ed.anchor));
        let text = current_text(app, id).unwrap_or_default();
        let n = text.chars().count();
        let set = |app: &mut PrismApp, caret: usize, extend: bool| {
            if let Some(e) = app.ui.text_edit.as_mut() {
                e.caret = caret.min(n);
                if !extend {
                    e.anchor = e.caret;
                }
            }
        };
        handled[k] = true;
        match ev {
            egui::Event::Text(s) | egui::Event::Paste(s) => insert(app, s),
            // A bare line break from the IME is the Enter key, which the key arm handles.
            egui::Event::Ime(egui::ImeEvent::Preedit { text: s, .. } | egui::ImeEvent::Commit(s)) if s == "\n" || s == "\r" => handled[k] = false,
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => ime_update(app, text, false),
            egui::Event::Ime(egui::ImeEvent::Commit(s)) => ime_update(app, s, true),
            egui::Event::Ime(_) => {}
            egui::Event::Copy | egui::Event::Cut => {
                if a < b {
                    ctx.copy_text(text.chars().skip(a).take(b - a).collect());
                    if matches!(ev, egui::Event::Cut) {
                        insert(app, "");
                    }
                }
            }
            egui::Event::Key { key, pressed: true, modifiers: m, .. } => {
                use egui::Key;
                let key = &flow_key(*key, vertical_flow);
                match key {
                    Key::Backspace | Key::Delete => {
                        if a == b {
                            let fwd = *key == Key::Delete;
                            let to = match (fwd, m.alt, m.command) {
                                (false, _, true) => line_edge(app, id, a, false),
                                (false, true, _) => word_boundary(&text, a, false),
                                (false, _, _) => a.saturating_sub(1),
                                (true, true, _) => word_boundary(&text, a, true),
                                (true, _, _) => (a + 1).min(n),
                            };
                            if to != a {
                                if let Some(e) = app.ui.text_edit.as_mut() {
                                    e.anchor = to;
                                }
                                insert(app, "");
                            }
                        } else {
                            insert(app, "");
                        }
                    }
                    // Photoshop: Alt/Option+←/→ at a collapsed caret kerns the pair before it by
                    // 20/1000 em (100 with ⌘/Ctrl), one history step per press.
                    Key::ArrowLeft | Key::ArrowRight if m.alt && !m.shift && a == b => {
                        let step = if m.command { 100.0 } else { 20.0 };
                        kern_pair(app, id, ed.caret, if *key == Key::ArrowRight { step } else { -step });
                    }
                    Key::ArrowLeft | Key::ArrowRight => {
                        let fwd = *key == Key::ArrowRight;
                        // Word movement: ⌘/Ctrl (Photoshop's; Alt is kerning), and Alt+Shift
                        // extends the selection by words; Home/End go to the line edges.
                        let to = if m.command || m.alt {
                            word_boundary(&text, ed.caret, fwd)
                        } else if a != b && !m.shift {
                            if fwd { b } else { a }
                        } else if fwd {
                            ed.caret + 1
                        } else {
                            ed.caret.saturating_sub(1)
                        };
                        set(app, to, m.shift);
                    }
                    Key::ArrowUp | Key::ArrowDown => {
                        let to = if m.command {
                            if *key == Key::ArrowUp { 0 } else { n }
                        } else {
                            line_step(app, id, ed.caret, if *key == Key::ArrowUp { -1 } else { 1 })
                        };
                        set(app, to, m.shift);
                    }
                    Key::Home | Key::End => {
                        let to = line_edge(app, id, ed.caret, *key == Key::End);
                        set(app, to, m.shift);
                    }
                    Key::Enter if m.command => commit(app),
                    Key::Enter => insert(app, "\n"),
                    Key::Escape if crate::type_transform::active(app) => crate::type_transform::cancel_drag(app),
                    Key::Escape => commit(app),
                    Key::A if m.command && !m.shift && !m.alt => {
                        if let Some(e) = app.ui.text_edit.as_mut() {
                            e.anchor = 0;
                            e.caret = n;
                        }
                    }
                    // Photoshop: while editing type, ⌘/Ctrl+T shows or hides the Character panel
                    // (Free Transform of the layer being typed into is not what it means here).
                    Key::T if m.command && !m.shift && !m.alt => {
                        let _ = crate::menus::invoke(app, ctx, "window.panel.character", json!({}));
                    }
                    // Other command shortcuts (⌘Z, ⌘S, …) pass through to the menus.
                    _ if m.command => {
                        if *key == Key::Z {
                            crate::type_transform::cancel_drag(app);
                        }
                        handled[k] = false;
                    }
                    _ => {}
                }
            }
            egui::Event::Key { pressed: false, modifiers: m, .. } => handled[k] = !m.command,
            _ => handled[k] = false,
        }
    }
    if handled.iter().any(|h| *h) {
        let mut k = 0;
        ctx.input_mut(|i| {
            i.events.retain(|_| {
                let keep = !handled.get(k).copied().unwrap_or(false);
                k += 1;
                keep
            })
        });
    }
    app.ui.text_edit.is_some()
}

/// End the editing session. A new layer left empty is deleted; a new layer is named after its text.
pub fn commit(app: &mut PrismApp) {
    if app.ui.tool.is_type() {
        crate::type_transform::finish(app);
    }
    crate::type_transform::reset(app);
    let Some(ed) = app.ui.text_edit.take() else { return };
    let Some(text) = current_text(app, LayerId(ed.layer)) else { return };
    if text.trim().is_empty() && ed.created {
        let _ = app.run("layer.delete", json!({"layer": ed.layer}));
    } else if ed.created {
        let name = prism_engine::type_cmds::layer_name(&text);
        let _ = app.run("type.edit", json!({"layer": ed.layer, "name": name, "coalesce": ed.session}));
    }
}

/// Selection highlight, caret and text frame over the canvas.
pub fn draw_overlay(app: &mut PrismApp, painter: &egui::Painter, xf: &ViewXform) {
    let Some(ed) = app.ui.text_edit.clone() else { return };
    let id = LayerId(ed.layer);
    let Some((l, aff, text)) = layout(app, id) else { return };
    let t = crate::theme::Tokens::get(painter.ctx());
    // Text space → screen.
    let scr_t = |x: f32, y: f32| -> Pos2 {
        let p = aff.apply(Point::new(x as f64, y as f64));
        xf.to_screen(p.x as f32, p.y as f32)
    };
    // Line space (lines, clusters, carets) → screen: vertical type turns it 90° clockwise.
    let scr = |x: f32, y: f32| -> Pos2 {
        let (x, y) = l.to_text(x, y);
        scr_t(x, y)
    };
    // Tell the OS where the caret is: this is what enables the IME and places its candidate window.
    {
        let (x, top, bot) = l.caret(byte_of(&text, ed.caret));
        let (x, top, bot) = if l.lines.is_empty() { (0.0, -(12.0 * l.px_per_pt.max(1.0)), 3.0) } else { (x, top, bot) };
        let r = egui::Rect::from_two_pos(scr(x, top), scr(x, bot)).expand(1.0);
        painter.ctx().output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Normal, rect: r, cursor_rect: r, should_interrupt_composition: false });
        });
    }
    // Frame: paragraph text shows its box with handles; point text an underline per line.
    let mods = crate::workspace_ui::sticky_mods(app, painter.ctx().input(|i| i.modifiers));
    if crate::type_transform::draw(app, painter, xf, mods) {
        return;
    }
    let shape = app.session.active().and_then(|s| text_layer(&s.doc, id).map(|t| t.shape));
    let frame = Stroke::new(1.0, t.accent);
    match shape {
        Some(prism_doc::text::TextShape::Box { x, y, width, height }) => {
            let c = [scr_t(x, y), scr_t(x + width, y), scr_t(x + width, y + height), scr_t(x, y + height)];
            painter.add(egui::Shape::closed_line(c.to_vec(), frame));
            let mids = [c[0].lerp(c[1], 0.5), c[1].lerp(c[2], 0.5), c[2].lerp(c[3], 0.5), c[3].lerp(c[0], 0.5)];
            for p in c.iter().chain(mids.iter()) {
                let r = egui::Rect::from_center_size(*p, egui::vec2(7.0, 7.0));
                painter.rect_filled(r, 0.0, Color32::WHITE);
                painter.rect_stroke(r, 0.0, frame, egui::StrokeKind::Inside);
            }
        }
        _ => {
            for ln in &l.lines {
                // Horizontal: just under the baseline; vertical: the column's centre line.
                let y = if l.vertical { ln.baseline } else { ln.baseline + ln.descent * 0.25 };
                painter.line_segment([scr(ln.x0.min(0.0), y), scr(ln.x1.max(ln.x0 + 1.0), y)], Stroke::new(1.0, t.accent.gamma_multiply(0.8)));
            }
        }
    }
    // Uncommitted IME text is underlined.
    if let Some((ps, pl)) = ed.preedit {
        let (a, b) = (byte_of(&text, ps), byte_of(&text, ps + pl));
        for (li, ln) in l.lines.iter().enumerate() {
            let xs: Vec<(f32, f32)> =
                l.clusters.iter().filter(|c| c.line == li && c.range.start >= a && c.range.end <= b).map(|c| (c.x, c.x + c.advance)).collect();
            let (x0, x1) = xs.iter().fold((f32::MAX, f32::MIN), |(lo, hi), (p, q)| (lo.min(*p), hi.max(*q)));
            if x0 < x1 {
                let y = ln.baseline + ln.descent * 0.5;
                painter.line_segment([scr(x0, y), scr(x1, y)], Stroke::new(1.5, t.accent));
            }
        }
    }
    // Selection: per line, the clusters inside [a, b).
    let (a, b) = (byte_of(&text, ed.caret.min(ed.anchor)), byte_of(&text, ed.caret.max(ed.anchor)));
    if a < b {
        let fill = Color32::from_rgba_unmultiplied(t.accent.r(), t.accent.g(), t.accent.b(), 110);
        for (li, ln) in l.lines.iter().enumerate() {
            let xs: Vec<(f32, f32)> =
                l.clusters.iter().filter(|c| c.line == li && c.range.start >= a && c.range.end <= b).map(|c| (c.x, c.x + c.advance)).collect();
            let (mut x0, mut x1) = xs.iter().fold((f32::MAX, f32::MIN), |(lo, hi), (p, q)| (lo.min(*p), hi.max(*q)));
            // A selected line break shows as a small sliver past the line end.
            if b > ln.range.end && a <= ln.range.end {
                x1 = x1.max(ln.x1 + (ln.ascent + ln.descent) * 0.25);
                x0 = x0.min(ln.x1);
            }
            if x0 < x1 {
                let (top, bot) = (ln.baseline - ln.ascent, ln.baseline + ln.descent);
                painter.add(egui::Shape::convex_polygon(vec![scr(x0, top), scr(x1, top), scr(x1, bot), scr(x0, bot)], fill, Stroke::NONE));
            }
        }
    } else {
        // Blinking caret (Photoshop's ~0.53 s rhythm), solid while dragging.
        let time = painter.ctx().input(|i| i.time);
        if ed.dragging || (time * 1000.0 / 530.0) as i64 % 2 == 0 {
            let (x, top, bot) = l.caret(a);
            let (x, top, bot) = if l.lines.is_empty() { (0.0, -(12.0 * l.px_per_pt.max(1.0)), 3.0) } else { (x, top, bot) };
            let c = if crate::theme::Tokens::get(painter.ctx()).pro { Color32::WHITE } else { Color32::BLACK };
            painter.line_segment([scr(x, top), scr(x, bot)], Stroke::new(1.5, c));
            painter.line_segment([scr(x, top), scr(x, bot)], Stroke::new(0.75, Color32::BLACK));
        }
    }
}

/// Font families (bundled + system + locally loaded), cached until registration changes.
pub fn families() -> std::sync::Arc<Vec<String>> {
    type Cache = (u64, std::sync::Arc<Vec<String>>);
    static FAMILIES: std::sync::OnceLock<std::sync::Mutex<Cache>> = std::sync::OnceLock::new();
    let cache = FAMILIES.get_or_init(|| std::sync::Mutex::new((u64::MAX, Default::default())));
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    let revision = prism_engine::type_font_cmds::revision();
    if cache.0 != revision {
        let names = prism_text::shared().lock().unwrap_or_else(|e| e.into_inner()).fonts.families();
        *cache = (revision, std::sync::Arc::new(names));
    }
    cache.1.clone()
}

/// Reading font metadata is cached across frames and invalidated by local font imports.
#[cfg(test)]
fn korean_family_names() -> std::sync::Arc<std::collections::HashMap<String, String>> {
    type Cache = (u64, std::sync::Arc<std::collections::HashMap<String, String>>);
    static NAMES: std::sync::OnceLock<std::sync::Mutex<Cache>> = std::sync::OnceLock::new();
    let mut cache = NAMES.get_or_init(|| std::sync::Mutex::new((u64::MAX, Default::default()))).lock().unwrap_or_else(|e| e.into_inner());
    let revision = prism_engine::type_font_cmds::revision();
    if cache.0 != revision {
        let names = prism_text::shared().lock().unwrap_or_else(|e| e.into_inner()).fonts.korean_family_names();
        *cache = (revision, std::sync::Arc::new(names));
    }
    cache.1.clone()
}

#[derive(Default)]
struct FontCatalog {
    names: std::collections::HashMap<String, String>,
    korean: std::collections::HashSet<String>,
}

fn font_catalog() -> Arc<FontCatalog> {
    type Cache = (u64, Arc<FontCatalog>);
    static DETAILS: std::sync::OnceLock<std::sync::Mutex<Cache>> = std::sync::OnceLock::new();
    let mut cache = DETAILS.get_or_init(|| std::sync::Mutex::new((u64::MAX, Default::default()))).lock().unwrap_or_else(PoisonError::into_inner);
    let revision = prism_engine::type_font_cmds::revision();
    if cache.0 != revision {
        let details = prism_text::shared().lock().unwrap_or_else(PoisonError::into_inner).fonts.family_details();
        let korean = details.iter().filter(|f| f.supports_korean).map(|f| f.family.clone()).collect();
        let names = details.into_iter().map(|f| (f.family, f.display_name)).collect();
        *cache = (revision, Arc::new(FontCatalog { names, korean }));
    }
    cache.1.clone()
}

fn family_label<'a>(family: &'a str, names: &'a std::collections::HashMap<String, String>) -> &'a str {
    names.get(family).map(String::as_str).unwrap_or(family)
}

fn weight_name(w: f32) -> &'static str {
    match w.round() as i32 {
        ..=150 => "Thin",
        151..=250 => "ExtraLight",
        251..=350 => "Light",
        351..=450 => "Regular",
        451..=550 => "Medium",
        551..=650 => "SemiBold",
        651..=750 => "Bold",
        751..=850 => "ExtraBold",
        _ => "Black",
    }
}

/// Style names ("Regular", "Bold Italic", …) available for a family.
pub fn styles(family: &str) -> Vec<String> {
    let faces = prism_text::shared().lock().map(|mut e| e.fonts.faces(family)).unwrap_or_default();
    let mut v: Vec<(i32, bool, String)> = faces
        .iter()
        .map(|f| {
            let w = weight_name(f.weight);
            let name = match (w, f.italic) {
                ("Regular", true) => "Italic".to_string(),
                (w, true) => format!("{w} Italic"),
                (w, false) => w.to_string(),
            };
            (f.weight.round() as i32, f.italic, name)
        })
        .collect();
    v.sort();
    v.dedup_by(|a, b| a.2 == b.2);
    let v: Vec<String> = v.into_iter().map(|x| x.2).collect();
    if v.is_empty() { vec![tl!("Regular").into()] } else { v }
}

/// Localized style label for the dropdown. The raw string stays the engine's `fontStyle` key;
/// the words (weights and "Italic") are translated in the `fontWeight` context, where "Light"
/// means a weight — unlike the Camera Raw "Light" section.
pub fn style_label(style: &str) -> String {
    style.split(' ').map(|w| crate::i18n::tr_ctx(crate::i18n::current(), "fontWeight", w)).collect::<Vec<_>>().join(" ")
}

/// Searchable font-family combo box.
pub(crate) fn font_picker(app: &mut PrismApp, ui: &mut egui::Ui, current: &mut String, width: f32) -> bool {
    let favorites = app.session.prefs().type_.favorite_fonts.clone();
    let catalog = font_catalog();
    let action = font_picker_catalog(ui, current, width, &families(), &favorites, &catalog.names, &catalog.korean, &mut app.ui.tool_options.type_font_filter);
    if let Some((family, favorite)) = action.favorite
        && let Err(e) = app.run("type.favoriteFont", json!({"family":family, "favorite":favorite}))
    {
        app.ui.status = e;
        app.ui.status_error = true;
    }
    if action.import
        && let Err(e) = app.pick_file_bytes(|app, name, bytes| {
            if bytes.len() > prism_engine::type_font_cmds::MAX_FONT_BYTES {
                return Err("font exceeds 64 MiB".into());
            }
            let data = prism_engine::paint::tile::b64_encode(&bytes);
            let result = app.run("type.importFont", json!({"data":data}))?;
            app.ui.status = format!("{}: {}", tl!("Loaded font (this session)"), crate::file_open::display_name(&name));
            app.ui.status_error = false;
            Ok(result)
        })
        && e != crate::file_dialog::CANCELLED
    {
        app.ui.status = e;
        app.ui.status_error = true;
    }
    action.changed
}

#[derive(Default)]
struct FontPickerAction {
    changed: bool,
    favorite: Option<(String, bool)>,
    import: bool,
}

/// Favorite families first, preserving alphabetical order inside each section and search.
#[cfg(test)]
fn ordered_families<'a>(families: &'a [String], favorites: &[String], query: &str) -> Vec<&'a String> {
    ordered_families_with_names(families, favorites, query, &Default::default())
}

#[cfg(test)]
fn ordered_families_with_names<'a>(
    families: &'a [String],
    favorites: &[String],
    query: &str,
    names: &std::collections::HashMap<String, String>,
) -> Vec<&'a String> {
    let mut visible: Vec<_> =
        families.iter().filter(|f| query.is_empty() || f.to_lowercase().contains(query) || family_label(f, names).to_lowercase().contains(query)).collect();
    visible.sort_by_cached_key(|f| (!favorites.contains(f), family_label(f, names).to_lowercase(), f.to_lowercase()));
    visible
}

fn favorite_star(ui: &mut egui::Ui, family: &str, favorite: bool) -> bool {
    let label = format!("{} {family}", if favorite { tl!("Unfavorite") } else { tl!("Favorite") });
    let r = ui.add(egui::Button::new("").frame(false).min_size(egui::vec2(22.0, 20.0))).on_hover_text(&label);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let center = r.rect.center();
    let points = (0..10)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / 10.0 - std::f32::consts::FRAC_PI_2;
            center + egui::vec2(angle.cos(), angle.sin()) * if i % 2 == 0 { 8.0 } else { 3.5 }
        })
        .collect();
    let color = ui.visuals().text_color();
    ui.painter().add(egui::Shape::Path(egui::epaint::PathShape {
        points,
        closed: true,
        fill: if favorite { color } else { egui::Color32::TRANSPARENT },
        stroke: egui::Stroke::new(1.0, color).into(),
    }));
    r.clicked()
}

/// Maximum height of the font menu.
const FONT_MENU_HEIGHT: f32 = 460.0;

#[allow(clippy::too_many_arguments)]
fn font_picker_catalog(
    ui: &mut egui::Ui,
    current: &mut String,
    width: f32,
    families: &[String],
    favorites: &[String],
    names: &std::collections::HashMap<String, String>,
    korean: &std::collections::HashSet<String>,
    filter: &mut crate::state::TypeFontFilter,
) -> FontPickerAction {
    let mut action = FontPickerAction::default();
    let search_id = ui.id().with("font-search");
    let combo = egui::ComboBox::from_id_salt("type-font")
        .selected_text(family_label(current, names))
        .width(width)
        .height(FONT_MENU_HEIGHT)
        .icon(crate::widgets::chevron_icon)
        // Clicks inside the menu (the search field, the scroll bar) must not close it (#1369);
        // picking a font closes it explicitly below.
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let menu_width = 560.0_f32.min((ui.ctx().content_rect().width() - 24.0).max(100.0));
    combo.show_ui(ui, |ui| {
        ui.set_width(menu_width);
        let (pass_id, focus_id, height_id) = (search_id.with("pass"), search_id.with("focus"), search_id.with("height"));
        let pass = ui.ctx().cumulative_pass_nr();
        let last_pass: Option<u64> = ui.data(|d| d.get_temp(pass_id));
        // Freshly opened (not drawn last pass): focus the search field whatever the query, and keep
        // asking until it has focus (the first pass is egui's invisible sizing pass) (#1369).
        let opened = last_pass.is_none_or(|p| p.saturating_add(1) < pass);
        let mut focus = opened || ui.data(|d| d.get_temp(focus_id)).unwrap_or(false);
        let mut q: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
        let r = crate::widgets::text_field(ui, egui::TextEdit::singleline(&mut q).hint_text(tl!("Search fonts")).desired_width(200.0));
        if r.has_focus() {
            focus = false;
        } else if focus {
            r.request_focus();
        }
        ui.data_mut(|d| {
            d.insert_temp(pass_id, pass);
            d.insert_temp(focus_id, focus);
            d.insert_temp(search_id, q.clone());
        });
        if ui.button(tl!("Load Font File…")).on_hover_text(tl!("TTF, OTF, TTC, OTC — available until Prism exits")).clicked() {
            action.import = true;
            r.surrender_focus();
            ui.close();
        }
        ui.horizontal(|ui| {
            ui.selectable_value(filter, crate::state::TypeFontFilter::All, tl!("All fonts"));
            ui.selectable_value(filter, crate::state::TypeFontFilter::Korean, tl!("Korean only"));
        });
        ui.separator();
        let ql = q.to_lowercase();
        let mut visible: Vec<_> = families
            .iter()
            .filter(|f| {
                (*filter == crate::state::TypeFontFilter::All || korean.contains(*f))
                    && (ql.is_empty() || f.to_lowercase().contains(&ql) || family_label(f, names).to_lowercase().contains(&ql))
            })
            .collect();
        let group = |f: &String| {
            if favorites.contains(f) {
                0
            } else if korean.contains(f) {
                1
            } else {
                2
            }
        };
        visible.sort_by_cached_key(|f| (group(f), family_label(f, names).to_lowercase(), f.to_lowercase()));
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut previous_group = None;
        for f in visible {
            let favorite = favorites.contains(f);
            if previous_group.is_some_and(|g| g != group(f)) {
                ui.separator();
            }
            previous_group = Some(group(f));
            ui.allocate_ui_with_layout(egui::vec2(menu_width, 36.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if favorite_star(ui, family_label(f, names), favorite) {
                    action.favorite = Some((f.clone(), !favorite));
                    r.request_focus();
                }
                if ui
                    .add_sized(
                        [((menu_width - 260.0).max(40.0)), 36.0],
                        egui::Button::selectable(f == current, (family_label(f, names), egui::Atom::grow())).truncate(),
                    )
                    .on_hover_text(f)
                    .clicked()
                {
                    *current = f.clone();
                    action.changed = true;
                    r.surrender_focus();
                    ui.data_mut(|d| d.remove::<String>(search_id));
                    ui.close();
                }
                crate::font_preview::paint(ui, f);
            });
        }
        // egui measures a popup only when it opens and never lets it grow back, so a filtered
        // list would leave the menu short after the query is cleared (#1369). Keep the unfiltered
        // height while searching.
        if ql.is_empty() {
            let h = ui.min_rect().height();
            ui.data_mut(|d| d.insert_temp(height_id, h));
        } else if let Some(h) = ui.data(|d| d.get_temp::<f32>(height_id)) {
            ui.set_min_height(h.min(FONT_MENU_HEIGHT));
        }
    });
    action
}

/// The type layer the options bar edits: the one being edited, else the active layer if it is type.
fn target(app: &PrismApp) -> Option<(u64, Option<[usize; 2]>)> {
    if let Some(ed) = &app.ui.text_edit {
        let (a, b) = (ed.caret.min(ed.anchor), ed.caret.max(ed.anchor));
        return Some((ed.layer, (a < b).then_some([a, b])));
    }
    let st = app.session.active()?;
    let id = st.active_layer?;
    text_layer(&st.doc, id).map(|_| (id.0, None))
}

/// Scale of the target layer's transform. Like Photoshop, sizes show and edit as the layer
/// appears: a 12 pt layer scaled 200% (common in PSDs) reads 24 pt.
pub(crate) fn shown_scale(app: &PrismApp) -> f32 {
    let Some((id, _)) = target(app) else { return 1.0 };
    let Some(t) = app.session.active().and_then(|st| text_layer(&st.doc, LayerId(id))) else { return 1.0 };
    let m = t.transform.m;
    let k = (m[0] * m[3] - m[1] * m[2]).abs().sqrt() as f32;
    if k.is_finite() && k > 1e-3 { k } else { 1.0 }
}

/// Coalesce key while a field is being scrubbed: every step of one drag shares one history step
/// (Photoshop's single step per scrub, #124). Unique per press, so two drags are two steps.
fn drag_key(ctx: &egui::Context) -> Option<String> {
    let id = ctx.dragged_id()?;
    let t = ctx.input(|i| i.pointer.press_start_time())?;
    Some(format!("type-drag-{}-{}", id.value(), t.to_bits()))
}

/// Apply character/paragraph properties to the target (selection, else whole layer) and remember
/// them for new text; without a target, only remember them.
pub(crate) fn apply(app: &mut PrismApp, ctx: &egui::Context, props: serde_json::Value) {
    let scale = shown_scale(app);
    let Some((layer, range)) = target(app) else { return remember(app, &props, scale) };
    let mut p = props.clone();
    p["layer"] = json!(layer);
    if let Some(r) = range {
        p["range"] = json!(r);
    }
    if let Some(key) = app.ui.text_edit.as_ref().map(|ed| ed.session.clone()).or_else(|| drag_key(ctx)) {
        p["coalesce"] = json!(key);
    }
    match app.run("type.setStyle", p) {
        Ok(_) => remember(app, &props, scale),
        Err(e) => {
            app.ui.status = e;
            app.ui.status_error = true;
        }
    }
}

/// A colour of the active document's text as a screen colour.
pub(crate) fn screen_rgb(app: &PrismApp, rgb: [f32; 3]) -> [f32; 3] {
    let Some(st) = app.session.active() else { return rgb };
    let [r, g, b, _] = prism_engine::depth_cmds::screen(&st.doc, [rgb[0], rgb[1], rgb[2], 1.0]);
    [r, g, b]
}

/// Open the shared Color Picker with a snapshot of the text target. Sampling or cancelling
/// the dialog never changes the text selection, tool colours, or document history.
pub fn open_color_picker(app: &mut PrismApp, rgb: [f32; 3]) -> u64 {
    if let Some((layer, range)) = target(app) {
        let mut params = json!({"layer": layer});
        if let Some(range) = range {
            params["range"] = json!(range);
        }
        if let Some(ed) = &app.ui.text_edit {
            params["coalesce"] = json!(ed.session);
        }
        // `rgb` is the text's own colour; the picker takes screen colours.
        let rgb = screen_rgb(app, rgb);
        crate::color_picker_ui::open_for_command(app, "Color Picker (Text Color)", rgb, "type.setStyle", params)
    } else {
        crate::color_picker_ui::open(app, "foreground")
    }
}

/// While characters are selected in a type layer, a new foreground colour (Color and Swatches
/// panels, the Color Picker) recolours them, in the editing session's history step.
pub fn foreground_changed(app: &mut PrismApp) {
    let Some((layer, Some(range))) = target(app) else { return };
    let Some(ed) = app.ui.text_edit.as_ref() else { return };
    let p = json!({"layer": layer, "range": range, "color": hex(app.session.tools.foreground), "coalesce": ed.session});
    let _ = app.run("type.setStyle", p);
}

/// The type layer the options bar and panels show.
pub(crate) fn target_text(app: &PrismApp) -> Option<TextLayer> {
    let (id, _) = target(app)?;
    text_layer(&app.session.active()?.doc, LayerId(id)).cloned()
}

/// The layer the Warp Text dialog edits and, while its text is being edited, that session's key.
pub(crate) fn warp_target(app: &PrismApp) -> Option<(u64, Option<String>)> {
    target(app).map(|(id, _)| (id, app.ui.text_edit.as_ref().map(|ed| ed.session.clone())))
}

/// What new text starts with, as `type.create` keys: the options bar's settings and everything
/// set last in the Character and Paragraph panels.
fn new_text_props(app: &PrismApp) -> serde_json::Value {
    let o = &app.ui.tool_options;
    let mut p = serde_json::Value::Object(o.type_props.clone());
    p["font"] = json!(o.type_font);
    p["fontStyle"] = json!(o.type_style);
    p["size"] = json!(o.type_size);
    p["align"] = json!(o.type_align);
    p["color"] = json!(hex(app.session.tools.foreground));
    p
}

/// The styles the Character and Paragraph panels show: the target's, else new text's.
pub(crate) fn shown_styles(app: &PrismApp) -> (prism_doc::text::CharStyle, prism_doc::text::ParagraphStyle) {
    styles_at(app).unwrap_or_else(|| {
        let (mut c, mut p) = app.session.type_defaults.clone().unwrap_or_default();
        let props = new_text_props(app);
        prism_engine::type_cmds::apply_char_props(&mut c, &props);
        prism_engine::type_cmds::apply_para_props(&mut p, &props);
        (c, p)
    })
}

/// Keeps `props` for the next new text. `size` is as shown (`shown` × the layer's own).
fn remember(app: &mut PrismApp, props: &serde_json::Value, shown: f32) {
    let Some(m) = props.as_object() else { return };
    let o = &mut app.ui.tool_options;
    for (key, v) in m {
        match key.as_str() {
            "font" => v.as_str().map(|f| o.type_font = f.into()),
            "fontStyle" => v.as_str().map(|f| o.type_style = f.into()),
            "size" => v.as_f64().filter(|v| v.is_finite()).map(|v| o.type_size = (v as f32 * shown).clamp(0.1, 1296.0)),
            "align" => v.as_str().map(|a| o.type_align = a.into()),
            // The foreground colour is the text's; a kerned pair is that pair's alone.
            "color" => None,
            "kerning" if !v.is_string() => None,
            "features" => v.as_object().map(|tags| {
                let mut kept = o.type_props.get("features").and_then(serde_json::Value::as_object).cloned().unwrap_or_default();
                kept.extend(tags.clone());
                o.type_props.insert(key.clone(), kept.into());
            }),
            _ => {
                o.type_props.insert(key.clone(), v.clone());
                None
            }
        };
    }
}

/// The font family and style lists, side by side.
pub(crate) fn font_fields(app: &mut PrismApp, ui: &mut egui::Ui, id: &str, c: &prism_doc::text::CharStyle, family_w: f32, style_w: f32) {
    let mut fam = c.font_family.clone();
    let mut style = if c.font_style.is_empty() { "Regular".to_string() } else { c.font_style.clone() };
    ui.push_id(id, |ui| {
        if font_picker(app, ui, &mut fam, family_w) {
            let st = styles(&fam);
            style = if st.contains(&style) { style.clone() } else { st.first().cloned().unwrap_or_else(|| "Regular".into()) };
            apply(app, ui.ctx(), json!({"font": fam, "fontStyle": style}));
        }
    });
    let opts: Vec<(String, String)> = styles(&fam).into_iter().map(|s| (s.clone(), style_label(&s))).collect();
    let opts_ref: Vec<(String, &str)> = opts.iter().map(|(a, b)| (a.clone(), b.as_str())).collect();
    if crate::widgets::dropdown(ui, &format!("{id}-style"), &mut style, &opts_ref, style_w) {
        apply(app, ui.ctx(), json!({"fontStyle": style}));
    }
}

/// The text colour's swatch: a click opens the Color Picker.
pub(crate) fn color_swatch(app: &mut PrismApp, ui: &mut egui::Ui, c: &prism_doc::text::CharStyle, size: egui::Vec2) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let rgb = c.color.to_rgb();
    let shown = screen_rgb(app, rgb);
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    ui.painter().rect_filled(rect, t.radius_sm, Color32::from_rgb(q(shown[0]), q(shown[1]), q(shown[2])));
    ui.painter().rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.field_border), egui::StrokeKind::Inside);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tl!("Set the text color"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tl!("Set the text color")));
    if resp.clicked() {
        open_color_picker(app, rgb);
    }
}

/// The anti-aliasing list (the Type menu's methods).
pub(crate) fn anti_alias_field(app: &mut PrismApp, ui: &mut egui::Ui, id: &str, width: f32) {
    let shown = target_text(app).map(|t| prism_engine::type_extra_cmds::aa_name(t.antialias).to_string());
    let mut aa = shown.unwrap_or_else(|| app.ui.tool_options.type_aa.clone());
    let opts: Vec<(String, &str)> = ["none", "sharp", "crisp", "strong", "smooth", "windowsLcd", "windows"]
        .into_iter()
        .filter_map(|k| prism_engine::commands::find(&format!("type.antiAlias.{k}")).map(|c| (k.to_string(), c.label)))
        .collect();
    if crate::widgets::dropdown(ui, id, &mut aa, &opts, width) {
        app.ui.tool_options.type_aa = aa.clone();
        if let Some((layer, _)) = target(app) {
            let mut p = json!({"layer": layer, "antialias": aa});
            if let Some(ed) = &app.ui.text_edit {
                p["coalesce"] = json!(ed.session);
            }
            report(app, "type.edit", p);
        }
    }
}

/// Runs a command, showing why it failed in the status bar.
fn report(app: &mut PrismApp, id: &str, p: serde_json::Value) {
    if let Err(e) = app.run(id, p) {
        app.ui.status = e;
        app.ui.status_error = true;
    }
}

/// The dock's Character and Paragraph panels, wherever each one is.
const PANELS: [crate::dock_model::PanelId; 2] = [crate::dock_model::PanelId::Character, crate::dock_model::PanelId::Paragraph];

/// Shows the Character and Paragraph panels, or hides them when either is showing.
fn toggle_panels(app: &mut PrismApp, pro: bool) {
    use crate::dock_model::{panel_showing, toggle_panel};
    let showing = PANELS.iter().any(|p| panel_showing(&app.ui, *p, pro));
    // Paragraph first: in a shared group the panel shown last is the one in front.
    for p in PANELS.iter().rev() {
        toggle_panel(&mut app.ui, *p, pro, Some(!showing));
    }
}

/// Photoshop's Type options bar.
pub fn options_bar(app: &mut PrismApp, ui: &mut egui::Ui) {
    use crate::type_panel_ui::toggle;
    let t = crate::theme::Tokens::get(ui.ctx());
    let (c, para) = shown_styles(app);
    let layer = target_text(app);
    let vline = |ui: &mut egui::Ui| crate::widgets::vline(ui, 22.0);
    ui.spacing_mut().item_spacing.x = 6.0;
    if toggle(ui, "opt-type-orientation", 26.0, false, true, "Toggle text orientation") {
        use crate::state::Tool;
        match (target(app), &layer) {
            (Some((id, _)), Some(_)) => {
                let to = if is_vertical(app, LayerId(id)) { "horizontal" } else { "vertical" };
                report(app, &format!("type.orientation.{to}"), json!({"layer": id}));
            }
            // Nothing to turn: the next text's direction is the tool's.
            _ => app.ui.tool = if app.ui.tool == Tool::VerticalType { Tool::Type } else { Tool::VerticalType },
        }
    }
    vline(ui);
    font_fields(app, ui, "type-bar", &c, 165.0, 150.0);
    vline(ui);
    let k = shown_scale(app);
    let mut size = c.size_pt * k;
    let scrubbed = font_size_icon(ui, &mut size, 22.0, 0.1..=1296.0);
    if crate::widgets::preset_value_field(ui, tl!("Font size"), &mut size, 0.1..=1296.0, "pt", 80.0, &crate::type_panel_ui::SIZES) || scrubbed {
        apply(app, ui.ctx(), json!({"size": size / k}));
    }
    vline(ui);
    ui.spacing_mut().item_spacing.x = 2.0;
    {
        use prism_doc::text::TextAlign as A;
        let vertical = shows_vertical(app);
        for align in [A::Left, A::Center, A::Right] {
            let (key, icon, tip) = crate::type_panel_ui::align_look(align, vertical);
            if toggle(ui, icon, 26.0, para.align == align, true, tip) {
                apply(app, ui.ctx(), json!({"align": key}));
            }
        }
    }
    ui.spacing_mut().item_spacing.x = 6.0;
    vline(ui);
    color_swatch(app, ui, &c, egui::vec2(28.0, 18.0));
    vline(ui);
    ui.spacing_mut().item_spacing.x = 4.0;
    let dynamic = layer.as_ref().is_some_and(|l| l.dynamic);
    if toggle(ui, "opt-type-dynamic", 26.0, dynamic, layer.is_some(), "Dynamic Text")
        && let Some((id, session)) = warp_target(app)
    {
        let mut p = json!({"layer": id, "on": !dynamic});
        if let Some(key) = session {
            p["coalesce"] = json!(key);
        }
        report(app, "type.convertToDynamicText", p);
    }
    let warped = layer.as_ref().is_some_and(|l| l.warp.is_some());
    if toggle(ui, "opt-type-warp", 26.0, warped, layer.is_some(), "Create warped text")
        && let Err(e) = crate::type_warp_ui::open(app)
    {
        app.ui.status = e;
        app.ui.status_error = true;
    }
    vline(ui);
    let showing = PANELS.iter().any(|p| crate::dock_model::panel_showing(&app.ui, *p, t.pro));
    if toggle(ui, "opt-type-panels", 26.0, showing, true, "Toggle the Character and Paragraph panels") {
        toggle_panels(app, t.pro);
    }
    vline(ui);
    if app.ui.text_edit.is_some() {
        let done = crate::i18n::fmt(tl!("Commit any current edits ({key})"), &[("key", &crate::shortcuts::pretty("Cmd+Enter"))]);
        if word_button(ui, tl!("Cancel"), tl!("Cancel any current edits (Esc)")) {
            cancel(app);
        }
        if word_button(ui, tl!("OK"), &done) {
            commit(app);
        }
        vline(ui);
    }
}

/// A word on the options bar that acts as a button, without a box until the pointer is on it.
fn word_button(ui: &mut egui::Ui, label: &str, tip: &str) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let text = ui.painter().layout_no_wrap(label.to_owned(), crate::theme::medium(12.0), t.text);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(text.size().x + 14.0, 24.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, t.radius_sm, t.hover);
    }
    ui.painter().galley(rect.center() - text.size() / 2.0, text, t.text);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked()
}

/// Character and paragraph style at the target (selection start, else the layer's first run).
fn styles_at(app: &PrismApp) -> Option<(prism_doc::text::CharStyle, prism_doc::text::ParagraphStyle)> {
    let (layer, range) = target(app)?;
    let st = app.session.active()?;
    let t = text_layer(&st.doc, LayerId(layer))?;
    let at = range.map_or(0, |r| byte_of(&t.text, r[0]));
    let pick = |lens: Vec<usize>| -> usize {
        let mut acc = 0;
        for (i, len) in lens.iter().enumerate() {
            acc += len;
            if at < acc {
                return i;
            }
        }
        lens.len().saturating_sub(1)
    };
    let runs = t.char_runs();
    let paras = t.paragraph_runs();
    let c = runs.get(pick(runs.iter().map(|r| r.len).collect())).map(|r| r.style.clone())?;
    let p = paras.get(pick(paras.iter().map(|r| r.len).collect())).map(|r| r.style.clone()).unwrap_or_default();
    Some((c, p))
}

/// Kerning shown for the target: at a collapsed caret, the pair before it (Photoshop's
/// Character panel); else the style at the selection.
pub(crate) fn kerning_at(app: &PrismApp) -> Option<(prism_doc::text::Kerning, f32)> {
    let ed = app.ui.text_edit.as_ref().filter(|e| e.caret == e.anchor && e.caret > 0)?;
    let st = app.session.active()?;
    let t = text_layer(&st.doc, LayerId(ed.layer))?;
    let at = byte_of(&t.text, ed.caret - 1);
    let mut end = 0;
    t.char_runs()
        .into_iter()
        .find(|r| {
            end += r.len;
            at < end
        })
        .map(|r| (r.style.kerning, r.style.kern))
}

/// The Character panel's kerning text: "Metrics", "Optical" or the manual value.
pub(crate) fn kerning_label((mode, kern): (prism_doc::text::Kerning, f32)) -> String {
    use prism_doc::text::Kerning;
    match mode {
        _ if kern != 0.0 && kern.is_finite() => format!("{}", kern.round() as i64),
        Kerning::Metrics => "Metrics".into(),
        Kerning::Optical => "Optical".into(),
        Kerning::Off => "0".into(),
    }
}

/// Parses a typed kerning value: Metrics / Optical (any case) or a number in 1/1000 em
/// (Photoshop's range, -1000..10000). `None` for anything else.
pub(crate) fn parse_kerning(s: &str) -> Option<serde_json::Value> {
    let s = s.trim();
    match s.to_ascii_lowercase().as_str() {
        "metrics" => Some(json!("metrics")),
        "optical" => Some(json!("optical")),
        _ => s.parse::<f64>().ok().filter(|v| v.is_finite() && (-1000.0..=10000.0).contains(v)).map(|v| json!(v.round())),
    }
}

/// Photoshop's editable kerning combo: type a value or Metrics/Optical, or pick a preset.
fn kerning_field(ui: &mut egui::Ui, shown: &str, width: f32) -> Option<serde_json::Value> {
    let id = ui.make_persistent_id("props-kern-text");
    let mut buf: String = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| shown.to_string());
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let resp = crate::widgets::text_field(ui, egui::TextEdit::singleline(&mut buf).desired_width((width - 40.0).max(24.0)).id(id.with("edit")));
        if resp.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, buf.clone()));
        } else {
            ui.data_mut(|d| d.remove::<String>(id));
        }
        if resp.lost_focus() && buf.trim() != shown {
            out = parse_kerning(&buf);
        }
        let presets = ["Metrics", "Optical", "0", "-100", "-75", "-50", "-25", "-10", "-5", "5", "10", "25", "50", "75", "100", "200"];
        egui::ComboBox::from_id_salt("props-kern-presets").selected_text("").width(16.0).height(420.0).icon(crate::widgets::chevron_icon).show_ui(ui, |ui| {
            for p in presets {
                if ui.selectable_label(p == shown, p).clicked() {
                    out = parse_kerning(p);
                }
            }
        });
    });
    out
}

/// Applies a kerning value: at a collapsed caret to the pair before it, else to the selection
/// (or the whole layer).
pub(crate) fn apply_kerning(app: &mut PrismApp, ctx: &egui::Context, v: serde_json::Value) {
    match app.ui.text_edit.clone().filter(|e| e.caret == e.anchor) {
        Some(ed) if ed.caret > 0 => {
            let _ = app.run("type.edit", json!({"layer": ed.layer, "range": [ed.caret - 1, ed.caret], "kerning": v}));
        }
        Some(_) => {}
        None => apply(app, ctx, json!({ "kerning": v })),
    }
}

fn font_size_icon(ui: &mut egui::Ui, value: &mut f32, width: f32, range: std::ops::RangeInclusive<f32>) -> bool {
    scrub_icon(ui, "opt-type-size", "Font size", value, width, range)
}

/// A field's icon: dragging it sideways scrubs the value without taking the text selection.
pub(crate) fn scrub_icon(ui: &mut egui::Ui, icon: &str, tip: &str, value: &mut f32, width: f32, range: std::ops::RangeInclusive<f32>) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 22.0), egui::Sense::click_and_drag());
    crate::icons::paint(ui, rect, icon, width.min(18.0), if ui.is_enabled() { t.icon } else { t.text_faint });
    let response = response.on_hover_text(tl!(tip)).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tl!(tip)));
    let held = response.id.with("size-scrub");
    if response.drag_started() {
        ui.data_mut(|d| d.insert_temp(held, f64::from(*value)));
        if let Some(focused) = ui.memory(|m| m.focused()) {
            ui.memory_mut(|m| m.surrender_focus(focused));
        }
    }
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        let speed = ui.input(|i| {
            if i.modifiers.shift {
                5.0
            } else if i.modifiers.alt {
                0.05
            } else {
                0.5
            }
        });
        let accumulated = ui.data(|d| d.get_temp::<f64>(held)).unwrap_or(f64::from(*value));
        let next = accumulated + f64::from(response.drag_delta().x) * speed;
        if next.is_finite() {
            let next = next.clamp(f64::from(*range.start()), f64::from(*range.end()));
            ui.data_mut(|d| d.insert_temp(held, next));
            let before = *value;
            *value = (next * 100.0).round() as f32 / 100.0;
            return *value != before;
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<f64>(held));
    }
    false
}

fn font_size_field(ui: &mut egui::Ui, mut value: f32, width: f32) -> Option<f32> {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        changed = font_size_icon(ui, &mut value, 22.0, 0.1..=1296.0);
        changed |= crate::widgets::value_field(ui, &mut value, 0.1..=1296.0, "pt", width).changed();
    });
    changed.then_some(value)
}

fn icon_label(ui: &mut egui::Ui, icon: &str, tip: &str) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(egui::vec2(crate::props_layout::LABEL_W, 22.0), egui::Sense::hover());
    crate::icons::paint(ui, r, icon, 12.0, t.text_dim);
    resp.on_hover_text(tip);
}

/// Labelled numeric field (Photoshop's icon + value pairs). Returns the new value when edited.
fn num_field(ui: &mut egui::Ui, label: &str, tip: &str, v: f32, range: std::ops::RangeInclusive<f32>, unit: &str, width: f32) -> Option<f32> {
    let t = crate::theme::Tokens::get(ui.ctx());
    let mut v = v;
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (r, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, crate::theme::semibold(10.0), t.text_dim);
        resp.on_hover_text(tip);
        if crate::widgets::value_field(ui, &mut v, range, unit, width).changed() {
            out = Some(v);
        }
    });
    out
}

/// Photoshop's paragraph alignment glyphs: four text lines whose widths/offsets show the mode
/// (justify variants run full width, with the last line placed left/centre/right).
fn align_glyph(p: &egui::Painter, r: egui::Rect, a: prism_doc::text::TextAlign, c: Color32) {
    use prism_doc::text::TextAlign as A;
    let widths = [1.0, 0.62, 1.0, 0.62];
    for (i, w) in widths.iter().enumerate() {
        let y = r.top() + i as f32 * r.height() / 3.0;
        let full = r.width();
        let (len, x0) = match a {
            A::Left => (full * w, r.left()),
            A::Center => (full * w, r.center().x - full * w / 2.0),
            A::Right => (full * w, r.right() - full * w),
            A::JustifyAll => (full, r.left()),
            _ if i < 3 => (full, r.left()),
            A::JustifyLeft => (full * 0.55, r.left()),
            A::JustifyCenter => (full * 0.55, r.center().x - full * 0.275),
            _ => (full * 0.55, r.right() - full * 0.55),
        };
        p.line_segment([egui::pos2(x0, y), egui::pos2(x0 + len, y)], Stroke::new(1.5, c));
    }
}

/// A toggle button (faux styles, paragraph alignment) of width `w`, painted by `paint`.
fn toggle_cell(ui: &mut egui::Ui, w: f32, on: bool, tip: &str, paint: impl FnOnce(&egui::Ui, egui::Rect, Color32)) -> bool {
    let t = crate::theme::Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 24.0), egui::Sense::click());
    let bg = if on {
        t.accent_soft
    } else if resp.hovered() {
        t.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(r, t.radius_sm, bg);
    if on {
        ui.painter().rect_stroke(r, t.radius_sm, Stroke::new(1.0, t.accent_border), egui::StrokeKind::Inside);
    }
    paint(ui, r, if on { t.text } else { t.text_dim });
    let tip = tip.to_string();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, &tip));
    resp.on_hover_text(tl!(&tip)).clicked()
}

/// Width of each of `n` equal cells filling `avail` with 2 pt gaps.
fn cell_width(avail: f32, n: usize) -> f32 {
    let n = n.max(1) as f32;
    ((avail - (n - 1.0) * 2.0) / n).floor().max(20.0)
}

/// Properties panel sections for a type layer: Character, Paragraph and Type Options (#155).
pub fn type_properties(app: &mut PrismApp, ui: &mut egui::Ui) {
    type_sections(app, ui, true, true);
    type_options(app, ui);
}

/// The Character and/or Paragraph sections, with the shared collapsible headers and fields that
/// fill the panel width (#155).
fn type_sections(app: &mut PrismApp, ui: &mut egui::Ui, character: bool, paragraph: bool) {
    use crate::props_layout::{COL_GAP, LABEL_GAP, LABEL_W, field_width, section};
    use crate::theme::ROW_GAP;
    let Some((c, para)) = styles_at(app) else { return };
    let t = crate::theme::Tokens::get(ui.ctx());
    // Row helper: `ui.horizontal` with the column gap, then the shared row gap.
    let row = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = COL_GAP;
            add(ui)
        });
        ui.add_space(ROW_GAP);
    };
    if character && section(ui, "character", tl!("Character")) {
        let full = ui.available_width();
        let w = field_width(full, 2, LABEL_W);
        let mut fam = c.font_family.clone();
        row(ui, &mut |ui| {
            if font_picker(app, ui, &mut fam, full) {
                let st = styles(&fam);
                let style = if st.contains(&c.font_style) { c.font_style.clone() } else { st.first().cloned().unwrap_or_else(|| tl!("Regular").into()) };
                apply(app, ui.ctx(), json!({"font": fam, "fontStyle": style}));
            }
        });
        row(ui, &mut |ui| {
            let mut style = if c.font_style.is_empty() { "Regular".to_string() } else { c.font_style.clone() };
            let opts: Vec<(String, String)> = styles(&fam).into_iter().map(|s| (s.clone(), style_label(&s))).collect();
            let opts_ref: Vec<(String, &str)> = opts.iter().map(|(a, b)| (a.clone(), b.as_str())).collect();
            if crate::widgets::dropdown(ui, "props-type-style", &mut style, &opts_ref, full) {
                apply(app, ui.ctx(), json!({"fontStyle": style}));
            }
        });
        row(ui, &mut |ui| {
            let k = shown_scale(app);
            if let Some(v) = font_size_field(ui, c.size_pt * k, w) {
                apply(app, ui.ctx(), json!({"size": v / k}));
            }
            let lead = c.leading_pt.unwrap_or(c.size_pt * para.auto_leading.max(0.01)) * k;
            if let Some(v) = num_field(ui, "A↕", "Leading (set to the font size × auto-leading when Auto)", lead, 0.1..=5000.0, "pt", w) {
                apply(app, ui.ctx(), json!({"leading": v / k}));
            }
        });
        row(ui, &mut |ui| {
            let shown = kerning_label(kerning_at(app).unwrap_or((c.kerning, c.kern)));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = LABEL_GAP;
                icon_label(ui, "text-cursor", "Kerning: Metrics, Optical or a value in 1/1000 em (Alt+←/→ at the caret)");
                if let Some(v) = kerning_field(ui, &shown, w) {
                    apply_kerning(app, ui.ctx(), v);
                }
            });
            if let Some(v) = num_field(ui, "VA", "Tracking (1/1000 em)", c.tracking, -1000.0..=10000.0, "", w) {
                apply(app, ui.ctx(), json!({"tracking": v}));
            }
        });
        row(ui, &mut |ui| {
            if let Some(v) = num_field(ui, "↕T", "Vertical scale", c.vertical_scale * 100.0, 0.0..=1000.0, "%", w) {
                apply(app, ui.ctx(), json!({"verticalScale": v}));
            }
            if let Some(v) = num_field(ui, "↔T", "Horizontal scale", c.horizontal_scale * 100.0, 0.0..=1000.0, "%", w) {
                apply(app, ui.ctx(), json!({"horizontalScale": v}));
            }
        });
        row(ui, &mut |ui| {
            if let Some(v) = num_field(ui, "Aª", "Baseline shift", c.baseline_shift_pt, -1296.0..=1296.0, "pt", w) {
                apply(app, ui.ctx(), json!({"baselineShift": v}));
            }
            // Colour: label + a swatch filling the rest of the second column.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = LABEL_GAP;
                let g = ui.painter().layout_no_wrap(tl!("Color").into(), egui::FontId::proportional(12.0), t.text_dim);
                let lw = g.size().x.max(LABEL_W);
                let (lr, _) = ui.allocate_exact_size(egui::vec2(lw, 22.0), egui::Sense::hover());
                ui.painter().galley(egui::pos2(lr.left(), lr.center().y - g.size().y / 2.0), g, t.text_dim);
                let rgb = c.color.to_rgb();
                let shown = screen_rgb(app, rgb);
                let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                let sw = (LABEL_W + LABEL_GAP + w - lw - LABEL_GAP).max(24.0);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(sw, 22.0), egui::Sense::click());
                ui.painter().rect_filled(rect, t.radius_sm, Color32::from_rgb(q(shown[0]), q(shown[1]), q(shown[2])));
                ui.painter().rect_stroke(rect, t.radius_sm, Stroke::new(1.0, t.field_border), egui::StrokeKind::Inside);
                let resp = resp.on_hover_text(tl!("Text color"));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tl!("Text color")));
                if resp.clicked() {
                    open_color_picker(app, rgb);
                }
            });
        });
        // Faux styles: T (bold)  T (italic)  TT  Tᴛ  T̲  T̶, sharing the row evenly.
        let caps = c.caps;
        let toggles: [(&str, &str, bool, serde_json::Value); 6] = [
            ("T", "Faux Bold", c.faux_bold, json!({"fauxBold": !c.faux_bold})),
            ("T", "Faux Italic", c.faux_italic, json!({"fauxItalic": !c.faux_italic})),
            (
                "TT",
                tl!("All Caps"),
                caps == prism_doc::text::Caps::AllCaps,
                json!({"caps": if caps == prism_doc::text::Caps::AllCaps { "normal" } else { "allCaps" }}),
            ),
            (
                "Tᴛ",
                tl!("Small Caps"),
                caps == prism_doc::text::Caps::SmallCaps,
                json!({"caps": if caps == prism_doc::text::Caps::SmallCaps { "normal" } else { "smallCaps" }}),
            ),
            ("T", "Underline", c.underline, json!({"underline": !c.underline})),
            ("T", "Strikethrough", c.strikethrough, json!({"strikethrough": !c.strikethrough})),
        ];
        let cw = cell_width(full, toggles.len());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, (glyph, tip, on, props)) in toggles.into_iter().enumerate() {
                let clicked = toggle_cell(ui, cw, on, tip, |ui, r, col| {
                    let font = if i == 0 { crate::theme::semibold(13.0) } else { egui::FontId::proportional(13.0) };
                    let g = ui.painter().layout_no_wrap(glyph.to_string(), font, col);
                    let pos = r.center() - g.size() / 2.0;
                    let gr = egui::Rect::from_min_size(pos, g.size());
                    if i == 1 {
                        // Faux italic: a slanted T drawn as strokes (no italic face is bundled).
                        let (top, bot, cx) = (gr.top() + 3.0, gr.bottom() - 3.0, gr.center().x);
                        let slant = (bot - top) * 0.25;
                        ui.painter().line_segment([egui::pos2(cx - 4.0 + slant / 2.0, top), egui::pos2(cx + 4.0 + slant / 2.0, top)], Stroke::new(1.3, col));
                        ui.painter().line_segment([egui::pos2(cx + slant / 2.0, top), egui::pos2(cx - slant / 2.0, bot)], Stroke::new(1.3, col));
                    } else {
                        ui.painter().galley(pos, g, col);
                    }
                    if i == 4 {
                        ui.painter().line_segment([egui::pos2(gr.left(), gr.bottom() - 2.0), egui::pos2(gr.right(), gr.bottom() - 2.0)], Stroke::new(1.0, col));
                    }
                    if i == 5 {
                        ui.painter()
                            .line_segment([egui::pos2(gr.left() - 1.0, gr.center().y), egui::pos2(gr.right() + 1.0, gr.center().y)], Stroke::new(1.0, col));
                    }
                });
                if clicked {
                    apply(app, ui.ctx(), props);
                }
            }
        });
        ui.add_space(ROW_GAP);
    }
    if paragraph && section(ui, "paragraph", tl!("Paragraph")) {
        use prism_doc::text::TextAlign as A;
        let full = ui.available_width();
        let w = field_width(full, 2, LABEL_W);
        let items = [
            ("left", tl!("Left align text"), A::Left),
            ("center", tl!("Center text"), A::Center),
            ("right", tl!("Right align text"), A::Right),
            ("justifyLeft", tl!("Justify last left"), A::JustifyLeft),
            ("justifyCenter", tl!("Justify last centered"), A::JustifyCenter),
            ("justifyRight", tl!("Justify last right"), A::JustifyRight),
            ("justifyAll", tl!("Justify all"), A::JustifyAll),
        ];
        let cw = cell_width(full, items.len());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (key, tip, a) in items {
                let clicked = toggle_cell(ui, cw, para.align == a, tip, |ui, r, col| {
                    // The glyph keeps its size; the cell grows around it.
                    let g = egui::Rect::from_center_size(r.center(), egui::vec2(12.0, 10.0));
                    align_glyph(ui.painter(), g, a, if para.align == a { col } else { t.icon });
                });
                if clicked {
                    apply(app, ui.ctx(), json!({"align": key}));
                }
            }
        });
        ui.add_space(ROW_GAP);
        row(ui, &mut |ui| {
            if let Some(v) = num_field(ui, "→|", "Indent left margin", para.start_indent_pt, -1296.0..=1296.0, "pt", w) {
                apply(app, ui.ctx(), json!({"startIndent": v}));
            }
            if let Some(v) = num_field(ui, "|←", "Indent right margin", para.end_indent_pt, -1296.0..=1296.0, "pt", w) {
                apply(app, ui.ctx(), json!({"endIndent": v}));
            }
        });
        row(ui, &mut |ui| {
            if let Some(v) = num_field(ui, "¶→", "Indent first line", para.first_line_indent_pt, -1296.0..=1296.0, "pt", w) {
                apply(app, ui.ctx(), json!({"firstLineIndent": v}));
            }
        });
        row(ui, &mut |ui| {
            if let Some(v) = num_field(ui, "↑¶", "Add space before paragraph", para.space_before_pt, 0.0..=1296.0, "pt", w) {
                apply(app, ui.ctx(), json!({"spaceBefore": v}));
            }
            if let Some(v) = num_field(ui, "¶↓", "Add space after paragraph", para.space_after_pt, 0.0..=1296.0, "pt", w) {
                apply(app, ui.ctx(), json!({"spaceAfter": v}));
            }
        });
        let mut hy = para.hyphenate;
        if crate::widgets::checkbox(ui, &mut hy, "Hyphenate").changed() {
            apply(app, ui.ctx(), json!({"hyphenate": hy}));
        }
        ui.add_space(ROW_GAP);
    }
}

/// Type Options: anti-aliasing and orientation of the whole layer (the Type menu's commands).
fn type_options(app: &mut PrismApp, ui: &mut egui::Ui) {
    use crate::props_layout::{COL_GAP, LABEL_GAP};
    let Some((layer, _)) = target(app) else { return };
    let Some((aa, vertical)) = app
        .session
        .active()
        .and_then(|st| text_layer(&st.doc, LayerId(layer)))
        .map(|t| (prism_engine::type_extra_cmds::aa_name(t.antialias).to_string(), t.orientation == prism_doc::text::Orientation::Vertical))
    else {
        return;
    };
    if !crate::props_layout::section(ui, "typeOptions", "Type Options") {
        return;
    }
    let full = ui.available_width();
    let mut run: Option<String> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COL_GAP;
        // Anti-aliasing dropdown (aₐ glyph label), then the two orientation toggles.
        let orient_w = 2.0 * 28.0 + 2.0;
        let dd_w = (full - crate::props_layout::LABEL_W - LABEL_GAP - COL_GAP - orient_w).max(60.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = LABEL_GAP;
            let t = crate::theme::Tokens::get(ui.ctx());
            let (r, resp) = ui.allocate_exact_size(egui::vec2(crate::props_layout::LABEL_W, 22.0), egui::Sense::hover());
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "aa", crate::theme::semibold(11.0), t.text_dim);
            resp.on_hover_text(tl!("Anti-aliasing method"));
            let mut cur = aa.clone();
            let opts: Vec<(String, &str)> = ["none", "sharp", "crisp", "strong", "smooth", "windowsLcd", "windows"]
                .into_iter()
                .filter_map(|k| prism_engine::commands::find(&format!("type.antiAlias.{k}")).map(|c| (k.to_string(), c.label)))
                .collect();
            if crate::widgets::dropdown(ui, "props-type-aa", &mut cur, &opts, dd_w) {
                run = Some(format!("type.antiAlias.{cur}"));
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (key, tip, on) in [("horizontal", "Horizontal type", !vertical), ("vertical", "Vertical type", vertical)] {
                let clicked = toggle_cell(ui, 28.0, on, tip, |ui, r, col| {
                    let g = egui::Rect::from_center_size(r.center(), egui::vec2(12.0, 12.0));
                    let s = Stroke::new(1.3, col);
                    if key == "horizontal" {
                        ui.painter().line_segment([g.left_top(), g.right_top()], s);
                        ui.painter().line_segment([g.center_top(), g.center_bottom()], s);
                    } else {
                        ui.painter().line_segment([g.left_top(), g.left_bottom()], s);
                        ui.painter().line_segment([g.left_center(), g.right_center()], s);
                    }
                });
                if clicked && !on {
                    run = Some(format!("type.orientation.{key}"));
                }
            }
        });
    });
    ui.add_space(crate::theme::ROW_GAP);
    if let Some(id) = run
        && let Err(e) = app.run(&id, json!({}))
    {
        app.ui.status = e;
        app.ui.status_error = true;
    }
}

/// Cancel the editing session: undo it back to where it started (removes a new layer).
pub fn cancel(app: &mut PrismApp) {
    crate::type_transform::reset(app);
    let Some(ed) = app.ui.text_edit.take() else { return };
    let coalesced = app.session.active().is_some_and(|s| s.coalesce.as_deref() == Some(ed.session.as_str()));
    if coalesced {
        let _ = app.run("edit.undo", json!({}));
    }
}

#[cfg(test)]
#[path = "type_tool_tests.rs"]
mod canvas_tests;

#[cfg(test)]
#[path = "type_font_picker_tests.rs"]
mod font_picker_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> PrismApp {
        let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        app.session.execute("file.new", json!({"width": 400, "height": 200})).unwrap();
        app.sync_views();
        app.ui.tool = crate::state::Tool::Type;
        app
    }

    fn layer_text(app: &PrismApp) -> String {
        let ed = app.ui.text_edit.as_ref().unwrap();
        current_text(app, LayerId(ed.layer)).unwrap()
    }

    #[test]
    fn click_creates_placeholder_selected_and_typing_replaces_it() {
        let mut app = app();
        assert!(!pointer_down(&mut app, 50.0, 100.0, false));
        pointer_up(&mut app, [50.0, 100.0], [50.0, 100.0]);
        let ed = app.ui.text_edit.clone().unwrap();
        assert_eq!((ed.anchor, ed.caret), (0, PLACEHOLDER.chars().count()));
        insert(&mut app, "Héllo");
        insert(&mut app, " world");
        assert_eq!(layer_text(&app), "Héllo world");
        // Creating and typing share the session key: one step after the initial snapshot.
        let steps = app.session.active().unwrap().history.entries();
        assert_eq!(steps, ["Open", "New Type Layer"]);
        commit(&mut app);
        let doc = &app.session.active().unwrap().doc;
        assert_eq!(doc.layers.last().unwrap().name, "Héllo world");
        assert!(app.ui.text_edit.is_none());
    }

    #[test]
    fn a_name_from_text_after_blank_lines_keeps_following_the_text() {
        let mut app = app();
        pointer_up(&mut app, [50.0, 100.0], [50.0, 100.0]);
        insert(&mut app, "\n\nTitle");
        let id = app.ui.text_edit.as_ref().unwrap().layer;
        commit(&mut app);
        let name = |app: &PrismApp| app.session.active().unwrap().doc.layers.last().unwrap().name.clone();
        assert_eq!(name(&app), "Title");
        // Edited later, outside the session that created it (#483).
        app.run("type.edit", json!({"layer": id, "text": "\nSubtitle"})).unwrap();
        assert_eq!(name(&app), "Subtitle");
    }

    #[test]
    fn dragging_a_box_handle_resizes_the_paragraph_box() {
        let mut app = app();
        pointer_up(&mut app, [10.0, 10.0], [110.0, 60.0]);
        let id = LayerId(app.ui.text_edit.as_ref().unwrap().layer);
        let steps = app.session.active().unwrap().history.entries().len();
        // Top-left corner: the box keeps its bottom-right corner.
        assert!(pointer_down(&mut app, 10.0, 10.0, false));
        assert_eq!(app.ui.text_edit.as_ref().unwrap().resize, Some(0));
        pointer_move(&mut app, 20.0, 25.0);
        pointer_move(&mut app, 30.0, 30.0);
        pointer_up(&mut app, [10.0, 10.0], [30.0, 30.0]);
        assert_eq!(box_shape(&app, id), Some((0.0, 0.0, 80.0, 30.0)));
        let aff = layout(&mut app, id).unwrap().1;
        assert_eq!((aff.m[4], aff.m[5]), (30.0, 30.0));
        // The whole drag is one history step, and the edit session survives it.
        assert_eq!(app.session.active().unwrap().history.entries().len(), steps);
        assert!(app.ui.text_edit.is_some());
        // Right edge: only the width changes, and never below the minimum.
        assert!(pointer_down(&mut app, 110.0, 45.0, false));
        pointer_move(&mut app, 0.0, 99.0);
        pointer_up(&mut app, [110.0, 45.0], [0.0, 99.0]);
        assert_eq!(box_shape(&app, id), Some((0.0, 0.0, MIN_BOX, 30.0)));
    }

    #[test]
    fn ime_preedit_is_replaced_by_each_update_and_commit_finalises() {
        let mut app = app();
        pointer_up(&mut app, [50.0, 100.0], [50.0, 100.0]);
        // Each preedit update replaces the previous one (and the placeholder selection first).
        ime_update(&mut app, "に", false);
        assert_eq!(layer_text(&app), "に");
        ime_update(&mut app, "にほん", false);
        ime_update(&mut app, "にほんご", false);
        assert_eq!(layer_text(&app), "にほんご");
        assert_eq!(app.ui.text_edit.as_ref().unwrap().preedit, Some((0, 4)));
        ime_update(&mut app, "日本語", true);
        assert_eq!(layer_text(&app), "日本語");
        let ed = app.ui.text_edit.clone().unwrap();
        assert_eq!((ed.caret, ed.anchor, ed.preedit), (3, 3, None));
        // The next composition starts after the committed text; cancelling removes it again.
        ime_update(&mut app, "あ", false);
        assert_eq!(layer_text(&app), "日本語あ");
        ime_update(&mut app, "", false);
        assert_eq!(layer_text(&app), "日本語");
        assert_eq!(app.ui.text_edit.as_ref().unwrap().preedit, None);
        // A stale preedit range (text shortened by undo) must not panic.
        app.ui.text_edit.as_mut().unwrap().preedit = Some((10, 5));
        ime_update(&mut app, "x", true);
        assert_eq!(layer_text(&app), "日本語x");
    }

    #[test]
    fn empty_new_layer_is_deleted_on_commit() {
        let mut app = app();
        pointer_up(&mut app, [10.0, 50.0], [10.0, 50.0]);
        let n = app.session.active().unwrap().doc.layers.len();
        insert(&mut app, "");
        if let Some(e) = app.ui.text_edit.as_mut() {
            e.anchor = 0;
        }
        insert(&mut app, "");
        commit(&mut app);
        assert_eq!(app.session.active().unwrap().doc.layers.len(), n - 1);
    }

    #[test]
    fn word_boundaries() {
        assert_eq!(word_boundary("hello big world", 0, true), 5);
        assert_eq!(word_boundary("hello big world", 7, false), 6);
        assert_eq!(word_boundary("hello big world", 15, false), 10);
    }
}
