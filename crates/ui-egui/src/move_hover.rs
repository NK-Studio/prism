//! Move tool hover (Photoshop): the layer a press would Auto-Select shows before the press, as a
//! thin box around it on the canvas and as a lit row in the Layers panel.

use egui::{Painter, Pos2, Rect, Stroke, StrokeKind};
use prism_doc::{DocId, LayerId};

use crate::PrismApp;
use crate::canvas::ViewXform;
use crate::state::Tool;

/// The layer a Move-tool press at document point `p` would pick; `None` when the press would not
/// pick one. The Background is left out: it can't move, and its box would light the whole canvas
/// wherever nothing else is.
fn target(app: &PrismApp, tool: Tool, p: [f64; 2], mods: egui::Modifiers) -> Option<LayerId> {
    if tool != Tool::Move
        || app.drag.is_some()
        || app.guide_drag.is_some()
        || !app.ui.dialogs.is_empty()
        || crate::transform_tool::modal(app)
        || app.ui.tool_options.move_auto_select == mods.command
        || crate::move_ui::moves_selected_pixels(app)
        || crate::rulers::guide_at(app, p[0], p[1]).is_some()
    {
        return None;
    }
    let doc = &app.session.active()?.doc;
    let group = app.ui.tool_options.move_target == "group";
    let id = prism_engine::pick_cmds::auto_select_at(doc, p[0].floor() as i32, p[1].floor() as i32, group)?;
    doc.layer(id).filter(|l| !crate::doc_props_ui::is_background(doc, l)).map(|l| l.id)
}

/// Follows the pointer over the active document's canvas (`None`: it is elsewhere).
pub(crate) fn update(app: &mut PrismApp, ctx: &egui::Context, tool: Tool, p: Option<[f64; 2]>, mods: egui::Modifiers) {
    let hover = p.and_then(|p| target(app, tool, p, mods)).and_then(|id| Some((app.session.active()?.doc.id, id)));
    if app.move_hover != hover {
        app.move_hover = hover;
        // The Layers panel is laid out before the canvas, and may be in another window.
        ctx.request_repaint();
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

/// Is `layer` of document `doc` the one under the Move tool's pointer?
pub(crate) fn lights(app: &PrismApp, doc: DocId, layer: LayerId) -> bool {
    app.move_hover == Some((doc, layer))
}

/// The box around the hovered layer.
pub(crate) fn draw(app: &PrismApp, painter: &Painter, xf: &ViewXform) {
    let Some((doc, id)) = app.move_hover else { return };
    let Some(st) = app.session.active().filter(|st| st.doc.id == doc) else { return };
    let Some(b) = prism_engine::pick_cmds::outline(&st.doc, id) else { return };
    let corners = [(b.x0, b.y0), (b.x1, b.y0), (b.x1, b.y1), (b.x0, b.y1)].map(|(x, y)| xf.to_screen(x as f32, y as f32));
    let stroke = Stroke::new(1.0, crate::theme::Tokens::get(painter.ctx()).accent);
    match upright(corners) {
        // Outside, so thin strokes at the text's edge stay visible.
        Some(r) => painter.rect_stroke(r, 0.0, stroke, StrokeKind::Outside),
        None => painter.add(egui::Shape::closed_line(corners.to_vec(), stroke)),
    };
}

/// The corners as a rectangle, unless the view is rotated.
fn upright([a, b, c, d]: [Pos2; 4]) -> Option<Rect> {
    let level = (a.y - b.y).abs() < 0.01 && (c.y - d.y).abs() < 0.01 && (a.x - d.x).abs() < 0.01;
    level.then(|| Rect::from_two_pos(a, c))
}
