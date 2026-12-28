//! History for numbers typed in a slider's field: every keystroke is applied, so the canvas and a
//! save follow it, but one typing session (focus to Enter, Tab or click-away) is one history step.
//! Esc, or typing the old value again, takes that step back out.
//!
//! [`crate::widgets::typed`] says what the field did; [`keep`] applies a keystroke and [`end`]
//! undoes the session.

use serde_json::{Value, json};

use crate::PrismApp;

/// The running typing session of one coalescing key.
#[derive(Clone, Default)]
struct Session {
    /// The field's session number.
    n: u64,
    /// Command and params that put the old value back.
    restore: (String, Value),
    /// The history step is this session's own (not one an earlier edit with the same key began).
    own_step: bool,
    /// The document's saved revision, if it had no unsaved changes when the typing began.
    saved: Option<u64>,
}

/// The coalescing key of typing session `n` in the field `field` names.
pub fn key(field: &str, n: u64) -> String {
    format!("typed-{field}:{n}")
}

fn slot(key: &str) -> egui::Id {
    egui::Id::new(("typed-edit", key))
}

/// Run `cmd` with `params` as part of typing session `n`, coalescing under `key`. `restore` are
/// the params that set the value from before this edit; the session's first one is remembered.
pub fn keep(app: &mut PrismApp, ctx: &egui::Context, n: u64, key: &str, cmd: &str, mut params: Value, restore: Value) -> Result<Value, String> {
    let running = ctx.data(|d| d.get_temp::<Session>(slot(key))).is_some_and(|s| s.n == n);
    if !running && let Some(st) = app.session.active() {
        let own_step = st.coalesce.as_deref() != Some(key);
        let saved = (!st.is_dirty()).then_some(st.saved_revision);
        ctx.data_mut(|d| d.insert_temp(slot(key), Session { n, restore: (cmd.to_owned(), restore), own_step, saved }));
    }
    params["coalesce"] = json!(key);
    app.run(cmd, params)
}

/// Typing session `n` ended on the value it began with: drop its history step, or put the value
/// back with an edit when the step isn't its own or another edit followed it.
pub fn end(app: &mut PrismApp, ctx: &egui::Context, n: u64, key: &str) -> Result<(), String> {
    let Some(s) = ctx.data_mut(|d| d.remove_temp::<Session>(slot(key))).filter(|s| s.n == n) else {
        return Ok(());
    };
    let latest = app.session.active().is_some_and(|st| st.coalesce.as_deref() == Some(key) && st.history.can_undo());
    if !(s.own_step && latest) {
        let (cmd, mut params) = s.restore;
        params["coalesce"] = json!(key);
        return app.run(&cmd, params).map(|_| ());
    }
    app.run("edit.undo", json!({}))?;
    if let Some(st) = app.session.active_mut() {
        st.history.clear_redo();
        // Saved while typing: the file has the typed value, so the document differs from it.
        if s.saved == Some(st.saved_revision) {
            st.saved_revision = st.revision;
        }
    }
    Ok(())
}
