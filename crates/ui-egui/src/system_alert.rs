//! Alerts drawn by the operating system. On macOS 26 and later that is the Liquid Glass alert, on
//! earlier versions the alert of their time.
//!
//! The platform shell shows one through [`Services::alert`](crate::Services::alert) as a sheet on a
//! Prism window and returns at once; the event loop keeps running (a modal loop inside winit's
//! event handler aborts the app, #673). The answer arrives through the [`AlertReply`]. Where there
//! is no such service the caller draws its own alert.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

/// The key that presses an alert's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKey {
    Return,
    Escape,
    /// ⌘ and this letter (lowercase).
    Command(char),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertButton {
    /// In the UI language.
    pub label: String,
    pub key: AlertKey,
}

/// A caution alert. Texts are in the UI language; the first button is the default one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertRequest {
    pub title: String,
    pub message: String,
    pub buttons: Vec<AlertButton>,
}

/// Hands the pressed button's index to the app and wakes it. `None`, or dropping it unanswered,
/// counts as Cancel.
pub struct AlertReply {
    tx: Sender<Option<usize>>,
    ctx: egui::Context,
}

impl AlertReply {
    pub fn send(self, button: Option<usize>) {
        // Nothing is waiting any more when the alert was taken down meanwhile.
        let _ = self.tx.send(button);
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

/// Takes the alert down unanswered.
pub type DismissAlert = Box<dyn FnOnce()>;
/// Shows an alert on a window and returns at once; `None` when it can't be shown.
pub type AlertFn = Box<dyn FnMut(&AlertRequest, Option<&crate::FileDialogParent>, AlertReply) -> Option<DismissAlert>>;

/// An alert that is up. Dropping it takes it down.
pub(crate) struct Shown {
    answer: Receiver<Option<usize>>,
    dismiss: Option<DismissAlert>,
}

impl Shown {
    pub(crate) fn new(show: &mut AlertFn, request: &AlertRequest, parent: Option<&crate::FileDialogParent>, ctx: &egui::Context) -> Option<Self> {
        let (tx, answer) = mpsc::channel();
        let dismiss = show(request, parent, AlertReply { tx, ctx: ctx.clone() })?;
        Some(Self { answer, dismiss: Some(dismiss) })
    }

    /// The user's answer, once there is one: the button's index, or `Some(None)` for none of them.
    pub(crate) fn poll(&mut self) -> Option<Option<usize>> {
        let answer = match self.answer.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Ok(answer) => answer,
            Err(TryRecvError::Disconnected) => None,
        };
        // It closes by itself.
        self.dismiss = None;
        Some(answer)
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        if let Some(dismiss) = self.dismiss.take() {
            dismiss();
        }
    }
}
