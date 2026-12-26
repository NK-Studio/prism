//! macOS: a dialog's dropdown as a native popup menu (`prism_ui_egui::native_list`), an `NSMenu`
//! with the current item over the box, as a Mac pop-up button's is. All safe objc2 calls.
//!
//! The menu runs a tracking loop of its own, so it opens from the main queue, outside winit's
//! event handler (which must not be re-entered), and replies when it closes.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSControlStateValueOff, NSControlStateValueOn, NSMenu, NSMenuItem, NSScreen};
use objc2_foundation::{NSPoint, NSString};
use prism_ui_egui::native_list::{PopupListFn, Request};

pub fn service() -> PopupListFn {
    Box::new(|request, reply| {
        dispatch2::DispatchQueue::main().exec_async(move || reply(show(&request)));
    })
}

/// Where the menu goes, in AppKit's screen points (the origin at the bottom left of the first
/// screen, y up): the box's top left.
fn location(request: &Request, first_screen_height: f64) -> Option<NSPoint> {
    let at = request.at.min.to_vec2() * request.zoom;
    at.is_finite().then(|| NSPoint::new(f64::from(at.x), first_screen_height - f64::from(at.y)))
}

fn show(request: &Request) -> Option<usize> {
    let Some(mtm) = MainThreadMarker::new() else {
        log::warn!("popup menu: the main queue ran off the main thread");
        return None;
    };
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for (i, label) in request.items.iter().enumerate() {
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(label));
        item.setState(if request.selected == Some(i) { NSControlStateValueOn } else { NSControlStateValueOff });
        item.setEnabled(true);
        menu.addItem(&item);
    }
    menu.setMinimumWidth(f64::from(request.at.width() * request.zoom));
    // Prism's theme, not the system's: a dark list over a dark dialog on a light Mac too.
    let name = if request.dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" };
    menu.setAppearance(NSAppearance::appearanceNamed(&NSString::from_str(name)).as_deref());
    let height = NSScreen::screens(mtm).firstObject()?.frame().size.height;
    let selected = request.selected.and_then(|i| isize::try_from(i).ok()).filter(|i| *i < menu.numberOfItems()).and_then(|i| menu.itemAtIndex(i));
    if !menu.popUpMenuPositioningItem_atLocation_inView(selected.as_deref(), location(request, height)?, None) {
        return None;
    }
    usize::try_from(menu.indexOfItem(&*menu.highlightedItem()?)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(x: f32, y: f32, zoom: f32) -> Request {
        let at = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(170.0, 24.0));
        Request { items: vec!["Normal".into()], selected: Some(0), at, zoom, pixels_per_point: 2.0 * zoom, dark: true }
    }

    #[test]
    fn the_menu_goes_to_the_box_in_appkits_coordinates() {
        let p = location(&request(2553.0, 461.0, 1.0), 1080.0).unwrap();
        assert_eq!((p.x, p.y), (2553.0, 619.0));
        // Zoomed: egui points are larger than the desktop's.
        let p = location(&request(100.0, 200.0, 1.5), 1080.0).unwrap();
        assert_eq!((p.x, p.y), (150.0, 780.0));
        assert!(location(&request(f32::NAN, 0.0, 1.0), 1080.0).is_none());
    }
}
