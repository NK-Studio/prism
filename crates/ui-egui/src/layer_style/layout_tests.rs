//! The Layer Style dialog's layout: nothing leaves its box, whatever the language or page.

use egui_kittest::Harness;
use prism_engine::prefs::UiFontSize;
use serde_json::json;

use super::*;

fn app() -> PrismApp {
    let mut session = prism_engine::Session::new();
    session.execute("file.new", json!({"width": 64, "height": 64})).unwrap();
    session.execute("layer.new.layer", json!({})).unwrap();
    PrismApp::new(session, crate::Services::default())
}

/// The dialog open on a drop shadow, with every page in its list, at `size`.
fn dialog(size: UiFontSize) -> (Harness<'static, PrismApp>, Vec<String>) {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_pixels_per_point(1.5)
        .build_ui_state(|ui, app| crate::dialogs::show(app, ui.ctx()), app());
    PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ProMedium);
    crate::theme::set_ui_font_size(&h.ctx, size);
    open(h.state_mut(), Some("dropShadow")).unwrap();
    h.run_steps(8);
    let pages = add_every_page(&mut h.state_mut().ui.dialogs[0].fields);
    (h, pages)
}

/// Every plain shape of the frame, groups opened.
fn shapes(h: &Harness<'static, PrismApp>) -> Vec<egui::Shape> {
    fn flat(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flat(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| flat(&s.shape, &mut out));
    out
}

/// No page's text crosses a frame's side, and no page makes the dialog wider than its title band:
/// in both languages, at every UI font size (1.6.1: Korean at Medium ran Reset to Default and
/// "Soften" over the frames, widened the window and left the title band short).
#[test]
fn text_stays_inside_the_frames_at_every_font_size() {
    let mut bad = Vec::new();
    for code in ["en", "ko"] {
        let _language = crate::i18n::language_scope(crate::i18n::Lang::from_code(code).unwrap());
        for size in [UiFontSize::Tiny, UiFontSize::Small, UiFontSize::Medium, UiFontSize::Large] {
            let (mut h, pages) = dialog(size);
            for page in &pages {
                h.state_mut().ui.dialogs[0].fields.insert("selected".into(), json!(page));
                h.run_steps(4);
                let shapes = shapes(&h);
                let at = format!("{code} {size:?} {page}");
                let frame = crate::dialogs::rects(&h.ctx)[0];
                let band = shapes
                    .iter()
                    .filter_map(|s| match s {
                        egui::Shape::LineSegment { points: [a, b], .. } if a.y == b.y => Some((b.x - a.x).abs()),
                        _ => None,
                    })
                    .fold(0.0, f32::max);
                if (frame.width() - band).abs() > 3.0 {
                    bad.push(format!("{at}: the title band is {band} wide in a dialog of {}", frame.width()));
                }
                let content = page_content_height(&h.ctx).unwrap();
                if content > page_h(&h.ctx) + 0.5 {
                    bad.push(format!("{at}: scrolls, {content} tall"));
                }
                for s in &shapes {
                    let egui::Shape::LineSegment { points: [a, b], .. } = s else { continue };
                    // The sides of the list, the page and its boxes.
                    if a.x != b.x || (a.y - b.y).abs() < 30.0 {
                        continue;
                    }
                    let (top, bottom) = (a.y.min(b.y), a.y.max(b.y));
                    for t in &shapes {
                        let egui::Shape::Text(t) = t else { continue };
                        let ink = t.visual_bounding_rect();
                        if ink.left() < a.x + 1.0 && ink.right() > a.x - 1.0 && ink.center().y > top && ink.center().y < bottom {
                            bad.push(format!("{at}: {:?} {ink:?} crosses the frame at x {}", t.galley.text(), a.x));
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} problems:\n{}", bad.len(), bad.join("\n"));
}

/// The tallest page fits without scrolling at every UI font size and display scale: each rounds
/// its rows to pixels in its own way.
#[test]
fn blending_options_fits_at_every_display_scale() {
    let mut bad = Vec::new();
    for code in ["en", "ko"] {
        let _language = crate::i18n::language_scope(crate::i18n::Lang::from_code(code).unwrap());
        for size in [UiFontSize::Tiny, UiFontSize::Small, UiFontSize::Medium, UiFontSize::Large] {
            for ppp in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5] {
                let (mut h, _) = dialog(size);
                h.state_mut().ui.dialogs[0].fields.insert("selected".into(), json!(BLENDING));
                h.ctx.set_pixels_per_point(ppp);
                h.run_steps(1);
                // Room for the whole dialog (a new scale had shrunk the screen with it).
                h.set_size(egui::vec2(1400.0, 1000.0));
                h.run_steps(6);
                assert_eq!(h.ctx.pixels_per_point(), ppp);
                let (content, page) = (page_content_height(&h.ctx).unwrap(), page_h(&h.ctx));
                if content > page + 0.5 {
                    bad.push(format!("{code} {size:?} at {ppp}: {content} in {page}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// On a screen too short for the dialog the page and the list scroll: OK and the window's bottom
/// edge stay on it.
#[test]
fn a_short_screen_scrolls_the_page_instead_of_losing_the_bottom() {
    let (mut h, pages) = dialog(UiFontSize::Large);
    h.set_size(egui::vec2(1200.0, 600.0));
    h.state_mut().ui.dialogs[0].fields.insert("selected".into(), json!(pages[1]));
    h.run_steps(6);
    let frame = crate::dialogs::rects(&h.ctx)[0];
    assert!(frame.height() <= 600.0, "{frame:?}");
    assert!(page_content_height(&h.ctx).unwrap() > page_h(&h.ctx), "the page scrolls");
}

/// Run explicitly for visual QA: every page in English and Korean, at each UI font size.
#[test]
#[ignore = "writes target/layer-style-dialog/*.png for visual inspection"]
fn write_layer_style_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/layer-style-dialog");
    std::fs::create_dir_all(&out).unwrap();
    for (code, size) in [
        ("ko", UiFontSize::Medium),
        ("ko", UiFontSize::Small),
        ("ko", UiFontSize::Large),
        ("ko", UiFontSize::Tiny),
        ("en", UiFontSize::Small),
        ("en", UiFontSize::Large),
    ] {
        let _language = crate::i18n::language_scope(crate::i18n::Lang::from_code(code).unwrap());
        let mut h = Harness::builder()
            .with_size(egui::vec2(1120.0, 800.0))
            .with_pixels_per_point(1.5)
            .wgpu()
            .build_ui_state(|ui, app| crate::dialogs::show(app, ui.ctx()), app());
        PrismApp::setup_context(&h.ctx, crate::theme::ThemeKind::ProMedium);
        crate::theme::set_ui_font_size(&h.ctx, size);
        open(h.state_mut(), Some("dropShadow")).unwrap();
        h.run_steps(8);
        let pages = add_every_page(&mut h.state_mut().ui.dialogs[0].fields);
        for (i, page) in pages.iter().enumerate() {
            h.state_mut().ui.dialogs[0].fields.insert("selected".into(), json!(page));
            h.run_steps(4);
            h.render().unwrap().save(out.join(format!("{code}-{size:?}-{i:02}.png"))).unwrap();
        }
    }
}
