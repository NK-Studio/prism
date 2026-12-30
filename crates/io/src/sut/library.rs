//! Read-only import from an installed CLIP STUDIO PAINT's downloaded material library.
//!
//! Reads the local material catalog (`CatalogMaterial.cmdb`), the sub-tool caches the app keeps
//! for downloaded tools (`EditImageToolDownloadTool.dtdb`, then `EditImageTool.todb`) and the
//! tip material files those settings reference. Nothing is written, no server is contacted and
//! downloaded `.tool` containers are read when no cache exists. Layout evidence: docs/sut-analysis.md.
use super::layer_material::{INFO_LIMIT, LayerMaterial, MaterialInfo, parse_info};
use super::{
    Row, active_variant, read_tool, reference_paths,
    sqlite::{Database, Value},
};
use crate::abr_map::AbrImport;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;
const DB_LIMIT: u64 = 64 << 20;
const MATERIAL_LIMIT: u64 = 64 << 20;
/// Path segments of one material reference (`.:<bucket>:<bucket>:<uuid>:data:<file>`).
const MAX_SEGMENTS: usize = 16;
/// User tags kept per material, and the longest tag kept (characters).
const MAX_TAGS: usize = 64;
const MAX_TAG_CHARS: usize = 64;
/// Folders kept per material, and the longest folder path kept (characters).
const MAX_FOLDERS: usize = 16;
const MAX_FOLDER_CHARS: usize = 256;

const CATALOG: &str = "CLIPStudioCommon/MaterialDB/CatalogMaterial.cmdb";
const MATERIALS: &str = "CLIPStudioCommon/Material";
/// File stems of a material's content: downloads, then most materials installed with PAINT.
const DATA_NAMES: [&str; 2] = ["material_0", "material"];
/// Catalog path prefixes of the materials installed with PAINT.
const INSTALLED: [&str; 2] = [".:Install:", ".:Install2:"];
/// Where CLIP STUDIO's Windows installer puts their content, below `%ProgramData%`: the user's own
/// material folder then holds only their catalog files and previews.
const SHARED_MATERIALS: &str = "CELSYS/CLIPStudio/Common/Material";
const DOWNLOAD_CACHE: &str = "Tool/EditImageToolDownloadTool.dtdb";
const TOOL_LIBRARY: &str = "Tool/EditImageTool.todb";

/// Shown with every listing: local access is not a licence to use every material in Prism.
pub const LICENSE_NOTICE: &str = "Downloaded CLIP STUDIO ASSETS materials can be licensed for use in CLIP STUDIO software only; check each material's terms before using it in Prism, and never redistribute it";

/// Which CLIP STUDIO PAINT cache holds a brush's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheSource {
    /// Downloaded material container, without starting PAINT or creating a tool cache.
    MaterialFile,
    /// The cache PAINT keeps for downloaded sub-tools (closest to the download).
    DownloadCache,
    /// PAINT's current sub-tool library; reflects any edits made in PAINT.
    ToolLibrary,
}

impl CacheSource {
    pub fn id(self) -> &'static str {
        match self {
            Self::MaterialFile => "materialFile",
            Self::DownloadCache => "downloadCache",
            Self::ToolLibrary => "toolLibrary",
        }
    }
}

/// Whether a downloaded brush can be imported now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ready(CacheSource),
    /// The catalog still marks the download as pending or in progress.
    Downloading,
    /// No sub-tool cache yet: PAINT has not processed this material.
    NoCache,
    /// The material is not stored below the local material folder.
    UnsupportedLocation,
    /// A layer material or auto action whose file is not on disk.
    Missing,
    /// A material that comes with CLIP STUDIO PAINT, listed with its preview but not fetched yet.
    InCloud,
}

impl Status {
    pub fn id(self) -> &'static str {
        match self {
            Self::Ready(_) => "ready",
            Self::Downloading => "downloading",
            Self::NoCache => "noCache",
            Self::UnsupportedLocation => "unsupportedLocation",
            Self::Missing => "missing",
            Self::InCloud => "inCloud",
        }
    }
    /// What the user can do about a brush that is not ready.
    pub fn guidance(self) -> Option<&'static str> {
        match self {
            Self::Ready(_) => None,
            Self::Downloading => Some("The download has not finished in CLIP STUDIO; wait for it, then refresh"),
            Self::NoCache => {
                Some("CLIP STUDIO PAINT has not prepared this material yet; add it as a sub-tool in CLIP STUDIO PAINT once (or restart PAINT), then refresh")
            }
            Self::UnsupportedLocation => Some("This material is not stored in the local CLIP STUDIO material folder and cannot be read"),
            Self::InCloud => {
                Some("This material comes with CLIP STUDIO PAINT but is not downloaded yet; download it in CLIP STUDIO's Manage materials, then refresh")
            }
            Self::Missing => Some("The material's file is missing; download it again in CLIP STUDIO, then refresh"),
        }
    }
}

/// The catalog's material kinds that are CLIP STUDIO PAINT sub-tools: brushes, and other
/// sub-tools (fill, selection, …) that import for the Clip Studio workspace.
pub const TOOL_KINDS: [&str; 2] = ["brush", "other_tool"];
/// The catalog's material kinds that are layer materials (images, special rulers).
pub const LAYER_KINDS: [&str; 1] = ["image"];
/// The catalog's material kind of auto-action sets (`data/material_0.laf`).
pub const ACTION_KINDS: [&str; 1] = ["auto_action"];
/// Largest auto-action file read (the LAF reader's own limit).
const ACTION_LIMIT: u64 = 8 << 20;
/// The catalog's material kinds of gradients: one gradient sub-tool (`data/material_0.tool`)
/// and a gradient set (`data/material_0.colorset`).
pub const GRADIENT_KINDS: [&str; 2] = ["gradation", "gradation_set"];
/// Largest gradient material file read.
const GRADIENT_LIMIT: u64 = 8 << 20;
/// The catalog's material kind of colour sets (`data/material_0.colorset`, a SQLite palette).
pub const COLOR_SET_KINDS: [&str; 1] = ["color_set"];
/// The catalog's material kind of 3D figure poses (`data/material_0.pose`), whole figures and
/// hands alike.
pub const POSE_KINDS: [&str; 1] = ["pose"];
/// Listing reads each pose file to tell hand poses apart, up to this many poses.
pub const HAND_PEEK_LIMIT: usize = 256;

/// One downloaded sub-tool material.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryBrush {
    pub uuid: String,
    pub name: String,
    /// The catalog's material kind, one of [`TOOL_KINDS`].
    pub kind: String,
    /// The downloaded collection it belongs to (empty when unknown).
    pub catalog: String,
    pub status: Status,
    /// CLIP STUDIO's preview image of the material (`thumbnail/thumbnail.png`), resolved inside
    /// the material folder; read it with [`thumbnail_bytes`].
    pub thumbnail: Option<PathBuf>,
    /// The material's own user tags (CLIP STUDIO's "User tag"), in catalog order. Materials in a
    /// collection often have none; the collection's are on its [`Catalog`].
    pub tags: Vec<String>,
    /// CLIP STUDIO's Material palette folders, as stored: colon paths whose first segment is a
    /// system root in Japanese (`ダウンロード:Pack-1758445:Brushes`, `画像素材:ブラシ`) or a
    /// folder the user made.
    pub folders: Vec<String>,
    /// Marked as a favourite in CLIP STUDIO.
    pub favorite: bool,
}

/// One downloaded layer material: an image, or a layer carrying special rulers.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryLayer {
    pub uuid: String,
    pub name: String,
    /// The downloaded collection it belongs to (empty when unknown).
    pub catalog: String,
    pub status: Status,
    pub thumbnail: Option<PathBuf>,
    pub tags: Vec<String>,
    /// As [`LibraryBrush::folders`].
    pub folders: Vec<String>,
    pub favorite: bool,
    /// From the material's `icedata/layerData.xml`.
    pub info: MaterialInfo,
}

/// One downloaded auto-action set: it imports into the Actions panel.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryAction {
    pub uuid: String,
    pub name: String,
    /// The downloaded collection it belongs to (empty when unknown).
    pub catalog: String,
    pub status: Status,
    pub thumbnail: Option<PathBuf>,
    pub tags: Vec<String>,
    /// As [`LibraryBrush::folders`].
    pub folders: Vec<String>,
    pub favorite: bool,
}

/// One downloaded gradient material: it imports into the Gradients panel.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryGradient {
    pub uuid: String,
    pub name: String,
    /// One of [`GRADIENT_KINDS`].
    pub kind: String,
    /// The downloaded collection it belongs to (empty when unknown).
    pub catalog: String,
    pub status: Status,
    pub thumbnail: Option<PathBuf>,
    pub tags: Vec<String>,
    /// As [`LibraryBrush::folders`].
    pub folders: Vec<String>,
    pub favorite: bool,
}

/// One downloaded colour set: it imports into the Swatches panel.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryColorSet {
    pub uuid: String,
    pub name: String,
    /// The downloaded collection it belongs to (empty when unknown).
    pub catalog: String,
    pub status: Status,
    pub thumbnail: Option<PathBuf>,
    pub tags: Vec<String>,
    /// As [`LibraryBrush::folders`].
    pub folders: Vec<String>,
    pub favorite: bool,
}

/// One downloaded 3D figure pose: a whole figure becomes a figure in a 3D figure layer, a hand
/// pose poses a figure's hands.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryPose {
    pub uuid: String,
    pub name: String,
    /// `Some(left)` for a hand pose and the hand it was made for (read from the file when the
    /// library lists at most [`HAND_PEEK_LIMIT`] poses; `None` otherwise or for whole figures).
    pub hand: Option<bool>,
    /// The downloaded collection it belongs to (empty when unknown).
    pub catalog: String,
    pub status: Status,
    pub thumbnail: Option<PathBuf>,
    pub tags: Vec<String>,
    /// As [`LibraryBrush::folders`].
    pub folders: Vec<String>,
    pub favorite: bool,
}

/// One downloaded collection (catalog) and its cover image (`thumbnail/catalogThumb.png`).
#[derive(Clone, Debug, PartialEq)]
pub struct Catalog {
    pub name: String,
    pub thumbnail: Option<PathBuf>,
    /// The collection's user tags.
    pub tags: Vec<String>,
}

/// The downloaded brushes of one CLIP STUDIO user data folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Library {
    pub root: PathBuf,
    pub brushes: Vec<LibraryBrush>,
    /// Downloaded layer materials, in catalog order.
    pub layers: Vec<LibraryLayer>,
    /// Downloaded auto-action sets, in catalog order.
    pub actions: Vec<LibraryAction>,
    /// Downloaded gradients and gradient sets, in catalog order.
    pub gradients: Vec<LibraryGradient>,
    /// Downloaded colour sets, in catalog order.
    pub color_sets: Vec<LibraryColorSet>,
    /// Downloaded 3D figure poses, in catalog order.
    pub poses: Vec<LibraryPose>,
    /// The collections the brushes and layer materials belong to, in catalog order.
    pub catalogs: Vec<Catalog>,
    /// Folder-wide notices (license terms, stale snapshot, missing PAINT data).
    pub notices: Vec<String>,
}

/// The observed per-user CLIP STUDIO data folder (`%APPDATA%\CELSYSUserData\CELSYS` on
/// Windows, `~/Library/CELSYS` on macOS). Other platforms are unverified: pass the folder
/// explicitly.
pub fn default_root() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        "APPDATA"
    } else if cfg!(target_os = "macos") {
        "HOME"
    } else {
        return None;
    };
    root_below(Path::new(&std::env::var_os(base)?), cfg!(windows))
}

/// The data folder below `%APPDATA%` (Windows) or the home folder (macOS), when it exists.
fn root_below(base: &Path, windows: bool) -> Option<PathBuf> {
    let root = base.join(if windows { "CELSYSUserData" } else { "Library" }).join("CELSYS");
    root.is_dir().then_some(root)
}

/// The machine-wide material folder (Windows only), when it exists.
fn shared_materials() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let folder = Path::new(&std::env::var_os("ProgramData")?).join(SHARED_MATERIALS);
    folder.is_dir().then_some(folder)
}

/// The material folders a reference is looked up in, resolved once for [`resolve`].
#[derive(Default)]
struct Folders {
    /// The user's own (`None`: no such folder).
    user: Option<PathBuf>,
    /// [`shared_materials`]: holds only the materials installed with PAINT.
    shared: Option<PathBuf>,
}

impl Folders {
    fn new(root: &Path, shared: Option<&Path>) -> Self {
        Self { user: std::fs::canonicalize(root.join(MATERIALS)).ok(), shared: shared.and_then(|p| std::fs::canonicalize(p).ok()) }
    }

    /// The folder holding `reference` and the file itself; the user's own copy comes first.
    fn find(&self, reference: &str) -> Result<(&Path, PathBuf)> {
        let own = match self.user.as_deref() {
            Some(root) => resolve(root, reference).map(|path| (root, path)),
            None => Err(format!("{reference}: no CLIP STUDIO material folder")),
        };
        own.or_else(|e| {
            let shared = self.shared.as_deref().filter(|_| is_installed(reference)).ok_or_else(|| e.clone())?;
            resolve(shared, reference).map(|path| (shared, path)).map_err(|_| e)
        })
    }

    fn file(&self, reference: &str) -> Option<PathBuf> {
        self.find(reference).ok().map(|(_, path)| path)
    }

    /// An entry's content below `data/`, under either of [`DATA_NAMES`].
    fn content(&self, e: &Entry, extension: &str) -> Option<PathBuf> {
        DATA_NAMES.iter().find_map(|name| self.file(&format!("{}:data:{name}.{extension}", e.folder())))
    }
}

/// Whether a material reference is to one installed with PAINT.
fn is_installed(reference: &str) -> bool {
    INSTALLED.iter().any(|p| reference.starts_with(p))
}

/// List the downloaded brushes below `root` (a CLIP STUDIO user data folder).
pub fn list(root: &Path) -> Result<Library> {
    let snap = Snapshot::read(root)?;
    let image = |reference: String| snap.folders.file(&reference);
    let brushes = snap
        .entries
        .iter()
        .map(|e| LibraryBrush {
            uuid: e.uuid.clone(),
            name: e.name.clone(),
            kind: e.kind.clone(),
            catalog: e.catalog.clone(),
            status: snap.status(e),
            thumbnail: image(format!("{}:thumbnail:thumbnail.png", e.folder())),
            tags: e.tags.clone(),
            folders: e.folders.clone(),
            favorite: e.favorite,
        })
        .collect();
    let layers = snap
        .layer_entries
        .iter()
        .map(|e| {
            let reference = |file: &str| format!("{}:{file}", e.folder());
            let info = snap
                .folders
                .file(&reference("icedata:layerData.xml"))
                .and_then(|p| read_limited(&p, INFO_LIMIT).ok())
                .map(|b| parse_info(&String::from_utf8_lossy(&b)))
                .unwrap_or_default();
            LibraryLayer {
                uuid: e.uuid.clone(),
                name: e.name.clone(),
                catalog: e.catalog.clone(),
                status: snap.layer_status(e),
                thumbnail: image(reference("thumbnail:thumbnail.png")),
                tags: e.tags.clone(),
                folders: e.folders.clone(),
                favorite: e.favorite,
                info,
            }
        })
        .collect();
    let actions = snap
        .action_entries
        .iter()
        .map(|e| LibraryAction {
            uuid: e.uuid.clone(),
            name: e.name.clone(),
            catalog: e.catalog.clone(),
            status: snap.action_status(e),
            thumbnail: image(format!("{}:thumbnail:thumbnail.png", e.folder())),
            tags: e.tags.clone(),
            folders: e.folders.clone(),
            favorite: e.favorite,
        })
        .collect();
    let gradients = snap
        .gradient_entries
        .iter()
        .map(|e| LibraryGradient {
            uuid: e.uuid.clone(),
            name: e.name.clone(),
            kind: e.kind.clone(),
            catalog: e.catalog.clone(),
            status: snap.gradient_status(e),
            thumbnail: image(format!("{}:thumbnail:thumbnail.png", e.folder())),
            tags: e.tags.clone(),
            folders: e.folders.clone(),
            favorite: e.favorite,
        })
        .collect();
    let color_sets = snap
        .color_set_entries
        .iter()
        .map(|e| LibraryColorSet {
            uuid: e.uuid.clone(),
            name: e.name.clone(),
            catalog: e.catalog.clone(),
            status: snap.color_set_status(e),
            thumbnail: image(format!("{}:thumbnail:thumbnail.png", e.folder())),
            tags: e.tags.clone(),
            folders: e.folders.clone(),
            favorite: e.favorite,
        })
        .collect();
    let peek = snap.pose_entries.len() <= HAND_PEEK_LIMIT;
    let poses = snap
        .pose_entries
        .iter()
        .map(|e| LibraryPose {
            uuid: e.uuid.clone(),
            name: e.name.clone(),
            hand: if peek { snap.pose_file(e).and_then(|p| read_limited(&p, GRADIENT_LIMIT).ok()).and_then(|b| hand_side(&b)) } else { None },
            catalog: e.catalog.clone(),
            status: snap.pose_status(e),
            thumbnail: image(format!("{}:thumbnail:thumbnail.png", e.folder())),
            tags: e.tags.clone(),
            folders: e.folders.clone(),
            favorite: e.favorite,
        })
        .collect();
    let mut catalogs: Vec<Catalog> = Vec::new();
    let all = snap
        .entries
        .iter()
        .chain(&snap.layer_entries)
        .chain(&snap.action_entries)
        .chain(&snap.gradient_entries)
        .chain(&snap.color_set_entries)
        .chain(&snap.pose_entries);
    for e in all.filter(|e| !e.catalog.is_empty()) {
        if !catalogs.iter().any(|c| c.name == e.catalog) {
            catalogs.push(Catalog {
                name: e.catalog.clone(),
                thumbnail: image(format!("{}:thumbnail:catalogThumb.png", e.path)),
                tags: e.catalog_tags.clone(),
            });
        }
    }
    Ok(Library { root: root.to_path_buf(), brushes, layers, actions, gradients, color_sets, poses, catalogs, notices: snap.notices })
}

/// Left by CLIP STUDIO in a material's folder while its content is only in the cloud.
const CLOUD_MARKER: &str = "cloud_husk.dat";

/// How far CLIP STUDIO's download of a material has got, judged by its files: the catalog's own
/// flags read the same before and after the download of a material that comes with PAINT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadState {
    /// The catalog has no such material that Prism lists.
    Unknown,
    /// No content file yet.
    Absent,
    /// A content file beside CLIP STUDIO's cloud marker: still arriving.
    Partial,
    /// The content file is there. It can still be growing: compare `bytes` between two reads.
    Present { bytes: u64 },
}

impl DownloadState {
    pub fn id(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Absent => "absent",
            Self::Partial => "partial",
            Self::Present { .. } => "present",
        }
    }
}

/// One material's answer from [`download_states`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub state: DownloadState,
    /// What to ask CLIP STUDIO for ([`super::download_request`]): the catalog's `CatalogUuid`, when
    /// the material's folder is named after it too. Never the material's own id, which CLIP STUDIO
    /// does not know.
    pub catalog_id: Option<String>,
}

/// The [`Download`] of each material in `uuids`, in order. Reads the catalog and file
/// metadata only, so it is cheap enough to poll; nothing is opened for writing.
pub fn download_states(root: &Path, uuids: &[String]) -> Result<Vec<Download>> {
    download_states_in(root, shared_materials().as_deref(), uuids)
}

fn download_states_in(root: &Path, shared: Option<&Path>, uuids: &[String]) -> Result<Vec<Download>> {
    let bytes = read_limited(&root.join(CATALOG), DB_LIMIT)?;
    let catalog = |e| format!("CLIP STUDIO material catalog: {e}");
    let db = Database::new(&bytes).map_err(catalog)?;
    let (modifiers, meta) = (db.table("MaterialModifier").map_err(catalog)?, db.table("CatalogMetaData").map_err(catalog)?);
    let kinds: Vec<&str> = [&TOOL_KINDS[..], &LAYER_KINDS, &ACTION_KINDS, &GRADIENT_KINDS, &COLOR_SET_KINDS, &POSE_KINDS].concat();
    let entries = catalog_entries(&modifiers, &meta, &Tags::default(), &Tags::default(), &kinds);
    let by_id: std::collections::HashMap<&str, &Entry> = entries.iter().map(|e| (e.uuid.as_str(), e)).collect();
    let materials = Folders::new(root, shared);
    let state = |uuid: &String| {
        let Some(e) = by_id.get(uuid.as_str()) else { return DownloadState::Unknown };
        let Some(path) = content_extension(&e.kind).and_then(|extension| materials.content(e, extension)) else { return DownloadState::Absent };
        let Ok(size) = std::fs::metadata(&path).map(|m| m.len()) else { return DownloadState::Absent };
        // The marker speaks for the user's own copy; installed content is complete.
        let marked =
            || materials.user.as_deref().is_some_and(|root| path.starts_with(root) && resolve(root, &format!("{}:{CLOUD_MARKER}", e.folder())).is_ok());
        if size == 0 || e.pending || marked() { DownloadState::Partial } else { DownloadState::Present { bytes: size } }
    };
    let catalog_id = |uuid: &String| {
        let e = by_id.get(uuid.as_str())?;
        (!e.catalog_id.is_empty() && e.folder().rsplit(':').next() == Some(e.catalog_id.as_str())).then(|| e.catalog_id.clone())
    };
    Ok(uuids.iter().map(|uuid| Download { state: state(uuid), catalog_id: catalog_id(uuid) }).collect())
}

/// Largest preview image read by [`thumbnail_bytes`].
pub const THUMBNAIL_LIMIT: u64 = 4 << 20;

/// The bytes of a preview image from [`list`] (at most [`THUMBNAIL_LIMIT`]).
pub fn thumbnail_bytes(path: &Path) -> Result<Vec<u8>> {
    read_limited(path, THUMBNAIL_LIMIT)
}

/// Import one downloaded brush by material UUID. `group` defaults to its collection name.
/// Returns the preset and the parser's fidelity warnings (thumbnail fallbacks included).
pub fn import(root: &Path, uuid: &str, group: Option<&str>, ctl: &prism_raster::Interrupt) -> Result<(String, AbrImport)> {
    ctl.check().map_err(|e| e.to_string())?;
    let snap = Snapshot::read(root)?;
    let entry = snap.entries.iter().find(|e| e.uuid == uuid).ok_or_else(|| format!("no downloaded CLIP STUDIO brush has the id {uuid}"))?;
    let status = snap.status(entry);
    let Status::Ready(source) = status else {
        return Err(format!("{}: {}", entry.name, status.guidance().unwrap_or("not ready")));
    };
    if source == CacheSource::MaterialFile {
        let path = snap.raw_tool(entry).ok_or("the downloaded tool file is no longer available; refresh and try again")?;
        let bytes = read_limited(&path, MATERIAL_LIMIT)?;
        let group = group.unwrap_or(if entry.catalog.is_empty() { "CLIP STUDIO" } else { &entry.catalog }).to_string();
        let mut imp = super::read_sut(&bytes, &group, ctl)?;
        imp.notes.insert(0, "Imported directly from the downloaded CLIP STUDIO material file".into());
        return Ok((group, imp));
    }
    let (node, variant) = snap.tool(source, uuid).ok_or("the brush's CLIP STUDIO cache changed while reading; refresh and try again")?;
    let group = group.map(str::to_string).unwrap_or_else(|| if entry.catalog.trim().is_empty() { "CLIP STUDIO".into() } else { entry.catalog.clone() });
    let materials = snap.materials(variant)?;
    ctl.check().map_err(|e| e.to_string())?;
    let mut imp = read_tool(node, variant, &|| Ok(materials.clone()), &group, ctl)?;
    imp.notes.insert(
        0,
        match source {
            CacheSource::MaterialFile => "Imported directly from the downloaded CLIP STUDIO material file",
            CacheSource::DownloadCache => "Imported from CLIP STUDIO PAINT's download cache, not from a SUT export",
            CacheSource::ToolLibrary => {
                "Imported from CLIP STUDIO PAINT's current sub-tool library; any edits made there are included and it can differ from the original download"
            }
        }
        .into(),
    );
    Ok((group, imp))
}

/// Import one downloaded layer material by material UUID: its name, the decoded layers and
/// what its `layerData.xml` says.
pub fn import_layer(root: &Path, uuid: &str, ctl: &prism_raster::Interrupt) -> Result<(String, LayerMaterial, MaterialInfo)> {
    ctl.check().map_err(|e| e.to_string())?;
    let snap = Snapshot::read(root)?;
    let entry = snap.layer_entries.iter().find(|e| e.uuid == uuid).ok_or_else(|| format!("no downloaded CLIP STUDIO layer material has the id {uuid}"))?;
    let status = snap.layer_status(entry);
    if !matches!(status, Status::Ready(_)) {
        return Err(format!("{}: {}", entry.name, status.guidance().unwrap_or("not ready")));
    }
    let path = snap.layer_file(entry).ok_or("the downloaded layer material file is no longer available; refresh and try again")?;
    let (material, info) = read_layer_file(&path, ctl)?;
    Ok((entry.name.clone(), material, info))
}

/// The name and file bytes of one downloaded auto-action set, by material UUID, for
/// [`crate::laf::read_laf`]. Nothing is parsed or run here.
pub fn action_bytes(root: &Path, uuid: &str) -> Result<(String, Vec<u8>)> {
    let snap = Snapshot::read(root)?;
    let entry = snap.action_entries.iter().find(|e| e.uuid == uuid).ok_or_else(|| format!("no downloaded CLIP STUDIO auto action has the id {uuid}"))?;
    let status = snap.action_status(entry);
    if !matches!(status, Status::Ready(_)) {
        return Err(format!("{}: {}", entry.name, status.guidance().unwrap_or("not ready")));
    }
    let path = snap.action_file(entry).ok_or("the downloaded auto-action file is no longer available; refresh and try again")?;
    Ok((entry.name.clone(), read_limited(&path, ACTION_LIMIT)?))
}

/// One downloaded gradient material by material UUID: its name, its collection and its
/// gradients ([`super::gradient_material::read`]).
pub fn import_gradients(root: &Path, uuid: &str, ctl: &prism_raster::Interrupt) -> Result<(String, String, super::gradient_material::GradientMaterial)> {
    let snap = Snapshot::read(root)?;
    let entry = snap.gradient_entries.iter().find(|e| e.uuid == uuid).ok_or_else(|| format!("no downloaded CLIP STUDIO gradient has the id {uuid}"))?;
    let status = snap.gradient_status(entry);
    if !matches!(status, Status::Ready(_)) {
        return Err(format!("{}: {}", entry.name, status.guidance().unwrap_or("not ready")));
    }
    let path = snap.gradient_file(entry).ok_or("the downloaded gradient file is no longer available; refresh and try again")?;
    let material = super::gradient_material::read(&read_limited(&path, GRADIENT_LIMIT)?, ctl).map_err(|e| format!("{}: {e}", entry.name))?;
    Ok((entry.name.clone(), entry.catalog.clone(), material))
}

/// One downloaded colour set by material UUID: its name, its collection and its colours
/// ([`super::color_set::read`]).
pub fn import_color_set(root: &Path, uuid: &str, ctl: &prism_raster::Interrupt) -> Result<(String, String, super::color_set::ColorSet)> {
    let snap = Snapshot::read(root)?;
    let entry = snap.color_set_entries.iter().find(|e| e.uuid == uuid).ok_or_else(|| format!("no downloaded CLIP STUDIO colour set has the id {uuid}"))?;
    let status = snap.color_set_status(entry);
    if !matches!(status, Status::Ready(_)) {
        return Err(format!("{}: {}", entry.name, status.guidance().unwrap_or("not ready")));
    }
    let path = snap.color_set_file(entry).ok_or("the downloaded colour set file is no longer available; refresh and try again")?;
    let set = super::color_set::read(&read_limited(&path, GRADIENT_LIMIT)?, ctl).map_err(|e| format!("{}: {e}", entry.name))?;
    Ok((entry.name.clone(), entry.catalog.clone(), set))
}

/// `Some(left)` when pose file `bytes` holds a hand pose.
fn hand_side(bytes: &[u8]) -> Option<bool> {
    match super::pose::read_any(bytes, "", &prism_raster::Interrupt::NONE).ok()? {
        super::pose::Pose::Hand(h) => Some(h.left),
        super::pose::Pose::Body(_) => None,
    }
}

/// One downloaded 3D figure pose by material UUID: its collection and the posed figure (named
/// after the material; [`super::pose::read`]). Hand poses are refused: see [`import_pose_any`].
pub fn import_pose(root: &Path, uuid: &str, ctl: &prism_raster::Interrupt) -> Result<(String, prism_doc::figure::Figure)> {
    match import_pose_any(root, uuid, ctl)? {
        (catalog, super::pose::Pose::Body(f)) => Ok((catalog, f)),
        (_, super::pose::Pose::Hand(h)) => Err(format!("{}: a hand pose; apply it to a 3D figure's hands", h.name)),
    }
}

/// One downloaded pose by material UUID, a whole figure or a hand: its collection and content,
/// named after the material.
pub fn import_pose_any(root: &Path, uuid: &str, ctl: &prism_raster::Interrupt) -> Result<(String, super::pose::Pose)> {
    let snap = Snapshot::read(root)?;
    let entry = snap.pose_entries.iter().find(|e| e.uuid == uuid).ok_or_else(|| format!("no downloaded CLIP STUDIO pose has the id {uuid}"))?;
    let status = snap.pose_status(entry);
    if !matches!(status, Status::Ready(_)) {
        return Err(format!("{}: {}", entry.name, status.guidance().unwrap_or("not ready")));
    }
    let path = snap.pose_file(entry).ok_or("the downloaded pose file is no longer available; refresh and try again")?;
    let mut pose = super::pose::read_any(&read_limited(&path, GRADIENT_LIMIT)?, &entry.name, ctl).map_err(|e| format!("{}: {e}", entry.name))?;
    // The catalog's name is what the Material palette shows (the file's own is often "新規ポーズ_0").
    let catalog_name: Option<String> = (!entry.name.trim().is_empty()).then(|| entry.name.chars().take(prism_doc::figure::MAX_NAME).collect());
    match &mut pose {
        super::pose::Pose::Body(figure) => {
            if let Some(n) = catalog_name {
                figure.name = n;
            }
            figure.source = Some(format!("CLIP STUDIO: {}", figure.name));
        }
        super::pose::Pose::Hand(hand) => {
            if let Some(n) = catalog_name {
                hand.name = n;
            }
        }
    }
    Ok((entry.catalog.clone(), pose))
}

/// Read a layer material file (`data/material_0.layer` or `data/material.layer`), or the material folder holding one.
/// The material's `icedata/layerData.xml` beside `data/` is read when present.
pub fn read_layer_file(path: &Path, ctl: &prism_raster::Interrupt) -> Result<(LayerMaterial, MaterialInfo)> {
    let file = if path.is_dir() {
        let [first, second] = DATA_NAMES.map(|name| path.join("data").join(format!("{name}.layer")));
        if second.is_file() && !first.is_file() { second } else { first }
    } else {
        path.to_path_buf()
    };
    let bytes = read_limited(&file, MATERIAL_LIMIT)?;
    let material = super::layer_material::read(&bytes, ctl).map_err(|e| format!("{}: {e}", file.display()))?;
    let info = file
        .parent()
        .and_then(Path::parent)
        .map(|folder| folder.join("icedata").join("layerData.xml"))
        .filter(|p| p.is_file())
        .and_then(|p| read_limited(&p, INFO_LIMIT).ok())
        .map(|b| parse_info(&String::from_utf8_lossy(&b)))
        .unwrap_or_default();
    Ok((material, info))
}

/// A downloaded catalog brush or layer material.
struct Entry {
    /// `MaterialUuid`.
    uuid: String,
    /// `CatalogUuid`: a different id, which CLIP STUDIO finds the material by.
    catalog_id: String,
    name: String,
    kind: String,
    catalog: String,
    path: String,
    local: bool,
    /// Comes with PAINT rather than from a download or the user.
    installed: bool,
    pending: bool,
    tags: Vec<String>,
    catalog_tags: Vec<String>,
    folders: Vec<String>,
    favorite: bool,
}

impl Entry {
    /// The status when the content file is not on disk.
    fn absent(&self) -> Status {
        if self.installed { Status::InCloud } else { Status::Missing }
    }
    /// The material's own folder reference: inside a collection it sits below the collection.
    fn folder(&self) -> String {
        if self.catalog.is_empty() { self.path.clone() } else { format!("{}:{}", self.path, self.uuid) }
    }
}

/// One consistent in-memory read of the catalog and both sub-tool caches.
struct Snapshot {
    folders: Folders,
    entries: Vec<Entry>,
    layer_entries: Vec<Entry>,
    action_entries: Vec<Entry>,
    gradient_entries: Vec<Entry>,
    color_set_entries: Vec<Entry>,
    pose_entries: Vec<Entry>,
    caches: Vec<(CacheSource, Vec<Row>, Vec<Row>)>,
    notices: Vec<String>,
}

fn text<'a>(r: &'a Row, k: &str) -> &'a str {
    r.get(k).and_then(Value::text).unwrap_or("")
}
fn int(r: &Row, k: &str) -> i64 {
    r.get(k).and_then(Value::integer).unwrap_or(0)
}

/// Read a whole file, refusing anything larger than `limit`.
fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{}: file too large", path.display()));
    }
    Ok(bytes)
}

/// An uncommitted SQLite write-ahead log or rollback journal: the main file can be behind.
fn has_pending_writes(db: &Path) -> bool {
    ["-wal", "-journal"].iter().any(|suffix| {
        let mut name = db.as_os_str().to_owned();
        name.push(suffix);
        std::fs::metadata(PathBuf::from(name)).is_ok_and(|m| m.len() > 0)
    })
}

impl Snapshot {
    fn read(root: &Path) -> Result<Self> {
        Self::read_in(root, shared_materials().as_deref())
    }

    /// `shared`: the machine-wide material folder, [`shared_materials`].
    fn read_in(root: &Path, shared: Option<&Path>) -> Result<Self> {
        if !root.is_dir() {
            return Err(format!("CLIP STUDIO user data folder not found: {}", root.display()));
        }
        let mut notices = vec![LICENSE_NOTICE.to_string()];
        let mut stale = false;
        let catalog_path = root.join(CATALOG);
        if !catalog_path.is_file() {
            return Err(format!("no CLIP STUDIO material catalog in {}; start CLIP STUDIO once and download a brush", root.display()));
        }
        stale |= has_pending_writes(&catalog_path);
        let bytes = read_limited(&catalog_path, DB_LIMIT)?;
        let db = Database::new(&bytes).map_err(|e| format!("CLIP STUDIO material catalog: {e}"))?;
        let modifiers = db.table("MaterialModifier").map_err(|e| format!("CLIP STUDIO material catalog: {e}"))?;
        let meta = db.table("CatalogMetaData").map_err(|e| format!("CLIP STUDIO material catalog: {e}"))?;
        // Tags are optional: a catalog without (or with unreadable) tag tables lists untagged.
        let tags = match (db.table("Tag"), db.table("TableTagElementMap")) {
            (Ok(tags), Ok(map)) => Tags::new(&tags, &map, MAX_TAGS, MAX_TAG_CHARS),
            _ => Tags::default(),
        };
        // The Material palette's folders use the same layout; optional too.
        let folder_tags = match (db.table("FolderTag"), db.table("TableFolderTagElementMap")) {
            (Ok(tags), Ok(map)) => Tags::new(&tags, &map, MAX_FOLDERS, MAX_FOLDER_CHARS),
            _ => Tags::default(),
        };
        drop(bytes);
        let entries = catalog_entries(&modifiers, &meta, &tags, &folder_tags, &TOOL_KINDS);
        let layer_entries = catalog_entries(&modifiers, &meta, &tags, &folder_tags, &LAYER_KINDS);
        let action_entries = catalog_entries(&modifiers, &meta, &tags, &folder_tags, &ACTION_KINDS);
        let gradient_entries = catalog_entries(&modifiers, &meta, &tags, &folder_tags, &GRADIENT_KINDS);
        let color_set_entries = catalog_entries(&modifiers, &meta, &tags, &folder_tags, &COLOR_SET_KINDS);
        let pose_entries = catalog_entries(&modifiers, &meta, &tags, &folder_tags, &POSE_KINDS);

        let mut caches = Vec::new();
        match paint_folder(root) {
            Some(paint) => {
                for (source, rel, node_table, variant_table) in [
                    (CacheSource::DownloadCache, DOWNLOAD_CACHE, "ToolVariantNode", "ToolVariant"),
                    (CacheSource::ToolLibrary, TOOL_LIBRARY, "Node", "Variant"),
                ] {
                    let path = paint.join(rel);
                    if !path.is_file() {
                        continue;
                    }
                    stale |= has_pending_writes(&path);
                    let read = || -> Result<(Vec<Row>, Vec<Row>)> {
                        let bytes = read_limited(&path, DB_LIMIT)?;
                        let db = Database::new(&bytes)?;
                        Ok((db.table(node_table)?, db.table(variant_table)?))
                    };
                    match read() {
                        Ok((nodes, variants)) => caches.push((source, nodes, variants)),
                        Err(e) => notices.push(format!("CLIP STUDIO PAINT sub-tool cache {rel} could not be read ({e})")),
                    }
                }
            }
            None => notices.push("No CLIP STUDIO PAINT sub-tool cache was found; only self-contained downloaded tool files can be imported".into()),
        }
        if stale {
            notices.push("CLIP STUDIO appears to be running or has unsaved database changes; the newest downloads may be missing until it is closed".into());
        }
        let folders = Folders::new(root, shared);
        Ok(Self { folders, entries, layer_entries, action_entries, gradient_entries, color_set_entries, pose_entries, caches, notices })
    }

    fn tool(&self, source: CacheSource, uuid: &str) -> Option<(&Row, &Row)> {
        let (_, nodes, variants) = self.caches.iter().find(|(s, _, _)| *s == source)?;
        nodes.iter().filter(|n| text(n, "NodeMaterialUuid") == uuid).find_map(|n| active_variant(n, variants).ok().map(|v| (n, v)))
    }

    fn status(&self, e: &Entry) -> Status {
        if !e.local {
            return Status::UnsupportedLocation;
        }
        if e.pending {
            return Status::Downloading;
        }
        // The download cache comes first: the current library can hold edited settings.
        [CacheSource::DownloadCache, CacheSource::ToolLibrary]
            .into_iter()
            .find(|s| self.tool(*s, &e.uuid).is_some())
            .or_else(|| self.raw_tool(e).map(|_| CacheSource::MaterialFile))
            .map_or(Status::NoCache, Status::Ready)
    }

    fn layer_status(&self, e: &Entry) -> Status {
        if !e.local {
            return Status::UnsupportedLocation;
        }
        if e.pending {
            return Status::Downloading;
        }
        self.layer_file(e).map_or(e.absent(), |_| Status::Ready(CacheSource::MaterialFile))
    }

    fn action_status(&self, e: &Entry) -> Status {
        if !e.local {
            return Status::UnsupportedLocation;
        }
        if e.pending {
            return Status::Downloading;
        }
        self.action_file(e).map_or(e.absent(), |_| Status::Ready(CacheSource::MaterialFile))
    }

    fn gradient_status(&self, e: &Entry) -> Status {
        if !e.local {
            return Status::UnsupportedLocation;
        }
        if e.pending {
            return Status::Downloading;
        }
        self.gradient_file(e).map_or(e.absent(), |_| Status::Ready(CacheSource::MaterialFile))
    }

    fn pose_status(&self, e: &Entry) -> Status {
        if !e.local {
            return Status::UnsupportedLocation;
        }
        if e.pending {
            return Status::Downloading;
        }
        self.pose_file(e).map_or(e.absent(), |_| Status::Ready(CacheSource::MaterialFile))
    }

    fn pose_file(&self, e: &Entry) -> Option<PathBuf> {
        self.data_file(e, "pose")
    }

    fn color_set_status(&self, e: &Entry) -> Status {
        if !e.local {
            return Status::UnsupportedLocation;
        }
        if e.pending {
            return Status::Downloading;
        }
        self.color_set_file(e).map_or(e.absent(), |_| Status::Ready(CacheSource::MaterialFile))
    }

    fn color_set_file(&self, e: &Entry) -> Option<PathBuf> {
        self.data_file(e, "colorset")
    }

    fn gradient_file(&self, e: &Entry) -> Option<PathBuf> {
        self.data_file(e, if e.kind == "gradation_set" { "colorset" } else { "tool" })
    }

    fn action_file(&self, e: &Entry) -> Option<PathBuf> {
        self.data_file(e, "laf")
    }

    fn layer_file(&self, e: &Entry) -> Option<PathBuf> {
        self.data_file(e, "layer")
    }

    fn raw_tool(&self, e: &Entry) -> Option<PathBuf> {
        self.data_file(e, "tool")
    }

    /// The material's content below `data/`, under either of [`DATA_NAMES`].
    fn data_file(&self, e: &Entry, extension: &str) -> Option<PathBuf> {
        self.folders.content(e, extension)
    }

    /// `MaterialFile`-shaped rows for every tip and texture the variant references. Missing
    /// textures and dual brush tips are left out (the parser goes on without them, with a
    /// warning); a missing tip of the brush itself fails.
    fn materials(&self, variant: &Row) -> Result<Vec<Row>> {
        let mut rows: Vec<Row> = Vec::new();
        let mut keys = vec![("BrushPatternImageArray", int(variant, "BrushUsePatternImage") != 0), ("TextureImage", false)];
        if int(variant, "UseDualBrush") != 0 && int(variant, "DualUsePatternImage") != 0 {
            keys.push(("DualPatternImageArray", false));
        }
        for (key, required) in keys {
            let Some(refs) = variant.get(key).and_then(Value::blob) else { continue };
            // Unreadable reference blobs are reported by the parser itself.
            let Ok(paths) = reference_paths(refs, "materials") else { continue };
            for path in paths {
                if rows.iter().any(|r| text(r, "OriginalPath") == path) {
                    continue;
                }
                match material_file(&self.folders, &path) {
                    Ok(data) => rows.push(Row::from([("OriginalPath".into(), Value::Text(path)), ("FileData".into(), Value::Blob(data))])),
                    Err(e) if required => {
                        return Err(format!(
                            "a brush tip material is not available locally ({e}); open the brush once in CLIP STUDIO PAINT so it finishes downloading"
                        ));
                    }
                    Err(_) => {}
                }
            }
        }
        Ok(rows)
    }
}

/// The content file extension of a listed material kind.
fn content_extension(kind: &str) -> Option<&'static str> {
    match kind {
        "brush" | "other_tool" | "gradation" => Some("tool"),
        "gradation_set" | "color_set" => Some("colorset"),
        "image" => Some("layer"),
        "auto_action" => Some("laf"),
        "pose" => Some("pose"),
        _ => None,
    }
}

/// User tags by material modifier id (`TableTagElementMap.ElementId` is `MaterialModifier._PW_ID`).
#[derive(Default)]
struct Tags(std::collections::HashMap<i64, Vec<String>>);

impl Tags {
    /// `max` titles of at most `chars` characters per element.
    fn new(tags: &[Row], map: &[Row], max: usize, chars: usize) -> Self {
        let titles: std::collections::HashMap<i64, &str> =
            tags.iter().map(|t| (int(t, "_PW_ID"), text(t, "Title").trim())).filter(|(_, title)| !title.is_empty()).collect();
        let mut ordered: Vec<&Row> = map.iter().collect();
        ordered.sort_by_key(|m| int(m, "_PW_ID"));
        let mut out: std::collections::HashMap<i64, Vec<String>> = std::collections::HashMap::new();
        for m in ordered {
            let Some(title) = titles.get(&int(m, "TagId")) else { continue };
            let list = out.entry(int(m, "ElementId")).or_default();
            let title: String = title.chars().take(chars).collect();
            if list.len() < max && !list.contains(&title) {
                list.push(title);
            }
        }
        Self(out)
    }
    fn of(&self, id: i64) -> Vec<String> {
        self.0.get(&id).cloned().unwrap_or_default()
    }
}

/// Downloaded materials, the user's own and those installed with PAINT, joined to their
/// collection names, in catalog order.
fn catalog_entries(modifiers: &[Row], meta: &[Row], tags: &Tags, folders: &Tags, kinds: &[&str]) -> Vec<Entry> {
    // Indexed, first row winning: PAINT installs over a thousand materials.
    let mut meta_by_id = std::collections::HashMap::new();
    for m in meta {
        meta_by_id.entry(int(m, "ModifierID")).or_insert(m);
    }
    let mut collections = std::collections::HashMap::new();
    for m in modifiers.iter().filter(|m| text(m, "MaterialUuid").is_empty()) {
        let id = int(m, "_PW_ID");
        if meta_by_id.get(&id).is_some_and(|d| text(d, "MaterialKind") == "catalog") {
            collections.entry(text(m, "Path")).or_insert_with(|| (text(m, "MaterialName").to_string(), tags.of(id)));
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut ordered: Vec<&Row> = modifiers.iter().collect();
    ordered.sort_by_key(|m| int(m, "_PW_ID"));
    let mut out: Vec<Entry> = Vec::new();
    for m in ordered {
        let Some(d) = meta_by_id.get(&int(m, "_PW_ID")) else { continue };
        let uuid = text(m, "MaterialUuid");
        let kind = text(d, "MaterialKind");
        let path = text(m, "Path");
        let local = int(m, "PathType") == 0 && path.starts_with(".:");
        let installed = is_installed(path);
        if !kinds.contains(&kind) || (int(d, "Downloaded") == 0 && !local) || uuid.is_empty() || !seen.insert(uuid) {
            continue;
        }
        let (catalog, catalog_tags) = collections.get(path).cloned().unwrap_or_default();
        out.push(Entry {
            uuid: uuid.to_string(),
            catalog_id: text(m, "CatalogUuid").to_string(),
            name: text(m, "MaterialName").to_string(),
            kind: kind.to_string(),
            catalog,
            catalog_tags,
            tags: tags.of(int(m, "_PW_ID")),
            folders: folders.of(int(m, "_PW_ID")),
            favorite: int(d, "Favorite") != 0,
            path: path.to_string(),
            local,
            installed,
            pending: int(d, "DownloadNotYet") != 0 || int(d, "NewDownloading") != 0,
        });
    }
    out
}

/// The newest `CLIPStudioPaintVer*` folder that holds sub-tool data.
fn paint_folder(root: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .take(4096)
        .filter(|e| e.file_name().to_string_lossy().starts_with("CLIPStudioPaintVer"))
        .map(|e| e.path())
        .filter(|p| p.join("Tool").is_dir())
        .collect();
    found.sort();
    found.pop()
}

/// Resolve a material reference (`.:a:b:…:data:material_0.layer`) inside the canonical
/// material root, rejecting traversal and links that leave it.
fn resolve(root: &Path, reference: &str) -> Result<PathBuf> {
    let invalid = || format!("invalid material reference {reference:?}");
    let mut parts = reference.split(':');
    if parts.next() != Some(".") {
        return Err(invalid());
    }
    let mut path = root.to_path_buf();
    let mut count = 0;
    for part in parts {
        count += 1;
        if count > MAX_SEGMENTS || part.is_empty() || part == "." || part == ".." || part.contains(['/', '\\', '\0']) {
            return Err(invalid());
        }
        path.push(part);
    }
    if count < 2 {
        return Err(invalid());
    }
    let canonical = std::fs::canonicalize(&path).map_err(|e| format!("{reference}: {e}"))?;
    if !canonical.starts_with(root) || !canonical.is_file() {
        return Err(invalid());
    }
    Ok(canonical)
}

/// The SUT `MaterialFile` payload for one local material: a ustar package of the original
/// layer file and, when present, its thumbnail (the parser's explicit fallback).
fn material_file(folders: &Folders, reference: &str) -> Result<Vec<u8>> {
    let (root, layer_path) = folders.find(reference)?;
    let layer = read_limited(&layer_path, MATERIAL_LIMIT)?;
    let file_name = layer_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| n.ends_with(".layer") && n.len() <= 80)
        .unwrap_or_else(|| "material_0.layer".into());
    let mut entries = vec![(format!("data/{file_name}"), layer)];
    if let Some(folder) = layer_path.parent().and_then(Path::parent) {
        let thumb = folder.join("thumbnail").join("thumbnail.png");
        if let Ok(canonical) = std::fs::canonicalize(&thumb)
            && canonical.starts_with(root)
            && let Ok(bytes) = read_limited(&canonical, 16 << 20)
        {
            entries.push(("thumbnail/thumbnail.png".into(), bytes));
        }
    }
    Ok(ustar(&entries))
}

/// A minimal POSIX ustar archive (regular files, short names).
fn ustar(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data) in entries {
        let mut h = [0u8; 512];
        let put = |h: &mut [u8; 512], at: usize, s: &[u8]| {
            for (dst, src) in h.iter_mut().skip(at).zip(s) {
                *dst = *src;
            }
        };
        put(&mut h, 0, name.as_bytes().get(..99).unwrap_or(name.as_bytes()));
        put(&mut h, 100, b"0000644\0");
        put(&mut h, 108, b"0000000\0");
        put(&mut h, 116, b"0000000\0");
        put(&mut h, 124, format!("{:011o}\0", data.len()).as_bytes());
        put(&mut h, 136, b"00000000000\0");
        put(&mut h, 148, b"        ");
        h[156] = b'0';
        put(&mut h, 257, b"ustar\0");
        put(&mut h, 263, b"00");
        let sum: u32 = h.iter().map(|b| u32::from(*b)).sum();
        put(&mut h, 148, format!("{sum:06o}\0 ").as_bytes());
        out.extend_from_slice(&h);
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
