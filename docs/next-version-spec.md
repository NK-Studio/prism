# Next version (1.6.5): what has to be fixed

Spec sheet for the release after 1.6.4, written 2026-12-14 after the 1.6.4 bug sweep (slider
history, workspace clippy on Rust 1.99, the 12 failing `prism-ui-egui` tests). Each item says
what is wrong, how it was found, what "fixed" means and how to prove it. Work top to bottom:
P0 items lose work or hide breakage, P1 items are visible to users every day, P2 items are
parity gaps already tracked in `docs/scorecard.md`.

When an item lands, tick it here, add the user-facing line to `packaging/release/changes.toml`
and an entry to `log/devlog.md`; flip the matching scorecard row where there is one.

| Id | Priority | Item | Status |
|---|---|---|---|
| NV-1 | P0 | Typing in a slider row's number field is one history step | open |
| NV-2 | P0 | CI runs on NK-Studio/prism again, on a pinned toolchain | open |
| NV-3 | P0 | Out of memory is an error, never a crash (REL-212-1, REL-212-3) | open |
| NV-4 | P1 | Scorecard numbers and rows reflect today's code | open |
| NV-5 | P1 | Layer property edits within their performance budgets (P2-P7) | open |
| NV-6 | P2 | PSD keeps manual and optical kerning (BUG-206) | open |
| NV-7 | P2 | Settings that do nothing: 53 of 148 down to 0 (#204) | open |
| NV-8 | P2 | Save As JPEG opens Photoshop's JPEG Options dialog (FILE-215-19) | open |

## NV-1 Typing in a slider row's number field is one history step

**Problem.** Typing a value into the number field beside a slider leaves one history step per
keystroke. On a Brightness/Contrast layer, selecting the Brightness field and typing `125` gives
three "Modify Adjustment" steps (1, 12, 125); one Undo goes back to 12, not to the old value.
Reproduced 2026-12-14 with a throwaway kittest (click the field, ⌘A, type `1` `2` `5`, Enter).

**Cause.** `widgets::number_edit` builds its `egui::DragValue` with
`update_while_editing(!math)`, so the value changes on every keystroke, and
`widgets::slider_commit` treats any change with no pointer held as a commit. Found as the
"typing in a row's number field may still commit per keystroke (not checked)" note of the
1.6.4 slider-history fix.

**Fixed means.**
- Typing previews live (the canvas follows each keystroke, as today) but adds no history step.
- Enter, Tab or the field losing focus commits once: one step, the final value.
- Esc while typing restores the value from before the field was focused, with no step.
- A typed value equal to the starting one adds no step.
- Holds for every caller of `slider_row` / `slider_row_with`: the adjustment editors
  (`adjust_editors.rs`), Selective Color (`adjust_ui.rs`), Properties Opacity/Fill
  (`panels::props_pct_row`), and any option-bar row built on the same widgets.

**Prove it.** A kittest beside `scrubbing_a_slider_rows_number_is_one_history_step`
(`adjust_editors_tests.rs`): type `125` + Enter → exactly one new step, value 125; type then
Esc → no step, old value. The same for Properties Opacity (`props_opacity_tests.rs`). Each test
fails on the code before the fix.

## NV-2 CI runs on NK-Studio/prism again, on a pinned toolchain

**Problem.** `ci.yml` (tests, workspace clippy, layers, corpus) has not run on NK-Studio/prism
since 2026-10-13; only `Build` runs on `main`. In that gap 12 `prism-ui-egui` tests broke and
Rust 1.99 added 28 clippy warnings under `-D warnings`, all found by hand for 1.6.4. CI uses
`dtolnay/rust-toolchain@stable`, so any new clippy release can break the gate overnight.

**Fixed means.**
- `ci.yml` runs on pushes to `develop` and `main` and on pull requests (check the repository's
  Actions settings: disabled workflow, branch filters, required secrets).
- The toolchain is pinned (`rust-toolchain.toml` or an explicit version in the workflow), and a
  toolchain bump is its own change that fixes the new lints with it.
- A green CI run on `develop` is linked from the devlog.

## NV-3 Out of memory is an error, never a crash

**Problem.** A failed allocation aborts the process and loses unsaved work. Only
`io/flat.rs:221` uses `try_reserve`; codec `max_alloc` limits cover decoding only
(scorecard REL-212-1 and REL-212-3, both missing). Large pastes, fills, transforms, canvas
resizes and saves on 15000×10000 or 32-bit documents are the likely triggers.

**Fixed means.**
- Paste, erase, fill, transform, canvas/image size, save and import size their buffers with
  checked arithmetic and `try_reserve` (or an estimate checked against a limit) before
  allocating, and return an "not enough memory" error the user can act on.
- The document is unchanged after such an error (no half-applied edit, no history step).

**Prove it.** An allocation-limit injection (a test-only limit lower than the operation needs)
makes each of those commands return `Err` with the document byte-identical; REL-212-1 and
REL-212-3 flip to done.

## NV-4 Scorecard numbers and rows reflect today's code

**Problem.** `docs/scorecard.md` carries the 2026-10-05 performance baseline, and some rows no
longer match the code: P12 reports a wgpu validation panic that `crates/gpu/src/health.rs` now
handles, and BUG-205 rows say "missing" while `transform_cmds.rs` (`lone_target`) and
`transform_tool.rs` (`preview_mask`) implement them. Picking work from stale rows wastes time.

**Fixed means.** A full `cargo xtask perf --update-baseline` run, each BUG-205 and P12 row
checked against the code and its tests (flipped where done, with the test named), and the
regenerated `docs/scorecard.md` committed.

## NV-5 Layer property edits within their performance budgets

**Problem.** Scorecard P2-P7 (opacity, fill, blend mode, visibility, undo a move, redo a
property change) measure 212-530 ms p95 against budgets of 10-25 ms. These are the edits a user
makes most, and NV-4's fresh baseline may change the numbers.

**Fixed means.** Each of P2-P7 within budget on the perf harness (release build), with before
and after timings in the devlog and `enforce = true` set in `perf/budgets.toml` for those met.

## NV-6 PSD keeps manual and optical kerning

**Problem.** `CharStyle` holds only an auto-kern mode; PSD import maps everything but Off to
Metrics and drops manual kerning values; export writes `AutoKerning` as a bool and hard-codes
`Kerning` to 0 (BUG-206-1 to -4). A Photoshop file round-tripped through Prism changes its
letter spacing.

**Fixed means.** Per-character manual kerning modelled apart from the auto mode; PSD import and
export keep Metrics/Optical/Off and the values; Alt+Left/Right at a caret adjusts pair kerning;
a round-trip test on a corpus file with optical and manual kerning.

## NV-7 Settings that do nothing: 53 of 148 down to 0

**Problem.** The prefs audit counts 53 Preferences fields that no code reads (#204). Each one is
a control that silently does nothing.

**Fixed means.** Every field is read or listed in `prefs::HIDDEN_UNTIL_IMPLEMENTED` (so it is
not shown); the scorecard count is 0 and `engine/tests/prefs_usage.rs` stays green.

## NV-8 Save As JPEG opens Photoshop's JPEG Options dialog

**Problem.** Saving as JPEG uses `ExportSettings::jpeg_quality` 1-100 with no dialog; Photoshop
shows JPEG Options (Matte, quality 0-12 with Low/Medium/High/Maximum, Baseline/Optimized/
Progressive with scans, file size estimate) (FILE-215-19).

**Fixed means.** File › Save As with JPEG opens that dialog, remembers the last settings, maps
0-12 onto the encoder, and the command takes the same options as params (agents and Actions).
