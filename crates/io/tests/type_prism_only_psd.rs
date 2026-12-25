//! Type settings a PSD has no place for are reported when saving, not dropped in silence.

use prism_color::{ColorMode, SampleType};
use prism_doc::text::{CharStyle, Kinsoku, ListKind, ParagraphRun, ParagraphStyle, TextRun};
use prism_doc::{Document, Layer, LayerContent, Size, TextLayer};

fn warnings(edit: impl FnOnce(&mut TextLayer)) -> Vec<String> {
    let mut doc = Document::new("Type", Size::new(8, 8), ColorMode::Rgb, SampleType::U8);
    let mut text = TextLayer { text: "Text".into(), ..Default::default() };
    edit(&mut text);
    let mut layer = Layer::raster("Title", doc.pixel_format());
    layer.content = LayerContent::Text(text);
    doc.layers.push(layer);
    prism_io::document_to_psd_with(&doc, &Default::default()).1.into_iter().filter(|w| w.contains("only in .prism")).collect()
}

fn paragraph(style: ParagraphStyle) -> Vec<ParagraphRun> {
    vec![ParagraphRun { len: 4, style }]
}

#[test]
fn only_type_with_unsaved_settings_is_reported() {
    assert!(warnings(|_| {}).is_empty());
    let reported = [
        warnings(|t| t.dynamic = true),
        warnings(|t| t.paragraphs = paragraph(ParagraphStyle { list: ListKind::Bullet, ..Default::default() })),
        warnings(|t| t.paragraphs = paragraph(ParagraphStyle { kinsoku: Kinsoku::Weak, ..Default::default() })),
        warnings(|t| t.runs = vec![TextRun { len: 4, style: CharStyle { language: Some("ko-KR".into()), ..Default::default() } }]),
    ];
    for w in reported {
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("Title"));
    }
}
