//! Downloads for the CLIP STUDIO Materials panel ([`crate::csp_library_ui`]). CLIP STUDIO does
//! the downloading; Prism watches the materials' files (`brush.cspLibrary.downloadStatus`) and
//! checks each material once it has arrived. Importing stays the user's click: an image material
//! becomes a layer of the open document. No server, account or CLIP STUDIO file is touched.
//!
//! On macOS Prism asks CLIP STUDIO for the materials itself ([`Asking`]). The way it does is not
//! documented, so it can stop working: when nothing arrives, and on Windows always, the user does
//! it instead. Prism then opens CLIP STUDIO's Manage materials page and copies a name for its search
//! box. What to do there is not obvious, and its window covers Prism's once it opens: a guide with the steps
//! comes first (until told not to), and the panel keeps the next step in view while something is waiting.
use crate::{PrismApp, csp_library_ui as library, icons, notices, state::DialogKind, theme::Tokens, widgets};
use egui::{Rect, RichText, vec2};
use prism_engine::csp_library_cmds::MAX_DOWNLOAD_STATUS;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};

/// Hand materials to CLIP STUDIO: `{uuids}` (default: the checked ones not downloaded yet).
pub const DOWNLOAD: &str = "brush.cspLibrary.download";
/// Stop waiting: `{uuids}` (default: all).
pub const CANCEL: &str = "brush.cspLibrary.cancelDownload";
/// CLIP STUDIO's Manage materials page.
const MATERIALS_PAGE: &str = "clipstudio://www.clip-studio.com/showstart/materiallist";
const POLL: Duration = Duration::from_secs(2);
const GIVE_UP: Duration = Duration::from_secs(30 * 60);
/// Between looks while Prism does the asking.
const ASKING_POLL: Duration = Duration::from_secs(1);
/// Materials asked for at once.
const BATCH: usize = 20;
/// How long nothing may arrive: for the single material that shows CLIP STUDIO answers (it may
/// still be starting), and for a batch.
const FIRST_QUIET: Duration = Duration::from_secs(30);
const BATCH_QUIET: Duration = Duration::from_secs(60);
/// Requests per material, and quiet spells in a row, before the user takes over.
const MAX_TRIES: u8 = 2;
/// Failed reads in a row before waiting ends: CLIP STUDIO rewrites its catalog as it works.
const MAX_FAILURES: u32 = 5;
/// Marks the guide dialog's fields.
const GUIDE: &str = "__cspDownload";
const DONT_SHOW: &str = "dontShowAgain";
/// The preference that skips the guide.
pub(crate) const GUIDE_PREF: &str = "guide.cspDownload";
/// Height of the panel's next-step strip.
pub const STRIP_H: f32 = 84.0;
/// Width of a waiting row's two buttons.
pub const BUTTONS_W: f32 = 48.0;

/// A material handed to CLIP STUDIO that has not arrived.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Waiting {
    pub uuid: String,
    pub name: String,
    /// The content's size at the last look; the same size twice means it is complete.
    pub bytes: Option<u64>,
    #[serde(skip)]
    since: Option<Instant>,
    /// Prism asks CLIP STUDIO for it (else the user clicks there), how often it has, and whether
    /// an answer is due.
    #[serde(skip)]
    asked: bool,
    #[serde(skip)]
    tries: u8,
    #[serde(skip)]
    due: bool,
}

/// Prism asking CLIP STUDIO for materials. A CLIP STUDIO that is still starting drops all but the
/// first request, silently: one goes alone, and the rest follow in batches once it has arrived.
#[derive(Clone, Debug, PartialEq)]
pub struct Asking {
    /// The last request or arrival.
    since: Instant,
    /// Something has arrived since the last quiet spell.
    answering: bool,
    quiet: u8,
    /// This run's command files.
    dir: std::path::PathBuf,
}

impl Asking {
    fn new() -> Self {
        static RUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("prism-csp-request-{}-{run}", std::process::id()));
        Self { since: Instant::now(), answering: false, quiet: 0, dir }
    }
}

/// When to look next, and how many looks in a row failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Poll {
    next: Option<Instant>,
    failures: u32,
}

pub fn is_waiting(app: &PrismApp, uuid: &str) -> bool {
    app.ui.csp_library.waiting.iter().any(|w| w.uuid == uuid)
}

/// The checked materials CLIP STUDIO can download.
pub fn checked(app: &PrismApp) -> Vec<String> {
    let ids = library::ids_of(app, library::is_downloadable);
    app.ui.csp_library.selected.iter().filter(|id| ids.contains(id) && !is_waiting(app, id)).cloned().collect()
}

/// The `uuids` param, or `None` when it is left out.
fn uuids(params: &Value) -> Result<Option<Vec<String>>, String> {
    match params.get("uuids") {
        None => Ok(None),
        Some(v) => serde_json::from_value::<Vec<String>>(v.clone())
            .ok()
            .filter(|ids| !ids.is_empty() && ids.len() <= MAX_DOWNLOAD_STATUS)
            .map(Some)
            .ok_or_else(|| format!("`uuids` must be an array of 1 to {MAX_DOWNLOAD_STATUS} material ids from brush.cspLibrary.list")),
    }
}

/// Run [`DOWNLOAD`] or [`CANCEL`]; `None` for any other id.
pub fn menu(app: &mut PrismApp, ctx: &egui::Context, id: &str, params: &Value) -> Option<Result<Value, String>> {
    match id {
        DOWNLOAD => Some(uuids(params).and_then(|ids| {
            if app.ui.csp_library.listing.is_none() {
                library::refresh(app);
            }
            let ids = ids.unwrap_or_else(|| checked(app));
            if can_ask(app) { ask(app, &ids) } else { start(app, ctx, &ids) }
        })),
        CANCEL => Some(uuids(params).map(|ids| {
            stop(app, |w| ids.as_ref().is_none_or(|ids| ids.contains(&w.uuid)));
            json!({ "waiting": app.ui.csp_library.waiting.len() })
        })),
        _ => None,
    }
}

/// The panel's Download button: ask CLIP STUDIO; where that is not possible the guide first, or
/// straight to CLIP STUDIO once it is silenced.
pub fn request(app: &mut PrismApp, ids: Vec<String>) {
    if can_ask(app) {
        if let Err(e) = ask(app, &ids) {
            notices::error(app, e);
        }
    } else if app.session.prefs().dialogs.contains_key(GUIDE_PREF) {
        app.ui.csp_library.go = Some(ids);
    } else {
        open_guide(app, ids);
    }
}

/// Show what to do in CLIP STUDIO for `ids` (the first is searched for first).
pub fn open_guide(app: &mut PrismApp, ids: Vec<String>) {
    if ids.is_empty() || app.ui.dialogs.iter().any(|d| owns(&d.fields)) {
        return;
    }
    let first = app.ui.csp_library.listing.as_ref().and_then(|l| library::materials(l).find(|m| m["uuid"] == ids[0].as_str()));
    let (name, thumbnail) = first.map_or((Value::Null, Value::Null), |m| (m["name"].clone(), m["thumbnail"].clone()));
    let mut f = Map::new();
    f.insert(GUIDE.into(), json!(true));
    f.insert("__label".into(), json!("Download with CLIP STUDIO"));
    f.insert("name".into(), name);
    f.insert("thumbnail".into(), thumbnail);
    f.insert("uuids".into(), json!(ids));
    app.ui.open_dialog(DialogKind::Command, f);
}

/// Is this dialog the guide?
pub fn owns(f: &Map<String, Value>) -> bool {
    f.contains_key(GUIDE)
}

/// The guide: which material, and the three steps.
pub fn guide_body(ui: &mut egui::Ui, f: &mut Map<String, Value>) {
    let t = Tokens::get(ui.ctx());
    let name = f.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let more = f.get("uuids").and_then(Value::as_array).map_or(0, |a| a.len().saturating_sub(1));
    ui.set_width(430.0);
    ui.add(egui::Label::new(RichText::new(tl!("CLIP STUDIO does the downloading. Its window opens next; do this there:")).color(t.text).size(13.0)).wrap());
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(52.0, 52.0), egui::Sense::hover());
        let texture = library::thumbnail(ui, f.get("thumbnail").and_then(Value::as_str), &mut 1);
        library::paint_thumb(ui, r, texture.as_ref(), "image", &t);
        ui.vertical(|ui| {
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(&name).font(crate::theme::medium(14.0)).color(t.text)).truncate());
            if more > 0 {
                let text = crate::i18n::fmt(tl!("and {n} more, one at a time"), &[("n", &more.to_string())]);
                ui.label(RichText::new(text).color(t.text_faint).size(12.0));
            }
        });
    });
    ui.add_space(12.0);
    let paste = if cfg!(target_os = "macos") { "⌘V" } else { "Ctrl+V" };
    let steps = [
        (
            "search",
            tl!("Paste the name into the search box at the top").to_string(),
            crate::i18n::fmt(tl!("The name is copied for you: press {key}"), &[("key", paste)]),
        ),
        ("cloud", tl!("Click the green cloud button under the material").to_string(), tl!("That starts the download").to_string()),
        ("check", tl!("Come back to Prism and choose Import").to_string(), tl!("The material is checked here by itself once it has arrived").to_string()),
    ];
    for (i, (icon, title, detail)) in steps.iter().enumerate() {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), egui::Sense::hover());
            ui.painter().rect_filled(r, t.radius_sm, t.hover);
            if *icon == "cloud" {
                // As CLIP STUDIO draws it, so it is recognised there.
                let green = egui::Color32::from_rgb(0x6c, 0xe0, 0x5c);
                icons::paint(ui, r, icon, 24.0, green);
                let (c, s) = (r.center() + vec2(0.0, 3.0), egui::Stroke::new(1.75, green));
                ui.painter().line_segment([c - vec2(0.0, 4.0), c + vec2(0.0, 8.0)], s);
                ui.painter().line_segment([c + vec2(-3.5, 4.5), c + vec2(0.0, 8.0)], s);
                ui.painter().line_segment([c + vec2(3.5, 4.5), c + vec2(0.0, 8.0)], s);
            } else {
                icons::paint(ui, r, icon, 18.0, t.text);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(format!("{}. {title}", i + 1)).font(crate::theme::medium(13.0)).color(t.text));
                ui.label(RichText::new(detail).size(12.0).color(t.text_dim));
            });
        });
        ui.add_space(8.0);
    }
    let mut on = f.get(DONT_SHOW).and_then(Value::as_bool).unwrap_or(false);
    if widgets::checkbox(ui, &mut on, tl!("Open CLIP STUDIO directly from now on")).clicked() {
        f.insert(DONT_SHOW.into(), json!(on));
    }
    ui.add_space(6.0);
}

/// The guide's OK and Cancel labels.
pub fn guide_buttons() -> (&'static str, Option<&'static str>) {
    (tl!("Open CLIP STUDIO"), Some(tl!("Cancel")))
}

/// The guide's OK. The next frame opens CLIP STUDIO ([`tick`]): copying needs the main window.
pub fn guide_confirm(app: &mut PrismApp, f: &Map<String, Value>) -> Result<Value, String> {
    let ids = uuids(&json!({ "uuids": f.get("uuids") }))?.unwrap_or_default();
    if f.get(DONT_SHOW).and_then(Value::as_bool) == Some(true) {
        app.session.prefs.edit(|p| p.dialogs.insert(GUIDE_PREF.into(), json!(false)));
    }
    app.ui.csp_library.go = Some(ids);
    Ok(Value::Null)
}

/// Open CLIP STUDIO's Manage materials with `name` on the clipboard.
fn open_with_name(app: &mut PrismApp, ctx: &egui::Context, name: &str) -> Result<(), String> {
    let opened = app.services.open_url.as_ref().ok_or_else(|| "no URL service".to_string()).and_then(|open| open(MATERIALS_PAGE));
    opened.map_err(|e| format!("{}: {e}", tl!("CLIP STUDIO could not be opened")))?;
    copy_name(app, ctx, name);
    Ok(())
}

fn copy_name(app: &mut PrismApp, ctx: &egui::Context, name: &str) {
    ctx.copy_text(name.to_string());
    app.ui.status = crate::i18n::fmt(tl!("Copied “{name}”: paste it into CLIP STUDIO's search box, then click the material's cloud button"), &[("name", name)]);
    app.ui.status_error = false;
}

/// Act on the guide or the panel: start the new ones, or go back to CLIP STUDIO for one waiting.
fn go(app: &mut PrismApp, ctx: &egui::Context, ids: &[String]) {
    let again = app.ui.csp_library.waiting.iter().find(|w| ids.first() == Some(&w.uuid)).map(|w| w.name.clone());
    let r = match again {
        Some(name) => open_with_name(app, ctx, &name),
        None => start(app, ctx, ids).map(|_| ()),
    };
    if let Err(e) = r {
        notices::error(app, e);
    }
}

/// The panel's strip while something is waiting: the next material and what to do for it.
pub fn strip(app: &mut PrismApp, ui: &mut egui::Ui, rect: Rect) {
    let Some((uuid, name)) = app.ui.csp_library.waiting.first().map(|w| (w.uuid.clone(), w.name.clone())) else { return };
    let asking = is_asking(app).then(|| app.ui.csp_library.waiting.len().to_string());
    let t = Tokens::get(ui.ctx());
    ui.painter().rect_filled(rect, t.radius_sm, t.accent_soft);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 7.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
    let (next, detail) = match &asking {
        Some(n) => (
            crate::i18n::fmt(tl!("CLIP STUDIO is downloading: {n} left"), &[("n", n)]),
            tl!("Each one is checked here once it has arrived; CLIP STUDIO may open"),
        ),
        None => (crate::i18n::fmt(tl!("Next in CLIP STUDIO: {name}"), &[("name", &name)]), tl!("Search for the name, then click its green cloud button")),
    };
    ui.add(egui::Label::new(RichText::new(next).font(crate::theme::medium(12.5)).color(t.text)).truncate());
    ui.add(egui::Label::new(RichText::new(detail).size(11.5).color(t.text_dim)).truncate());
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        if asking.is_some() {
            if widgets::secondary_button(ui, tl!("Stop Waiting"), 0.0).clicked() {
                stop(app, |_| true);
            }
            return;
        }
        if widgets::secondary_button(ui, tl!("Copy Name and Open CLIP STUDIO"), 0.0).clicked() {
            app.ui.csp_library.go = Some(vec![uuid.clone()]);
        }
        if widgets::secondary_button(ui, tl!("Show Steps"), 0.0).clicked() {
            open_guide(app, vec![uuid.clone()]);
        }
    });
}

/// Can Prism ask CLIP STUDIO itself? Only for the catalog CLIP STUDIO uses: it takes an id it does
/// not know to its server instead.
pub fn can_ask(app: &PrismApp) -> bool {
    let Some(csp) = &app.services.csp_downloads else { return false };
    app.ui.csp_library.root.as_ref().is_none_or(|root| (csp.root)().is_some_and(|own| own == std::path::Path::new(root)))
}

/// Is Prism asking CLIP STUDIO for materials now?
pub fn is_asking(app: &PrismApp) -> bool {
    app.ui.csp_library.asking.is_some()
}

/// Stop waiting for the materials `which` picks. One already asked for may still arrive.
pub fn stop(app: &mut PrismApp, which: impl Fn(&Waiting) -> bool) {
    let state = &mut app.ui.csp_library;
    state.waiting.retain(|w| !which(w));
    if !state.waiting.iter().any(|w| w.asked) {
        finish_asking(app);
    }
}

fn finish_asking(app: &mut PrismApp) {
    if let Some(asking) = app.ui.csp_library.asking.take() {
        // Prism's own files; the system clears what cannot be removed.
        let _ = std::fs::remove_dir_all(asking.dir);
    }
}

/// Wait for `ids` and have CLIP STUDIO asked for them from the next look on ([`advance`]).
fn ask(app: &mut PrismApp, ids: &[String]) -> Result<Value, String> {
    let mut new = eligible(app, ids)?;
    for w in &mut new {
        w.asked = true;
    }
    let started = wait_for(app, new);
    app.ui.csp_library.asking.get_or_insert_with(Asking::new);
    Ok(json!({ "waiting": started, "asking": true }))
}

/// Send the next request once the last one is answered or overdue. `arrived`: something came since
/// the last look. `states` is that look's `downloadStatus`.
fn advance(app: &mut PrismApp, now: Instant, arrived: bool, states: &Value) {
    let state = &mut app.ui.csp_library;
    let Some(asking) = &mut state.asking else { return };
    if arrived {
        (asking.since, asking.answering, asking.quiet) = (now, true, 0);
    }
    if state.waiting.iter().any(|w| w.due) {
        if now.saturating_duration_since(asking.since) < if asking.answering { BATCH_QUIET } else { FIRST_QUIET } {
            return;
        }
        (asking.answering, asking.quiet) = (false, asking.quiet.saturating_add(1));
        state.waiting.iter_mut().for_each(|w| w.due = false);
    }
    let (count, give_up) = (if asking.answering { BATCH } else { 1 }, asking.quiet >= MAX_TRIES);
    let missing = |w: &Waiting| w.asked && w.bytes.is_none();
    if !state.waiting.iter().any(missing) {
        // What is left has its content and only has to settle.
        if !state.waiting.iter().any(|w| w.asked) {
            finish_asking(app);
        }
        return;
    }
    // Only what the catalog still lists as not here, by the id CLIP STUDIO knows it by; the ones
    // asked for least often first.
    let catalog_id = |uuid: &str| {
        let m = states["materials"].as_array()?.iter().find(|m| m["uuid"] == uuid)?;
        (m["state"] == "absent" || m["state"] == "partial").then(|| m["catalogId"].as_str().map(str::to_string)).flatten()
    };
    let mut next: Vec<(&mut Waiting, String)> =
        state.waiting.iter_mut().filter(|w| missing(w) && w.tries < MAX_TRIES).filter_map(|w| catalog_id(&w.uuid).map(|id| (w, id))).collect();
    next.sort_by_key(|(w, _)| w.tries);
    next.truncate(if give_up { 0 } else { count });
    if next.is_empty() {
        return hand_over(app, None);
    }
    let mut ids = Vec::new();
    for (w, id) in next {
        w.tries += 1;
        w.due = true;
        ids.push(id);
    }
    asking.since = now;
    let sent = prism_io::sut::download_request::write(&asking.dir, &ids)
        .and_then(|files| app.services.csp_downloads.as_ref().map_or_else(|| Err("no CLIP STUDIO service".into()), |csp| (csp.open)(&files)));
    if let Err(e) = sent {
        hand_over(app, Some(e));
    }
}

/// CLIP STUDIO did not answer: the user takes over, with the guide. They keep waiting, so late
/// arrivals still count.
fn hand_over(app: &mut PrismApp, error: Option<String>) {
    finish_asking(app);
    let mut ids = Vec::new();
    for w in app.ui.csp_library.waiting.iter_mut().filter(|w| w.asked) {
        (w.asked, w.due) = (false, false);
        if w.bytes.is_none() {
            ids.push(w.uuid.clone());
        }
    }
    let n = ids.len().to_string();
    let text = crate::i18n::fmt(tl!("CLIP STUDIO did not download {n} materials by itself; follow the steps to get them"), &[("n", &n)]);
    app.ui.status = error.map_or(text.clone(), |e| format!("{text} ({e})"));
    app.ui.status_error = true;
    open_guide(app, ids);
}

/// The materials of `ids` that can be downloaded and are not waiting yet, in that order.
fn eligible(app: &PrismApp, ids: &[String]) -> Result<Vec<Waiting>, String> {
    let mut new: Vec<Waiting> = Vec::new();
    if let Some(listing) = &app.ui.csp_library.listing {
        for m in library::materials(listing).filter(|m| library::is_downloadable(m)) {
            let (Some(uuid), Some(name)) = (m["uuid"].as_str(), m["name"].as_str()) else { continue };
            if ids.iter().any(|id| id == uuid) && !is_waiting(app, uuid) {
                new.push(Waiting { uuid: uuid.into(), name: name.into(), ..Default::default() });
            }
        }
    }
    // The first one checked is the first one searched for.
    new.sort_by_key(|w| ids.iter().position(|id| *id == w.uuid));
    if new.is_empty() {
        return Err(tl!("No material to download is selected").to_string());
    }
    if app.ui.csp_library.waiting.len() + new.len() > MAX_DOWNLOAD_STATUS {
        return Err(crate::i18n::fmt(tl!("At most {n} materials can wait for CLIP STUDIO at once"), &[("n", &MAX_DOWNLOAD_STATUS.to_string())]));
    }
    Ok(new)
}

/// Move `new` from the checked materials to the waiting ones; returns their ids.
fn wait_for(app: &mut PrismApp, new: Vec<Waiting>) -> Vec<String> {
    let state = &mut app.ui.csp_library;
    state.selected.retain(|id| !new.iter().any(|w| w.uuid == *id));
    let started: Vec<String> = new.iter().map(|w| w.uuid.clone()).collect();
    state.waiting.extend(new);
    state.poll = Poll::default();
    started
}

/// Open CLIP STUDIO's Manage materials and wait for `ids`. Nothing changes when it cannot open.
fn start(app: &mut PrismApp, ctx: &egui::Context, ids: &[String]) -> Result<Value, String> {
    let new = eligible(app, ids)?;
    let first = new.first().map(|w| w.name.clone()).unwrap_or_default();
    open_with_name(app, ctx, &first)?;
    Ok(json!({ "waiting": wait_for(app, new), "copied": first }))
}

/// Look for arrivals while something is waiting, whether or not the panel shows.
pub fn tick(app: &mut PrismApp, ctx: &egui::Context) {
    if let Some(ids) = app.ui.csp_library.go.take() {
        go(app, ctx, &ids);
    }
    if app.ui.csp_library.waiting.is_empty() {
        return;
    }
    let now = Instant::now();
    poll(app, now);
    let state = &app.ui.csp_library;
    if let (false, Some(next)) = (state.waiting.is_empty(), state.poll.next) {
        ctx.request_repaint_after(next.saturating_duration_since(now));
    }
}

fn poll(app: &mut PrismApp, now: Instant) {
    let state = &mut app.ui.csp_library;
    if state.waiting.is_empty() || state.poll.next.is_some_and(|next| now < next) {
        return;
    }
    state.poll.next = now.checked_add(if state.asking.is_some() { ASKING_POLL } else { POLL });
    let ids: Vec<&str> = state.waiting.iter().map(|w| w.uuid.as_str()).collect();
    let mut params = json!({ "uuids": ids });
    if let Some(root) = &state.root {
        params["root"] = json!(root);
    }
    let result = app.session.execute("brush.cspLibrary.downloadStatus", params);
    let state = &mut app.ui.csp_library;
    let found = match result {
        Ok(v) => v,
        Err(e) => {
            state.poll.failures += 1;
            if state.poll.failures >= MAX_FAILURES {
                stop(app, |_| true);
                notices::error(app, format!("{}: {e}", tl!("Stopped waiting for CLIP STUDIO")));
            }
            return;
        }
    };
    state.poll.failures = 0;
    let (mut arrived, mut late, mut answered) = (Vec::new(), 0usize, false);
    state.waiting.retain_mut(|w| {
        let bytes = found["materials"].as_array().into_iter().flatten().find(|m| m["uuid"] == w.uuid.as_str()).and_then(|m| m["bytes"].as_u64());
        if bytes.is_some() && bytes == w.bytes {
            arrived.push(w.uuid.clone());
            return false;
        }
        if bytes.is_some() {
            answered |= w.asked && w.bytes.is_none();
            w.due = false;
        }
        w.bytes = bytes;
        let expired = now.saturating_duration_since(*w.since.get_or_insert(now)) >= GIVE_UP;
        late += usize::from(expired);
        !expired
    });
    if late > 0 {
        app.ui.status = crate::i18n::fmt(tl!("{n} materials did not arrive from CLIP STUDIO; select them to try again"), &[("n", &late.to_string())]);
        app.ui.status_error = true;
    }
    advance(app, now, answered, &found);
    if arrived.is_empty() {
        return;
    }
    library::refresh(app);
    let ready = library::ids_of(app, library::is_ready);
    arrived.retain(|id| ready.contains(id));
    if arrived.is_empty() {
        return;
    }
    let n = arrived.len().to_string();
    let selected = &mut app.ui.csp_library.selected;
    selected.retain(|id| !arrived.contains(id));
    selected.extend(arrived);
    notices::toast(app, crate::i18n::fmt(tl!("{n} CLIP STUDIO materials are ready to import"), &[("n", &n)]));
}

/// A waiting material's buttons, right-aligned at `right`: copy its name, stop waiting.
pub fn buttons(app: &mut PrismApp, ui: &mut egui::Ui, uuid: &str, name: &str, right: f32, y: f32) {
    let rect = Rect::from_min_max(egui::pos2(right - BUTTONS_W, y - 11.0), egui::pos2(right, y + 11.0));
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("csp-waiting", uuid)).max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
    if icons::button(&mut ui, "copy", 22.0, false, tl!("Copy name for CLIP STUDIO's search box")).clicked() {
        let ctx = ui.ctx().clone();
        copy_name(app, &ctx, name);
    }
    if icons::button(&mut ui, "x", 22.0, false, tl!("Stop waiting for this material")).clicked() {
        stop(app, |w| w.uuid == uuid);
    }
}

#[cfg(test)]
#[path = "csp_download_ui_tests.rs"]
mod tests;
