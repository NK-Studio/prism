//! Photoshop's clipping-mask glyphs, drawn as shapes so they are crisp at any scale:
//! - the clip cursor (⌥ over the line between two layers): a black arrow hooked down onto a
//!   light layer square, ringed in white so it reads on any row;
//! - the release cursor: the same, struck through;
//! - the clipped-layer mark left of a clipped layer's thumbnail: the same hooked arrow, thin;
//! - the base layer's underlined name.
//!
//! Geometry measured from Photoshop 2026 screenshots at 200 % (Windows), halved to points.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

/// The cursor's hot spot: the arrow's tip, in the design box's points (origin top-left).
const TIP: Vec2 = vec2(6.0, 22.0);
/// The white ring around every black part.
const HALO: f32 = 1.0;
/// The layer square's light fill.
const SQUARE_FILL: Color32 = Color32::from_gray(230);
/// The release cursor's strike width.
const STRIKE_W: f32 = 1.75;

/// The cursor's parts, `o` the design box's top-left on screen.
struct Cursor {
    bar: Rect,
    stem: Rect,
    head: [Pos2; 3],
    square: Rect,
    strike: [Pos2; 2],
}

impl Cursor {
    fn at(o: Pos2) -> Self {
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(o + vec2(x0, y0), o + vec2(x1, y1));
        Self {
            bar: r(4.5, 6.0, 12.0, 8.5),
            stem: r(4.5, 6.0, 7.5, 15.0),
            head: [o + vec2(0.5, 15.0), o + vec2(11.5, 15.0), o + TIP],
            square: r(18.5, 1.5, 35.0, 18.0),
            strike: [o + vec2(-4.0, 3.0), o + vec2(15.5, 23.0)],
        }
    }
}

/// Paint the clip cursor (or the release cursor) with its hot spot on `p`.
pub fn paint_cursor(painter: &Painter, p: Pos2, release: bool) {
    let c = Cursor::at(p - TIP);
    let white = Color32::WHITE;
    // The halo first, so the black parts sit on one white silhouette.
    for r in [c.bar, c.stem, c.square] {
        painter.rect_filled(r.expand(HALO), 0.0, white);
    }
    painter.add(Shape::convex_polygon(c.head.to_vec(), white, Stroke::new(2.0 * HALO, white)));
    if release {
        let [a, b] = c.strike;
        let d = (b - a).normalized() * HALO;
        painter.line_segment([a - d, b + d], Stroke::new(STRIKE_W + 2.0 * HALO, white));
    }
    painter.rect_filled(c.bar, 0.0, Color32::BLACK);
    painter.rect_filled(c.stem, 0.0, Color32::BLACK);
    painter.add(Shape::convex_polygon(c.head.to_vec(), Color32::BLACK, Stroke::NONE));
    painter.rect_filled(c.square, 0.0, Color32::BLACK);
    painter.rect_filled(c.square.shrink(1.25), 0.0, SQUARE_FILL);
    if release {
        painter.line_segment(c.strike, Stroke::new(STRIKE_W, Color32::BLACK));
    }
}

/// Width the clipped-layer mark takes left of the thumbnail.
pub const MARK_W: f32 = 12.0;

/// Paint the clipped-layer mark in the `MARK_W` slot starting at `x`, centred on `cy` (the
/// thumbnail's centre): a stem hooked right at the top, ending in a solid arrowhead.
pub fn paint_mark(painter: &Painter, x: f32, cy: f32, color: Color32) {
    // The stem's centre, 5 pt left of the thumbnail.
    let sx = x + MARK_W - 5.0;
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(sx + x0, cy + y0), pos2(sx + x1, cy + y1));
    painter.rect_filled(r(-0.5, -3.25, 3.5, -1.75), 0.0, color);
    painter.rect_filled(r(-0.5, -3.25, 0.5, 1.25), 0.0, color);
    painter.add(Shape::convex_polygon(vec![pos2(sx - 2.5, cy + 1.25), pos2(sx + 2.5, cy + 1.25), pos2(sx, cy + 4.75)], color, Stroke::NONE));
}

/// Underline a clipping group's base layer name (`galley` painted at `text_pos`) as Photoshop does:
/// a thin line just under the baseline, through the descenders, the name's full width.
pub fn paint_base_underline(painter: &Painter, text_pos: Pos2, galley: &egui::Galley, color: Color32) {
    let Some(row) = galley.rows.first() else { return };
    let Some(glyph) = row.glyphs.first() else { return };
    let y = text_pos.y + row.pos.y + glyph.pos.y + 0.75;
    painter.line_segment([pos2(text_pos.x - 1.0, y), pos2(text_pos.x + galley.size().x, y)], Stroke::new(0.75, color));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hot_spot_is_the_arrow_tip_and_the_layer_square_sits_right_of_it() {
        let p = pos2(100.0, 50.0);
        let c = Cursor::at(p - TIP);
        assert_eq!(c.head[2], p, "the tip is the hot spot");
        assert!(c.square.left() > p.x && c.square.bottom() < p.y, "the square is up and to the right");
        assert!(c.strike[0].x < c.head[0].x && c.strike[1].y > p.y, "the strike crosses the whole arrow");
    }
}
