# Next version (1.6.7): what has to be fixed

Spec sheet for the release after 1.6.6. The items were written 2026-12-14 for 1.6.5, after the
1.6.4 bug sweep (slider history, workspace clippy on Rust 1.99, the 12 failing `prism-ui-egui`
tests), and carried over twice: 1.6.5 went to Photoshop-parity UI work and 32-bit documents, and
1.6.6 is a small release with NV-1 (a typed number is one history step, Esc cancels it). NV-1 is
gone from this list; the other ids are unchanged. The rest were checked against the code on
2026-12-28 and nothing they describe has changed since. NV-5's timings were not measured again.

Each item says what is wrong, how it was found, what "fixed" means and how to prove it. Work top
to bottom: P0 items lose work or hide breakage, P1 items are visible to users every day, P2 items
are parity gaps already tracked in `docs/scorecard.md`.

When an item lands, tick it here, add the user-facing line to `packaging/release/changes.toml`
and an entry to `log/devlog.md`; flip the matching scorecard row where there is one.

| Id | Priority | Item | Status |
|---|---|---|---|
| NV-2 | P0 | CI runs on NK-Studio/prism again, on a pinned toolchain | in progress: toolchain and triggers landed; the workflow is still disabled |
| NV-3 | P0 | Out of memory is an error, never a crash (REL-212-1, REL-212-3) | **done** (2026-12-28) |
| NV-4 | P1 | Scorecard numbers and rows reflect today's code | **done** (2026-12-28) |
| NV-5 | P1 | Layer property edits within their performance budgets (P2-P7) | **done** (2026-12-28) |
| NV-6 | P2 | PSD keeps Optical kerning chosen in Prism (BUG-206) | **done** (2026-12-28) |
| NV-7 | P2 | Settings that do nothing: 52 of 148 down to 0 (#204) | **done** (2026-12-28) |
| NV-8 | P2 | Save As JPEG opens Photoshop's JPEG Options dialog (FILE-215-19) | **done** (2026-12-28) |

## NV-2 CI runs on NK-Studio/prism again, on a pinned toolchain

**Problem.** `ci.yml` (tests, workspace clippy, layers, corpus) has not run on NK-Studio/prism
since 2026-10-13: the workflow is disabled in the repository's Actions settings, its last three
runs failed (the last one in the macOS and Windows `test` jobs), and its push trigger covers
`main` only. Only `Build` runs on `main`. In that gap 12 `prism-ui-egui` tests broke and Rust
1.99 added 28 clippy warnings under `-D warnings`, all found by hand for 1.6.4. CI uses
`dtolnay/rust-toolchain@stable`, so any new clippy release can break the gate overnight.

**Fixed means.**
- `ci.yml` runs on pushes to `develop` and `main` and on pull requests: enable the workflow, add
  `develop` to its push branches, and fix what made those jobs fail (check required secrets too).
- The toolchain is pinned (`rust-toolchain.toml` or an explicit version in the workflow), and a
  toolchain bump is its own change that fixes the new lints with it.
- A green CI run on `develop` is linked from the devlog.

## NV-3 Out of memory is an error, never a crash

**Done.** `prism_raster::memory::require` checks each operation's estimate against physical
memory and `try_reserve` before it allocates; `engine/tests/out_of_memory.rs` proves it.

**Problem.** A failed allocation aborts the process and loses unsaved work. `try_reserve`
is used in the file readers (`io`, `psd`, `codecs`, `affinity`, `format`) and a few blur filters
(`algo`), but not in the operations listed below (scorecard REL-212-1 and REL-212-3, both
missing). Large pastes, fills, transforms, canvas resizes and saves on 15000×10000 or 32-bit
documents are the likely triggers.

**Fixed means.**
- Paste, erase, fill, transform, canvas/image size, save and import size their buffers with
  checked arithmetic and `try_reserve` (or an estimate checked against a limit) before
  allocating, and return an "not enough memory" error the user can act on.
- The document is unchanged after such an error (no half-applied edit, no history step).

**Prove it.** An allocation-limit injection (a test-only limit lower than the operation needs)
makes each of those commands return `Err` with the document byte-identical; REL-212-1 and
REL-212-3 flip to done.

## NV-4 Scorecard numbers and rows reflect today's code

**Done.**

**Problem.** `docs/scorecard.md` carries the 2026-10-05 performance baseline, and some rows no
longer match the code: P12 reports a wgpu validation panic that `crates/gpu/src/health.rs` now
handles, all five BUG-206 rows say "missing" though most of it landed (NV-6), and BUG-205 rows
say "missing" while `transform_cmds.rs` (`lone_target`) and `transform_tool.rs` (`preview_mask`)
implement them. Picking work from stale rows wastes time.

**Fixed means.** A full `cargo xtask perf --update-baseline` run, each BUG-205, BUG-206 and
P12 row checked against the code and its tests (flipped where done, with the test named), and
the regenerated `docs/scorecard.md` committed.

## NV-5 Layer property edits within their performance budgets

**Done.** Already met by the current code: the 212-530 ms below came from the stale 2026-10-05
baseline. P1-P8 and P12 are now enforced. The fresh run also
found P25 (cancel a blur) over budget: restoring locked transparency ignored Cancel; fixed.

**Problem.** Scorecard P2-P7 (opacity, fill, blend mode, visibility, undo a move, redo a
property change) measure 212-530 ms p95 against budgets of 10-25 ms. These are the edits a user
makes most, and NV-4's fresh baseline may change the numbers.

**Fixed means.** Each of P2-P7 within budget on the perf harness (release build), with before
and after timings in the devlog and `enforce = true` set in `perf/budgets.toml` for those met.

## NV-6 PSD keeps Optical kerning chosen in Prism

**Done.** Export warns when Optical can't be kept (building `Txt2` can't be verified without
Photoshop reading it back).

**Landed already** (`c08322b7`, #259). `CharStyle::kern` holds manual kerning apart from the
automatic mode; PSD import reads both (Optical from the document's `Txt2` block); export writes
manual values and Off; Alt+Left/Right at a caret kerns the pair. `crates/io/tests/psd_kerning.rs`
covers it, with Photoshop-authored oracles under the `corpus` feature.

**Problem.** Photoshop keeps Metrics and Optical apart only in `Txt2`. Export carries over the
`Txt2` a file came with but never writes one, so Optical chosen in Prism, on a new type layer or
as a change to an imported one, is not in the exported PSD and comes back as Metrics or the old
mode.

**Fixed means.** Export writes the automatic mode where Photoshop reads it, or, if building
`Txt2` is not feasible, warns that Optical kerning is not kept. The BUG-206 scorecard rows match
the code.

**Prove it.** A test that sets Optical in Prism, exports, imports and finds Optical (or the
warning), for a new layer and for an edited import.

## NV-7 Settings that do nothing: 52 of 148 down to 0

**Done.** All 52 fields were already hidden from Preferences; the scorecard counted hidden ones as
dead. It now lists them apart. They are still not implemented.

**Problem.** The prefs audit counts 52 Preferences fields that no code reads (#204). Each one is
a control that silently does nothing.

**Fixed means.** Every field is read or listed in `prefs::HIDDEN_UNTIL_IMPLEMENTED` (so it is
not shown); the scorecard count is 0 and `engine/tests/prefs_usage.rs` stays green.

## NV-8 Save As JPEG opens Photoshop's JPEG Options dialog

**Done.** `ui-egui/src/jpeg_options_ui.rs`; `file.saveACopy` takes the same options.

**Problem.** Prism's Save window offers JPEG quality 1-100 and 4:4:4 colour only; transparency is
always matted over white. Photoshop shows JPEG Options (Matte, quality 0-12 with
Low/Medium/High/Maximum, Baseline/Optimized/Progressive with scans, file size estimate)
(FILE-215-19).

**Fixed means.** File › Save As with JPEG opens that dialog, remembers the last settings, maps
0-12 onto the encoder, and the command takes the same options as params (agents and Actions).
