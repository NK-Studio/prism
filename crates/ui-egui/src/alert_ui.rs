//! Photoshop-style alerts: an edit the target layer can't take is answered with a small dialog
//! ("Could not use the ellipse tool because the content of the layer is not directly editable.")
//! rather than only a line in the status bar, and a selection command that leaves nothing selected
//! warns. What is refused, and the wording, is the engine's ([`prism_engine::refusal`]); this
//! module shows it. Measured behaviour: `docs/refusal-messages.md`.
//!
//! An alert is an ordinary dialog in the UI state (`ui.inspect` shows it, `ui.dialog.confirm` and
//! `ui.dialog.cancel` answer it). `engine.execute` is programmatic: it gets the message as its
//! error and never opens one ([`quietly`]).

use prism_engine::channel_cmds::ChannelTarget;
use prism_engine::refusal;
use serde_json::{Map, Value, json};

use crate::PrismApp;
use crate::state::{DialogKind, Tool};

const MARK: &str = "__alert";
/// "Don't show again" of the alert that has one, and the preference it sets.
const DONT_SHOW: &str = "dontShowAgain";
const NO_PIXELS_PREF: &str = "alert.noPixelsSelected";

const NO_PIXELS: &str = "Warning: No pixels are selected.";
const FAINT: &str = "Warning: No pixels are more than 50% selected. The selection edges will not be visible.";
const BACKGROUND: &str = "The currently selected layer is a Background layer. You cannot move a Background layer, or change its stacking order, blending mode, or opacity.\n\nHowever, you can convert it to a normal layer, and then change any of these attributes.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Refused,
    Warning,
    /// Dragging the Background with the Move tool: OK converts it to a normal layer.
    Background,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Refused => "refused",
            Kind::Warning => "warning",
            Kind::Background => "background",
        }
    }

    fn of(f: &Map<String, Value>) -> Option<Kind> {
        let k = f.get(MARK)?.as_str()?;
        [Kind::Refused, Kind::Warning, Kind::Background].into_iter().find(|x| x.key() == k)
    }
}

fn open(app: &mut PrismApp, kind: Kind, message: &str) {
    if app.alerts_muted || app.ui.dialogs.iter().any(|d| owns(&d.fields)) {
        return;
    }
    let mut f = Map::new();
    f.insert(MARK.into(), json!(kind.key()));
    f.insert("__label".into(), json!("Prism"));
    f.insert("message".into(), json!(message));
    app.ui.open_dialog(DialogKind::Command, f);
}

/// Is this dialog an alert?
pub fn owns(fields: &Map<String, Value>) -> bool {
    fields.contains_key(MARK)
}

/// Run `f` without opening alerts; its errors still reach the caller and the status bar.
pub(crate) fn quietly<R>(app: &mut PrismApp, f: impl FnOnce(&mut PrismApp) -> R) -> R {
    let was = std::mem::replace(&mut app.alerts_muted, true);
    let r = f(app);
    app.alerts_muted = was;
    r
}

/// Alert about a failed command when its message is a refusal; any other error stays in the
/// status bar.
pub(crate) fn report(app: &mut PrismApp, error: &str) {
    if refusal::split(error).is_some() {
        open(app, Kind::Refused, error);
    }
}

/// Refuse an edit: the alert, and the same text in the status bar.
pub(crate) fn refuse(app: &mut PrismApp, message: String) {
    open(app, Kind::Refused, &message);
    app.ui.status = message;
    app.ui.status_error = true;
}

/// `error` saying it was `action` that could not be done.
pub(crate) fn reworded(error: &str, action: &str) -> String {
    refusal::split(error).map_or_else(|| error.to_string(), |(_, why)| refusal::text(action, why))
}

/// The command that tells whether a press with `tool` is refused, with the params that name it.
fn tool_command(app: &PrismApp, tool: Tool) -> Option<(&'static str, Value)> {
    let o = &app.ui.tool_options;
    let id = match tool {
        Tool::Move => "layer.translate",
        Tool::Brush => "paint.stroke",
        Tool::Eraser => return Some(("paint.stroke", json!({"erase": true}))),
        Tool::Pencil => "paint.pencil",
        Tool::MixerBrush => "paint.mixerBrush",
        Tool::BackgroundEraser => "paint.backgroundEraser",
        Tool::MagicEraser => "paint.magicEraser",
        Tool::PaintBucket => "paint.bucket",
        // The live Gradient makes a new Gradient Fill layer above the target, which Photoshop
        // allows over a hidden layer; only the classic one paints the target itself, as does the
        // live one into a mask or channel (`gradient_ui::live_mode`).
        Tool::Gradient if o.gradient_classic || (app.ui.tool == Tool::Gradient && !crate::gradient_ui::live_mode(app)) => "paint.gradient",
        Tool::CloneStamp => "paint.cloneStamp",
        Tool::PatternStamp => "paint.patternStamp",
        Tool::Healing => "paint.healingBrush",
        Tool::SpotHealing => "paint.spotHealing",
        Tool::RedEye => "paint.redEye",
        Tool::HistoryBrush => "paint.historyBrush",
        Tool::Blur => "paint.blur",
        Tool::Sharpen => "paint.sharpen",
        Tool::Smudge => "paint.smudge",
        Tool::Dodge => "paint.dodge",
        Tool::Burn => "paint.burn",
        Tool::Sponge => "paint.sponge",
        Tool::MagicWand => return Some(("select.magicWand", json!({"sampleAllLayers": o.sample_all_layers}))),
        Tool::QuickSelection => return Some(("select.quick", json!({"sampleAllLayers": o.sample_all_layers}))),
        _ => return None,
    };
    Some((id, json!({})))
}

/// Why a press with `tool` must not start: the engine would refuse its command, and refusing the
/// press keeps the live stroke from drawing first.
pub(crate) fn press(app: &PrismApp, tool: Tool) -> Option<String> {
    // Checked ahead of the layer, as in Photoshop.
    if matches!(tool, Tool::CloneStamp | Tool::Healing) && crate::retouch_ui::clone_params(app).is_none() {
        return Some(no_source(tool).into());
    }
    let (id, mut p) = tool_command(app, tool)?;
    // The layer mask, an alpha channel or the Quick Mask when targeted.
    if id.starts_with("paint.")
        && let Some(o) = p.as_object_mut()
    {
        o.insert("target".into(), crate::canvas::paint_target(app));
    }
    refusal::press_refusal(&app.session, id, &p)
}

/// A clone or healing stroke without a source point. Option-click on the Mac.
pub(crate) fn no_source(tool: Tool) -> &'static str {
    match (tool, cfg!(target_os = "macos")) {
        (Tool::Healing, false) => "Alt-click to define a source point to be used to repair the image.",
        (Tool::Healing, true) => "Option-click to define a source point to be used to repair the image.",
        (_, false) => "Could not use the clone stamp tool because the area to clone has not been defined (Alt-click to define a source point).",
        (_, true) => "Could not use the clone stamp tool because the area to clone has not been defined (Option-click to define a source point).",
    }
}

/// The Move tool dragged the Background: offer to convert it. False when the active layer isn't
/// a Background by itself.
pub(crate) fn background(app: &mut PrismApp) -> bool {
    let Some(st) = app.session.active() else { return false };
    let alone = st.selected_layers().len() == 1;
    if !alone || !st.active_layer.and_then(|id| st.doc.layer(id)).is_some_and(prism_engine::extra_cmds::is_background) {
        return false;
    }
    open(app, Kind::Background, BACKGROUND);
    app.ui.status = refusal::text("use the move tool", refusal::LOCKED);
    app.ui.status_error = true;
    true
}

/// Filters that work from the layer's own pixels, so an empty layer gives them nothing to do.
/// (The Render filters make pixels.)
const FILTERS: [&str; 7] = ["blur", "blurGallery", "noise", "sharpen", "stylize", "pixelate", "distort"];

/// Why `id`, chosen from a menu, has nothing to work on: the target layer, or the selected part of
/// it, is empty. The engine runs such a command as a no-op, so scripts and actions don't stop.
pub(crate) fn nothing_to_edit(app: &PrismApp, id: &str) -> Option<String> {
    let adjustment = (id.starts_with("image.adjustments.") && id != "image.adjustments.hdrToning")
        || matches!(id, "image.autoTone" | "image.autoContrast" | "image.autoColor");
    let filter = id.strip_prefix("filter.").and_then(|r| r.split_once('.')).is_some_and(|(menu, _)| FILTERS.contains(&menu));
    if !(adjustment || filter) || crate::canvas::paint_target(app) != json!("pixels") {
        return None;
    }
    let st = app.session.active()?;
    if matches!(st.channel_view.target, ChannelTarget::Alpha(_)) {
        return None;
    }
    let prism_doc::LayerContent::Raster(surf) = &st.doc.layer(st.active_layer?)?.content else { return None };
    if !surf.format().alpha {
        return None;
    }
    let content = surf.content_bounds();
    if filter {
        let label = prism_engine::commands::find(id)?.label.trim_end_matches('…');
        return content.is_empty().then(|| refusal::text(&format!("complete the {label} command"), refusal::EMPTY_AREA));
    }
    let area = st.doc.selection.as_ref().map(|m| m.content_bounds());
    let reason = match area {
        None if content.is_empty() => refusal::EMPTY_LAYER,
        Some(a) if a.intersect(&content).is_empty() => refusal::EMPTY_AREA,
        _ => return None,
    };
    let action = if id == "image.adjustments.equalize" { "complete the Equalize command" } else { refusal::COMMAND };
    Some(refusal::text(action, reason))
}

/// Commands that answer an emptied selection with a warning.
fn selects(id: &str) -> bool {
    id.starts_with("select.modify.")
        || matches!(
            id,
            "select.inverse" | "select.rect" | "select.lasso" | "select.magneticLasso" | "select.magicWand" | "select.colorRange" | "select.refineEdge"
        )
}

/// After selection command `id`: warn when it left nothing selected, or a selection so faint that
/// its edges don't show.
pub(crate) fn after_command(app: &mut PrismApp, id: &str) {
    if app.alerts_muted || !selects(id) || app.session.has_jobs() {
        return;
    }
    let Some(st) = app.session.active() else { return };
    match st.doc.selection.as_ref().map(strongest) {
        Some(k) if k > 0.5 => {}
        Some(k) if k > 0.0 => open(app, Kind::Warning, FAINT),
        _ if app.session.prefs().dialogs.contains_key(NO_PIXELS_PREF) => {}
        _ => open(app, Kind::Warning, NO_PIXELS),
    }
}

/// The preferences of the dialogs that can be told not to show again.
const SILENCED: [&str; 2] = [NO_PIXELS_PREF, crate::csp_download_ui::GUIDE_PREF];

/// Was a dialog told not to show again?
pub(crate) fn any_silenced(app: &PrismApp) -> bool {
    SILENCED.iter().any(|key| app.session.prefs().dialogs.contains_key(*key))
}

/// Preferences › General › Reset All Warning Dialogs: show them all again.
pub(crate) fn reset_silenced(app: &mut PrismApp) {
    app.session.prefs.edit(|p| p.dialogs.retain(|key, _| !SILENCED.contains(&key.as_str())));
}

/// How selected the most selected pixel is; stops at the first one past 50%.
fn strongest(sel: &prism_raster::Surface) -> f32 {
    let b = sel.content_bounds();
    let mut max = 0.0f32;
    let mut y = b.y0;
    while y < b.y1 {
        let to = y.saturating_add(64).min(b.y1);
        for v in sel.read_region(prism_geom::Rect::new(b.x0, y, b.x1, to)) {
            max = max.max(v);
        }
        if max > 0.5 {
            break;
        }
        y = to;
    }
    max
}

/// `message` in the UI language: whole, or put together from its action and reason.
pub fn shown(message: &str) -> String {
    let lang = crate::i18n::current();
    if crate::i18n::has(lang, message) {
        return crate::i18n::t(message).to_string();
    }
    translated(message).unwrap_or_else(|| message.to_string())
}

fn translated(message: &str) -> Option<String> {
    let lang = crate::i18n::current();
    const TEMPLATE: &str = "Could not {action} because {reason}.";
    if !crate::i18n::has(lang, TEMPLATE) {
        return None;
    }
    // A part without a translation would mix languages: keep the message whole instead.
    let part = |s: &str| {
        let t = crate::i18n::tr_ctx(lang, "refusal", s);
        (t != s).then(|| t.to_string())
    };
    let (action, reason) = refusal::split(message)?;
    let action = part(action).or_else(|| {
        let name = action.strip_prefix("complete the ")?.strip_suffix(" command")?;
        Some(crate::i18n::fmt(&part("complete the {name} command")?, &[("name", command_label(name))]))
    })?;
    let reason = part(reason).or_else(|| {
        let name = reason.strip_prefix("the layer \"")?.strip_suffix("\" is locked")?;
        Some(crate::i18n::fmt(&part("the layer \"{name}\" is locked")?, &[("name", name)]))
    })?;
    Some(crate::i18n::fmt(crate::i18n::t(TEMPLATE), &[("action", &action), ("reason", &reason)]))
}

/// A menu command's name in the UI language (menus catalogue it with or without its "…").
fn command_label(name: &str) -> &str {
    let lang = crate::i18n::current();
    if crate::i18n::has(lang, name) {
        return crate::i18n::t(name);
    }
    let dots = format!("{name}…");
    if !crate::i18n::has(lang, &dots) {
        return name;
    }
    // The catalogue's text lives as long as the program; the key doesn't.
    prism_engine::command_specs().iter().find(|c| c.label == dots).map_or(name, |c| crate::i18n::t(c.label).trim_end_matches('…'))
}

/// The alert's body: the message with a mark, and "Don't show again" where Photoshop offers it.
pub fn body(ui: &mut egui::Ui, f: &mut Map<String, Value>) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let kind = Kind::of(f).unwrap_or(Kind::Refused);
    let text = shown(f.get("message").and_then(Value::as_str).unwrap_or_default());
    ui.set_width(WIDTH);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
        if kind == Kind::Refused {
            // A crossed red disc.
            let (c, d) = (r.center(), 5.5);
            ui.painter().circle_filled(c, 14.0, t.danger);
            for s in [egui::vec2(d, d), egui::vec2(d, -d)] {
                ui.painter().line_segment([c - s, c + s], egui::Stroke::new(2.5, egui::Color32::WHITE));
            }
        } else {
            crate::icons::paint(ui, r, "triangle-alert", 30.0, t.warning);
        }
        ui.vertical(|ui| {
            ui.add_space(6.0);
            ui.add(egui::Label::new(egui::RichText::new(text).color(t.text).size(13.0)).wrap());
            if kind == Kind::Warning && f.get("message").and_then(Value::as_str) == Some(NO_PIXELS) {
                ui.add_space(8.0);
                let mut on = f.get(DONT_SHOW).and_then(Value::as_bool).unwrap_or(false);
                if crate::widgets::checkbox(ui, &mut on, tl!("Don't show again")).clicked() {
                    f.insert(DONT_SHOW.into(), json!(on));
                }
            }
        });
    });
    ui.add_space(6.0);
}

const WIDTH: f32 = 400.0;

/// The button row: the OK label, and the Cancel label where there is a choice.
pub fn buttons(f: &Map<String, Value>) -> (&'static str, Option<&'static str>) {
    match Kind::of(f) {
        Some(Kind::Background) => (tl!("Convert to Normal Layer"), Some(tl!("Cancel"))),
        _ => (tl!("OK"), None),
    }
}

/// OK.
pub fn confirm(app: &mut PrismApp, f: &Map<String, Value>) -> Result<Value, String> {
    if Kind::of(f) == Some(Kind::Background) {
        return app.run("layer.new.layerFromBackground", json!({}));
    }
    if f.get(DONT_SHOW).and_then(Value::as_bool) == Some(true) {
        app.session.prefs.edit(|p| p.dialogs.insert(NO_PIXELS_PREF.into(), json!(false)));
    }
    Ok(Value::Null)
}

#[cfg(test)]
#[path = "alert_ui_tests.rs"]
mod tests;
