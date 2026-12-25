//! Prism's questions as the system's own alert (`Services::alert`): an `NSAlert`, which macOS 26 and
//! later draw in Liquid Glass (for a binary linked with the macOS 26 SDK or later) and earlier
//! versions in their own style. Safe AppKit calls only.
//!
//! Shown as a sheet, so Prism's event loop keeps running, like the file dialogs.

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSEventModifierFlags, NSModalResponse, NSWindow};
use objc2_foundation::NSString;
use prism_ui_egui::system_alert::{AlertKey, AlertReply, AlertRequest, DismissAlert};
use std::cell::Cell;

/// Show `request` on `parent`. `None` (the caller draws the alert itself) without a window.
pub fn show(request: &AlertRequest, parent: Option<&prism_ui_egui::FileDialogParent>, reply: AlertReply) -> Option<DismissAlert> {
    let mtm = MainThreadMarker::new()?;
    let window = ns_window(mtm, parent?)?;
    let alert = build(request, mtm);
    // The handler is called once; `Fn` blocks can't move out, so the reply waits in a cell.
    let reply = Cell::new(Some(reply));
    let handler = RcBlock::new(move |response: NSModalResponse| {
        if let Some(reply) = reply.take() {
            reply.send(button_index(response));
        }
    });
    alert.beginSheetModalForWindow_completionHandler(&window, Some(&handler));
    Some(Box::new(move || {
        let sheet = alert.window();
        if let Some(parent) = sheet.sheetParent() {
            parent.endSheet(&sheet);
        }
    }))
}

/// winit's window id is the address of its `NSWindow`.
fn ns_window(mtm: MainThreadMarker, window: &prism_ui_egui::FileDialogParent) -> Option<Retained<NSWindow>> {
    let id = u64::from(window.id());
    NSApplication::sharedApplication(mtm).windows().iter().find(|w| Retained::as_ptr(w).addr() as u64 == id)
}

/// The alert for `request`, not shown yet.
pub(crate) fn build(request: &AlertRequest, mtm: MainThreadMarker) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    // The caution sign, badged with Prism's icon.
    alert.setAlertStyle(NSAlertStyle::Critical);
    alert.setMessageText(&NSString::from_str(&request.title));
    alert.setInformativeText(&NSString::from_str(&request.message));
    for button in &request.buttons {
        let (key, modifiers) = match button.key {
            AlertKey::Return => ("\r".to_string(), NSEventModifierFlags::empty()),
            AlertKey::Escape => ("\u{1b}".to_string(), NSEventModifierFlags::empty()),
            AlertKey::Command(c) => (c.to_string(), NSEventModifierFlags::Command),
        };
        // Set explicitly: AppKit only knows the keys of the English "Cancel" and "Don't Save".
        let added = alert.addButtonWithTitle(&NSString::from_str(&button.label));
        added.setKeyEquivalent(&NSString::from_str(&key));
        added.setKeyEquivalentModifierMask(modifiers);
    }
    alert
}

/// The button a response stands for; `None` when the sheet ended without one.
fn button_index(response: NSModalResponse) -> Option<usize> {
    response.checked_sub(NSAlertFirstButtonReturn).and_then(|i| usize::try_from(i).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn responses_map_to_buttons_in_the_order_they_were_added() {
        assert_eq!(button_index(NSAlertFirstButtonReturn), Some(0));
        assert_eq!(button_index(NSAlertFirstButtonReturn + 2), Some(2));
        // `endSheet:` without a code, `NSModalResponseAbort`, and the extreme value.
        for ended in [0, -1001, isize::MIN] {
            assert_eq!(button_index(ended), None);
        }
    }
}
