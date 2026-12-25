//! The Magic Wand's options bar, as Photoshop 2026 lays it out: selection mode, Sample Size,
//! Tolerance, Anti-alias, Contiguous, Sample All Layers, Select Subject (with its processing
//! menu) and Select and Mask.

use egui::{Sense, vec2};
use prism_algo::selection::WAND_SAMPLE_SIZES;
use serde_json::json;

use crate::PrismApp;
use crate::panels::{opt_label, scrub_label, selection_mode_buttons};
use crate::theme::Tokens;
use crate::widgets::{self, bar_checkbox};
use crate::{icons, menus};

/// Photoshop's Sample Size names, in the order of [`WAND_SAMPLE_SIZES`].
const SIZE_NAMES: [&str; 7] = ["Point Sample", "3 x 3 Average", "5 x 5 Average", "11 x 11 Average", "31 x 31 Average", "51 x 51 Average", "101 x 101 Average"];

/// Extra room between the checkboxes, so each tick reads with its own label.
const CHECK_GAP: f32 = 5.0;

pub fn options_bar(app: &mut PrismApp, ui: &mut egui::Ui) {
    selection_mode_buttons(app, ui);
    widgets::vline(ui, 22.0);
    let o = &mut app.ui.tool_options;
    // A setting saved by hand or by another version: fall back rather than fail every click.
    if !WAND_SAMPLE_SIZES.contains(&o.sample_size) {
        o.sample_size = 1;
    }
    opt_label(ui, tl!("Sample Size"));
    let sizes: Vec<(u32, &str)> = WAND_SAMPLE_SIZES.into_iter().zip(SIZE_NAMES).collect();
    ui.scope(|ui| {
        widgets::dropdown(ui, "wand-sample-size", &mut o.sample_size, &sizes, 112.0);
    })
    .response
    .on_hover_text(tl!("Size of the area whose colours a click picks up"));
    let label = opt_label(ui, tl!("Tolerance"));
    let dragged = scrub_label(ui, &label, &mut o.tolerance, &(0.0..=255.0));
    let field = widgets::value_field(ui, &mut o.tolerance, 0.0..=255.0, "", 48.0).on_hover_text(tl!("How far a colour may be from the clicked one"));
    // Whole levels only, as Photoshop's field.
    if (dragged || field.changed()) && o.tolerance.is_finite() {
        o.tolerance = o.tolerance.round().clamp(0.0, 255.0);
    }
    bar_checkbox(ui, &mut o.anti_alias, tl!("Anti-alias")).on_hover_text(tl!("Softens the edge of the selection"));
    ui.add_space(CHECK_GAP);
    bar_checkbox(ui, &mut o.contiguous, tl!("Contiguous")).on_hover_text(tl!("Selects only pixels connected to the click"));
    ui.add_space(CHECK_GAP);
    bar_checkbox(ui, &mut o.sample_all_layers, tl!("Sample All Layers")).on_hover_text(tl!("Samples colours from all visible layers"));
    widgets::vline(ui, 22.0);
    select_subject(app, ui);
    widgets::vline(ui, 22.0);
    if widgets::secondary_button(ui, tl!("Select and Mask…"), 0.0).clicked() {
        let _ = menus::invoke(app, ui.ctx(), "select.selectAndMask", json!({}));
    }
}

/// The Select Subject button and the ▾ beside it that picks where it is processed. Prism has no
/// cloud service, so that choice is shown greyed.
fn select_subject(app: &mut PrismApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let has_document = app.session.is_enabled("select.subject");
    ui.add_enabled_ui(has_document, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if widgets::secondary_button(ui, tl!("Select Subject"), 0.0).clicked() {
            let _ = app.run("select.subject", json!({}));
        }
        let height = ui.spacing().interact_size.y.max(24.0);
        let (rect, arrow) = ui.allocate_exact_size(vec2(22.0, height), Sense::click());
        widgets::button_face(ui, rect, &arrow, false);
        icons::paint(ui, rect, "chevron-down", 12.0, if arrow.hovered() { t.text } else { t.text_dim });
        arrow.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tl!("Select Subject Processing")));
        let arrow = arrow.on_hover_text(tl!("Select Subject Processing"));
        egui::Popup::menu(&arrow).show(|ui| {
            ui.set_min_width(170.0);
            ui.label(egui::RichText::new(tl!("Select Subject Processing")).small().color(t.text_dim));
            let _ = ui.radio(true, tl!("Device"));
            ui.add_enabled(false, egui::RadioButton::new(false, tl!("Cloud"))).on_disabled_hover_text(tl!("Prism processes images on this computer only"));
        });
    });
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, Rect, accesskit::Role, vec2};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;

    use crate::PrismApp;
    use crate::state::Tool;

    fn harness() -> Harness<'static, PrismApp> {
        let mut session = prism_engine::Session::new();
        session.execute("file.new", json!({"width": 400, "height": 300})).unwrap();
        let mut h = Harness::builder().with_size(vec2(1440.0, 900.0)).with_max_steps(64).build_eframe(move |cc| {
            PrismApp::setup_context(&cc.egui_ctx, Default::default());
            PrismApp::new(session, crate::Services::default())
        });
        h.state_mut().ui.tool = Tool::MagicWand;
        h.run_steps(8);
        h
    }

    fn named(n: &egui_kittest::Node<'_>, label: &str) -> bool {
        // egui publishes a plain label's text as its value, a button's as its name.
        n.accesskit_node().label().or_else(|| n.accesskit_node().value()).is_some_and(|l| l == label)
    }

    /// The topmost node with this role and label (the options bar sits above every panel).
    fn node(h: &Harness<'_, PrismApp>, label: &str, role: Role) -> Rect {
        h.query_all_by_role(role)
            .filter(|n| named(n, label))
            .map(|n| n.rect())
            .min_by(|a, b| a.top().total_cmp(&b.top()))
            .unwrap_or_else(|| panic!("no {role:?} {label}"))
    }

    /// The Sample Size list: the combo box in the options bar's row (the menu bar has its own).
    fn size_box(h: &Harness<'_, PrismApp>) -> Rect {
        let row = node(h, "Sample Size:", Role::Label).center().y;
        h.query_all_by_role(Role::ComboBox).map(|n| n.rect()).find(|r| (r.center().y - row).abs() < 4.0).expect("a combo box in the bar")
    }

    fn click(h: &mut Harness<'_, PrismApp>, at: Pos2) {
        h.hover_at(at);
        h.run_steps(1);
        h.drag_at(at);
        h.run_steps(1);
        h.drop_at(at);
        h.run_steps(3);
    }

    fn mode_label(name: &str, key: &str) -> String {
        format!("{name}  ({})", crate::shortcuts::pretty(key))
    }

    /// Is the mode button drawn as the active one?
    fn lit(h: &Harness<'_, PrismApp>, label: &str) -> bool {
        h.query_all_by_role(Role::Button).filter(|n| named(n, label)).any(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
    }

    #[test]
    fn the_bar_follows_photoshops_order() {
        let h = harness();
        let tolerance = h.query_all_by_role(Role::SpinButton).map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        let size = size_box(&h);
        let order = [
            node(&h, "Home", Role::Button),
            node(&h, "Tool Preset Picker", Role::Button),
            node(&h, "New selection", Role::Button),
            node(&h, &mode_label("Add to selection", "Shift"), Role::Button),
            node(&h, &mode_label("Subtract from selection", "Alt"), Role::Button),
            node(&h, &mode_label("Intersect with selection", "Shift+Alt"), Role::Button),
            node(&h, "Sample Size:", Role::Label),
            size,
            node(&h, "Tolerance:", Role::Label),
            tolerance,
            node(&h, "Anti-alias", Role::Label),
            node(&h, "Contiguous", Role::Label),
            node(&h, "Sample All Layers", Role::Label),
            node(&h, "Select Subject", Role::Button),
            node(&h, "Select Subject Processing", Role::Button),
            node(&h, "Select and Mask…", Role::Button),
        ];
        for pair in order.windows(2) {
            assert!(pair[0].right() <= pair[1].left() + 0.5, "{pair:?}");
            assert!((pair[0].center().y - pair[1].center().y).abs() < 4.0, "one row: {pair:?}");
        }
    }

    #[test]
    fn held_keys_light_the_mode_they_would_use() {
        let mut h = harness();
        h.state_mut().run("select.all", json!({})).unwrap();
        h.run_steps(2);
        let (add, subtract, both) =
            (mode_label("Add to selection", "Shift"), mode_label("Subtract from selection", "Alt"), mode_label("Intersect with selection", "Shift+Alt"));
        assert!(lit(&h, "New selection"));
        for (mods, shown) in [
            (egui::Modifiers::SHIFT, add.as_str()),
            (egui::Modifiers::ALT, subtract.as_str()),
            (egui::Modifiers::SHIFT | egui::Modifiers::ALT, both.as_str()),
            (egui::Modifiers::NONE, "New selection"),
        ] {
            h.event(egui::Event::ModifiersChanged(mods));
            h.run_steps(2);
            assert!(lit(&h, shown), "{mods:?}");
            assert_eq!(h.state().ui.selection_mode, 0, "held keys don't change the chosen mode");
        }
        let b = node(&h, &subtract, Role::Button).center();
        click(&mut h, b);
        assert_eq!(h.state().ui.selection_mode, 2);
    }

    #[test]
    fn sample_size_is_chosen_from_the_list_and_reaches_the_wand() {
        let mut h = harness();
        let size = size_box(&h);
        click(&mut h, size.center());
        for label in ["Point Sample", "3 x 3 Average", "5 x 5 Average", "11 x 11 Average", "31 x 31 Average", "51 x 51 Average", "101 x 101 Average"] {
            assert!(h.query_all_by_label(label).next().is_some(), "{label}");
        }
        let five = h.query_all_by_label("5 x 5 Average").next().unwrap().rect().center();
        click(&mut h, five);
        assert_eq!(h.state().ui.tool_options.sample_size, 5);
        let canvas = h.state().last_canvas_rect.center();
        click(&mut h, canvas);
        let st = h.state().session.active().unwrap();
        assert!(st.doc.selection.is_some(), "{}", h.state().ui.status);
        let (id, params) = h.state().session.journal.last().cloned().unwrap();
        assert_eq!((id.as_str(), params["sampleSize"].clone()), ("select.magicWand", json!(5)));
    }

    #[test]
    fn a_saved_sample_size_that_is_not_a_choice_is_point_sample() {
        let mut h = harness();
        h.state_mut().ui.tool_options.sample_size = 7;
        h.run_steps(2);
        assert_eq!(h.state().ui.tool_options.sample_size, 1);
    }

    #[test]
    fn dragging_the_tolerance_label_changes_it_in_whole_steps_within_range() {
        let mut h = harness();
        let label = node(&h, "Tolerance:", Role::Label).center();
        for (dx, want) in [(20.0_f32, 52.0_f32), (-500.0, 0.0), (900.0, 255.0)] {
            h.hover_at(label);
            h.run_steps(1);
            h.drag_at(label);
            h.run_steps(1);
            h.hover_at(label + vec2(dx, 0.0));
            h.run_steps(1);
            h.drop_at(label + vec2(dx, 0.0));
            h.run_steps(2);
            assert_eq!(h.state().ui.tool_options.tolerance, want, "{dx}");
        }
    }

    #[test]
    fn the_tool_preset_picker_lists_and_adds_presets() {
        let mut h = harness();
        let picker = node(&h, "Tool Preset Picker", Role::Button).center();
        click(&mut h, picker);
        let before = h.state().session.presets.tool_presets.len();
        let add = h.query_all_by_label("Create new tool preset").next().expect("picker open").rect().center();
        h.state_mut().ui.tool_options.tolerance = 77.0;
        click(&mut h, add);
        let presets = &h.state().session.presets.tool_presets;
        assert_eq!(presets.len(), before + 1);
        assert_eq!(presets.last().unwrap().tool, "magicWand");
        assert_eq!(presets.last().unwrap().options["toolOptions"]["tolerance"], json!(77.0));
    }

    #[test]
    fn select_subject_processing_offers_the_device_and_greys_the_cloud() {
        let mut h = harness();
        let arrow = node(&h, "Select Subject Processing", Role::Button).center();
        click(&mut h, arrow);
        assert!(h.query_all_by_label("Device").next().is_some());
        let cloud = h.query_all_by_label("Cloud").next().expect("menu open");
        assert!(cloud.accesskit_node().is_disabled(), "Prism processes on this computer only");
    }
}
