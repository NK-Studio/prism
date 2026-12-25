//! The macOS system alert (`src/mac_alert.rs`) read back from AppKit, on the main thread
//! (`harness = false`): the texts, the buttons in order, and the keys that press them, which AppKit
//! sets by itself only for the English "Cancel" and "Don't Save". Nothing is shown on screen.

#[cfg(target_os = "macos")]
#[path = "../src/mac_alert.rs"]
#[allow(unused_imports, dead_code)]
mod mac_alert;

#[cfg(target_os = "macos")]
fn main() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSEventModifierFlags};
    use prism_ui_egui::system_alert::{AlertButton, AlertKey, AlertRequest};

    let mtm = MainThreadMarker::new().expect("harness = false runs on the main thread");
    let _app = NSApplication::sharedApplication(mtm);
    let button = |label: &str, key| AlertButton { label: label.into(), key };
    let request = AlertRequest {
        title: "저장하지 않은 변경 사항".into(),
        message: "저장할까요?".into(),
        buttons: vec![button("저장", AlertKey::Return), button("저장 안 함", AlertKey::Command('d')), button("취소", AlertKey::Escape)],
    };
    let alert = mac_alert::build(&request, mtm);
    alert.layout();
    assert_eq!(alert.messageText().to_string(), request.title);
    assert_eq!(alert.informativeText().to_string(), request.message);
    let buttons: Vec<_> = alert.buttons().iter().map(|b| (b.title().to_string(), b.keyEquivalent().to_string(), b.keyEquivalentModifierMask())).collect();
    let none = NSEventModifierFlags::empty();
    let want = [("저장", "\r", none), ("저장 안 함", "d", NSEventModifierFlags::Command), ("취소", "\u{1b}", none)];
    assert_eq!(buttons, want.map(|(label, key, modifiers)| (label.to_string(), key.to_string(), modifiers)));
    println!("mac_alert_appkit: ok");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
