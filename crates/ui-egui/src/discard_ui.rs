//! Save / Don't Save / Cancel prompt for actions that would throw away unsaved changes: closing
//! documents, Revert, and leaving the app (File › Exit or the window's close button).
//!
//! egui is immediate-mode, so the action is parked in [`Prompt`] while the modal is up and re-run
//! once every affected document has been answered. Cancel at any point drops it. Documents are
//! tracked by id, not tab index, so closing one elsewhere while the prompt is up can't retarget it.
//!
//! On macOS the question is the system's own alert (Liquid Glass on macOS 26 and later), a sheet on
//! the originating window ([`poll_alert`]). Prism draws it itself elsewhere, and for an app started
//! with a control channel: agents can neither see nor press a system alert.

use egui::Key;
use prism_doc::DocId;
use serde_json::{Value, json};

use crate::PrismApp;
use crate::system_alert::{AlertButton, AlertKey, AlertRequest, Shown};
use crate::widgets::{ButtonRole, DialogButton};

const EXIT: &str = "file.exit";
/// Width of the macOS alert's column (and of each stacked answer).
const MAC_ALERT_WIDTH: f32 = 236.0;

/// An action waiting on the user, and the dirty documents still to ask about.
pub struct Prompt {
    id: String,
    params: Value,
    /// The document the command was aimed at (`document` param, else the active one), if it has one.
    target: Option<DocId>,
    docs: Vec<DocId>,
    window: Option<u64>,
    presented: bool,
    entry: Entry,
    /// The system alert asking about a document, while it is up.
    alert: Option<(DocId, Shown)>,
    /// The system alert couldn't be shown: Prism draws this one.
    drawn: bool,
}

/// How the prompt appears. In a window of its own it shows at once, opaque, as soon as it is laid
/// out: easing it in meant preparing it hidden, and a click on Close waited for that.
#[derive(Default)]
struct Entry {
    /// Its own window was sent back to be measured (and centred) afresh.
    remeasured: bool,
    /// The opacity its own window was last given, if any.
    alpha: Option<f32>,
    /// When it started to appear (`InputState::time`).
    shown_at: Option<f64>,
    /// The next document's question in a window already up: that one fades in, so it doesn't
    /// look like the same question again (see [`fade_window`]).
    stay_up: bool,
}

/// The least opacity a prompt that stays up fades in from: a fully clear layered window lets
/// clicks through to the window behind it.
const STAY_UP_MIN_ALPHA: f32 = 0.02;

fn index_of(app: &PrismApp, id: DocId) -> Option<usize> {
    app.session.documents().iter().position(|d| d.doc.id == id)
}

/// Which documents a command discards, relative to its target (the `document` param, else the active one).
#[derive(Clone, Copy)]
enum Reach {
    Target,
    AllButTarget,
    All,
}

/// Every command that can throw away unsaved changes. A new one only needs a row here.
const DISCARDING: &[(&str, Reach)] = &[
    ("file.close", Reach::Target),
    ("file.revert", Reach::Target),
    ("file.closeOthers", Reach::AllButTarget),
    ("file.closeAll", Reach::All),
    (EXIT, Reach::All),
];

/// The command's target document and the unsaved documents it would discard (empty for commands
/// that discard nothing).
fn discarded(app: &PrismApp, id: &str, params: &Value) -> (Option<DocId>, Vec<DocId>) {
    let docs = app.session.documents();
    let target = params.get("document").and_then(Value::as_u64).map(|i| i as usize).or(app.session.active_index());
    let affected: Vec<usize> = match DISCARDING.iter().find(|(c, _)| *c == id) {
        Some((_, Reach::Target)) => target.into_iter().collect(),
        Some((_, Reach::AllButTarget)) => (0..docs.len()).filter(|&i| Some(i) != target).collect(),
        Some((_, Reach::All)) => (0..docs.len()).collect(),
        None => Vec::new(),
    };
    let dirty = affected.into_iter().filter_map(|i| docs.get(i)).filter(|d| d.is_dirty()).map(|d| d.doc.id).collect();
    (target.and_then(|i| docs.get(i)).map(|d| d.doc.id), dirty)
}

/// Park `id` behind a prompt if it would discard unsaved work. Returns whether it did.
pub fn intercept(app: &mut PrismApp, id: &str, params: &Value) -> bool {
    let (target, docs) = discarded(app, id, params);
    if docs.is_empty() {
        return false;
    }
    let prompt = Prompt {
        id: id.to_string(),
        params: params.clone(),
        target,
        docs,
        window: if id == EXIT { None } else { app.ui.active_window },
        presented: false,
        entry: Entry::default(),
        alert: None,
        drawn: false,
    };
    match &app.discard {
        None => app.discard = Some(prompt),
        // Quitting overrides whatever is pending: it covers every document, so nothing is lost.
        Some(open) if id == EXIT && open.id != EXIT => app.discard = Some(prompt),
        // Repeated quit requests (the X pressed again) keep the prompt, and the answers so far.
        Some(open) if open.id == id => {}
        Some(_) => {
            app.ui.status = tl!("Answer the unsaved-changes prompt first").into();
            app.ui.status_error = true;
        }
    }
    true
}

impl PrismApp {
    /// Whether closing now would lose work: a document has unsaved changes and closing wasn't
    /// confirmed.
    pub fn has_unsaved_work(&self) -> bool {
        !self.allow_close && self.session.documents().iter().any(|d| d.is_dirty())
    }
}

/// Called once per frame: holds back a window close request while there is unsaved work. Every
/// way of leaving (File › Exit / Quit, the close button, the OS's quit event, `app.quit`) ends up
/// here as a close request.
pub fn guard_window_close(app: &mut PrismApp, ctx: &egui::Context) {
    if !ctx.input(|i| i.viewport().close_requested()) {
        return;
    }
    if !app.allow_close && intercept(app, EXIT, &Value::Null) {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        return;
    }
    // A downloaded update armed to install starts its installer now; it waits for Prism to exit.
    crate::update_ui::on_exit(app);
    if app.services.quit.is_none() {
        // Saving the layout and letting go of the GPU takes 100-200 ms: the windows go first.
        let open: Vec<_> = ctx.input(|i| i.raw.viewports.keys().copied().collect());
        for id in open.into_iter().chain([egui::ViewportId::ROOT]) {
            ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Visible(false));
        }
    }
    // Leaving: through the platform's own quit where there is one (see `Services::quit`), with
    // the window left open for it to close.
    if let Some(quit) = app.services.quit.as_mut() {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        quit();
    }
}

/// Commands that close several documents: each one closes as soon as it is answered, as in
/// Photoshop, rather than all of them together once the last one is.
fn closes_each(id: &str) -> bool {
    matches!(id, "file.closeAll" | "file.closeOthers" | EXIT)
}

/// Moves on to the next document, or runs the parked action once none are left.
fn advance(app: &mut PrismApp, ctx: &egui::Context) {
    let Some(p) = app.discard.as_mut() else { return };
    let answered = (!p.docs.is_empty()).then(|| p.docs.remove(0));
    if p.docs.is_empty() {
        return run_parked(app, ctx);
    }
    if closes_each(&p.id)
        && let Some(i) = answered.and_then(|doc| index_of(app, doc))
    {
        // Saved or not saved: the answered document closes now; the rest are still asked about.
        if let Err(e) = crate::menus::invoke_unguarded(app, ctx, "file.close", json!({"document": i})) {
            app.ui.status = e;
            app.ui.status_error = true;
        }
        // The prompt moves to the main window if it was over the window that just closed.
        if let Some(p) = app.discard.as_mut()
            && p.window.is_some_and(|w| !app.ui.windows.iter().any(|x| x.id == w && x.open))
        {
            p.window = None;
        }
    }
    if let Some(p) = app.discard.as_mut() {
        // The next document is asked about in a prompt that eases in afresh. Its own window
        // fades in again where it is, without being hidden and measured again first: hidden, the
        // OS window lost the pointer over it, so clicking the next answer without moving the
        // mouse (No, No, No…) did nothing.
        p.entry = if ctx.embed_viewports() { Entry::default() } else { Entry { remeasured: true, stay_up: true, ..Entry::default() } };
        p.presented = false;
    }
}

/// Runs the parked action once every document has been answered.
fn run_parked(app: &mut PrismApp, ctx: &egui::Context) {
    let Some(Prompt { id, mut params, target, .. }) = app.discard.take() else { return };
    if id == EXIT {
        app.allow_close = true;
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
        return;
    }
    if let Some(target) = target {
        // The tab may have moved since the command was issued; aim it at the same document.
        let Some(i) = index_of(app, target) else { return };
        params = json!({"document": i});
    }
    if let Err(e) = crate::menus::invoke_unguarded(app, ctx, &id, params) {
        app.ui.status = e;
        app.ui.status_error = true;
    }
}

/// Saves `doc`; true once it is saved. A document without a file to write back to asks where in
/// the save dialog: the prompt then hides until it is answered, and moves on only if it saved.
fn save(app: &mut PrismApp, ctx: &egui::Context, doc: DocId) -> bool {
    let Some(i) = index_of(app, doc) else { return false };
    app.session.set_active(i);
    let saved = crate::menus::invoke_unguarded(app, ctx, "file.save", json!({}));
    if saved.is_ok() && app.file_dialog_open() {
        let ctx = ctx.clone();
        app.after_file_dialog(move |app, saved| {
            let saved = saved.map_err(couldnt_save)?;
            saved_document(app, &ctx, doc);
            Ok(saved)
        });
        return false;
    }
    match saved {
        Ok(_) => app.tiff_options.is_none(),
        // Backing out of the file dialog is the user's choice, not an error.
        Err(e) if e == crate::file_dialog::CANCELLED => false,
        Err(e) => {
            app.ui.status = couldnt_save(e);
            app.ui.status_error = true;
            false
        }
    }
}

/// A completed save may release the close prompt. Choosing a path only starts a layered TIFF
/// save; TIFF Options calls this after the write. Copies and failed writes leave the doc dirty.
pub(crate) fn saved_document(app: &mut PrismApp, ctx: &egui::Context, doc: DocId) {
    // Still the prompt that asked (quitting may have replaced it meanwhile).
    if app.tiff_options.is_none()
        && app.discard.as_ref().and_then(|p| p.docs.first()) == Some(&doc)
        && index_of(app, doc).is_some_and(|i| !app.session.documents()[i].is_dirty())
    {
        advance(app, ctx);
    }
}

/// A save failure as reported ("cancelled" stays as it is: it isn't reported).
fn couldnt_save(e: String) -> String {
    if e == crate::file_dialog::CANCELLED { e } else { format!("Couldn't save: {e}") }
}

/// The prompt's own OS window, above the document windows (see [`crate::floating_window`]).
pub(crate) fn viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("discard-prompt")
}

/// Bring the prompt forward (and a hidden or minimised host back). Reassert only if another Prism
/// window takes focus; repainting while another application is active must never steal focus.
/// Returns whether the prompt's own window should take focus this frame (the caller sends that
/// from inside it: it may not exist yet); embedded, the host is focused here.
fn focus_prompt(app: &mut PrismApp, ctx: &egui::Context) -> bool {
    if !crate::doc_windows::application_active(app, ctx) {
        return false;
    }
    let Some(p) = &mut app.discard else { return false };
    let host = crate::doc_windows::viewport(p.window);
    if host != ctx.viewport_id() {
        return false;
    }
    let (own_window, prompt) = (!ctx.embed_viewports(), viewport());
    // Its first frame only measures it, hidden: present it once it can be seen.
    if own_window && !crate::floating_window::measured(ctx, egui::Id::new("discard-prompt")) {
        return false;
    }
    let other_focused = if own_window {
        // Edge-triggered: only when focus moves to another Prism window. A window's focus flag can
        // stay set after the prompt takes focus; reasserting on every repaint (each pointer move)
        // re-ordered the windows each frame and made the prompt flicker.
        let owner = ctx.input(|i| i.raw.viewports.iter().filter(|(_, info)| info.focused == Some(true)).map(|(id, _)| *id).find(|id| *id != prompt));
        let key = egui::Id::new("discard-prompt-focus-owner");
        let last = ctx.data(|m| m.get_temp::<Option<egui::ViewportId>>(key)).flatten();
        ctx.data_mut(|m| m.insert_temp(key, owner));
        owner.is_some() && owner != last
    } else {
        ctx.input(|i| !i.focused && i.raw.viewports.iter().any(|(id, info)| *id != host && info.focused == Some(true)))
    };
    if p.presented && !other_focused {
        return false;
    }
    if own_window {
        // Showing the host orders it to the front, so it is restored only when minimised, and the
        // prompt is focused a frame later: sent together, whichever the OS handled last ended on
        // top, burying the prompt behind its document or making the two trade places (flicker).
        if ctx.input(|i| i.viewport().minimized) == Some(true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.data_mut(|m| m.remove::<Option<egui::ViewportId>>(egui::Id::new("discard-prompt-focus-owner")));
            return false;
        }
        p.presented = true;
        return true;
    }
    p.presented = true;
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    false
}

/// Whether the prompt is the system's alert rather than drawn here.
fn native(app: &PrismApp) -> bool {
    app.services.alert.is_some() && app.control_rx.is_none() && app.discard.as_ref().is_some_and(|p| !p.drawn)
}

/// Whether window `host` is minimised, and whether it has the focus.
fn host_state(ctx: &egui::Context, host: egui::ViewportId) -> (bool, bool) {
    ctx.input(|i| i.raw.viewports.get(&host).map_or((false, false), |v| (v.minimized == Some(true), v.focused == Some(true))))
}

/// Brings back a minimised window that a system alert is about to be shown on (called every frame,
/// also while the main window is hidden and draws nothing).
pub(crate) fn restore_host(app: &PrismApp, ctx: &egui::Context) {
    if !native(app) || app.file_dialog_open() || app.tiff_options.is_some() {
        return;
    }
    let Some(p) = app.discard.as_ref().filter(|p| p.alert.is_none()) else { return };
    let host = crate::doc_windows::viewport(p.window);
    if host_state(ctx, host).0 {
        ctx.send_viewport_cmd_to(host, egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(host, egui::ViewportCommand::Visible(true));
    }
}

/// Called at the end of every frame of the main window, which has the OS window (`frame`) a prompt
/// over it belongs to: shows the system alert for the next document and takes its answer.
pub(crate) fn poll_alert(app: &mut PrismApp, ctx: &egui::Context, frame: Option<&eframe::Frame>) {
    // Save can ask for a path and then TIFF Options; the prompt comes back if they are cancelled.
    if !native(app) || app.file_dialog_open() || app.tiff_options.is_some() {
        return;
    }
    let Some(&doc) = app.discard.as_ref().and_then(|p| p.docs.first()) else { return };
    let Some(question) = question(app, doc, true) else {
        // Closed by something else while the prompt was up: nothing left to ask about.
        return advance(app, ctx);
    };
    let active = crate::doc_windows::application_active(app, ctx);
    let Some(p) = app.discard.as_mut() else { return };
    if let Some((_, alert)) = p.alert.as_mut().filter(|(asked, _)| *asked == doc) {
        let Some(pressed) = alert.poll() else { return };
        p.alert = None;
        p.presented = false;
        let answer = pressed.and_then(|i| question.buttons.get(i)).map_or(Answer::Cancel, |b| b.4);
        answered(app, ctx, doc, answer);
        // The next question, or this one again after a failed save.
        ctx.request_repaint();
        return;
    }
    p.alert = None;
    let host = crate::doc_windows::viewport(p.window);
    let (minimized, focused) = host_state(ctx, host);
    if minimized {
        // `restore_host` is bringing it back.
        ctx.request_repaint();
        return;
    }
    if !p.presented {
        // The window it belongs to comes forward first and the alert follows next frame, but
        // never while another application is in front.
        p.presented = true;
        if active && !focused {
            ctx.send_viewport_cmd_to(host, egui::ViewportCommand::Focus);
            ctx.request_repaint();
            return;
        }
    }
    let child = p.window.and_then(|_| eframe::native_viewport_window(ctx, host));
    let window = if p.window.is_some() { child.as_deref() } else { frame.and_then(eframe::Frame::winit_window).map(AsRef::as_ref) };
    let shown = app.services.alert.as_mut().and_then(|show| Shown::new(show, &question.alert(), window, ctx));
    if shown.is_none() {
        p.presented = false;
        p.drawn = true;
        ctx.request_repaint();
    }
    p.alert = shown.map(|alert| (doc, alert));
}

type QuestionButton = (ButtonRole, &'static str, Option<Key>, f32, Answer);

/// What the prompt asks about a document, in the UI language (button labels are translated where
/// they are shown).
struct Question {
    title: String,
    message: String,
    buttons: Vec<QuestionButton>,
}

impl Question {
    /// As a system alert, with macOS's own keys: ↩, ⌘D and Esc.
    fn alert(&self) -> AlertRequest {
        let key = |role: ButtonRole| match role {
            ButtonRole::Default => AlertKey::Return,
            ButtonRole::Alternate | ButtonRole::Apply => AlertKey::Command('d'),
            ButtonRole::Cancel => AlertKey::Escape,
        };
        let buttons = self.buttons.iter().map(|b| AlertButton { label: tl!(b.1).to_string(), key: key(b.0) }).collect();
        AlertRequest { title: self.title.clone(), message: self.message.clone(), buttons }
    }
}

/// The question about `doc` for the parked action; `None` once the document is closed.
fn question(app: &PrismApp, doc: DocId, mac: bool) -> Option<Question> {
    let p = app.discard.as_ref()?;
    let (exits, reverts) = (p.id == EXIT, p.id == "file.revert");
    let name = index_of(app, doc).and_then(|i| app.session.documents().get(i)).map(|d| d.doc.name.clone())?;
    let (title, message) = if reverts {
        ("Revert", crate::i18n::fmt(tl!("Revert “{name}” to the last saved version? Your changes will be lost."), &[("name", &name)]))
    } else {
        let template = if exits {
            tl!("Do you want to save the changes you made to “{name}” before quitting?")
        } else {
            tl!("Do you want to save the changes you made to “{name}” before closing?")
        };
        (tl!("Unsaved changes"), crate::i18n::fmt(template, &[("name", &name)]))
    };
    // The answers in the platform's words; `dialog_buttons` puts them in its order. Windows (and
    // Linux) ask Yes / No / Cancel with Y, N and Esc, as Photoshop does there; macOS stacks
    // Save / Don't Save / Cancel like its own alerts. Esc always cancels (the modal closes on it).
    let cancel = (ButtonRole::Cancel, "Cancel", mac.then_some(Key::C), 84.0, Answer::Cancel);
    let buttons = if reverts {
        vec![(ButtonRole::Default, "Revert", Some(Key::R), 84.0, Answer::Discard), cancel]
    } else if mac {
        vec![
            (ButtonRole::Default, "Save", Some(Key::S), 84.0, Answer::Save),
            (ButtonRole::Alternate, "Don't Save", Some(Key::D), 100.0, Answer::Discard),
            cancel,
        ]
    } else {
        vec![(ButtonRole::Default, "Yes", Some(Key::Y), 84.0, Answer::Save), (ButtonRole::Alternate, "No", Some(Key::N), 84.0, Answer::Discard), cancel]
    };
    Some(Question { title: tl!(&title).to_string(), message, buttons })
}

/// Carries out the user's answer about `doc`.
fn answered(app: &mut PrismApp, ctx: &egui::Context, doc: DocId, answer: Answer) {
    match answer {
        Answer::Cancel => app.discard = None,
        Answer::Discard => advance(app, ctx),
        Answer::Save => {
            if save(app, ctx, doc) {
                advance(app, ctx);
            }
        }
    }
}

pub fn show(app: &mut PrismApp, ctx: &egui::Context) {
    if native(app) {
        return;
    }
    // Save can ask for a path and then TIFF Options. Wait for both; cancellation brings us back.
    if app.file_dialog_open() || app.tiff_options.is_some() {
        if let Some(p) = &mut app.discard {
            p.presented = false;
            // It comes back with its entry animation once the save dialog is dismissed.
            p.entry = Entry::default();
        }
        return;
    }
    let Some(p) = &app.discard else { return };
    if crate::doc_windows::viewport(p.window) != ctx.viewport_id() {
        return;
    }
    let id = egui::Id::new("discard-prompt");
    if let Some(p) = &mut app.discard
        && !ctx.embed_viewports()
        && !p.entry.remeasured
    {
        // Laid out again, and centred again, as its message changes.
        p.entry.remeasured = true;
        ctx.data_mut(|m| {
            m.remove::<egui::Vec2>(id.with("size"));
            m.remove::<egui::Pos2>(id.with("pos"));
        });
    }
    let focus = focus_prompt(app, ctx);
    let Some(p) = &app.discard else { return };
    let Some(&doc) = p.docs.first() else { return };
    let mac = ctx.os() == egui::os::OperatingSystem::Mac;
    let Some(Question { title, message, buttons }) = question(app, doc, mac) else {
        // Closed by something else while the prompt was up: nothing left to ask about.
        advance(app, ctx);
        return;
    };
    let labels: Vec<String> = buttons.iter().map(|b| b.2.map_or_else(|| tl!(b.1).to_string(), |k| mnemonic(b.1, k))).collect();
    let row: Vec<DialogButton> = buttons.iter().zip(&labels).map(|(b, label)| DialogButton::new(b.0, label, b.3)).collect();
    let mut answer = None;
    crate::floating_window::show(app, ctx, id, viewport(), title.clone(), |app, ctx| {
        let own_window = !ctx.embed_viewports();
        if focus && own_window {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // Its own window shows at once (the next question fades as a whole); embedded, the
        // contents ease in.
        let entry = if own_window { fade_window(app, ctx) } else { entry_progress(app, ctx) };
        let opacity = if own_window { 1.0 } else { entry };
        if entry < 1.0 {
            ctx.request_repaint();
        }
        answer = ctx.input_mut(|i| buttons.iter().find(|b| b.2.is_some_and(|k| i.consume_key(egui::Modifiers::NONE, k))).map(|b| b.4));
        // The frame is drawn inside the content so the entry animation fades and lifts it too.
        let mut modal = egui::Modal::new(id).frame(egui::Frame::NONE);
        let frame = if own_window {
            modal = modal.area(crate::floating_window::area(id)).backdrop_color(egui::Color32::TRANSPARENT);
            crate::floating_window::frame(ctx)
        } else {
            modal = modal.backdrop_color(egui::Color32::from_black_alpha((100.0 * entry).round() as u8));
            egui::Frame::popup(&ctx.global_style())
        };
        // Embedded, it also grows from 96 % and rises 8 pt into place.
        let rect_key = id.with("entry-rect");
        let lift = match ctx.data(|m| m.get_temp::<egui::Rect>(rect_key)) {
            Some(r) if !own_window && entry < 1.0 => {
                let c = r.center().to_vec2();
                let scale = 0.96 + 0.04 * entry;
                egui::emath::TSTransform::from_translation(c + egui::vec2(0.0, 8.0 * (1.0 - entry)))
                    * egui::emath::TSTransform::from_scaling(scale)
                    * egui::emath::TSTransform::from_translation(-c)
            }
            _ => egui::emath::TSTransform::IDENTITY,
        };
        let mut sizing = false;
        let modal = modal.show(ctx, |ui| {
            ui.multiply_opacity(opacity);
            ui.with_visual_transform(lift, |ui| {
                frame.show(ui, |ui| {
                    sizing = ui.is_sizing_pass();
                    if mac {
                        // A macOS alert: caution sign, bold title, message, and full-width answers stacked
                        // Save / Don't Save / Cancel, all left-aligned in a narrow column.
                        let pad = 10.0;
                        ui.set_width(MAC_ALERT_WIDTH + 2.0 * pad);
                        egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
                            ui.set_width(MAC_ALERT_WIDTH);
                            let icon = crate::widgets::caution_icon(ui, 48.0).rect;
                            if own_window {
                                let bar = egui::Rect::from_min_max(icon.min, egui::pos2(ui.max_rect().right(), icon.bottom()));
                                crate::floating_window::drag_window(ui.ctx(), &ui.interact(bar, id.with("title"), egui::Sense::DRAG));
                            }
                            ui.add_space(14.0);
                            ui.add(egui::Label::new(egui::RichText::new(&title).font(crate::theme::semibold(14.0))).selectable(false));
                            ui.add_space(8.0);
                            ui.label(&message);
                            ui.add_space(18.0);
                            if let Some(role) = crate::widgets::dialog_buttons_stacked(ui, &row, MAC_ALERT_WIDTH) {
                                answer = buttons.iter().find(|b| b.0 == role).map(|b| b.4);
                            }
                        });
                        return;
                    }
                    ui.set_max_width(420.0);
                    let t = ui.add(egui::Label::new(egui::RichText::new(&title).font(crate::theme::semibold(15.0))).selectable(false)).rect;
                    let bar = egui::Rect::from_min_max(t.min, egui::pos2(ui.max_rect().right(), t.bottom()));
                    if own_window {
                        // Not focusable: Tab walks the answers only.
                        crate::floating_window::drag_window(ui.ctx(), &ui.interact(bar, id.with("title"), egui::Sense::DRAG));
                    }
                    ui.add_space(4.0);
                    crate::widgets::hairline(ui);
                    ui.add_space(8.0);
                    ui.label(&message);
                    ui.add_space(12.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if let Some(role) = crate::widgets::dialog_buttons(ui, &row) {
                            answer = buttons.iter().find(|b| b.0 == role).map(|b| b.4);
                        }
                    });
                })
            });
        });
        if !sizing {
            ctx.data_mut(|m| m.insert_temp(rect_key, modal.response.rect));
        }
        if modal.should_close() {
            answer = Some(Answer::Cancel);
        }
        // Enter takes the default answer, unless Tab focused a button: that one took the Enter as a click.
        if answer.is_none() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
            answer = buttons.iter().find(|b| b.0 == ButtonRole::Default).map(|b| b.4);
        }
        (!sizing).then_some(modal.response.rect)
    });
    // Answered back in the host window's pass: closing documents acts on their windows.
    if let Some(answer) = answer {
        answered(app, ctx, doc, answer);
    }
}

/// How long the embedded prompt, or the next question in its own window, takes to ease in, in seconds.
pub(crate) const ENTRY_SECS: f32 = 0.18;

/// How far the embedded prompt's entry animation has come, eased out (0 hidden, 1 in place).
fn entry_progress(app: &mut PrismApp, ctx: &egui::Context) -> f32 {
    let Some(p) = &mut app.discard else { return 1.0 };
    let now = ctx.input(|i| i.time);
    eased_since(*p.entry.shown_at.get_or_insert(now), now)
}

fn eased_since(start: f64, now: f64) -> f32 {
    eased(((now - start) / f64::from(ENTRY_SECS)).clamp(0.0, 1.0) as f32)
}

/// Cubic ease-out: quick to start, settling gently.
fn eased(t: f32) -> f32 {
    if t.is_finite() { 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3) } else { 1.0 }
}

/// Fades the next document's question in, in the prompt's own OS window that stayed up, and
/// returns how far it has come. Never hidden in between, and never fully clear, so clicks land.
/// The first question, and any the platform can't fade, shows at once.
fn fade_window(app: &mut PrismApp, ctx: &egui::Context) -> f32 {
    let Some(p) = &mut app.discard else { return 1.0 };
    let e = &mut p.entry;
    if !e.stay_up {
        return 1.0;
    }
    let now = ctx.input(|i| i.time);
    let progress = eased_since(*e.shown_at.get_or_insert(now), now);
    let alpha = progress.max(STAY_UP_MIN_ALPHA);
    if e.alpha != Some(alpha)
        && let Some(set) = app.services.window_opacity.as_mut()
        && set(ctx, alpha)
    {
        e.alpha = Some(alpha);
    }
    if e.alpha.is_some_and(|a| a < 1.0) {
        // Until it is opaque again (a failed step is retried, never left translucent).
        ctx.request_repaint();
    }
    progress
}

#[derive(Clone, Copy)]
enum Answer {
    Save,
    Discard,
    Cancel,
}

/// "(S)ave": the key in parentheses, or appended ("Guardar (S)") when the translation doesn't start with it.
fn mnemonic(label: &str, key: Key) -> String {
    let (label, k) = (tl!(label), key.name());
    match label.split_at_checked(1) {
        Some((first, rest)) if first.eq_ignore_ascii_case(k) => format!("({first}){rest}"),
        _ => format!("{label} ({k})"),
    }
}

/// The save prompt blocks every Prism window; it is drawn in a window of its own (shown from its
/// originating window), or, with embedded viewports, in the originating window itself.
pub(crate) fn here(app: &PrismApp, ctx: &egui::Context) -> bool {
    app.discard.as_ref().is_none_or(|p| ctx.embed_viewports() && crate::doc_windows::viewport(p.window) == ctx.viewport_id())
}

/// While the prompt is up, a window behind it takes no input at all: no pointer, no keys, no
/// edits through its panels (`ui.disable` alone leaves floating panel windows live).
pub(crate) fn block(app: &PrismApp, ctx: &egui::Context) {
    let blocked = !here(app, ctx) && !app.file_dialog_open() && app.tiff_options.is_none();
    if blocked {
        crate::floating_window::block(ctx, true);
    }
    // The window's own close / minimise / zoom buttons are inert too (no hover, no click).
    crate::floating_window::enable_buttons(ctx, app.discard.is_none());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with_docs(n: usize) -> PrismApp {
        let mut app = PrismApp::new(prism_engine::Session::new(), crate::Services::default());
        for _ in 0..n {
            app.run("file.new", json!({"width": 8, "height": 8})).unwrap();
        }
        app.sync_views();
        app
    }

    fn make_dirty(app: &mut PrismApp, doc: usize) {
        app.session.set_active(doc);
        app.run("layer.new.layer", json!({})).unwrap();
    }

    fn doc_id(app: &PrismApp, i: usize) -> DocId {
        app.session.documents()[i].doc.id
    }

    #[test]
    fn clean_documents_close_without_asking() {
        let mut app = app_with_docs(2);
        let ctx = egui::Context::default();
        crate::menus::invoke(&mut app, &ctx, "file.close", json!({})).unwrap();
        assert!(app.discard.is_none());
        assert_eq!(app.session.documents().len(), 1);
    }

    #[test]
    fn closing_a_dirty_document_waits_for_an_answer() {
        let mut app = app_with_docs(2);
        let ctx = egui::Context::default();
        make_dirty(&mut app, 1);
        crate::menus::invoke(&mut app, &ctx, "file.close", json!({"document": 1})).unwrap();
        assert_eq!(app.session.documents().len(), 2, "nothing closes before the user answers");
        assert!(app.discard.is_some());
        advance(&mut app, &ctx);
        assert!(app.discard.is_none());
        assert_eq!(app.session.documents().len(), 1);
    }

    #[test]
    fn only_documents_that_would_be_discarded_are_asked_about() {
        let mut app = app_with_docs(3);
        make_dirty(&mut app, 0);
        make_dirty(&mut app, 2);
        let ids = [doc_id(&app, 0), doc_id(&app, 2)];
        assert_eq!(discarded(&app, "file.closeOthers", &json!({"document": 0})), (Some(ids[0]), vec![ids[1]]));
        assert_eq!(discarded(&app, "file.closeAll", &json!({})).1, ids);
        assert_eq!(discarded(&app, EXIT, &json!({})).1, ids);
        assert!(discarded(&app, "view.zoomIn", &json!({})).1.is_empty());
    }

    #[test]
    fn close_all_asks_per_dirty_document_then_runs() {
        let mut app = app_with_docs(3);
        let ctx = egui::Context::default();
        make_dirty(&mut app, 0);
        make_dirty(&mut app, 2);
        let (first, rest) = (doc_id(&app, 0), [doc_id(&app, 1), doc_id(&app, 2)]);
        crate::menus::invoke(&mut app, &ctx, "file.closeAll", json!({})).unwrap();
        advance(&mut app, &ctx);
        // The answered document's tab goes at once; the others wait for the second answer.
        assert!(index_of(&app, first).is_none());
        assert_eq!(app.session.documents().iter().map(|d| d.doc.id).collect::<Vec<_>>(), rest);
        advance(&mut app, &ctx);
        assert!(app.session.documents().is_empty());
    }

    #[test]
    fn its_own_window_stays_up_between_documents_so_repeated_clicks_land() {
        let mut app = app_with_docs(3);
        for i in 0..3 {
            make_dirty(&mut app, i);
        }
        assert!(intercept(&mut app, "file.closeAll", &Value::Null));
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let id = egui::Id::new("discard-prompt");
        // The first prompt has been laid out and is up.
        if let Some(p) = app.discard.as_mut() {
            p.entry = Entry { remeasured: true, alpha: Some(1.0), shown_at: Some(0.0), stay_up: false };
        }
        let size = egui::vec2(300.0, 120.0);
        ctx.data_mut(|m| m.insert_temp(id.with("size"), size));
        let set = std::rc::Rc::new(std::cell::RefCell::new(Vec::<f32>::new()));
        let log = set.clone();
        app.services.window_opacity = Some(Box::new(move |_, a| {
            log.borrow_mut().push(a);
            true
        }));
        advance(&mut app, &ctx);
        assert!(crate::floating_window::measured(&ctx, id), "never hidden in between");
        // The second question fades in again, in the window that stayed up, never fully clear.
        let seen: Vec<f32> = (0..=15).map(|i| fade_frame(&mut app, &ctx, 1.0 + f64::from(i) / 60.0, Some(size))).collect();
        assert!(crate::floating_window::measured(&ctx, id), "still shown while it fades");
        assert!(seen[0] < 0.5 && seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
        assert_eq!(seen.last().copied(), Some(1.0));
        let set = set.borrow();
        assert!(set.iter().all(|&a| a >= STAY_UP_MIN_ALPHA), "clicks still land: {set:?}");
        assert_eq!(set.last().copied(), Some(1.0), "left opaque: {set:?}");
    }

    #[test]
    fn quitting_closes_each_answered_document_and_cancel_keeps_the_rest() {
        let mut app = app_with_docs(3);
        let ctx = egui::Context::default();
        for i in 0..3 {
            make_dirty(&mut app, i);
        }
        assert!(intercept(&mut app, EXIT, &Value::Null));
        advance(&mut app, &ctx);
        assert_eq!(app.session.documents().len(), 2);
        assert_eq!(app.discard.as_ref().map(|p| p.docs.len()), Some(2));
        // Cancel on the second: the remaining documents stay open, and Prism stays up.
        app.discard = None;
        assert_eq!(app.session.documents().len(), 2);
        assert!(!app.allow_close);
    }

    #[test]
    fn close_others_closes_each_answered_document_but_keeps_its_target() {
        let mut app = app_with_docs(3);
        let ctx = egui::Context::default();
        make_dirty(&mut app, 1);
        make_dirty(&mut app, 2);
        let keep = doc_id(&app, 0);
        crate::menus::invoke(&mut app, &ctx, "file.closeOthers", json!({"document": 0})).unwrap();
        advance(&mut app, &ctx);
        assert_eq!(app.session.documents().len(), 2);
        advance(&mut app, &ctx);
        assert_eq!(app.session.documents().iter().map(|d| d.doc.id).collect::<Vec<_>>(), [keep]);
    }

    #[test]
    fn the_parked_close_still_hits_its_document_after_tabs_move() {
        let mut app = app_with_docs(3);
        let ctx = egui::Context::default();
        make_dirty(&mut app, 2);
        let doomed = doc_id(&app, 2);
        crate::menus::invoke(&mut app, &ctx, "file.close", json!({"document": 2})).unwrap();
        // Another document closes while the prompt is up, shifting the tab to index 1.
        app.run("file.close", json!({"document": 0})).unwrap();
        advance(&mut app, &ctx);
        assert_eq!(app.session.documents().len(), 1);
        assert!(index_of(&app, doomed).is_none());
    }

    #[test]
    fn quitting_replaces_a_pending_close_but_other_requests_are_refused() {
        let mut app = app_with_docs(2);
        make_dirty(&mut app, 0);
        make_dirty(&mut app, 1);
        assert!(intercept(&mut app, "file.close", &json!({"document": 0})));
        assert!(intercept(&mut app, "file.closeAll", &Value::Null));
        assert_eq!(app.discard.as_ref().map(|p| (p.id.as_str(), p.docs.len())), Some(("file.close", 1)));
        assert!(app.ui.status_error);
        assert!(intercept(&mut app, EXIT, &Value::Null));
        assert_eq!(app.discard.as_ref().map(|p| (p.id.as_str(), p.docs.len())), Some((EXIT, 2)));
        // Pressing the window's X again must not restart the questions.
        app.discard.as_mut().unwrap().docs.remove(0);
        assert!(intercept(&mut app, EXIT, &Value::Null));
        assert_eq!(app.discard.as_ref().unwrap().docs.len(), 1);
    }

    #[test]
    fn exit_is_held_back_until_confirmed() {
        let mut app = app_with_docs(1);
        let ctx = egui::Context::default();
        make_dirty(&mut app, 0);
        assert!(intercept(&mut app, EXIT, &Value::Null));
        assert!(!app.allow_close);
        advance(&mut app, &ctx);
        assert!(app.allow_close);
    }

    #[test]
    fn prompt_focus_is_requested_once_and_never_stolen_from_another_application() {
        use std::{cell::Cell, rc::Rc};
        let foreground = Rc::new(Cell::new(true));
        let active = foreground.clone();
        let mut app = app_with_docs(1);
        make_dirty(&mut app, 0);
        app.services.application_active = Some(Box::new(move || active.get()));
        assert!(intercept(&mut app, EXIT, &Value::Null));
        let ctx = egui::Context::default();
        let child = crate::doc_windows::viewport(Some(12));
        let mut frame = |focused: bool| {
            let mut raw = egui::RawInput { focused, ..Default::default() };
            raw.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { focused: Some(focused), ..Default::default() });
            raw.viewports.insert(child, egui::ViewportInfo { parent: Some(egui::ViewportId::ROOT), focused: Some(!focused), ..Default::default() });
            let mut out = ctx.run_ui(raw, |ui| {
                focus_prompt(&mut app, ui.ctx());
            });
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT].commands.clone()
        };
        let focused = |commands: &[egui::ViewportCommand]| commands.iter().any(|c| matches!(c, egui::ViewportCommand::Focus));
        let first = frame(true);
        assert!(focused(&first));
        assert!(first.contains(&egui::ViewportCommand::Minimized(false)), "a hidden main window is restored");
        assert!(!focused(&frame(true)), "ordinary repaints don't reassert focus");
        foreground.set(false);
        assert!(!focused(&frame(false)), "another app remains foreground");
        foreground.set(true);
        assert!(focused(&frame(false)), "a sibling Prism window yields focus to the prompt host");
    }

    #[test]
    fn a_floating_prompt_is_focused_once_not_on_every_repaint() {
        // A document window whose focus flag stayed set used to trigger a reassert (and a host
        // `Visible`, which reorders it in front) on every pointer move: the prompt flickered.
        let mut app = app_with_docs(1);
        make_dirty(&mut app, 0);
        app.services.application_active = Some(Box::new(|| true));
        app.ui.active_window = Some(4);
        assert!(intercept(&mut app, "file.close", &Value::Null));
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        ctx.data_mut(|m| m.insert_temp(egui::Id::new("discard-prompt").with("size"), egui::vec2(300.0, 200.0)));
        let host = crate::doc_windows::viewport(Some(4));
        let mut frame = |minimized: bool| {
            let mut raw = egui::RawInput { viewport_id: host, ..Default::default() };
            raw.viewports.insert(host, egui::ViewportInfo { focused: Some(true), minimized: Some(minimized), ..Default::default() });
            raw.viewports.insert(viewport(), egui::ViewportInfo { focused: Some(true), ..Default::default() });
            let mut focus = false;
            let mut out = ctx.run_ui(raw, |ui| focus = focus_prompt(&mut app, ui.ctx()));
            out.textures_delta.clear();
            (focus, out.viewport_output.get(&host).map(|v| v.commands.clone()).unwrap_or_default())
        };
        let (focus, commands) = frame(true);
        assert!(!focus && commands.contains(&egui::ViewportCommand::Minimized(false)), "a minimised host is restored first");
        let (focus, commands) = frame(false);
        assert!(focus && commands.is_empty(), "then the prompt alone is focused: {commands:?}");
        for _ in 0..5 {
            assert_eq!(frame(false), (false, Vec::new()), "repaints leave the windows alone");
        }
    }

    #[test]
    fn title_bar_buttons_toggle_once_per_change() {
        let ctx = egui::Context::default();
        let run = |enabled: bool| {
            let mut out = ctx.run_ui(Default::default(), |ui| crate::floating_window::enable_buttons(ui.ctx(), enabled));
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT].commands.iter().filter(|c| matches!(c, egui::ViewportCommand::EnableButtons { .. })).count()
        };
        assert_eq!(run(true), 0);
        assert_eq!(run(false), 1);
        assert_eq!(run(false), 0);
        assert_eq!(run(true), 1);
    }

    #[test]
    fn the_prompt_eases_in_then_stays_put() {
        assert_eq!(eased(0.0), 0.0);
        assert_eq!(eased(1.0), 1.0);
        assert!(eased(0.5) > 0.5, "eases out: most of the way there by half time");
        assert_eq!(eased(f32::NAN), 1.0);
        let mut app = app_with_docs(1);
        make_dirty(&mut app, 0);
        let mut h =
            egui_kittest::Harness::builder().with_size(egui::vec2(800.0, 600.0)).with_step_dt(1.0 / 60.0).build_ui_state(|ui, app| show(app, ui.ctx()), app);
        PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
        assert!(intercept(h.state_mut(), "file.close", &Value::Null));
        let ctx = h.ctx.clone();
        let mut seen = Vec::new();
        for _ in 0..20 {
            h.step();
            seen.push(entry_progress(h.state_mut(), &ctx));
        }
        assert!(seen[0] < 0.5, "starts faint: {seen:?}");
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "never goes backwards: {seen:?}");
        assert_eq!(seen.last().copied(), Some(1.0), "settles fully opaque: {seen:?}");
        // Answering hides it; the next prompt animates in again from the start.
        h.state_mut().discard = None;
        h.step();
        assert!(intercept(h.state_mut(), "file.close", &Value::Null));
        h.step();
        assert!(entry_progress(h.state_mut(), &ctx) < 0.5);
    }

    #[test]
    fn each_document_asked_about_gets_a_prompt_that_eases_in_afresh() {
        let mut app = app_with_docs(3);
        for i in 0..3 {
            make_dirty(&mut app, i);
        }
        let mut h =
            egui_kittest::Harness::builder().with_size(egui::vec2(800.0, 600.0)).with_step_dt(1.0 / 60.0).build_ui_state(|ui, app| show(app, ui.ctx()), app);
        PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
        assert!(intercept(h.state_mut(), EXIT, &Value::Null));
        let ctx = h.ctx.clone();
        for left in [3, 2, 1] {
            h.step();
            assert!(entry_progress(h.state_mut(), &ctx) < 0.5, "starts faint with {left} documents left");
            for _ in 0..20 {
                h.step();
            }
            assert_eq!(entry_progress(h.state_mut(), &ctx), 1.0);
            assert_eq!(h.state().discard.as_ref().map(|p| p.docs.len()), Some(left));
            // "No": move on to the next document.
            h.key_press(Key::N);
            h.step();
        }
        assert!(h.state().discard.is_none() && h.state().allow_close, "all answered: quitting");
    }

    /// Runs one frame of `fade_window` at `time`, with the window's inner size as the OS reports it.
    fn fade_frame(app: &mut PrismApp, ctx: &egui::Context, time: f64, inner: Option<egui::Vec2>) -> f32 {
        let mut raw = egui::RawInput { time: Some(time), ..Default::default() };
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().inner_rect = inner.map(|s| egui::Rect::from_min_size(egui::Pos2::ZERO, s));
        let mut out = f32::NAN;
        let mut output = ctx.run_ui(raw, |ui| out = fade_window(app, ui.ctx()));
        output.textures_delta.clear();
        out
    }

    /// One frame of the app's main window with the prompt in an OS window of its own; `visible`
    /// is what the prompt's window was asked to be, `soon` whether the main window is drawn again
    /// right away.
    fn own_window_frame(app: &mut PrismApp, ctx: &egui::Context) -> (Option<bool>, bool) {
        let mut raw = egui::RawInput::default();
        raw.viewports.entry(egui::ViewportId::ROOT).or_default().inner_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)));
        let visible = std::rc::Rc::new(std::cell::Cell::new(None));
        let seen = visible.clone();
        egui::Context::set_immediate_viewport_renderer(move |ctx, mut v| {
            seen.set(v.builder.visible);
            let mut raw = egui::RawInput { viewport_id: v.ids.this, ..Default::default() };
            raw.viewports.insert(v.ids.this, egui::ViewportInfo { parent: Some(v.ids.parent), ..Default::default() });
            let mut out = ctx.run_ui(raw, |ui| (v.viewport_ui_cb)(ui));
            out.textures_delta.clear();
        });
        let mut out = ctx.run_ui(raw, |ui| show(app, ui.ctx()));
        out.textures_delta.clear();
        let soon = out.viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v| v.repaint_delay.is_zero());
        (visible.get(), soon)
    }

    #[test]
    fn its_own_window_shows_opaque_as_soon_as_it_is_laid_out() {
        let mut app = app_with_docs(1);
        make_dirty(&mut app, 0);
        let faded = std::rc::Rc::new(std::cell::Cell::new(false));
        let log = faded.clone();
        app.services.window_opacity = Some(Box::new(move |_, _| {
            log.set(true);
            true
        }));
        let instant = std::rc::Rc::new(std::cell::Cell::new(None));
        let log = instant.clone();
        app.services.instant_window = Some(Box::new(move |c| log.set(Some(c.viewport_id()))));
        let ctx = egui::Context::default();
        PrismApp::setup_context(&ctx, crate::theme::ThemeKind::ALL[0]);
        ctx.set_embed_viewports(false);
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear(); // fonts
        // Twice: a second prompt is measured afresh, whatever the first one left behind.
        for _ in 0..2 {
            assert!(intercept(&mut app, "file.close", &Value::Null));
            let mut hidden = 0;
            loop {
                let (visible, soon) = own_window_frame(&mut app, &ctx);
                if visible == Some(true) {
                    break;
                }
                // The OS is slow to repaint hidden windows (eframe waits 100 ms): the main window
                // must be the one asked to draw the next frame.
                assert!(soon, "the main window draws the next frame at once");
                hidden += 1;
                assert!(hidden <= 2, "hidden only while it is measured");
            }
            assert!(!faded.get(), "never made transparent");
            assert_eq!(instant.take(), Some(viewport()), "without the system's own fade");
            app.discard = None;
            own_window_frame(&mut app, &ctx);
        }
    }

    /// A system alert the test is holding open: what it asked, and its unsent reply.
    type OpenAlerts = std::rc::Rc<std::cell::RefCell<Vec<(AlertRequest, crate::system_alert::AlertReply)>>>;

    /// `n` unsaved documents behind a system alert service; also counts the alerts taken down.
    fn app_with_alerts(n: usize) -> (PrismApp, OpenAlerts, std::rc::Rc<std::cell::Cell<usize>>) {
        let mut app = app_with_docs(n);
        for i in 0..n {
            make_dirty(&mut app, i);
        }
        let (open, dismissed): (OpenAlerts, std::rc::Rc<std::cell::Cell<usize>>) = Default::default();
        let (held, count) = (open.clone(), dismissed.clone());
        app.services.alert = Some(Box::new(move |request, _, reply| {
            held.borrow_mut().push((request.clone(), reply));
            let count = count.clone();
            Some(Box::new(move || count.set(count.get() + 1)))
        }));
        (app, open, dismissed)
    }

    fn press(open: &OpenAlerts, button: Option<usize>) {
        let (_, reply) = open.borrow_mut().pop().expect("an alert is up");
        reply.send(button);
    }

    #[test]
    fn a_system_alert_asks_about_each_document_and_its_buttons_answer() {
        let (mut app, open, dismissed) = app_with_alerts(3);
        let ctx = egui::Context::default();
        assert!(intercept(&mut app, "file.closeAll", &Value::Null));
        for _ in 0..3 {
            poll_alert(&mut app, &ctx, None);
        }
        assert_eq!(open.borrow().len(), 1, "one alert, however many frames pass");
        let request = open.borrow()[0].0.clone();
        let name = app.session.documents()[0].doc.name.clone();
        assert!(request.message.contains(&name), "{request:?}");
        let keys: Vec<_> = request.buttons.iter().map(|b| (b.label.as_str(), b.key)).collect();
        assert_eq!(keys, [("Save", AlertKey::Return), ("Don't Save", AlertKey::Command('d')), ("Cancel", AlertKey::Escape)]);
        // Don't Save: the document closes and the next one is asked about.
        press(&open, Some(1));
        poll_alert(&mut app, &ctx, None);
        assert_eq!(app.session.documents().len(), 2);
        poll_alert(&mut app, &ctx, None);
        assert_eq!(open.borrow().len(), 1);
        // Cancel keeps the rest.
        press(&open, Some(2));
        poll_alert(&mut app, &ctx, None);
        assert!(app.discard.is_none());
        assert_eq!(app.session.documents().len(), 2);
        assert_eq!(dismissed.get(), 0, "answered alerts close by themselves");
    }

    #[test]
    fn a_system_alert_that_goes_away_unanswered_cancels() {
        for lost in [false, true] {
            let (mut app, open, _) = app_with_alerts(1);
            let ctx = egui::Context::default();
            assert!(intercept(&mut app, "file.close", &Value::Null));
            poll_alert(&mut app, &ctx, None);
            if lost {
                open.borrow_mut().clear()
            } else {
                press(&open, None)
            }
            poll_alert(&mut app, &ctx, None);
            assert!(app.discard.is_none());
            assert_eq!(app.session.documents().len(), 1);
        }
    }

    #[test]
    fn saving_from_a_system_alert_waits_for_the_save_dialog_and_asks_again_if_it_is_cancelled() {
        let (mut app, open, _) = app_with_alerts(1);
        let ctx = egui::Context::default();
        let (show, asked) = crate::file_dialog::fake(vec![None]);
        app.services.file_dialog = Some(show);
        assert!(intercept(&mut app, "file.close", &Value::Null));
        poll_alert(&mut app, &ctx, None);
        press(&open, Some(0));
        poll_alert(&mut app, &ctx, None);
        assert!(app.file_dialog_open());
        poll_alert(&mut app, &ctx, None);
        assert!(open.borrow().is_empty(), "no alert over the save dialog");
        app.poll_file_dialog(&ctx, None);
        assert_eq!(asked.borrow().len(), 1);
        poll_alert(&mut app, &ctx, None);
        assert_eq!(open.borrow().len(), 1, "cancelled: asked again");
        assert_eq!(app.session.documents().len(), 1);
    }

    #[test]
    fn quitting_takes_down_a_pending_close_alert() {
        let (mut app, open, dismissed) = app_with_alerts(1);
        let ctx = egui::Context::default();
        assert!(intercept(&mut app, "file.close", &Value::Null));
        poll_alert(&mut app, &ctx, None);
        assert!(intercept(&mut app, EXIT, &Value::Null));
        assert_eq!(dismissed.get(), 1);
        poll_alert(&mut app, &ctx, None);
        assert!(open.borrow()[1].0.message.contains("before quitting"));
    }

    #[test]
    fn prism_draws_the_prompt_when_the_system_alert_cant_be_used() {
        // The service fails (no window): this prompt is drawn from then on.
        let (mut app, _, _) = app_with_alerts(1);
        app.services.alert = Some(Box::new(|_, _, _| None));
        assert!(intercept(&mut app, "file.close", &Value::Null));
        assert!(native(&app));
        poll_alert(&mut app, &egui::Context::default(), None);
        assert!(!native(&app) && app.discard.is_some());
        // Driven over a control channel: agents can't answer a system alert.
        let (mut app, open, _) = app_with_alerts(1);
        app = app.with_control(std::sync::mpsc::channel().1);
        assert!(intercept(&mut app, "file.close", &Value::Null));
        poll_alert(&mut app, &egui::Context::default(), None);
        assert!(!native(&app) && open.borrow().is_empty());
    }

    #[test]
    fn a_minimised_window_comes_back_before_its_alert() {
        let (mut app, open, _) = app_with_alerts(1);
        assert!(intercept(&mut app, EXIT, &Value::Null));
        let ctx = egui::Context::default();
        let mut frame = |minimized: bool| {
            let mut raw = egui::RawInput::default();
            raw.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { minimized: Some(minimized), focused: Some(!minimized), ..Default::default() });
            let mut out = ctx.run_ui(raw, |ui| {
                restore_host(&app, ui.ctx());
                poll_alert(&mut app, ui.ctx(), None);
            });
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Minimized(false))
        };
        assert!(frame(true));
        assert!(open.borrow().is_empty());
        assert!(!frame(false));
        assert_eq!(open.borrow().len(), 1);
    }

    #[test]
    fn mnemonic_labels_bracket_the_key() {
        assert_eq!(mnemonic("Don't Save", Key::D), "(D)on't Save");
        assert_eq!(mnemonic("Guardar", Key::S), "Guardar (S)");
        assert_eq!(mnemonic("保存", Key::S), "保存 (S)");
    }

    type Prompted = egui_kittest::Harness<'static, PrismApp>;

    /// The unsaved-changes prompt for `command` over `app`'s dirty documents, as `os` draws it (with
    /// the file dialogs shown and answered at the end of each frame, as the app does).
    fn prompt_for(app: PrismApp, command: &str, os: egui::os::OperatingSystem) -> Prompted {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(800.0, 600.0)).build_ui_state(
            |ui, app| {
                show(app, ui.ctx());
                app.poll_file_dialog(ui.ctx(), None);
            },
            app,
        );
        PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ALL[0]);
        h.ctx.set_os(os);
        assert!(intercept(h.state_mut(), command, &Value::Null));
        h.run_steps(2);
        h
    }

    /// The unsaved-changes prompt for Close All over two dirty documents, as `os` draws it.
    fn prompt_on(os: egui::os::OperatingSystem) -> Prompted {
        let mut app = app_with_docs(2);
        make_dirty(&mut app, 0);
        make_dirty(&mut app, 1);
        prompt_for(app, "file.closeAll", os)
    }

    /// The buttons named `labels`, sorted by where they are drawn, left to right.
    fn drawn_order<'a>(h: &Prompted, labels: [&'a str; 3]) -> Vec<&'a str> {
        use egui_kittest::kittest::Queryable;
        let mut v = labels.map(|l| (h.get_by_label(l).rect().left(), l)).to_vec();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|(_, l)| l).collect()
    }

    /// Tab walks `labels` left to right and wraps; Shift+Tab steps back.
    fn tab_walks(h: &mut Prompted, labels: [&str; 3]) {
        use egui_kittest::kittest::Queryable;
        let focused = |h: &Prompted| labels.into_iter().find(|l| h.get_by_label(l).is_focused());
        for want in [labels[0], labels[1], labels[2], labels[0]] {
            h.key_press(Key::Tab);
            h.run_steps(2);
            assert_eq!(focused(h), Some(want));
        }
        h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
        h.run_steps(2);
        assert_eq!(focused(h), Some(labels[2]));
    }

    fn docs_left(h: &Prompted) -> Option<usize> {
        h.state().discard.as_ref().map(|p| p.docs.len())
    }

    #[test]
    fn windows_and_linux_ask_yes_no_cancel_with_the_default_first() {
        for os in [egui::os::OperatingSystem::Windows, egui::os::OperatingSystem::Nix] {
            let mut h = prompt_on(os);
            let labels = ["(Y)es", "(N)o", "Cancel"];
            assert_eq!(drawn_order(&h, labels), labels, "{os:?}");
            tab_walks(&mut h, labels);
            h.key_press(Key::N);
            h.run_steps(2);
            assert_eq!(docs_left(&h), Some(1), "N answered the first document");
            // Cancel has no letter here: C does nothing, Esc cancels.
            h.key_press(Key::C);
            h.run_steps(2);
            assert_eq!(docs_left(&h), Some(1));
            h.key_press(Key::Escape);
            h.run_steps(2);
            assert!(h.state().discard.is_none());
            assert_eq!(h.state().session.documents().len(), 1, "N closed the first; Cancel kept the second");
        }
    }

    #[test]
    fn macos_stacks_save_dont_save_cancel_full_width() {
        use egui_kittest::kittest::Queryable;
        let mut h = prompt_on(egui::os::OperatingSystem::Mac);
        let labels = ["(S)ave", "(D)on't Save", "(C)ancel"];
        let rects = labels.map(|l| h.get_by_label(l).rect());
        for pair in rects.windows(2) {
            assert!(pair[0].bottom() <= pair[1].top(), "stacked top to bottom: {rects:?}");
            assert_eq!(pair[0].left(), pair[1].left(), "one column: {rects:?}");
            assert_eq!(pair[0].width(), pair[1].width(), "every answer full width: {rects:?}");
        }
        assert_eq!(rects[0].width(), MAC_ALERT_WIDTH);
        tab_walks(&mut h, labels);
        h.key_press(Key::D);
        h.run_steps(2);
        assert_eq!(docs_left(&h), Some(1), "D answered the first document");
        h.key_press(Key::C);
        h.run_steps(2);
        assert!(h.state().discard.is_none());
        assert_eq!(h.state().session.documents().len(), 1, "D closed the first; Cancel kept the second");
    }

    #[test]
    fn enter_takes_the_default_answer_or_the_focused_button() {
        let mut h = prompt_on(egui::os::OperatingSystem::Windows);
        // Backing out of the save dialog keeps the prompt.
        let (show, asked) = crate::file_dialog::fake(vec![None]);
        h.state_mut().services.file_dialog = Some(show);
        h.key_press(Key::Enter);
        h.run_steps(2);
        assert_eq!(asked.borrow().len(), 1, "Enter answered Yes, which saves");
        assert_eq!(docs_left(&h), Some(2));
        // Tab to No: Enter now presses it.
        for _ in 0..2 {
            h.key_press(Key::Tab);
            h.run_steps(2);
        }
        h.key_press(Key::Enter);
        h.run_steps(2);
        assert_eq!(asked.borrow().len(), 1, "no second dialog");
        assert_eq!(docs_left(&h), Some(1), "Enter pressed the focused No");
    }

    #[test]
    fn saving_from_the_prompt_waits_for_the_save_dialog_then_closes() {
        use crate::{FileDialogAnswer, FileDialogReply};
        use egui_kittest::kittest::Queryable;
        use std::{cell::RefCell, rc::Rc};
        let written: Rc<RefCell<Vec<String>>> = Rc::default();
        let (w, waiting): (_, Rc<RefCell<Option<FileDialogReply>>>) = (written.clone(), Rc::default());
        let held = waiting.clone();
        let mut app = app_with_docs(1);
        make_dirty(&mut app, 0);
        app.services.export = Some(Box::new(|_: &prism_doc::Document, _: &str, _: &crate::ExportSettings| Ok((b"out".to_vec(), Vec::new()))));
        app.services.write = Some(Box::new(move |p: &str, _: &[u8]| {
            w.borrow_mut().push(p.to_string());
            Ok(())
        }));
        // A dialog the user takes their time with.
        app.services.file_dialog = Some(Box::new(move |_, _, reply| *held.borrow_mut() = Some(reply)));
        let mut h = prompt_for(app, "file.close", egui::os::OperatingSystem::Windows);
        let answer = |h: &mut Prompted, a: Option<FileDialogAnswer>| {
            waiting.borrow_mut().take().expect("the save dialog is open").send(a);
            h.run_steps(2);
        };
        // Cancelling the save dialog brings the prompt back.
        h.key_press(Key::Y);
        h.run_steps(3);
        assert!(h.state().file_dialog_open());
        assert!(h.query_by_label("(Y)es").is_none(), "the prompt waits behind the dialog");
        answer(&mut h, None);
        assert_eq!(docs_left(&h), Some(1));
        assert!(h.query_by_label("(Y)es").is_some());
        // Saving closes the document.
        h.key_press(Key::Y);
        h.run_steps(3);
        assert_eq!(h.state().session.documents().len(), 1, "still open while the dialog is");
        answer(&mut h, Some(FileDialogAnswer::SaveTo("/pics/kept.psd".into())));
        assert_eq!(*written.borrow(), ["/pics/kept.psd"]);
        assert!(h.state().discard.is_none());
        assert!(h.state().session.documents().is_empty());
    }

    #[path = "tiff_tests.rs"]
    mod tiff_tests;

    /// One frame with the window's close button pressed; the commands the guard sent.
    fn window_close_commands(app: &mut PrismApp) -> Vec<egui::ViewportCommand> {
        let mut info = egui::ViewportInfo::default();
        info.events.push(egui::ViewportEvent::Close);
        let mut input = egui::RawInput::default();
        input.viewports.insert(egui::ViewportId::ROOT, info);
        let mut out = egui::Context::default().run_ui(input, |ui| guard_window_close(app, ui.ctx()));
        out.textures_delta.clear();
        out.viewport_output.remove(&egui::ViewportId::ROOT).map(|o| o.commands).unwrap_or_default()
    }

    /// One frame with the window's close button pressed; whether the guard cancelled the close.
    fn press_window_close(app: &mut PrismApp) -> bool {
        let commands = &window_close_commands(app);
        let cancelled = commands.iter().any(|c| matches!(c, egui::ViewportCommand::CancelClose));
        assert_eq!(commands.iter().any(|c| matches!(c, egui::ViewportCommand::Focus)), cancelled);
        cancelled
    }

    #[test]
    fn window_close_is_cancelled_while_work_is_unsaved() {
        let mut app = app_with_docs(1);
        make_dirty(&mut app, 0);
        assert!(press_window_close(&mut app));
        assert!(app.discard.is_some());
    }

    #[test]
    fn unsaved_work_is_any_dirty_document_until_closing_is_confirmed() {
        let mut app = app_with_docs(2);
        assert!(!app.has_unsaved_work());
        make_dirty(&mut app, 1);
        assert!(app.has_unsaved_work(), "a dirty document that isn't the active one counts");
        app.allow_close = true;
        assert!(!app.has_unsaved_work());
    }

    #[test]
    fn window_close_goes_through_when_nothing_is_unsaved_or_it_was_confirmed() {
        let mut app = app_with_docs(1);
        assert!(!press_window_close(&mut app));
        make_dirty(&mut app, 0);
        app.allow_close = true;
        assert!(!press_window_close(&mut app));
        assert!(app.discard.is_none());
    }

    #[test]
    fn leaving_hides_the_window_at_once_but_asking_does_not() {
        let hides = |c: &[egui::ViewportCommand]| c.contains(&egui::ViewportCommand::Visible(false));
        let mut app = app_with_docs(1);
        assert!(hides(&window_close_commands(&mut app)), "nothing to ask about");
        make_dirty(&mut app, 0);
        assert!(!hides(&window_close_commands(&mut app)), "the prompt is up");
        app.discard = None;
        app.allow_close = true;
        assert!(hides(&window_close_commands(&mut app)), "answered");
        app.services.quit = Some(Box::new(|| {}));
        assert!(!hides(&window_close_commands(&mut app)), "the platform's quit closes it");
    }

    /// With a platform quit (macOS), leaving runs it and keeps the window open for it to close;
    /// unsaved work still asks first.
    #[test]
    fn leaving_runs_the_platform_quit_instead_of_closing_the_window() {
        use std::{cell::Cell, rc::Rc};
        let quits = Rc::new(Cell::new(0));
        let mut app = app_with_docs(1);
        let counted = quits.clone();
        app.services.quit = Some(Box::new(move || counted.set(counted.get() + 1)));
        // The close is cancelled for the quit to do it, with no prompt brought forward.
        let cancels_only = |c: &[egui::ViewportCommand]| {
            c.iter().any(|c| matches!(c, egui::ViewportCommand::CancelClose)) && !c.iter().any(|c| matches!(c, egui::ViewportCommand::Focus))
        };

        assert!(cancels_only(&window_close_commands(&mut app)), "the window stays for the quit to close");
        assert_eq!(quits.get(), 1);

        make_dirty(&mut app, 0);
        assert!(press_window_close(&mut app), "unsaved work asks first");
        assert_eq!(quits.get(), 1, "no quit while the prompt is up");
        assert!(app.discard.is_some());

        // Don't Save: the prompt confirms, and the close it sends quits.
        app.discard = None;
        app.allow_close = true;
        assert!(cancels_only(&window_close_commands(&mut app)));
        assert_eq!(quits.get(), 2);
    }
}
