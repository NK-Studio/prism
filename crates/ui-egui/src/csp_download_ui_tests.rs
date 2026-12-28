use super::*;
use egui_kittest::{Harness, kittest::Queryable};
use std::{cell::RefCell, path::PathBuf, rc::Rc};

const NOWHERE: &str = "/nonexistent/prism-csp-root";

fn material(uuid: &str, name: &str, status: &str) -> Value {
    json!({"uuid": uuid, "name": name, "kind": "image", "catalog": "", "folders": [], "status": status, "guidance": null, "thumbnail": null})
}

/// An app listing one ready and two cloud materials, and the links it opened.
fn app() -> (PrismApp, Rc<RefCell<Vec<String>>>) {
    let opened = Rc::new(RefCell::new(Vec::new()));
    let log = opened.clone();
    let services = crate::Services {
        open_url: Some(Box::new(move |u: &str| {
            log.borrow_mut().push(u.to_string());
            Ok(())
        })),
        ..Default::default()
    };
    let mut app = PrismApp::new(prism_engine::Session::new(), services);
    app.ui.csp_library.root = Some(NOWHERE.into());
    app.ui.csp_library.listing = Some(json!({"brushes": [], "catalogs": [], "notices": [], "layers": [
        material("have", "Argyle", "ready"), material("gold", "Goldfish fabric", "inCloud"), material("rose", "Gothic roses", "inCloud"),
        material("lost", "Lost", "missing"),
    ]}));
    (app, opened)
}

fn run(app: &mut PrismApp, id: &str, params: Value) -> Result<Value, String> {
    crate::menus::invoke(app, &egui::Context::default(), id, params)
}

fn waiting(app: &PrismApp) -> Vec<&str> {
    app.ui.csp_library.waiting.iter().map(|w| w.uuid.as_str()).collect()
}

fn harness(app: PrismApp) -> Harness<'static, PrismApp> {
    let mut h = Harness::builder().with_size(egui::vec2(420.0, 560.0)).build_ui_state(
        |ui, app: &mut PrismApp| {
            if ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                tick(app, ui.ctx());
                library::body(app, ui);
            }
        },
        app,
    );
    PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::Pro);
    h.run_steps(3);
    h
}

#[test]
fn checked_cloud_materials_download_and_ready_ones_stay_checked() {
    let (app, opened) = app();
    let mut h = harness(app);
    assert!(h.query_by_label("Lost").is_none(), "a missing file is not a download");
    for name in ["Argyle", "Gothic roses", "Goldfish fabric"] {
        h.get_by_label(name).click();
        h.run_steps(2);
    }
    assert!(h.query_by_label("Import 1").is_some());
    h.get_by_label("Download 2").click();
    h.run_steps(2);
    // The steps come first: CLIP STUDIO has not opened and nothing is waiting.
    let guide = h.state().ui.dialogs.last().map(|d| (d.id, d.fields.clone())).expect("the guide");
    assert!(owns(&guide.1));
    assert_eq!((guide.1["name"].as_str(), guide.1["uuids"].as_array().unwrap().len()), (Some("Gothic roses"), 2));
    assert!(opened.borrow().is_empty() && waiting(h.state()).is_empty());
    crate::dialogs::confirm(h.state_mut(), guide.0).unwrap();
    h.step();
    let copied: Vec<String> =
        h.output().platform_output.commands.iter().filter_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).collect();
    assert_eq!(copied, ["Gothic roses"], "the first one checked");
    h.run_steps(2);
    assert_eq!(*opened.borrow(), [MATERIALS_PAGE]);
    assert_eq!(waiting(h.state()), ["rose", "gold"]);
    assert_eq!(h.state().ui.csp_library.selected, ["have"]);
    assert!(h.query_by_label("Gothic roses").is_none(), "a waiting material cannot be checked");
    assert!(h.query_by_label("Import 1").is_some());
    // The panel keeps the next step in view, and goes back to CLIP STUDIO for it.
    assert!(h.query_by_label("Next in CLIP STUDIO: Gothic roses").is_some());
    h.get_by_label("Copy Name and Open CLIP STUDIO").click();
    h.run_steps(3);
    assert_eq!(opened.borrow().len(), 2);
    assert_eq!(waiting(h.state()), ["rose", "gold"]);
    h.get_by_label("Show Steps").click();
    h.run_steps(2);
    assert!(h.state().ui.dialogs.iter().any(|d| owns(&d.fields)));
    // Finishing an import keeps what is checked for download.
    h.state_mut().ui.csp_library.waiting.clear();
    h.state_mut().ui.csp_library.selected = vec!["have".into(), "gold".into()];
    library::imported(h.state_mut(), &json!({"count": 1, "brushes": 0}));
    assert_eq!(h.state().ui.csp_library.selected, ["gold"]);
}

#[test]
fn nothing_waits_when_clip_studio_does_not_open_or_nothing_fits() {
    let (mut app, _) = app();
    app.ui.csp_library.selected = vec!["gold".into()];
    app.services.open_url = Some(Box::new(|_| Err("no app".into())));
    let e = run(&mut app, DOWNLOAD, json!({})).unwrap_err();
    assert!(e.contains("no app"), "{e}");
    app.services.open_url = None;
    assert!(run(&mut app, DOWNLOAD, json!({})).is_err());
    assert!(waiting(&app).is_empty());
    assert_eq!(app.ui.csp_library.selected, ["gold"]);
    app.services.open_url = Some(Box::new(|_| Ok(())));
    for p in [json!({"uuids": []}), json!({"uuids": "gold"}), json!({"uuids": [1]}), json!({"uuids": ["have"]}), json!({"uuids": ["unknown"]})] {
        assert!(run(&mut app, DOWNLOAD, p.clone()).is_err(), "{p}");
    }
    assert!(waiting(&app).is_empty());
}

#[test]
fn waiting_can_be_cancelled_one_by_one_or_all_at_once() {
    let (mut app, _) = app();
    run(&mut app, DOWNLOAD, json!({"uuids": ["gold", "rose"]})).unwrap();
    // Asking again for one already waiting adds nothing.
    assert!(run(&mut app, DOWNLOAD, json!({"uuids": ["gold"]})).is_err());
    assert_eq!(waiting(&app), ["gold", "rose"]);
    run(&mut app, CANCEL, json!({"uuids": ["gold"]})).unwrap();
    assert_eq!(waiting(&app), ["rose"]);
    run(&mut app, CANCEL, json!({})).unwrap();
    assert!(waiting(&app).is_empty());
}

#[test]
fn waiting_ends_after_repeated_read_failures() {
    let (mut app, _) = app();
    run(&mut app, DOWNLOAD, json!({"uuids": ["gold"]})).unwrap();
    let start = Instant::now();
    for i in 0..MAX_FAILURES {
        assert_eq!(waiting(&app), ["gold"], "look {i}");
        poll(&mut app, start + POLL * i);
        // Between looks nothing is read.
        poll(&mut app, start + POLL * i + POLL / 2);
    }
    assert!(waiting(&app).is_empty());
}

/// A minimal SQLite file (one leaf page per table, from the public format spec): the catalog rows
/// of image materials that come with PAINT. No CELSYS data.
fn catalog(ids: &[&str]) -> Vec<u8> {
    const PAGE: usize = 4096;
    enum V<'a> {
        Null,
        Int(u8),
        Text(&'a str),
    }
    fn varint(n: usize) -> Vec<u8> {
        if n < 128 { vec![n as u8] } else { vec![(n >> 7) as u8 | 0x80, (n & 0x7f) as u8] }
    }
    let leaf = |page: &mut [u8], header: usize, rows: &[Vec<V>]| {
        let mut at = PAGE;
        for (i, row) in rows.iter().enumerate() {
            let (mut types, mut data) = (Vec::new(), Vec::new());
            for v in row {
                match v {
                    V::Null => types.push(0),
                    V::Int(n) => {
                        types.push(1);
                        data.push(*n);
                    }
                    V::Text(t) => {
                        types.extend(varint(13 + 2 * t.len()));
                        data.extend(t.as_bytes());
                    }
                }
            }
            let record = [varint(types.len() + 1), types, data].concat();
            let cell = [varint(record.len()), varint(i + 1), record].concat();
            at -= cell.len();
            page[at..at + cell.len()].copy_from_slice(&cell);
            page[header + 8 + i * 2..header + 10 + i * 2].copy_from_slice(&(at as u16).to_be_bytes());
        }
        page[header] = 13;
        page[header + 3..header + 5].copy_from_slice(&(rows.len() as u16).to_be_bytes());
        page[header + 5..header + 7].copy_from_slice(&(at as u16).to_be_bytes());
    };
    let modifier =
        "CREATE TABLE MaterialModifier(_PW_ID INTEGER PRIMARY KEY, MaterialName TEXT, MaterialUuid TEXT, PathType INTEGER, Path TEXT, CatalogUuid TEXT)";
    let meta = "CREATE TABLE CatalogMetaData(_PW_ID INTEGER PRIMARY KEY, ModifierID INTEGER, MaterialKind TEXT, Downloaded INTEGER)";
    let table = |name, page, sql| vec![V::Text("table"), V::Text(name), V::Text(name), V::Int(page), V::Text(sql)];
    let mut db = vec![0; 3 * PAGE];
    db[..16].copy_from_slice(b"SQLite format 3\0");
    db[16..18].copy_from_slice(&(PAGE as u16).to_be_bytes());
    db[56..60].copy_from_slice(&1u32.to_be_bytes());
    leaf(&mut db[..PAGE], 100, &[table("MaterialModifier", 2, modifier), table("CatalogMetaData", 3, meta)]);
    // As in the real catalog, the folder is named after `CatalogUuid`, never after `MaterialUuid`.
    let folders: Vec<String> = ids.iter().map(|id| folder_of(id)).collect();
    let paths: Vec<String> = folders.iter().map(|f| format!(".:Install2:Paint905:{f}")).collect();
    let rows: Vec<_> =
        (0..ids.len()).map(|i| vec![V::Null, V::Text("Goldfish fabric"), V::Text(ids[i]), V::Int(0), V::Text(&paths[i]), V::Text(&folders[i])]).collect();
    leaf(&mut db[PAGE..2 * PAGE], 0, &rows);
    let rows: Vec<_> = (1..=ids.len()).map(|i| vec![V::Null, V::Int(i as u8), V::Text("image"), V::Int(0)]).collect();
    leaf(&mut db[2 * PAGE..], 0, &rows);
    db
}

/// The `CatalogUuid` of the material `id`: its folder, and what CLIP STUDIO is asked for.
fn folder_of(id: &str) -> String {
    format!("f-{id}")
}

struct Folder(PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A CLIP STUDIO folder with one image material that comes with PAINT, not downloaded.
fn clip_studio(name: &str) -> (Folder, PathBuf) {
    let folder = clip_studio_with(name, &["gold"]);
    let material = folder.0.join(PAINT).join(folder_of("gold"));
    (folder, material)
}

const PAINT: &str = "CLIPStudioCommon/Material/Install2/Paint905";

fn clip_studio_with(name: &str, ids: &[&str]) -> Folder {
    let root = std::env::temp_dir().join(format!("prism-csp-download-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let common = root.join("CLIPStudioCommon");
    std::fs::create_dir_all(common.join("MaterialDB")).unwrap();
    std::fs::write(common.join("MaterialDB/CatalogMaterial.cmdb"), catalog(ids)).unwrap();
    for id in ids {
        let material = root.join(PAINT).join(folder_of(id));
        std::fs::create_dir_all(&material).unwrap();
        std::fs::write(material.join("cloud_husk.dat"), b"").unwrap();
    }
    Folder(root)
}

#[test]
fn an_arrived_material_is_checked_but_not_imported() {
    let (folder, material) = clip_studio("arrive");
    let (mut app, _) = app();
    app.session.execute("file.new", json!({"width": 16, "height": 16})).unwrap();
    let layers = |app: &PrismApp| app.session.active().unwrap().doc.layers.len();
    let before = layers(&app);
    app.ui.csp_library.root = Some(folder.0.to_string_lossy().into_owned());
    library::refresh(&mut app);
    run(&mut app, DOWNLOAD, json!({"uuids": ["gold"]})).unwrap();
    let start = Instant::now();
    let look = |app: &mut PrismApp, i: u32| poll(app, start + POLL * i);
    look(&mut app, 0);
    // A refresh while waiting keeps waiting.
    library::refresh(&mut app);
    // Growing beside the marker, then growing without it.
    std::fs::create_dir_all(material.join("data")).unwrap();
    std::fs::write(material.join("data/material.layer"), b"123").unwrap();
    look(&mut app, 1);
    look(&mut app, 2);
    std::fs::remove_file(material.join("cloud_husk.dat")).unwrap();
    look(&mut app, 3);
    std::fs::write(material.join("data/material.layer"), b"123456").unwrap();
    look(&mut app, 4);
    assert_eq!(waiting(&app), ["gold"]);
    look(&mut app, 5);
    assert!(waiting(&app).is_empty());
    assert_eq!(app.ui.csp_library.selected, ["gold"]);
    assert!(app.ui.toast.is_some());
    assert_eq!(layers(&app), before, "importing is the user's click");
}

#[test]
fn waiting_gives_up_after_half_an_hour() {
    let (folder, _) = clip_studio("late");
    let (mut app, _) = app();
    app.ui.csp_library.root = Some(folder.0.to_string_lossy().into_owned());
    library::refresh(&mut app);
    run(&mut app, DOWNLOAD, json!({"uuids": ["gold"]})).unwrap();
    let start = Instant::now();
    poll(&mut app, start);
    poll(&mut app, start + GIVE_UP - POLL);
    assert_eq!(waiting(&app), ["gold"]);
    poll(&mut app, start + GIVE_UP);
    assert!(waiting(&app).is_empty() && app.ui.status_error);
    assert!(app.ui.csp_library.selected.is_empty());
}

#[test]
fn the_guide_can_be_cancelled_silenced_and_brought_back() {
    let (mut app, opened) = app();
    let ctx = egui::Context::default();
    request(&mut app, vec!["gold".into()]);
    request(&mut app, vec!["gold".into()]);
    assert_eq!(app.ui.dialogs.len(), 1, "one guide at a time");
    let id = app.ui.dialogs[0].id;
    app.ui.close_dialog(id);
    tick(&mut app, &ctx);
    assert!(opened.borrow().is_empty() && waiting(&app).is_empty());

    request(&mut app, vec!["gold".into()]);
    let id = app.ui.dialogs[0].id;
    app.ui.dialog_mut(id).unwrap().fields.insert(DONT_SHOW.into(), json!(true));
    crate::dialogs::confirm(&mut app, id).unwrap();
    tick(&mut app, &ctx);
    assert_eq!((opened.borrow().len(), waiting(&app)), (1, vec!["gold"]));

    // From now on straight to CLIP STUDIO, until the warnings are reset in Preferences.
    request(&mut app, vec!["rose".into()]);
    assert!(app.ui.dialogs.is_empty());
    tick(&mut app, &ctx);
    assert_eq!((opened.borrow().len(), waiting(&app)), (2, vec!["gold", "rose"]));
    assert!(crate::alert_ui::any_silenced(&app));
    crate::alert_ui::reset_silenced(&mut app);
    request(&mut app, vec!["rose".into()]);
    assert_eq!(app.ui.dialogs.len(), 1);
}

#[test]
fn the_panel_says_so_when_clip_studio_does_not_open() {
    let (mut app, _) = app();
    app.services.open_url = Some(Box::new(|_| Err("no app".into())));
    app.ui.csp_library.go = Some(vec!["gold".into()]);
    tick(&mut app, &egui::Context::default());
    assert!(waiting(&app).is_empty());
    assert!(app.ui.notices.iter().any(|n| n.error && format!("{}{}", n.title, n.lines.join(" ")).contains("no app")));
}

/// The ids of each request CLIP STUDIO got.
type Requests = Rc<RefCell<Vec<Vec<String>>>>;

fn download(folder: &std::path::Path, id: &str) {
    let material = folder.join(PAINT).join(folder_of(id));
    std::fs::create_dir_all(material.join("data")).unwrap();
    std::fs::write(material.join("data/material.layer"), b"123").unwrap();
    let _ = std::fs::remove_file(material.join("cloud_husk.dat"));
}

/// An app whose CLIP STUDIO downloads the asked materials `answers` accepts (request number, id).
fn asking_app(folder: &Folder, answers: impl Fn(usize, &str) -> bool + 'static) -> (PrismApp, Requests) {
    let (mut app, _) = app();
    let requests = Requests::default();
    let (log, root, own) = (requests.clone(), folder.0.clone(), folder.0.clone());
    app.services.csp_downloads = Some(crate::CspDownloads {
        root: Box::new(move || Some(own.clone())),
        open: Box::new(move |files| {
            let known = |f: &PathBuf| f.file_stem().unwrap().to_string_lossy().strip_prefix("f-").expect("not a `CatalogUuid`").to_string();
            let ids: Vec<String> = files.iter().map(known).collect();
            for (id, file) in ids.iter().zip(files) {
                assert_eq!(std::fs::read(file).unwrap(), prism_io::sut::download_request::command(&folder_of(id)).unwrap());
                if answers(log.borrow().len(), id) {
                    download(&root, id);
                }
            }
            log.borrow_mut().push(ids);
            Ok(())
        }),
    });
    app.ui.csp_library.root = Some(folder.0.to_string_lossy().into_owned());
    library::refresh(&mut app);
    (app, requests)
}

fn sizes(requests: &Requests) -> Vec<usize> {
    requests.borrow().iter().map(Vec::len).collect()
}

fn guides(app: &PrismApp) -> Vec<&Map<String, Value>> {
    app.ui.dialogs.iter().map(|d| &d.fields).filter(|f| owns(f)).collect()
}

#[test]
fn clip_studio_is_asked_for_one_material_and_then_for_twenty_at_a_time() {
    let ids: Vec<String> = (0..25).map(|i| format!("m{i}")).collect();
    let names: Vec<&str> = ids.iter().map(String::as_str).collect();
    let folder = clip_studio_with("batches", &names);
    let (mut app, requests) = asking_app(&folder, |_, _| true);
    request(&mut app, ids.clone());
    let (start, dir) = (Instant::now(), app.ui.csp_library.asking.as_ref().unwrap().dir.clone());
    for i in 0..8 {
        poll(&mut app, start + POLL * i);
    }
    assert_eq!(sizes(&requests), [1, 20, 4]);
    assert_eq!(requests.borrow().concat(), ids, "each once, in the order checked");
    assert!(waiting(&app).is_empty() && !is_asking(&app) && guides(&app).is_empty());
    assert_eq!(app.ui.csp_library.selected.len(), 25);
    assert!(!dir.exists(), "Prism's command files are gone");
}

#[test]
fn a_dropped_request_is_repeated() {
    let folder = clip_studio_with("dropped", &["a", "b", "c"]);
    let (mut app, requests) = asking_app(&folder, |n, id| id == "a" || n > 1);
    request(&mut app, ["a", "b", "c"].map(String::from).to_vec());
    let start = Instant::now();
    let secs = |s| start + Duration::from_secs(s);
    for s in [0, 2, 4, 40] {
        poll(&mut app, secs(s));
    }
    assert_eq!(sizes(&requests), [1, 2], "still time to answer");
    for s in [70, 72, 74, 76] {
        poll(&mut app, secs(s));
    }
    // CLIP STUDIO may have been restarted: one alone again, then the rest.
    assert_eq!(sizes(&requests), [1, 2, 1, 1]);
    assert!(waiting(&app).is_empty() && guides(&app).is_empty());
}

#[test]
fn the_guide_takes_over_when_clip_studio_does_not_answer() {
    let folder = clip_studio_with("silent", &["a", "b", "c"]);
    let (mut app, requests) = asking_app(&folder, |_, _| false);
    request(&mut app, ["a", "b", "c"].map(String::from).to_vec());
    let start = Instant::now();
    let secs = |s| start + Duration::from_secs(s);
    for s in [0, 10, 35] {
        poll(&mut app, secs(s));
    }
    assert!(sizes(&requests) == [1, 1] && guides(&app).is_empty() && is_asking(&app));
    poll(&mut app, secs(70));
    assert_eq!(guides(&app)[0]["uuids"], json!(["a", "b", "c"]));
    assert!(!is_asking(&app) && app.ui.status_error);
    poll(&mut app, secs(200));
    assert_eq!(sizes(&requests), [1, 1], "never asked again by itself");
    // The guide's OK opens CLIP STUDIO for the ones still waiting; a late arrival counts.
    let id = app.ui.dialogs[0].id;
    crate::dialogs::confirm(&mut app, id).unwrap();
    tick(&mut app, &egui::Context::default());
    assert_eq!(waiting(&app), ["a", "b", "c"]);
    download(&folder.0, "b");
    poll(&mut app, secs(300));
    poll(&mut app, secs(310));
    assert_eq!((waiting(&app), app.ui.csp_library.selected.clone()), (vec!["a", "c"], vec!["b".to_string()]));
}

#[test]
fn the_guide_takes_over_at_once_when_clip_studio_cannot_be_asked() {
    let (folder, _) = clip_studio("refused");
    let (mut app, _) = asking_app(&folder, |_, _| true);
    app.services.csp_downloads.as_mut().unwrap().open = Box::new(|_| Err("not installed".into()));
    run(&mut app, DOWNLOAD, json!({"uuids": ["gold"]})).unwrap();
    poll(&mut app, Instant::now());
    assert_eq!(guides(&app).len(), 1);
    assert!(app.ui.status.contains("not installed") && !is_asking(&app));
}

#[test]
fn only_clip_studios_own_catalog_is_asked_for() {
    let (folder, _) = clip_studio("other-root");
    let (mut app, requests) = asking_app(&folder, |_, _| true);
    app.services.csp_downloads.as_mut().unwrap().root = Box::new(|| Some("/elsewhere".into()));
    assert!(!can_ask(&app));
    request(&mut app, vec!["gold".into()]);
    assert!(guides(&app).len() == 1 && requests.borrow().is_empty());
}

#[test]
fn a_material_gone_from_the_catalog_is_never_asked_for() {
    let (folder, _) = clip_studio("gone");
    let (mut app, requests) = asking_app(&folder, |_, _| true);
    request(&mut app, vec!["gold".into()]);
    std::fs::write(folder.0.join("CLIPStudioCommon/MaterialDB/CatalogMaterial.cmdb"), catalog(&["other"])).unwrap();
    poll(&mut app, Instant::now());
    assert!(requests.borrow().is_empty() && guides(&app).len() == 1);
}

#[test]
fn stopping_ends_the_asking() {
    let folder = clip_studio_with("stop", &["a", "b", "c"]);
    let (app, requests) = asking_app(&folder, |_, _| false);
    let mut h = harness(app);
    request(h.state_mut(), ["a", "b", "c"].map(String::from).to_vec());
    h.run_steps(3);
    assert_eq!(sizes(&requests), [1]);
    assert!(h.query_by_label("CLIP STUDIO is downloading: 3 left").is_some());
    assert!(h.query_by_label("Show Steps").is_none());
    h.get_by_label("Stop Waiting").click();
    h.run_steps(3);
    assert!(waiting(h.state()).is_empty() && !is_asking(h.state()));
    poll(h.state_mut(), Instant::now() + FIRST_QUIET * 3);
    assert!(sizes(&requests) == [1] && guides(h.state()).is_empty());
}
