//! Superscript/subscript, Tsume, Kinsoku, Mojikumi, lists and Dynamic Text.

use prism_doc::text::{CharPosition, CharStyle, FontFeature, ParagraphRun, ParagraphStyle, TextAlign};

use super::*;
use crate::{TextEngine, TextLayout};

fn styled(text: &str, style: CharStyle) -> TextLayer {
    TextLayer { text: text.into(), runs: vec![TextRun { len: text.len(), style }], ..Default::default() }
}

fn sized(text: &str, size_pt: f32) -> TextLayer {
    styled(text, CharStyle { size_pt, ..Default::default() })
}

fn with_para(mut t: TextLayer, style: ParagraphStyle) -> TextLayer {
    t.paragraphs = vec![ParagraphRun { len: t.text.len(), style }];
    t
}

fn boxed(mut t: TextLayer, width: f32, height: f32) -> TextLayer {
    t.shape = TextShape::Box { x: 0.0, y: 0.0, width, height };
    t
}

fn line_texts<'a>(text: &'a str, l: &TextLayout) -> Vec<&'a str> {
    l.lines.iter().map(|ln| text[ln.range.clone()].trim_end()).collect()
}

fn line_width(l: &TextLayout) -> f32 {
    l.lines[0].x1 - l.lines[0].x0
}

#[test]
fn superscript_and_subscript_shrink_and_move_the_text_but_keep_the_leading() {
    let mut e = TextEngine::new();
    let lay = |e: &mut TextEngine, position| e.layout(&styled("ab\ncd", CharStyle { size_pt: 40.0, position, ..Default::default() }), 72.0);
    let normal = lay(&mut e, CharPosition::Normal);
    for (position, up) in [(CharPosition::Superscript, true), (CharPosition::Subscript, false)] {
        let l = lay(&mut e, position);
        assert!((line_width(&l) / line_width(&normal) - 0.583).abs() < 0.02, "{position:?}");
        let shift = l.styles[0].baseline_shift_pt;
        assert!(shift.abs() > 10.0 && (shift > 0.0) == up, "{position:?}: {shift}");
        let gap = |l: &TextLayout| l.lines[1].baseline - l.lines[0].baseline;
        assert!((gap(&l) - gap(&normal)).abs() < 0.01, "leading follows the full size");
    }
}

#[test]
fn tsume_closes_the_gaps_between_characters() {
    let mut e = TextEngine::new();
    let mut at = |tsume| line_width(&e.layout(&styled("HHHH", CharStyle { size_pt: 40.0, tsume, ..Default::default() }), 72.0));
    let (none, half, full) = (at(0.0), at(0.5), at(1.0));
    assert!(none > half && half > full, "{none} {half} {full}");
    assert!((none - half - (half - full)).abs() < 0.1, "proportional");
    // Out-of-range values from a hostile file.
    assert!((at(9.0) - full).abs() < 0.01);
    assert!((at(f32::NAN) - none).abs() < 0.01);
}

#[test]
fn kinsoku_keeps_marks_off_line_ends() {
    let cx = |before, after, k: Kinsoku| match k {
        Kinsoku::None => free(before, after),
        Kinsoku::Weak => weak(before, after),
        Kinsoku::Maximum => maximum(before, after),
    };
    use Kinsoku::{Maximum, None as Off, Weak};
    assert_eq!(cx('日', '。', Off), Some(true));
    assert_eq!(cx('日', '。', Weak), Some(false));
    assert_eq!(cx('「', '日', Weak), Some(false));
    assert_eq!(cx('日', 'ょ', Weak), Some(true));
    assert_eq!(cx('日', 'ょ', Maximum), Some(false));
    assert_eq!(cx('日', '。', Maximum), Some(false));
    // Latin and Hangul keep the Unicode rules.
    for k in [Off, Weak, Maximum] {
        assert_eq!(cx('a', 'b', k), None);
        assert_eq!(cx('한', '글', k), None);
    }
}

fn cluster(start: usize, c: char, x: f32) -> ClusterInfo {
    ClusterInfo { range: start..start + c.len_utf8(), x, advance: 20.0, line: 0, rtl: false }
}

#[test]
fn mojikumi_takes_out_the_blank_halves_its_set_names() {
    let text = "日」「本。";
    let cut = |set| {
        let mut x = 0.0;
        let mut clusters: Vec<ClusterInfo> = text
            .char_indices()
            .map(|(i, c)| {
                x += 20.0;
                cluster(i, c, x - 20.0)
            })
            .collect();
        let mut deco = [DecorationRect { x0: 0.0, y0: 0.0, x1: 100.0, y1: 1.0, style: 0 }];
        let total = mojikumi(set, text, &mut clusters, &mut [], &mut deco);
        assert!((deco[0].x1 - (100.0 - total)).abs() < 1e-3, "{set:?}: the underline follows the text");
        let end = clusters.last().unwrap();
        assert!((end.x + end.advance - (100.0 - total)).abs() < 1e-3, "{set:?}");
        total
    };
    assert_eq!(cut(Mojikumi::None), 0.0);
    assert_eq!(cut(Mojikumi::Set1), 30.0, "every mark is half width");
    assert_eq!(cut(Mojikumi::Set2), 20.0, "between marks and at the line end");
    assert_eq!(cut(Mojikumi::Set3), 10.0, "between marks");
    assert_eq!(cut(Mojikumi::Set4), 0.0, "all full width");
    assert_eq!(mojikumi(Mojikumi::Set1, "", &mut [cluster(4, 'x', 0.0)], &mut [], &mut []), 0.0);
}

#[test]
fn list_markers_number_and_hang() {
    let mut c = ListCounter::default();
    assert_eq!(c.marker(ListKind::Number), "1.\u{a0}");
    assert_eq!(c.marker(ListKind::Number), "2.\u{a0}");
    assert_eq!(c.marker(ListKind::None), "");
    assert_eq!(c.marker(ListKind::Number), "1.\u{a0}");

    let mut e = TextEngine::new();
    let text = "one two three four five six\nseven";
    let plain = e.layout(&boxed(sized(text, 20.0), 160.0, 400.0), 72.0);
    for list in [ListKind::Bullet, ListKind::Number] {
        let l = e.layout(&boxed(with_para(sized(text, 20.0), ParagraphStyle { list, ..Default::default() }), 160.0, 400.0), 72.0);
        assert!(l.glyphs.len() > plain.glyphs.len(), "{list:?}: the marker is drawn");
        assert_eq!(l.clusters.len(), plain.clusters.len(), "{list:?}: the marker is not text");
        let first = |line: usize| l.clusters.iter().find(|c| c.line == line).unwrap().x;
        assert!(first(0) > 5.0);
        assert!((first(0) - first(1)).abs() < 0.6, "{list:?}: {} {}", first(0), first(1));
        assert_eq!(l.lines.last().map(|ln| &text[ln.range.clone()]), Some("seven"));
    }
}

#[test]
fn dynamic_text_fills_its_box_and_keeps_run_proportions() {
    let mut e = TextEngine::new();
    let text = "Hello big world";
    let mut t = boxed(sized(text, 10.0), 300.0, 200.0);
    t.runs = [(6, 10.0), (4, 20.0), (5, 10.0)].map(|(len, size_pt)| TextRun { len, style: CharStyle { size_pt, ..Default::default() } }).to_vec();
    let before = t.clone();
    e.fit_dynamic(&mut t, 72.0);
    assert_eq!(t.runs, before.runs, "ordinary paragraph text keeps its sizes");
    t.dynamic = true;
    e.fit_dynamic(&mut t, 72.0);
    let sizes: Vec<f32> = t.runs.iter().map(|r| r.style.size_pt).collect();
    assert!(sizes[0] > 20.0, "{sizes:?}");
    assert!((sizes[1] / sizes[0] - 2.0).abs() < 0.01);
    assert!(e.fits_box(&t, 72.0));
    let mut larger = t.clone();
    larger.runs = scaled(&t.runs, 1.02);
    assert!(!e.fits_box(&larger, 72.0), "the largest size that fits");
    // A bigger box gives bigger text; fitting again changes nothing.
    let mut wide = boxed(t.clone(), 600.0, 400.0);
    e.fit_dynamic(&mut wide, 72.0);
    assert!(wide.runs[0].style.size_pt > sizes[0] * 1.5);
    let mut again = t.clone();
    e.fit_dynamic(&mut again, 72.0);
    assert!((again.runs[0].style.size_pt / sizes[0] - 1.0).abs() < 0.01);
}

#[test]
fn hostile_dynamic_text_is_left_alone() {
    let mut e = TextEngine::new();
    for (w, h, size) in [(0.0, 10.0, 12.0), (f32::NAN, 10.0, 12.0), (-5.0, 5.0, 12.0), (100.0, 100.0, 0.0), (100.0, 100.0, f32::NAN)] {
        let mut t = boxed(sized("text", size), w, h);
        t.dynamic = true;
        e.fit_dynamic(&mut t, 72.0);
        assert!(t.runs[0].style.size_pt.to_bits() == size.to_bits());
    }
    let mut tiny = boxed(sized("a long line of text", 12.0), 0.01, 0.01);
    tiny.dynamic = true;
    e.fit_dynamic(&mut tiny, 72.0);
    assert!(tiny.runs[0].style.size_pt > 0.0);
}

#[test]
fn psd_round_trips_position_tsume_and_contextual_alternates() {
    for (position, tsume, calt) in [(CharPosition::Superscript, 0.5, true), (CharPosition::Subscript, 1.0, false), (CharPosition::Normal, 0.0, true)] {
        let features = if calt { Vec::new() } else { vec![FontFeature { tag: "calt".into(), value: 0 }] };
        let t = styled("x2", CharStyle { position, tsume, features: features.clone(), ..Default::default() });
        let back = crate::psd::text_layer_from_tysh(&crate::psd::build_tysh(&t, 72.0, None), 72.0).unwrap();
        let s = &back.char_runs()[0].style;
        assert_eq!((s.position, s.tsume, &s.features), (position, tsume, &features));
    }
}

#[test]
fn face_features_list_what_the_font_substitutes() {
    let mut e = TextEngine::new();
    let tags = e.fonts.face_features("Inter", 400, false);
    assert!(tags.iter().any(|t| t == "calt"), "{tags:?}");
    assert!(!tags.iter().any(|t| t == "swsh"));
    assert_eq!(tags, e.fonts.face_features("no such family", 400, false), "falls back to the default family");
}

#[test]
fn mojikumi_and_right_alignment_keep_the_right_edge() {
    let Some((mut e, family)) = crate::vertical_tests::cjk_engine() else { return };
    let t = |mojikumi| {
        with_para(
            styled("「日本」「語」", CharStyle { font_family: family.clone(), size_pt: 20.0, ..Default::default() }),
            ParagraphStyle { align: TextAlign::Right, mojikumi, ..Default::default() },
        )
    };
    let (full, half) = (e.layout(&t(Mojikumi::None), 72.0), e.layout(&t(Mojikumi::Set1), 72.0));
    assert!(line_width(&half) < line_width(&full) - 20.0);
    assert!((half.lines[0].x1 - full.lines[0].x1).abs() < 0.1);
}

#[test]
fn kinsoku_moves_the_mark_with_its_character() {
    let Some((mut e, family)) = crate::vertical_tests::cjk_engine() else { return };
    let text = "日本語文。章";
    let mut lines = |kinsoku| {
        let t = with_para(
            styled(text, CharStyle { font_family: family.clone(), size_pt: 20.0, ..Default::default() }),
            ParagraphStyle { kinsoku, ..Default::default() },
        );
        line_texts(text, &e.layout(&boxed(t, 81.0, 400.0), 72.0)).into_iter().map(str::to_string).collect::<Vec<_>>()
    };
    assert_eq!(lines(Kinsoku::None), ["日本語文", "。章"]);
    assert_eq!(lines(Kinsoku::Weak), ["日本語", "文。章"]);
}
