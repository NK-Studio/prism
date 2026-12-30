//! Brushes downloaded into an installed CLIP STUDIO PAINT, imported without a SUT export.
//! Read-only: see `prism_io::sut::library` for what is read and what is never touched.
use crate::{EngineError, Result, Session, commands::CommandSpec};
use prism_io::sut::library::{self, Status};
use serde_json::{Value, json};
use std::path::PathBuf;

const LIST: &str = "brush.cspLibrary.list";
const IMPORT: &str = "brush.cspLibrary.import";
const DOWNLOAD_STATUS: &str = "brush.cspLibrary.downloadStatus";
/// Materials looked up by one `downloadStatus`.
pub const MAX_DOWNLOAD_STATUS: usize = 256;
/// Brushes imported by one command: more than a whole library holds, so checking every brush in
/// the panel works. Only listed brushes are read, each once.
const MAX_IMPORT: usize = 4096;

fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

/// `root` when given, else the platform's default CLIP STUDIO user data folder.
pub(crate) fn root(cmd: &str, p: &Value) -> Result<PathBuf> {
    match p.get("root") {
        Some(v) => v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from).ok_or_else(|| bad(cmd, "`root` must be a non-empty folder path")),
        None => library::default_root()
            .ok_or_else(|| EngineError::Other("CLIP STUDIO user data folder not found; is CLIP STUDIO installed? Pass `root` to choose the folder".into())),
    }
}

fn list(_s: &mut Session, p: &Value) -> Result<Value> {
    let root = root(LIST, p)?;
    let lib = library::list(&root).map_err(EngineError::Other)?;
    let brushes: Vec<Value> = lib
        .brushes
        .iter()
        .map(|b| {
            let source = match b.status {
                Status::Ready(source) => Value::from(source.id()),
                _ => Value::Null,
            };
            let thumbnail = b.thumbnail.as_ref().map(|p| p.display().to_string());
            json!({ "uuid": b.uuid, "name": b.name, "kind": b.kind, "catalog": b.catalog, "status": b.status.id(), "source": source, "guidance": b.status.guidance(), "thumbnail": thumbnail, "tags": b.tags, "folders": b.folders, "favorite": b.favorite })
        })
        .collect();
    let ready = lib.brushes.iter().filter(|b| matches!(b.status, Status::Ready(_))).count();
    // Layer materials (images, special rulers) go into a document with layer.cspMaterial.import.
    let layers: Vec<Value> = lib
        .layers
        .iter()
        .map(|l| {
            let thumbnail = l.thumbnail.as_ref().map(|p| p.display().to_string());
            json!({ "uuid": l.uuid, "name": l.name, "kind": "image", "catalog": l.catalog, "status": l.status.id(), "guidance": l.status.guidance(), "thumbnail": thumbnail, "tags": l.tags, "folders": l.folders, "favorite": l.favorite, "ruler": l.info.ruler(), "tiling": l.info.tiling })
        })
        .collect();
    // Auto-action sets import into the Actions panel with actions.importLaf.
    let actions: Vec<Value> = lib
        .actions
        .iter()
        .map(|a| {
            let thumbnail = a.thumbnail.as_ref().map(|p| p.display().to_string());
            json!({ "uuid": a.uuid, "name": a.name, "kind": "auto_action", "catalog": a.catalog, "status": a.status.id(), "guidance": a.status.guidance(), "thumbnail": thumbnail, "tags": a.tags, "folders": a.folders, "favorite": a.favorite })
        })
        .collect();
    // Gradients and gradient sets import into the Gradients panel with gradient.presets.importCsp.
    let gradients: Vec<Value> = lib
        .gradients
        .iter()
        .map(|g| {
            let thumbnail = g.thumbnail.as_ref().map(|p| p.display().to_string());
            json!({ "uuid": g.uuid, "name": g.name, "kind": g.kind, "catalog": g.catalog, "status": g.status.id(), "guidance": g.status.guidance(), "thumbnail": thumbnail, "tags": g.tags, "folders": g.folders, "favorite": g.favorite })
        })
        .collect();
    // Colour sets import into the Swatches panel with swatches.importCsp.
    let color_sets: Vec<Value> = lib
        .color_sets
        .iter()
        .map(|c| {
            let thumbnail = c.thumbnail.as_ref().map(|p| p.display().to_string());
            json!({ "uuid": c.uuid, "name": c.name, "kind": "color_set", "catalog": c.catalog, "status": c.status.id(), "guidance": c.status.guidance(), "thumbnail": thumbnail, "tags": c.tags, "folders": c.folders, "favorite": c.favorite })
        })
        .collect();
    // Poses become figures of a 3D figure layer with layer.figure.new / layer.figure.addPose.
    let poses: Vec<Value> = lib
        .poses
        .iter()
        .map(|c| {
            let thumbnail = c.thumbnail.as_ref().map(|p| p.display().to_string());
            let hand = c.hand.map(|left| if left { "left" } else { "right" });
            json!({ "uuid": c.uuid, "name": c.name, "kind": "pose", "hand": hand, "catalog": c.catalog, "status": c.status.id(), "guidance": c.status.guidance(), "thumbnail": thumbnail, "tags": c.tags, "folders": c.folders, "favorite": c.favorite })
        })
        .collect();
    let catalogs: Vec<Value> =
        lib.catalogs.iter().map(|c| json!({ "name": c.name, "thumbnail": c.thumbnail.as_ref().map(|p| p.display().to_string()), "tags": c.tags })).collect();
    Ok(
        json!({ "root": lib.root.display().to_string(), "brushes": brushes, "layers": layers, "actions": actions, "gradients": gradients, "colorSets": color_sets, "poses": poses, "catalogs": catalogs, "count": brushes.len(), "ready": ready, "notices": lib.notices }),
    )
}

/// The `uuids` param: 1 to `max` material ids.
fn uuids(cmd: &str, p: &Value, max: usize) -> Result<Vec<String>> {
    p.get("uuids")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty() && a.len() <= max)
        .ok_or_else(|| bad(cmd, format!("`uuids` must be an array of 1 to {max} material ids from {LIST}")))?
        .iter()
        .map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 128).map(str::to_string))
        .collect::<Option<_>>()
        .ok_or_else(|| bad(cmd, "every `uuids` entry must be a non-empty material id string"))
}

fn download_status(_s: &mut Session, p: &Value) -> Result<Value> {
    let uuids = uuids(DOWNLOAD_STATUS, p, MAX_DOWNLOAD_STATUS)?;
    let states = library::download_states(&root(DOWNLOAD_STATUS, p)?, &uuids).map_err(EngineError::Other)?;
    let materials: Vec<Value> = uuids
        .iter()
        .zip(states)
        .map(|(uuid, library::Download { state, catalog_id })| {
            let bytes = match state {
                library::DownloadState::Present { bytes } => Value::from(bytes),
                _ => Value::Null,
            };
            json!({ "uuid": uuid, "state": state.id(), "bytes": bytes, "catalogId": catalog_id })
        })
        .collect();
    Ok(json!({ "materials": materials }))
}

fn import(s: &mut Session, p: &Value) -> Result<Value> {
    let mut uuids = uuids(IMPORT, p, MAX_IMPORT)?;
    let mut seen = std::collections::HashSet::new();
    uuids.retain(|id| seen.insert(id.clone()));
    for k in ["replace", "select"] {
        if p.get(k).is_some_and(|v| !v.is_boolean()) {
            return Err(bad(IMPORT, format!("`{k}` must be a boolean")));
        }
    }
    let group = match p.get("group") {
        Some(v) => Some(
            v.as_str()
                .map(str::trim)
                .filter(|g| !g.is_empty() && g.chars().count() <= 255)
                .ok_or_else(|| bad(IMPORT, "`group` must be a non-empty string of at most 255 characters"))?
                .to_string(),
        ),
        None => None,
    };
    let root = root(IMPORT, p)?;
    let apply = p.clone();
    crate::jobs::run(
        s,
        "Import CLIP STUDIO Brushes",
        false,
        move |ctx| {
            let mut done: Vec<(String, prism_io::abr_map::AbrImport)> = Vec::new();
            let mut failed = Vec::new();
            let n = uuids.len() as f32;
            for (i, uuid) in uuids.iter().enumerate() {
                ctx.check()?;
                let result =
                    ctx.stage(i as f32 / n, (i + 1) as f32 / n, "Reading CLIP STUDIO brush", |ctl| library::import(&root, uuid, group.as_deref(), ctl));
                match result {
                    Ok(imported) => done.push(imported),
                    Err(_) if ctx.cancelled() => return Err(EngineError::Cancelled),
                    Err(error) => failed.push(json!({ "uuid": uuid, "error": error })),
                }
            }
            if done.is_empty() {
                let reasons: Vec<&str> = failed.iter().filter_map(|f| f["error"].as_str()).collect();
                return Err(EngineError::Other(format!("no CLIP STUDIO brush was imported: {}", reasons.join("; "))));
            }
            Ok((done, failed))
        },
        move |s, (done, failed)| {
            let replace = apply.get("replace").and_then(Value::as_bool).unwrap_or(true);
            let mut select = apply.get("select").and_then(Value::as_bool).unwrap_or(false);
            let (mut imported, mut warnings, mut notes, mut groups) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let mut brushes = 0u64;
            for (group, imp) in done {
                // Re-importing a brush replaces that brush, not the rest of its collection.
                if replace {
                    s.tools.presets.retain(|x| x.builtin || x.group != group || !imp.presets.iter().any(|n| n.name == x.name));
                }
                let names: Vec<String> = imp.presets.iter().map(|x| x.name.clone()).collect();
                warnings.extend(imp.warnings.iter().map(|w| format!("{}: {w}", names.join(", "))));
                notes.extend(imp.notes.iter().map(|w| format!("{}: {w}", names.join(", "))));
                let r = crate::preset_import_cmds::add_abr_presets(s, &json!({ "replace": false, "select": select }), group.clone(), imp)?;
                select = false;
                imported.extend(r["imported"].as_array().cloned().unwrap_or_default());
                brushes += r["brushes"].as_u64().unwrap_or(0);
                if !groups.contains(&group) {
                    groups.push(group);
                }
            }
            Ok(
                json!({ "format": "csp-library", "imported": imported, "count": imported.len(), "brushes": brushes, "groups": groups, "warnings": warnings, "notes": notes, "failed": failed }),
            )
        },
    )
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: LIST,
            label: "List CLIP STUDIO Downloaded Brushes",
            menu: &[],
            shortcut: None,
            params: r#"{"root":"CLIP STUDIO user data folder"?=platform default} → {root, brushes:[{uuid,name,kind,catalog,status,source,guidance,thumbnail:path?,tags:[user tag],folders:[CLIP STUDIO folder path "root:sub:…"],favorite}], layers:[{uuid,name,kind:"image",catalog,status,guidance,thumbnail:path?,tags,folders,favorite,ruler:bool,tiling:bool}] (add with layer.cspMaterial.import), actions:[{uuid,name,kind:"auto_action",catalog,status,guidance,thumbnail:path?,tags,folders,favorite}] (import with actions.importLaf {"uuid"}), gradients:[{uuid,name,kind:"gradation|gradation_set",catalog,status,guidance,thumbnail:path?,tags,folders,favorite}] (import with gradient.presets.importCsp {"uuid"}), colorSets:[{uuid,name,kind:"color_set",catalog,status,guidance,thumbnail:path?,tags,folders,favorite}] (import with swatches.importCsp {"uuid"}), poses:[{uuid,name,kind:"pose",hand:"left"|"right"|null (a hand pose),catalog,status,guidance,thumbnail:path?,tags,folders,favorite}] (add with layer.figure.new {"uuids"} or layer.figure.addPose {"uuid"}; hand poses with layer.figure.applyHandPose {"uuid"}), catalogs:[{name,thumbnail:path?,tags:[user tag]}], count, ready, notices}"#,
            enabled: |_| Ok(()),
            run: list,
            journal: false,
        },
        CommandSpec {
            id: IMPORT,
            label: "Import from CLIP STUDIO…",
            menu: &[],
            shortcut: None,
            params: r#"{"uuids":[1 to 4096 brush ids from brush.cspLibrary.list],"root":string?,"group":string?=collection name,"replace":bool=true (replace a same-named brush in its group),"select":bool=false}"#,
            enabled: |_| Ok(()),
            run: import,
            journal: true,
        },
        CommandSpec {
            id: DOWNLOAD_STATUS,
            label: "CLIP STUDIO Material Download Status",
            menu: &[],
            shortcut: None,
            params: r#"{"uuids":[1 to 256 material ids from brush.cspLibrary.list, any kind],"root":string?} → {materials:[{uuid,state:"absent"|"partial"|"present"|"unknown",bytes:number?,catalogId:string?}]} (read-only and cheap to poll; CLIP STUDIO does the downloading; "present" is complete once bytes stops changing)"#,
            enabled: |_| Ok(()),
            run: download_status,
            journal: false,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_params_fail_without_changing_the_library() {
        let mut s = Session::new();
        let presets = s.tools.presets.clone();
        let brush = s.tools.brush.clone();
        let many: Vec<String> = (0..=MAX_IMPORT).map(|i| format!("id-{i}")).collect();
        for p in [
            json!({}),
            json!({"uuids": []}),
            json!({"uuids": "id"}),
            json!({"uuids": [1]}),
            json!({"uuids": [""]}),
            json!({"uuids": many}),
            json!({"uuids": ["id"], "select": 2}),
            json!({"uuids": ["id"], "group": ""}),
            json!({"uuids": ["id"], "root": ""}),
            json!({"uuids": ["id"], "root": "/nonexistent/prism-csp-root"}),
        ] {
            assert!(s.execute(IMPORT, p.clone()).is_err(), "{p}");
            assert_eq!(s.tools.presets, presets);
            assert_eq!(s.tools.brush, brush);
        }
        for p in [json!({"root": 3}), json!({"root": ""}), json!({"root": "/nonexistent/prism-csp-root"})] {
            assert!(s.execute(LIST, p).is_err());
        }
    }

    /// Checking every brush of a library (156 here) was refused: the limit was 64.
    #[test]
    fn a_whole_library_is_looked_up_in_one_import_and_each_brush_once() {
        let mut s = Session::new();
        let mut ids: Vec<String> = (0..300).map(|i| format!("id-{i}")).collect();
        ids.extend_from_within(..);
        let error = s.execute(IMPORT, json!({"uuids": ids, "root": "/nonexistent/prism-csp-root"})).unwrap_err().to_string();
        assert!(error.contains("no CLIP STUDIO brush was imported"), "{error}");
        assert_eq!(error.matches("folder not found").count(), 300, "a repeated id is read once");
    }

    #[test]
    fn download_status_refuses_bad_params() {
        let mut s = Session::new();
        let many: Vec<String> = (0..=MAX_DOWNLOAD_STATUS).map(|i| format!("id-{i}")).collect();
        for p in [
            json!({}),
            json!({"uuids": []}),
            json!({"uuids": [1]}),
            json!({"uuids": many}),
            json!({"uuids": ["id"], "root": 3}),
            json!({"uuids": ["id"], "root": "/nonexistent/prism-csp-root"}),
        ] {
            assert!(s.execute(DOWNLOAD_STATUS, p.clone()).is_err(), "{p}");
        }
    }

    #[test]
    #[ignore = "reads the local CLIP STUDIO user data folder (PRISM_TEST_CSP_ROOT or the default)"]
    fn local_download_status_agrees_with_the_listing() {
        let mut s = Session::new();
        let mut p = json!({});
        if let Some(root) = std::env::var_os("PRISM_TEST_CSP_ROOT") {
            p["root"] = json!(root.to_string_lossy());
        }
        let listed = s.execute(LIST, p.clone()).unwrap();
        let mut seen = std::collections::BTreeMap::new();
        for key in ["layers", "poses"] {
            for chunk in listed[key].as_array().unwrap().chunks(MAX_DOWNLOAD_STATUS) {
                p["uuids"] = chunk.iter().map(|m| m["uuid"].clone()).collect();
                let start = std::time::Instant::now();
                let r = s.execute(DOWNLOAD_STATUS, p.clone()).unwrap();
                eprintln!("{} {key} in {:?}", chunk.len(), start.elapsed());
                for (m, d) in chunk.iter().zip(r["materials"].as_array().unwrap()) {
                    *seen.entry((key, m["status"].to_string(), d["state"].to_string())).or_insert(0) += 1;
                    assert_eq!(m["status"] == "ready", d["state"] == "present", "{m} {d}");
                    // Downloads from ASSETS have none; what can be asked for needs one.
                    assert!(d["catalogId"].as_str().map_or(m["status"] != "inCloud", |id| m["uuid"] != id), "{m} {d}");
                }
            }
        }
        eprintln!("{seen:?}");
    }

    /// Local, user-owned CLIP STUDIO data; never bundled or committed.
    #[test]
    #[ignore = "reads the local CLIP STUDIO user data folder (PRISM_TEST_CSP_ROOT or the default)"]
    fn local_library_imports_ready_brushes_into_the_library() {
        let mut s = Session::new();
        let mut p = json!({});
        if let Some(root) = std::env::var_os("PRISM_TEST_CSP_ROOT") {
            p["root"] = json!(root.to_string_lossy());
        }
        let listed = s.execute(LIST, p.clone()).unwrap();
        let ready: Vec<Value> = listed["brushes"].as_array().unwrap().iter().filter(|b| b["status"] == "ready").map(|b| b["uuid"].clone()).collect();
        assert!(!ready.is_empty());
        p["uuids"] = json!(ready);
        p["select"] = json!(true);
        let r = s.execute(IMPORT, p.clone()).unwrap();
        assert_eq!(r["count"].as_u64(), Some(ready.len() as u64));
        let n = s.tools.presets.len();
        s.execute(IMPORT, p).unwrap();
        assert_eq!(s.tools.presets.len(), n, "re-importing replaces the same brushes");
        s.execute("file.new", json!({"width":128,"height":128,"depth":8,"background":"transparent"})).unwrap();
        s.execute("paint.stroke", json!({"points":[[20,64,0.3],[100,64,1.0]]})).unwrap();
    }
}
