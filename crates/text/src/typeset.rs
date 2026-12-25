//! Paragraph-panel rules for CJK text and lists: Kinsoku Shori (line breaking), Mojikumi
//! (punctuation spacing), list markers, and Dynamic Text (font sizes that follow the box).

use parley::LineBreakOverrideFn;
use prism_doc::TextLayer;
use prism_doc::text::{Kinsoku, ListKind, Mojikumi, TextRun, TextShape};

use crate::layout::{ClusterInfo, DecorationRect, PlacedGlyph, is_closing, is_opening};

// ---------- Kinsoku ----------

/// Characters JIS Weak keeps off the start of a line (Adobe's documented set).
const WEAK_NO_START: &str = "’”、。々〉》」』】〕ゝゞ・ヽヾ！％），．：；？］｝";
/// Characters JIS Weak keeps off the end of a line.
const WEAK_NO_END: &str = "‘“〈《「『【〔（［｛";
/// What JIS Maximum adds: small kana, the long-vowel mark, voicing marks and units.
const MAX_NO_START: &str = "¢—‰℃℉ぁぃぅぇぉっゃゅょゎ゛゜ァィゥェォッャュョヮヵヶー";
const MAX_NO_END: &str = "£§〒＃＄＠￥";

/// Ideographs, kana and full-width punctuation: text that breaks between any two characters.
/// Hangul is left to the Unicode rules, which already know it.
fn breaks_anywhere(c: char) -> bool {
    matches!(u32::from(c),
        0x3001..=0x3029 | 0x3030..=0x3035 | 0x3041..=0x3096 | 0x309B..=0x30FF | 0x31F0..=0x31FF
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF01..=0xFF60 | 0x20000..=0x3FFFF)
}

fn free(before: char, after: char) -> Option<bool> {
    (breaks_anywhere(before) && breaks_anywhere(after)).then_some(true)
}

fn weak(before: char, after: char) -> Option<bool> {
    if WEAK_NO_START.contains(after) || WEAK_NO_END.contains(before) { Some(false) } else { free(before, after) }
}

fn maximum(before: char, after: char) -> Option<bool> {
    if MAX_NO_START.contains(after) || MAX_NO_END.contains(before) { Some(false) } else { weak(before, after) }
}

/// The line-break rule of a paragraph. Text without CJK keeps the Unicode rules.
pub(crate) fn line_breaks(k: Kinsoku) -> &'static LineBreakOverrideFn {
    match k {
        Kinsoku::None => &|cx| free(cx.before, cx.after),
        Kinsoku::Weak => &|cx| weak(cx.before, cx.after),
        Kinsoku::Maximum => &|cx| maximum(cx.before, cx.after),
    }
}

// ---------- Mojikumi ----------

/// Applies `set` to one line in line space: takes the blank half of full-width punctuation out
/// where the set asks for half-width marks. Returns the length removed from the line.
pub(crate) fn mojikumi(set: Mojikumi, text: &str, clusters: &mut [ClusterInfo], glyphs: &mut [PlacedGlyph], decorations: &mut [DecorationRect]) -> f32 {
    if matches!(set, Mojikumi::None | Mojikumi::Set4) || clusters.iter().any(|c| c.rtl) {
        return 0.0;
    }
    let chars: Vec<Option<char>> = clusters.iter().map(|c| text.get(c.range.clone()).and_then(|s| s.chars().next())).collect();
    let at = |i: usize| chars.get(i).copied().flatten();
    // Blank halves removed before and after each cluster.
    let cuts: Vec<(f32, f32)> = clusters
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let half = if c.advance.is_finite() { (c.advance * 0.5).max(0.0) } else { 0.0 };
            let (prev, cur, next) = (i.checked_sub(1).and_then(at), at(i), at(i + 1));
            let (opening, closing) = (cur.is_some_and(is_opening), cur.is_some_and(is_closing));
            let before = opening && (set == Mojikumi::Set1 || prev.is_some_and(is_opening));
            let after = closing
                && match set {
                    Mojikumi::Set1 => true,
                    _ => next.is_some_and(|n| is_opening(n) || is_closing(n)) || (set == Mojikumi::Set2 && i + 1 == clusters.len()),
                };
            (if before { half } else { 0.0 }, if after { half } else { 0.0 })
        })
        .collect();
    let starts: Vec<f32> = clusters.iter().map(|c| c.x).collect();
    let mut shifts = Vec::with_capacity(cuts.len());
    let mut total = 0.0f32;
    for (c, (before, after)) in clusters.iter_mut().zip(&cuts) {
        c.x -= total;
        c.advance -= before + after;
        total += before;
        shifts.push(total);
        total += after;
    }
    if total <= 0.0 {
        return 0.0;
    }
    let shift_at = |x: f32| starts.iter().rposition(|&s| s <= x + 1e-3).and_then(|i| shifts.get(i)).copied().unwrap_or(0.0);
    for g in glyphs {
        g.x -= shift_at(g.x);
    }
    let end = starts.last().copied().unwrap_or(0.0);
    for d in decorations {
        d.x0 -= shift_at(d.x0);
        d.x1 -= if d.x1 > end + 1e-3 { total } else { shift_at(d.x1) };
    }
    total
}

// ---------- lists ----------

/// Numbers consecutive numbered paragraphs.
#[derive(Default)]
pub(crate) struct ListCounter(u32);

impl ListCounter {
    /// The marker in front of the next paragraph ("" for a paragraph outside a list). Its spaces
    /// don't break, so the first word never leaves the marker alone on a line.
    pub fn marker(&mut self, kind: ListKind) -> String {
        self.0 = if kind == ListKind::Number { self.0.saturating_add(1) } else { 0 };
        match kind {
            ListKind::None => String::new(),
            ListKind::Bullet => "•\u{a0}\u{a0}".into(),
            ListKind::Number => format!("{}.\u{a0}", self.0),
        }
    }
}

// ---------- Dynamic Text ----------

/// Smallest and largest font size Dynamic Text uses, in points (the Character panel's range).
const DYNAMIC_MIN_PT: f32 = 0.1;
const DYNAMIC_MAX_PT: f32 = 1296.0;

impl crate::TextEngine {
    /// Sets the font sizes of a Dynamic Text layer to the largest that fit its box, keeping the
    /// runs' proportions (fixed leading and baseline shifts scale along). Other layers are left
    /// alone.
    pub fn fit_dynamic(&mut self, t: &mut TextLayer, dpi: f32) {
        let TextShape::Box { width, height, .. } = t.shape else { return };
        if !t.dynamic || t.text.trim().is_empty() || !(width > 0.0 && height > 0.0) {
            return;
        }
        let runs = t.char_runs();
        let base = runs.iter().map(|r| r.style.size_pt).fold(0.0f32, f32::max);
        if !(base.is_finite() && base > 0.0) {
            return;
        }
        let k = if dpi > 0.0 { dpi / 72.0 } else { 1.0 };
        let (mut lo, mut hi) = (DYNAMIC_MIN_PT, (width.max(height) * 2.0 / k).clamp(DYNAMIC_MIN_PT, DYNAMIC_MAX_PT));
        let mut trial = t.clone();
        trial.cache = None;
        trial.psd_raw = None;
        // Halving the range on a log scale: 16 steps are finer than 0.02 % of any size.
        for _ in 0..16 {
            let mid = (lo * hi).sqrt();
            trial.runs = scaled(&runs, mid / base);
            if self.fits_box(&trial, dpi) { lo = mid } else { hi = mid }
        }
        t.runs = scaled(&runs, lo / base);
        t.sync_summary();
    }

    /// Whether all of a box text layer's text is inside its box.
    fn fits_box(&mut self, t: &TextLayer, dpi: f32) -> bool {
        let TextShape::Box { width, height, .. } = t.shape else { return true };
        let l = self.layout(t, dpi);
        let along = if l.vertical { height } else { width };
        let reached = l.lines.iter().map(|ln| ln.range.end).max().unwrap_or(0);
        // The line stacker drops lines past the end of the box, but always tries the first.
        reached >= t.text.trim_end().len() && l.lines.iter().all(|ln| ln.x1 - ln.x0 <= along + 0.5)
    }
}

fn scaled(runs: &[TextRun], by: f32) -> Vec<TextRun> {
    let mut out = runs.to_vec();
    for r in &mut out {
        r.style.size_pt = (r.style.size_pt * by).max(0.01);
        r.style.leading_pt = r.style.leading_pt.map(|l| l * by);
        r.style.baseline_shift_pt *= by;
    }
    out
}

#[cfg(test)]
#[path = "typeset_tests.rs"]
mod tests;
