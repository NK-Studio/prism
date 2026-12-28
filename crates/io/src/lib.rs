//! # prism-io
//!
//! Import and export between [`prism_doc::Document`] and files:
//!
//! * PSD / PSB (detected by the `8BPS` signature) via `prism-psd`, with
//!   fidelity levels 1–3 (raster layers, masks, blend/opacity/fill,
//!   visibility, names, groups, clipping, adjustment and fill layers).
//!   Every layer keeps its unmodelled tagged blocks in `Layer::psd_blocks`
//!   (vector masks, blending options, original adjustment/fill blocks, text
//!   and smart-object data) and re-export writes them back; text, shape and
//!   smart-object layers also keep their pixels as the cached raster, and fill
//!   layers keep Photoshop's rendering in `Layer::fill_cache`.
//! * Camera raws (DNG, CR2, uncompressed / lossless TIFF-EP raws) via
//!   `prism-raw`, developed into a 16-bit ProPhoto RGB "Background"
//!   layer; unsupported raw variants fall back to the embedded JPEG preview.
//! * Layered TIFFs (Photoshop layer data in tags 37724 and 34377) open with their
//!   layers through the PSD path and are written back the same way; see `tiff_layers`.
//! * Affinity documents (`.af`, `.afdesign`, `.afphoto`, `.afpub`) open natively
//!   with no source save path, what isn't imported listed in the warnings; a file
//!   whose native data can't be read opens as its embedded preview; see `affinity`.
//! * Every other format goes through `prism-codecs` as a single
//!   "Background" layer (depth and Gray/RGB/CMYK model preserved).
//!
//! Exports to PSD render the merged composite with
//! `prism_compose::flatten`; flat exports report what is lost.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod abr_map;
mod adjust_map;
pub mod affinity;
pub mod annotations_map;
pub mod atn;
pub mod blocks;
mod channel_map;
pub mod comps_map;
mod csp_container;
pub mod effects_map;
mod flat;
mod gradient_bake;
pub mod laf;
pub mod linked;
pub mod model;
mod multichannel_map;
pub mod pattern_map;
pub mod pixels;
mod psd_export;
mod psd_import;
pub mod raw;
pub mod slices_map;
pub mod smart_map;
pub mod sut;
pub mod svg;
mod text_import;
pub mod text_styles_map;
pub mod thumbnail;
pub mod tiff_layers;
pub mod vector_map;

use prism_codecs::{CodecError, EncodeOptions};
use prism_doc::Document;
use prism_psd::{PsdError, PsdFile};
use prism_raster::memory;

pub use adjust_map::ADJUSTMENT_KEYS;
pub use flat::{document_to_image, import_tiff_page};
pub use psd_export::{PsdExportOptions, document_to_psd, document_to_psd_with};
pub use psd_import::{psd_to_document, psd_to_document_with};

/// Errors from import/export.
#[derive(Debug, thiserror::Error)]
pub enum IoError {
    /// PSD parse/write failure.
    #[error("PSD: {0}")]
    Psd(#[from] PsdError),
    /// Codec failure.
    #[error("codec: {0}")]
    Codec(#[from] CodecError),
    /// The file type could not be determined.
    #[error("unknown file format: {0}")]
    UnknownFormat(String),
    /// The requested conversion is not possible.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// Native `.prism` bundle failure.
    #[error("prism: {0}")]
    Prism(#[from] prism_format::FormatError),
    /// Camera raw decode failure.
    #[error("{0}")]
    Raw(#[from] prism_raw::RawError),
    /// An SVG that does not parse (or is too large to rasterise).
    #[error("SVG: {0}")]
    Svg(String),
    /// A background import was cancelled ([`import_with`]).
    #[error("cancelled")]
    Cancelled,
    /// The file needs more memory than there is (#212).
    #[error(transparent)]
    OutOfMemory(#[from] prism_raster::OutOfMemory),
}

/// Result of [`import`].
#[derive(Debug, Clone)]
pub struct ImportResult {
    /// The imported document.
    pub document: Document,
    /// Human-readable notes about anything approximated or dropped.
    pub warnings: Vec<String>,
    /// Save must not write back to the source (an Affinity document: Prism can't write it).
    pub source_read_only: bool,
    /// Only a stand-in picture of the file (an Affinity document whose native data couldn't be
    /// read): Open shows it with its warning; Place and other auxiliary imports refuse it.
    pub preview_only: bool,
}

/// The import note for a file whose horizontal and vertical resolutions (`x`, `y`, in pixels per
/// inch) differ: a document has one resolution, so it keeps the horizontal one and saves it on
/// both axes (#1018). Differences under 0.01 ppi are below what the warning can show.
pub(crate) fn unequal_resolution_warning(x: f64, y: f64) -> Option<String> {
    ((x - y).abs() >= 0.01)
        .then(|| format!("the vertical resolution ({y:.2} ppi) differs from the horizontal ({x:.2} ppi); the document keeps {x:.2} ppi for both"))
}

/// Result of [`export`].
#[derive(Debug, Clone)]
pub struct ExportResult {
    /// Encoded file.
    pub bytes: Vec<u8>,
    /// Human-readable notes about anything approximated or dropped.
    pub warnings: Vec<String>,
}

/// Which part of the document's XMP packet and free-form text a flat export embeds.
/// PSD/PSB always keep XMP; `.prism` keeps both. Save As and conversions keep the whole packet, as
/// Photoshop's Save As does; Export As starts at `None`, because the packet lists the text of
/// every type layer and one id per placed document (#647).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum XmpEmbed {
    /// Embed the document's whole XMP packet and free-form text.
    #[default]
    All,
    /// Embed no XMP or free-form text.
    None,
}

/// Export options.
#[derive(Debug, Clone)]
pub struct ExportOptions {
    /// Codec options for flat formats.
    pub encode: EncodeOptions,
    /// Write PSB even for `.psd` names when the document is small.
    pub force_psb: bool,
    /// TIFF: keep the layers (Photoshop layer data in tag 37724). Off by default, so scripted
    /// and agent saves (CLI, batch, MCP) write a flat TIFF unless they ask for layers; the app's
    /// Save As sets it from its Layers option, which keeps them as Photoshop does. `false` is
    /// Photoshop's "Discard Layers and Save a Copy".
    pub tiff_layers: bool,
    /// Which part of the document's XMP packet and free-form text a flat export embeds.
    /// PSD/PSB always keep XMP; `.prism` keeps both. Everything by default, as Save As does;
    /// Export As offers None.
    pub xmp: XmpEmbed,
    /// The colour (sRGB, 0..1) transparency is flattened over for formats without it. `None`:
    /// white, with a warning that it happened.
    pub matte: Option<[f32; 3]>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions { encode: EncodeOptions::default(), force_psb: false, tiff_layers: false, xmp: XmpEmbed::All, matte: None }
    }
}

/// `true` if `bytes` start with the PSD/PSB signature.
pub fn is_psd(bytes: &[u8]) -> bool {
    bytes.starts_with(b"8BPS")
}

/// Imports a file. PSD/PSB, Affinity containers and camera raws are detected by magic; everything
/// else is decoded with `prism-codecs`.
pub fn import(name: &str, bytes: &[u8]) -> Result<ImportResult, IoError> {
    import_with(name, bytes, &prism_raster::Interrupt::NONE)
}

/// [`import`] for a background open: checks `ctl` between stages (and per layer for PSD/PSB) and
/// reports progress. A cancelled import fails with [`IoError::Cancelled`].
pub fn import_with(name: &str, bytes: &[u8], ctl: &prism_raster::Interrupt) -> Result<ImportResult, IoError> {
    ctl.check().map_err(|_| IoError::Cancelled)?;
    let r = import_stages(name, bytes, ctl)?;
    ctl.check().map_err(|_| IoError::Cancelled)?;
    ctl.progress(1.0);
    Ok(r)
}

fn import_stages(name: &str, bytes: &[u8], ctl: &prism_raster::Interrupt) -> Result<ImportResult, IoError> {
    // A declared native extension must reach its loader so malformed bundles retain format errors.
    if has_extension(name, prism_format::EXTENSION) || has_extension(name, prism_format::LEGACY_EXTENSION) || prism_format::is_prism(bytes) {
        let d = prism_format::LoadOptions::default();
        let opts = prism_format::LoadOptions { max_total_bytes: d.max_total_bytes.min(memory::limit()), ..d };
        let document = prism_format::load_from_bytes_with(bytes, &opts).map_err(native_error)?;
        return Ok(ImportResult { document, warnings: Vec::new(), source_read_only: false, preview_only: false });
    }
    if is_psd(bytes) {
        let file = PsdFile::from_bytes(bytes)?;
        // Nesting past the document model's cap could never be saved (.prism refuses it) and
        // would overflow the importer's recursion; reject the file with the actionable limit.
        if psd_import::group_depth(&file) > prism_doc::MAX_GROUP_DEPTH {
            return Err(IoError::Unsupported(format!("layer groups nested deeper than {}", prism_doc::MAX_GROUP_DEPTH)));
        }
        ctl.check().map_err(|_| IoError::Cancelled)?;
        ctl.progress(0.05);
        memory::require(psd_import_bytes(&file))?;
        let (mut document, warnings) = psd_import::psd_to_document_with(&file, ctl).ok_or(IoError::Cancelled)?;
        document.name = name.to_string();
        text_import::prepare(&mut document);
        return Ok(ImportResult { document, warnings, source_read_only: false, preview_only: false });
    }
    if affinity::is_affinity(bytes) || affinity::has_extension(name) {
        return affinity::import(name, bytes);
    }
    if raw::is_raw(bytes) {
        return raw::import_raw(name, bytes);
    }
    if has_extension(name, "svg") || has_extension(name, "svgz") || svg::is_svg(bytes) {
        return svg::import_svg(name, bytes);
    }
    flat::import_flat(name, bytes)
}

fn extension(name_or_ext: &str) -> String {
    name_or_ext.rsplit(['.', '/', '\\']).next().unwrap_or(name_or_ext).to_ascii_lowercase()
}

fn has_extension(name: &str, expected: &str) -> bool {
    name.rsplit(['/', '\\']).next().and_then(|name| name.rsplit_once('.')).is_some_and(|(base, ext)| !base.is_empty() && ext.eq_ignore_ascii_case(expected))
}

/// The preview images of a `.prism` bundle: screen pixels, so a linear 32-bit document's are
/// sRGB-encoded like its exports.
pub fn previews(doc: &Document) -> prism_format::SaveOptions {
    let linear = doc.depth == prism_color::SampleType::F32
        && doc.icc_profile.as_ref().and_then(|b| prism_cms::Profile::parse(b).ok()).is_some_and(|p| {
            p.trc.as_ref().is_some_and(|t| t.iter().all(prism_cms::Curve::is_identity)) || p.gray_trc.as_ref().is_some_and(prism_cms::Curve::is_identity)
        });
    let shot = |side| {
        let mut buf = prism_compose::thumbnail_buffer(doc, side);
        if linear {
            for p in &mut buf.px {
                p.iter_mut().take(3).for_each(|v| *v = prism_color::convert::linear_to_srgb(v.max(0.0)));
            }
        }
        buf.to_rgba8()
    };
    prism_format::SaveOptions { thumbnail: Some(shot(256)), composite: Some(shot(1024)) }
}

/// A bundle that expands past this machine's memory is out of memory, not over a format limit.
fn native_error(e: prism_format::FormatError) -> IoError {
    match e {
        prism_format::FormatError::LimitExceeded(m)
            if m.contains("expands beyond") && memory::limit() < prism_format::LoadOptions::default().max_total_bytes =>
        {
            IoError::OutOfMemory(prism_raster::OutOfMemory { needed: memory::limit().saturating_add(1) })
        }
        e => e.into(),
    }
}

/// The layers of a PSD decoded, once as planes and once as tiles; its merged image without layers.
fn psd_import_bytes(file: &PsdFile) -> u64 {
    let h = &file.header;
    let sample = usize::from(h.depth.div_ceil(8));
    let canvas = memory::buffer_bytes(h.width, h.height, sample * usize::from(h.channels));
    let layers = file.layers().iter().map(|l| {
        let r = &l.rect;
        let side = |a: i32, b: i32| u32::try_from(i64::from(b) - i64::from(a)).unwrap_or(0);
        memory::buffer_bytes(side(r.left, r.right), side(r.top, r.bottom), sample * l.channels.len())
    });
    let layers = layers.fold(0, u64::saturating_add);
    (if layers == 0 { canvas } else { layers }).saturating_mul(2)
}

/// What writing `doc` as `ext` holds at once: the layers encoded (at worst as large as they are)
/// and, outside `.prism`, the flattened canvas with its encoded copy.
fn export_bytes(doc: &Document, ext: &str) -> u64 {
    let layers = || {
        let surfaces = doc.walk().into_iter().flat_map(|(_, _, l)| l.surface().into_iter().chain(l.mask.as_ref().map(|m| &m.surface)));
        surfaces.chain(doc.channels.iter().map(|c| &c.surface)).map(memory::surface_bytes).fold(0, u64::saturating_add)
    };
    let canvas = memory::buffer_bytes(doc.size.width, doc.size.height, doc.pixel_format().bytes_per_pixel()).saturating_mul(2);
    match ext {
        "psd" | "psb" => layers().saturating_mul(2).saturating_add(canvas),
        e if prism_format::is_native_extension(e) => layers(),
        _ => canvas,
    }
}

/// Exports `doc` to the format named by `name_or_ext` (a file name, path or
/// bare extension).
pub fn export(doc: &Document, name_or_ext: &str, opts: &ExportOptions) -> Result<ExportResult, IoError> {
    let ext = extension(name_or_ext);
    memory::require(export_bytes(doc, &ext))?;
    if affinity::EXTENSIONS.contains(&ext.as_str()) {
        return Err(IoError::Unsupported("Affinity export is not implemented; save a new PSD, PNG or .prism copy".into()));
    }
    if prism_format::is_native_extension(&ext) {
        return Ok(ExportResult { bytes: prism_format::save_to_bytes(doc, &previews(doc))?, warnings: Vec::new() });
    }
    if ext == "psd" || ext == "psb" {
        let o = PsdExportOptions { force_psb: opts.force_psb || ext == "psb", ..Default::default() };
        let (mut file, mut warnings) = document_to_psd_with(doc, &o);
        if !doc.metadata.text.is_empty() {
            warnings.push("free-form text metadata is not supported by PSD/PSB; it will be dropped".into());
        }
        warnings.extend(tiff_layers::strip_foreign_order_blocks(&mut file));
        // Never write a header the reader would refuse (e.g. a zero-sized canvas).
        file.header.validate()?;
        let bytes = file.to_bytes()?;
        return Ok(ExportResult { bytes, warnings });
    }
    let format = prism_codecs::from_extension(&ext).ok_or_else(|| IoError::UnknownFormat(name_or_ext.to_string()))?;
    if format == prism_codecs::Format::Tiff && opts.tiff_layers && tiff_layers::would_write_layers(doc) {
        return tiff_layers::export_layered(doc, opts);
    }
    flat::export_flat(doc, format, opts)
}

/// The PSD's merged composite as straight RGBA floats (row-major), converted
/// with the document pixel model and un-matted from white (Photoshop mattes
/// the merged image of transparent documents). Used as the compositing oracle.
pub fn merged_composite(file: &PsdFile) -> Result<Vec<[f32; 4]>, IoError> {
    let img = file.composite_rgba8().ok();
    let h = &file.header;
    // CMYK goes through the colour-managed model conversion (the PSD crate's RGBA preview is a
    // naive, profile-free conversion).
    if let (Some(img), false) = (img, matches!(h.color_mode, prism_psd::ColorMode::Lab | prism_psd::ColorMode::Cmyk)) {
        let unmatte = file.merged_has_alpha();
        return Ok(img
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let mut v: [f32; 4] = std::array::from_fn(|i| f32::from(p[i]) / 255.0);
                if unmatte {
                    for c in 0..3 {
                        v[c] = pixels::unmatte(v[c], v[3], 1.0).clamp(0.0, 1.0);
                    }
                }
                v
            })
            .collect());
    }
    // Generic path (Lab, CMYK and others) via the raster model conversion.
    let (doc, _) = psd_to_document(&PsdFile { layer_info: None, ..file.clone() });
    // Multichannel documents keep their channels apart (no layer): composite them.
    if doc.layers.is_empty() && doc.mode == prism_color::ColorMode::Multichannel {
        return Ok(prism_compose::flatten(&doc).px);
    }
    let l = doc.layers.first().ok_or_else(|| IoError::Unsupported("no merged image".into()))?;
    let s = l.surface().ok_or_else(|| IoError::Unsupported("no merged image".into()))?;
    Ok(prism_compose::surface_to_buffer(s, doc.bounds()).px)
}
