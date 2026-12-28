//! What the large edits are about to allocate, checked before they start (#212): see
//! [`prism_raster::memory`]. Estimates are upper bounds taken from the rectangles an operation
//! reads and writes, so an edit that doesn't fit fails with the document untouched instead of
//! taking the app down half-way.

use prism_algo::transform::Homography;
use prism_color::PixelFormat;
use prism_doc::{Document, Layer};
use prism_geom::Rect;
use prism_paint::StrokePoint;
use prism_raster::Surface;
use prism_raster::memory::{buffer_bytes, float_bytes, surface_bytes, tile_bytes};

use crate::{EngineError, Result};

pub(crate) fn require(bytes: u64) -> Result<()> {
    prism_raster::memory::require(bytes).map_err(EngineError::from)
}

/// Bytes of an `[f32; 4]` buffer over `r`.
pub(crate) fn rgba_bytes(r: Rect) -> u64 {
    buffer_bytes(r.width(), r.height(), 16)
}

/// Editing `r` of a surface of `format` through a float copy: the copy and the tiles written.
pub(crate) fn edit_bytes(r: Rect, format: &PixelFormat) -> u64 {
    float_bytes(r, format).saturating_add(tile_bytes(r, format))
}

/// Every pixel surface of `doc`: layers and their caches, masks, channels and the selection.
pub(crate) fn surfaces(doc: &Document) -> Vec<&Surface> {
    let layers = doc.walk().into_iter().flat_map(|(_, _, l)| {
        let mask = l.mask.as_ref().map(|m| &m.surface);
        [l.surface(), mask, l.fill_cache.as_ref().map(|c| &c.surface)].into_iter().flatten()
    });
    layers.chain(doc.channels.iter().chain(doc.quick_mask.as_ref()).map(|c| &c.surface)).chain(doc.selection.as_ref()).collect()
}

/// A copy of every pixel of `doc` (moving or cropping it).
pub(crate) fn document_bytes(doc: &Document) -> u64 {
    surfaces(doc).into_iter().map(surface_bytes).fold(0, u64::saturating_add)
}

/// Warping `s` by `h`: float copies of the source and of the result, and the tiles written.
pub(crate) fn warp_bytes(s: &Surface, h: &Homography) -> u64 {
    let src = prism_compose::bounds::content_bounds(s);
    if src.is_empty() {
        return 0;
    }
    let format = PixelFormat::new(s.format().mode, s.format().sample, true);
    let corners = [(src.x0, src.y0), (src.x1, src.y0), (src.x1, src.y1), (src.x0, src.y1)].map(|(x, y)| h.apply(f64::from(x), f64::from(y)));
    // The warp clips its result to ±2^20, too.
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for (x, y) in corners {
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
    }
    let lim = f64::from(1 << 20);
    let at = |v: f64| v.clamp(-lim, lim) as i32;
    let dst = Rect::new(at(lo.0.floor()), at(lo.1.floor()), at(hi.0.ceil()), at(hi.1.ceil()));
    // Splitting by a selection and flattening a mask keep up to three copies of the source.
    float_bytes(src, &format).saturating_mul(3).saturating_add(tile_bytes(src, &format)).saturating_add(edit_bytes(dst, &format))
}

/// Transforming `l`, its linked mask and everything in it by `h`.
pub(crate) fn transform_bytes(l: &Layer, h: &Homography) -> u64 {
    let own = l.surface().into_iter().chain(l.mask.as_ref().filter(|m| m.linked).map(|m| &m.surface)).map(|s| warp_bytes(s, h));
    own.chain(l.children().into_iter().flatten().map(|c| transform_bytes(c, h))).fold(0, u64::saturating_add)
}

/// The tiles of `format` a stroke of `size` px through `points` can touch inside `canvas`.
pub(crate) fn stroke_bytes(points: &[StrokePoint], size: f64, canvas: Rect, format: &PixelFormat) -> u64 {
    let reach = if size.is_finite() { size.max(1.0) } else { 1.0 };
    let around = |points: &[StrokePoint]| {
        let r =
            points.iter().fold(Rect::EMPTY, |r, p| r.union(&Rect::new((p.x - reach) as i32, (p.y - reach) as i32, (p.x + reach) as i32, (p.y + reach) as i32)));
        tile_bytes(r.intersect(&canvas), format)
    };
    let along = points.windows(2).map(&around).fold(0, u64::saturating_add);
    if points.len() < 2 { around(points) } else { along.min(around(points)) }
}
