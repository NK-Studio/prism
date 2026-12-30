# Clip Studio Paint SUT investigation

2026-11-03: [Current compatibility audit](sut-compatibility-audit.md) reconciles
the 444-material library (154 brushes, 2 other sub-tools, 288 image/layer materials),
reruns the local stroke check, and records the SUT/Photoshop smoothing coupling,
active option gaps and fresh read-only REA/direct-Ghidra evidence.

2026-11-03: [Brush response investigation](brush-latency.md) records the matched
local bush-brush settings, CPU preparation/preview costs, original-app capture
limits and the short mouse-gesture input regression separately from static REA.

Investigation: 2026-10-15, on `codex/feature-sut-brush`. This continues the initial
importer described in [sut-brushes.md](sut-brushes.md). Successful import is not
evidence of matching Clip Studio rendering.

## Scope and provenance

The maintainer requested local REA analysis of Clip Studio Paint for SUT support.
Only static, read-only inspection of the installed application, its directly
related resources and two local SUT files was performed. Proprietary code,
decompiler output, executables and brush assets are not copied into Prism source.
Prism's Rust reader is implemented independently from observed format facts and
the public [SQLite file format](https://www.sqlite.org/fileformat.html).

| Target | Identity |
| --- | --- |
| Executable | `C:\Program Files\CELSYS\CLIP STUDIO 1.5\CLIP STUDIO PAINT\CLIPStudioPaint.exe` |
| File version | `5.0.4.0` |
| Size | 92,879,872 bytes |
| SHA-256 | `2e08e084c7f2256d4bba1d6a5bfcdd3498b8cd026667e1952e116c56c9ac9a2a` |
| Tools | REA `6.4.0`, Ghidra `12.1.4 PUBLIC`, Node `24.21.0`, Temurin JDK `21.0.12.1+1` |

The existing isolated tools are under ignored `target/rea-tools`. This run's
requests, complete evidence, scripts and identical executable copy are under
`target/rea-tools/csp` (helper launch scripts are alongside it). No global REA
registration, installed application, or application settings were changed.

### REA coverage and direct Ghidra fallback

REA's initial sandboxed target open failed at Windows path canonicalization.
An authorized execution outside that sandbox reached target validation, which
rejected this executable's overlapping DOS/PE headers: `e_lfanew` is `0x10`,
with `PE\0\0` at that offset; REA 6.4.0 requires an offset of at least 64.
The original bytes were preserved. Neither a successful native REA session nor
full-program REA analysis is claimed.

REA's independent PE resource operation **did** succeed on the original file:

- Evidence ID: `ev_b7218f56d145aa7dad019da09a7ff245516b2cf544aa9494dd342fc010e0ae12`.
- Provider: `rea-pe-resources`, version `1`.
- Retained response: `evidence/03-resources.json`.
- Scope: static resource-tree inventory. Payloads other than icon-group metadata
  remain opaque; this does not establish brush behavior.

Direct Ghidra imports the identical executable copy using `-noanalysis`,
`-readOnly` and `-deleteProject`. Its PE loader reports an overlapping-header
data insertion warning, then successfully imports the image with zero additional
files loaded. Focused decompilation is recorded separately, **not** as REA
Evidence. Raw byte scans are candidate discovery, not validated instructions.
Recovered signatures and types are provisional; the large brush settings
function reports unsettled type propagation. Findings use concrete field
offsets, keys and call relationships rather than treating inferred types as
original declarations. `evidence/manifest.json` records retained output hashes.

## Findings

### Material references: observed framing, implemented

Independent SQLite inspection of the two local files found the same framing in
`BrushPatternImageArray` and `TextureImage`:

| Offset | Encoding | Meaning |
| --- | --- | --- |
| 0 | big-endian u32 | Header size, observed value 8 |
| 4 | big-endian u32 | Number of reference records |
| Each record + 0 | big-endian u32 | Total record byte length, including this field |
| Each record + 4 | big-endian u32 | Path byte length |
| Each record + 8 | UTF-16LE | Exact `MaterialFile.OriginalPath` |
| Remaining record bytes | opaque | Names and other material metadata; not needed to resolve the path |

The two-tip array is 520 bytes: 8-byte header plus records of 258 and 254
bytes. The sampled texture array is 310 bytes: header plus a 302-byte record.
Evidence is retained in `evidence/sut-0.json` and `evidence/sut-1.json`, each
including original-file SHA-256. These are independent SQLite observations,
not REA Evidence. The initial synthetic fixtures had omitted record lengths;
they now use this observed framing and original synthetic paths/pixels.

The reader now resolves full paths, preserves reference order and repetitions,
and rejects malformed framing, invalid UTF-16, missing paths and ambiguous
duplicate material rows. It no longer searches for path substrings anywhere in
the blob. Unknown metadata is skipped within the validated record length.
Coverage is the observed layout; other material formats remain unsupported.

### Identifier precision and texture recovery: source-confirmed fixes

The original reader converted SQLite integers to floating point, then compared
Variant IDs after parameter clamping to ±1,000,000. Different variants could
therefore alias. SQLite integer values now retain their signed 64-bit identity;
node/variant selection and schema page IDs use an exact integer accessor.
Integral REAL values remain accepted within the signed 64-bit range.

A non-BLOB `TextureImage` formerly returned an error before entering the
recoverable texture-import boundary. It now produces a warning and keeps the
brush, matching the behavior already used for unreadable texture materials.

### Texture mode mapping: initial label inventory

The installed English resource contains texture labels with resource paths
`[1,14,1,26]` through `[1,14,1,35]`: Normal, Multiply, Subtract, Compare,
Outline, Overlay, Color dodge, Color burn, Hard mix, Height. This is a resource
inventory, **not** a mapping from `TextureCompositeMode` values. The parser and
file hash are retained in `evidence/resource-labels.json`.

The [official Texture documentation](https://help.clip-studio.com/en-us/manual_en/810_subtools/T.htm)
describes mode choices and per-tip versus per-stroke application, but does not
specify serialized enum values. Its displayed list also differs from the
installed resource inventory. Unused resource labels may exist; neither source
proves that every label is an active menu entry in this build.

Focused Ghidra confirmed property-name initialization at `0x1401108b0`
(`TextureCompositeMode`, global `0x1454de8c0`), `0x14010ba80`
(`BrushSizeEffector`, global `0x1454deb30`), and `0x14010b690`
(`BrushPatternImageArray`, global `0x1454def80`). These initialize named keys;
they do not establish rendering formulas. See `evidence/ghidra-focused.txt`.

The settings reader `0x142b5c0f0` and writer `0x142b5ee30` connect the
texture-mode key to internal property ID `0x66`. The larger brush readers/writers
`0x142b79920` / `0x142b8fff0` connect `BrushSizeEffector` to `0x3e9` and
`TextureDensityEffector` to `0x70`. Both use the same effector serialization
helpers. Evidence: `evidence/ghidra-globals.txt`. This narrows the next trace;
an internal property ID is not a serialized mode enum.

### Follow-up: verified texture dispatch and independent float implementation

The property-to-renderer chain is now established: settings builder `0x142b5e030`
copies property `0x66` to configuration `+0x14`; renderer setup `0x14266e450`
copies it to texture object `+0x48`. Sampling dispatch at `0x14266e089` uses ten
image-relative branch targets from `0x14266e320`. Each target was independently
disassembled/decompiled after automatic switch recovery failed. Successful direct
Ghidra outputs are `texture-pass1/2/5/6/7/8/9.txt` under `target/rea-tools/csp`.
Passes 3/4 had script errors and are **not** evidence despite process exit status 0.

The ABR conversion bridge `0x142f0a5c0`, reached from `0x142f0b9d0`, independently
links named tokens to codes 1,2,3,5,6,7,8,9. Code 2 accepts `linearBurn`, and
subtraction tokens additionally toggle inversion; code 9 merges Height and
linearHeight. Thus reusing Photoshop's similarly named modes is insufficient.
Names Normal/Outline for codes 0/4 are an inference from the remaining resource
labels and the eight independently linked modes; their **numeric behavior** is
directly verified by renderer branches `0x14266e145` and `0x14266e1cb`.

For normalized coverage `v`, adjusted darkness `q`, density `d`, `x=q*d`, and
coverage ceiling `h`, the stress-disabled equations are:

| Code | Prism CSP mode | Result before final range clamp |
| --- | --- | --- |
| 0 | Normal | `v*(1.5-x)` |
| 1 | Multiply | `v*(1-x)` |
| 2 | Subtract | `v-x` |
| 3 | Compare | `min(v,1-x)` |
| 4 | Outline | `v*(1+d)-x` |
| 5 | Overlay | Standard overlay of `v` with `1-x` |
| 6 | Color dodge | `min(1,v/x)`, with the zero divisor handled explicitly |
| 7 | Color burn | `max(0,1-(1-v)/(1-x))`, with endpoint cases handled explicitly |
| 8 | Hard mix | `2*v-x` (continuous, unlike the existing binary mask) |
| 9 | Height | `min(h,10*d*v-(1-q)*h)` |

Density setter `0x14266dab0` confirms Height's gain of 10 and separate coverage
ceiling. Caller `0x142650000` scales sampled coverage by the same state field
passed as `h` by `0x142669c60`. Prism applies per-tip CSP modes to flow-scaled
coverage and passes that scale to Height. Applying nonlinear modes before flow
would give a different result. Stroke-level textures use Prism's normalized
stroke buffer. Full CSP stroke accumulation/opacity equivalence remains unverified.

The raw texture luminance becomes darkness before the clipped brightness/contrast
curve; inversion changes both that conversion and the brightness sign. Tone
adjustment happens after bilinear sampling. Setup `0x14266e450` and independently
decoded floating constants establish these transforms. The UI swatch shares the
same tone function, and CSP brightness/contrast controls use a ±100 range.

The model stores `texture.cspMode` separately from existing `texture.mode`; old
presets and ABR imports preserve their previous mask behavior. Known SUT values
0–9 select the source-specific equations. Unknown values retain a warning and
fall back to CSP Multiply. The existing brush command, replay, preview cache and
disk preset store preserve the mode and independent pressure curves.

Native calculations use 15-bit fixed-point coverage and density quantized to
1/1024; Prism uses bounded floating-point equations at all supported document
depths. This is mathematical mode support, **not** a claim of bit-identical CSP
pixels. Emphasize density uses a separate image-reference calculation and remains
an explicitly warned contrast approximation; rotation and matched resampling
also remain outside this implementation.

### Effector flags: native corroboration, activation fix implemented

Local default effector blobs have a nonzero word at bytes 4–7 (`0x1f0` or
`0xf0`) while bytes 8–11 are zero. Other effectors have nonzero words at
bytes 8–11 and appended curve data.

Direct Ghidra corroborates the distinction:

- Reader `0x142cbf0d0` reads the header length, then assigns serialized bytes
  4–7 to object offset `+0xc` and bytes 8–11 to object offset `+8`.
- Writer `0x142cc0240` emits these two object fields in that same order.
- Constructor `0x142cbeb80` initializes the field at `+0xc` to `0xf0` and
  the field at `+8` to zero.
- Consumers `0x142cbf8b0` and `0x142cbf9d0` require bit `0x10` in **both**
  fields before configuring the corresponding curve/parameter. They similarly
  gate other controls using matching bits in both fields.

Evidence: `evidence/ghidra-effector.txt` and `evidence/ghidra-flags.txt`.
The field roles are inferred as supported controls and active controls from
initialization, serialization and consumption together. The first control's
pen-pressure interpretation is corroborated by the subsequent runtime consumer
trace below. Other input sources remain incompletely mapped. No runtime execution was observed.

The importer now requires both `0x10` bits, with a bounded header of at least
40 bytes (the native reader's unconditional fields). Previously the supported
mask alone enabled pressure even when the active mask was zero. The fix applies
to both brush size and per-tip texture density. That initial fix did not add custom
curves; the follow-up below adds curves, minimums and opacity/flow mappings.

### Follow-up: independent pressure responses

The same executable identity was reverified before continuing. Direct Ghidra
outputs `ghidra-curves-1.txt` through `ghidra-curves-5.txt` are retained under
`target/rea-tools/csp`; these are not REA Evidence objects.

The effector reader/writer (`0x142cbf0d0`, `0x142cc0240`) establish a big-endian
header with a percentage minimum at byte 12, pressure-curve byte length at 32,
second curve length at 36, and third length at 44 for headers of at least 48 bytes.
Observed headers are 40, 44 and 48 bytes. Curve blocks follow the header in order.
The minimum consumers `0x142cbf8b0` / `0x142cbf9d0` multiply by the independently
decoded constant 0.01. The parameter consumer `0x1425717f0` applies
`minimum + (1 - minimum) * response(pressure)` before other enabled controls.

Curve reader `0x1423f1fc0` and writer `0x1423f2680` establish three big-endian u32
fields: header size (12), point count (at most 16), and point-record stride (16).
Each point stores two big-endian f64 coordinates. The default constructor
`0x1423f1c50` uses endpoints (0,0) and (1,1). The importer checks lengths and
bounded counts before allocating, validates finite normalized coordinates and
strictly increasing input coordinates, and rejects invalid responses with a
parameter-specific warning while retaining the brush.

Evaluator `0x1423f0ef0` dispatches to `0x143209150`. Two points define a straight
line; with three or more, interior points are quadratic Bezier controls, joined
at adjacent controls' midpoints. First and last points are endpoints. This is
not straight interpolation through every stored point. Boundary fallback uses
the segment's endpoint chord (`0x141a943e0`). Prism independently evaluates the
standard quadratic equations and clamps the resulting normalized response.
Synthetic analytic checks include the three-point curve (0,0), (0.5,1), (1,1),
whose response is `2*x - x*x`, and a four-point midpoint-join example.

Size, opacity, flow and per-tip texture density each retain their own response
and minimum. Curves are immutable shared data in `prism-paint`, serialized as
bounded point arrays, applied after pressure-sample interpolation, and preserved
by the existing brush commands and preset store. Legacy presets omit the optional
`pressureCurve` field and retain their previous linear behavior. Unsupported
enabled effector controls produce warnings instead of silently becoming pressure.
The engine and isolated paint tests enable serde_json's accurate `float_roundtrip` parser: default
JSON parsing changed 935 of 10,006 independently generated fractional f64 values
by an ULP in a local check. A regression test round-trips adjacent input coordinates
exactly, preventing persisted curves from drifting or collapsing two input points.

The two local files contain 3-, 4- and 16-point responses; their private values
are retained only in `evidence/curve-inventory.json`. Synthetic tests use original
invented points. Neither the binary nor proprietary curves are runtime inputs to
Prism's implementation.

## Initial importer validation (2026-10-15)

- `cargo test -p prism-io -j2`: 368 passed, 2 ignored across 44 suites,
  including all 13 SUT unit tests. Synthetic cases cover malformed framing,
  exact signed 64-bit identifiers, texture recovery and independent pressure flags.
- Both available local SUT files import, paint nonblank strokes and survive
  preset-store save/load. The final report explicitly records zero failed imports,
  blank strokes, persistence failures or panics. An earlier sandboxed run could
  not persist either preset; its passing test status alone was not acceptance.
  Final report: `target/rea-tools/csp/evidence/sut-import-final-report.md`.
- Engine `panic_hunt` passes with adversarial command parameters.
- `cargo xtask layers`: 29 crates, no violations. Changed-file Rust 2024
  formatting and `git diff --check` pass.
- `cargo clippy -p prism-io --all-targets --no-deps -j2 -- -D warnings`
  passes. The same command without `--no-deps` stops at the existing
  `clippy::nonminimal_bool` in `crates/text/src/cjk.rs:71`; a fully clean
  dependency-inclusive Clippy run is not claimed.
- `cargo xtask test-corpus -p prism-io` verifies the pinned corpora and runs
  all library/integration tests with `corpus,heif`. The default thin-LTO build
  was stopped during test linking; the final run keeps release optimization
  with `CARGO_PROFILE_RELEASE_LTO=false`, `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`
  and two build jobs. Final result: **389 passed, 0 failed, 2 ignored across
  43 suites**, including `psd_tools_mutations_never_panic`; command exit status 0.
  Log: `target/sut-corpus-no-lto.log`. A long tool/host interruption occurred
  during the mutation test, so its wall time is not a performance measurement.

These checks establish importer robustness and local round trips, not matched
Clip Studio rendering. No pixel-parity or physical-pen comparison was performed.

## Curve and texture follow-up validation (2026-10-15)

- Library tests: paint **101 passed**, IO **115 passed / 1 ignored**, engine
  **993 passed / 13 ignored**. Coverage includes all ten texture equations,
  tone-after-sampling and alpha-before-mode ordering, independent pressure
  responses, exact f64 persistence, malformed command atomicity and 8/16/32-bit
  incremental-stroke equivalence. Log: `target/sut-verified-libs.log`.
- The two new CSP UI tests pass, covering dropdown selection, command patch
  replay, preset selection and preview-cache invalidation. The final full UI
  library run is **1374 passed, 3 failed, 13 ignored**. Its failures are the
  existing Windows save-path tests: `a_full_path_in_the_name_is_taken_as_the_location`,
  `a_picked_file_sets_the_folder_name_and_format` and
  `saving_over_a_file_open_in_another_tab_warns`. Logs:
  `target/sut-final-ui-focused.log`, `target/sut-final-ui-all.log`.
- Pinned IO corpus: **392 passed, 0 failed, 2 ignored across 43 suites**;
  `cargo xtask test-corpus -p prism-io` exited successfully with release LTO
  disabled, 16 codegen units and two build jobs. Log: `target/sut-final-corpus.log`.
- Both available local SUTs import, paint nonblank strokes and preserve their
  settings exactly through preset-store save/load: **2/2**, zero failed imports,
  blank strokes, persistence failures or panics. Report:
  `target/rea-tools/csp/evidence/sut-curves-textures-report.md`.
- Paint/IO scoped Clippy passes with `--all-targets --no-deps -D warnings`.
  Strict engine/UI Clippy encounters existing `nonminimal_bool`,
  `manual_range_contains`, `collapsible_match` and `type_complexity` findings in
  unrelated files (the last is `engine/examples/brush_compare/main.rs:964`);
  a completely clean workspace lint run is not claimed.
  Engine/UI all-target scoped Clippy passes with only those four pre-existing
  lint categories allowed on the command line; no source-level allowances were
  added. Log: `target/sut-final-clippy-known-baseline.log`.
- `cargo xtask layers`: **29 crates, zero violations**.
- Engine `panic_hunt` passes with adversarial command parameters (1 test,
  11.94 s); log: `target/sut-final-panic-hunt.log`. Changed-file Rust 2024
  formatting and `git diff --check` pass. Binary SHA-256 is unchanged.
- Native offscreen UI snapshots were rendered and visually inspected at
  1440x900: `target/sut-csp-texture-ui.png` and
  `target/sut-csp-texture-menu.png`. Korean Outline selection, all ten menu
  choices, brightness 37, contrast -33 and the pressure-shaped stroke preview
  are present. The script uses an original synthetic stroke and procedural
  texture, not private SUT assets. Snapshot logs identify the Microsoft Basic
  Render Driver; their frame timings are not a hardware-GPU performance claim.
- Release pressure benchmark: 6000x6000 sparse canvas, 40 px brush, 500 input
  points, 3310 dabs, 85 touched tiles, warmup then three-run medians: baseline
  **44.14 ms**, two-point identity **43.59 ms**, sixteen-point identity
  **43.33 ms**. Pixel and dab equivalence is checked outside timed regions.
  These nearby timings do not establish a speedup. One million response
  evaluations take 2.34 / 9.25 / 21.74 ms respectively. This is a sparse brush
  workload, not a dense 36 MP scan. Log: `target/sut-pressure-perf.log`.
- `cargo xtask perf --quick` completed successfully. Its baseline comparison
  was skipped because the stored baseline is macOS/M4 Pro and this host is
  Windows/AMD with RTX 3070 Ti; tracked over-budget scenarios remain. No budget
  or checked-in baseline was changed. Log: `target/sut-final-perf-quick.log`;
  measurements: `target/perf/results.json`.

These results validate the independently implemented equations and persistence,
not matching CSP pixels or physical pen behavior. Native stress/emphasize-density
and stroke accumulation remain outside the verified model.

## Remaining research

1. Validate the static texture equations against matched rendered strokes, including
   fixed-point rounding, stroke-level opacity/flow, emphasize density and resampling.
2. Resolve the remaining effector controls (tilt, speed, random, etc.); verify curves
   with matched settings and pressure traces before claiming rendering fidelity.
3. Verify tip-order enums, dual-brush behavior, texture rotation and wet effects.
4. Re-run the prior 237-file collection on a machine where it is available.
   This Windows checkout has two local samples; the earlier count is historical.
5. Compare matched strokes in Clip Studio and Prism. Static decompilation and
   successful imports do not replace pixel or physical-pen comparison.

## Grainy Pen mouse-stroke follow-up (2026-10-15)

The maintainer supplied a mouse-stroke comparison and a CSP UI capture showing
15 px, 90% opacity and 322.4% zoom. The file's stored brush size is 10 px; the
comparison harness overrides that size and uses constant pressure 1. The
user's screenshots are visual references, not identical-path pixel oracles.

### Observations and independent implementation

- The material's last PNG is a **thumbnail**, not the original raster. The local
  texture thumbnail is 300×300 while its linked original is 501×501; the tip is
  52×72 in both. A bounded native Rust reader now validates ustar checksums,
  C2F framing/CRC, complete SQLite schema records and the linked original raster,
  then decodes bounded 256×256 zlib blocks. It supports the observed one-channel
  8-bit black/alpha layout and (2026-10-16, the Gouache tip) the gray layout: pixel
  kind 17, two planes per tile (Parameter `[17, 1, 1, 2, 65536, 1, 256, 1, 256, 65536,
  256, 256, 8, 8]`), the alpha plane first and the gray plane second, matched against
  the material thumbnail value for value. Each block header gives the expanded tile size
  (65536 per plane). Monochrome materials (리얼 G 펜) use the black/alpha layout with
  32-byte rows and trailing word 1: one alpha bit per pixel, most significant bit first
  (8192-byte tiles), matched bit for bit against the thumbnail. That material's SQLite
  database also uses 4096-byte pages: the encoded 5120-byte prefix then hides pages 1–2,
  and recovery tries 1024- and 4096-byte pages, accepting exactly one validated reading.
  RGBA materials (kind 33, five planes) remain unsupported and warn before thumbnail
  fallback.
- This is limited recovery, not a complete C2F decoder. Its encoded prefix is
  unavailable. Only complete schema leaf records in the first 512 plaintext
  pages are candidates; linked roots, text encoding, ownership and raster layout
  must all validate. The normal SUT database parser retains its strict header
  checks. Synthetic tests cover UTF-8/UTF-16, old trailing NULL columns, cropped
  tiles, CRC/length/checksum failures, cycles and decompression output limits.
- The spray property reader and per-step loop establish independent area size,
  particle size and count. `BrushSprayDensity=8` is eight particles per step;
  `BrushSpraySize=2` is the particle diameter, not the 15 px brush-area diameter.
  `BrushSprayBias=-100` places particle centres on the circumference. Prism
  preserves these separately in `cspSpray`, using its own deterministic random
  streams and a 256-particle work cap. Particle size/count retain independent
  pressure curves. Positive distribution-bias branches were cross-checked
  against instructions before deriving the normalized mathematical behavior.
- Particle rotation is separate from the area rotation. The local file's
  `BrushRotationEffectorInSpray=3` does not enable its stored random amount 100;
  the effective particle angle is zero. Unsupported active rotation controls,
  synchronized/physical particle sizes and fixed-point placement warn.
- The texture factory builds at most two reduced levels when both original
  dimensions exceed three. Each step discards odd trailing edges and uses a
  2×2 integer average with downward rounding: 501→250→125. Nominal level scales
  are 100/50/25%, independent of those rounded dimensions. At 25% the selected
  125×125 level has effective scale 1. Below 25% that same level is sampled at
  the remaining scale. Sampling uses integer destination coordinates without
  a half-pixel offset: nearest at requested scale ≤100%, bilinear above it.
- No evidence supports bypassing a parameter's pressure curve for mouse input.
  Texture density's consumer uses the ordinary pressure path. Constant mouse
  pressure therefore remains 1 and each parameter evaluates its own curve.

Direct Ghidra outputs (not REA Evidence records) and private assets remain under
ignored `target/rea-tools/csp`: `texture-mouse-pass1..5.txt`, `spray-pass3..6*`,
`spray-evidence-manifest.json`, `texture-findings.md`, `spray-findings.md` and
`evidence/grainy-raster-ledger.json`. The executable identity above is unchanged.

### Limits

General RGB and continuous mask paths confirm coverage scaling before texture,
but the scaling member has not been proven to be the UI Flow control. An earlier
binary auxiliary-mask path alone cannot establish general brush alpha semantics.
Random streams, exact accumulation, wet edge, automatic spacing and remaining
input controls do not yet have matched CSP pixel validation. The implementation
must not be described as complete CSP rendering parity or behavior-only research.

### Small-particle coverage and texture polarity

The initial spray implementation exposed a second problem: treating CSP's
disabled anti-aliasing as Prism's Pencil mode thresholded small, partially
covered particles away. These are different sampling rules. Direct read-only
Ghidra traces in `spray-aa3.txt` through `spray-aa5.txt` establish:

- `0x1425260a0` selects reduced tip levels only for anti-alias settings above 1.
- `0x14264a900` dispatches setting 0 to the unfiltered scan path.
- `0x14264b4b0` maps destination pixel centres into the original tip raster;
  `0x142641900` reads nearest source alpha and scales coverage by alpha/255.
  There is no 50% alpha cutoff. The auxiliary binary-mask branch is not the
  ordinary brush-alpha path.

Prism now stores `cspAntiAlias` independently of its existing Pencil `aliased`
flag. Setting false samples the original tip with nearest sampling, preserves
fractional alpha, and does not snap the dab centre to the Pencil grid. Synthetic
tests preserve a 0.4-alpha, 2 px particle at 8/16/32f while checking that legacy
Pencil thresholding is unchanged. The enabled levels are mapped too; see
"Anti-aliasing levels" below.

The texture sampler also required an explicit polarity conversion: Prism's
public texture tile stores luminance, whereas the native CSP sampler consumes
the black/alpha plane. Convert `g = 1 - luminance` before the source-specific
tone equations. Reduced levels average integer alpha, rounding down, rather
than averaging floating luminance. Synthetic tests cover polarity, rounding,
odd dimensions, sample phase and unchanged legacy texture behavior.

### Matched Prism comparison and runnable build

The local comparison uses the supplied SUT, red paint, 15 px, opacity 0.9,
constant pressure 1, no smoothing, and the same 321-point sinusoidal path over
a 0.6-gray background. The before/after images are
`target/rea-tools/csp/grainy-matched-before.png` and
`target/rea-tools/csp/grainy-matched-after.png`. The old smooth band becomes a
granular stroke with visible small particles and gaps. Compared visually with
the supplied CSP screenshot, **Prism still has more gaps**. The reference uses
a different path and screen zoom; it is not a registered pixel oracle. Do not
equate fixing particle loss with complete CSP density or accumulation parity.

The native app was built with `cargo build -p prism --profile fast -j2` to
`target/fast/prism.exe` (2026-10-15 20:32 KST, 67,682,816 bytes). Reimport the
SUT before testing: an existing saved preset retains its previously decoded
thumbnail and settings. Set brush size to 15 px and opacity to 90% explicitly.

A 6000x6000 sparse-canvas smoke benchmark used 500 inputs, one warmup and three
timed runs: single-tip configuration 16,260 dabs / 134.720 ms median; CSP spray
130,080 dabs / 90.729 ms. The configurations have different footprints and
outputs, so these numbers are not evidence of an equivalent-work speedup or a
dense 36 MP processing budget. Log: `target/grainy-spray-perf.log`.

### Follow-up validation

- Paint unit tests: **108 passed**. IO unit tests: **127 passed, 2 ignored**;
  explicitly running the private Grainy original-raster oracle also passes.
- Engine: **994 passed, 13 ignored**. UI: **1374 passed, 3 failed, 13 ignored**.
  The three failures are the unchanged Windows save-path tests listed in the
  preceding validation section. New spray command persistence/validation and
  preview cache checks pass. Log: `target/grainy-engine-ui-final.log`.
- IO release corpus: **404 passed, 0 failed, 3 ignored across 43 suites** with
  two build jobs, LTO disabled and 16 codegen units. Log:
  `target/grainy-corpus.log`.
- Engine adversarial-input `panic_hunt`: **1 passed**, 12.76 s. Layers:
  **29 crates, zero violations**. Relevant four-crate all-target no-deps Clippy
  passes with only the previously documented four baseline categories allowed
  on the command line. No source lint allowances were added. Logs:
  `target/grainy-panic-hunt.log`, `target/grainy-layers.log` and
  `target/grainy-clippy-final.log`. `git diff --check` passes.
- Native offscreen UI capture `target/grainy-final-ui.png` was inspected at
  1440x900. It displays the actual after-render image, 15 px / 90% controls,
  and a nonblank synthetic spray preview using the changed preview scaling.
  This UI check uses a synthetic tip, not an assertion that the current UI
  preset is the imported Grainy preset. The capture uses Microsoft Basic
  Render Driver; its timings are not hardware-GPU performance measurements.
- `cargo xtask perf --quick` completed with exit 0; measurements are in
  `target/perf/results.json` and `target/grainy-perf-quick.log`. Existing
  over-budget UI scenarios remain. No tracked budget or baseline was changed;
  the cross-platform stored baseline is not a same-machine regression oracle.

## 240% tip thickness and live CSP comparison (2026-10-15)

The previous importer incorrectly constrained `BrushThickness=240` to legacy
roundness 1.0. Native property 0x41a is converted by 0.01 into runtime +0x208
in `0x142b80a20`; property 0x41c selects the thickness axis through flag 0x40.
`0x1422e0db0` evaluates thickness, `0x142618d40` forwards it, and
`0x14264b860` applies the selected local-axis scale before rotation. The
minimum for positive radius r is `max(t, min(1, 1/r))`, with no upper-one
clamp. For this SUT the local Y scale is 2.4: the 52x72 sampled tip at 2px
particle diameter has support approximately 1.444x4.8px. This does not change
the spray-area diameter, count or spacing. Raw findings and constants are in
ignored `target/rea-tools/csp/thickness-findings.md` and associated JSON.

Prism preserves this as optional `cspTipScale: [1, 2.4]`, independently of
legacy roundness. Rendering applies it in tip coordinates and expands damage
bounds to avoid clipping rotated tips. Presets and preview cache preserve the
field. Commands reject invalid scales and scaled diameters above 5000px;
direct rendering bounds them defensively. The 1000% scale cap is Prism's
work limit, not a verified CSP UI maximum. Thickness pressure/random controls
remain outside this static-scale implementation.

Live CSP was inspected using Computer Use after the maintainer resumed control.
Its Grainy Pen settings visibly confirm 15px, 90%, thickness 240% with vertical
direction and 2px particles. A separate transparent 512x512 document was
created, a horizontal mouse drag drawn, and the original PNG saved as
`target/rea-tools/csp/csp-live-15px-90.png`. The user's original illustration
was retained. Prism renders use the same nominal dimensions/settings, a
horizontal path x64..444 at y254 and pressure1. The actual mouse sample
stream and random seed are not synchronized, so this is a controlled visual
and statistical comparison, not a registered pixel-equality oracle.

`thickness-live-comparison.png` shows CSP / before / after on identical 0.6-gray
backgrounds at 3x nearest enlargement. No generated artwork is substituted.
Metrics in `thickness-live-metrics.json` use x100..409, y247..261:

| Measurement | CSP | Prism before | Prism after |
|---|---:|---:|---:|
| Mean core alpha | 0.7169 | 0.3817 | 0.6481 |
| Nonzero core fraction | 1.0000 | 0.5305 | 0.8286 |
| Core fraction above alpha 0.5 | 0.6761 | 0.4585 | 0.7604 |
| Maximum alpha | 1.0000 | 0.9020 | 0.9020 |
| Full nonzero vertical extent | 26px | 16px | 20px |

The thickness correction substantially changes coverage, but **the results
are not identical**. CSP has faint edge pixels and stronger peak accumulation;
Prism retains more empty pixels and a different distribution of middle alpha.
The SUT enables unsupported `BrushUseWaterEdge`; that is a concrete remaining
lead, not proof it alone explains every difference. Exact accumulation,
input sampling and random-stream differences also remain unverified.

Current native test build: `target/fast/prism.exe`, 2026-10-15 23:16 KST,
67,658,752 bytes, SHA256
`c47aa579f911fbff153cbf97ed552a020ab46110791103acc8627c464fb3bb2c`.
Reimport the SUT before testing. Paint109/IO128 unit tests and the explicit
local 501px material oracle pass; engine995 pass. UI1375 pass with the same
three pre-existing Windows save-path failures (13 ignored in engine and UI).
The sandboxed engine run failed filesystem operations; the same current test
binary passed outside the sandbox. See `target/thickness-engine-verified.log`
and `target/thickness-ui-verified.log`.

Final IO corpus:405 pass, zero failures, three ignored across43 suites.
Current panic_hunt and layers29/0 pass. Scoped all-target Clippy passes with
only the four previously documented baseline categories allowed on the command
line. Current offscreen screenshot `target/thickness-final-ui.png` was visually
inspected:15px/90% controls, actual Prism after PNG and a separate synthetic
preview with the new scale. The snapshot uses Microsoft Basic Render Driver.

The final `cargo xtask perf --quick` completed and wrote
`target/perf/results.json` (log `target/thickness-perf.log`). Existing UI
scenarios remain over budget; no performance baseline or budget was changed.
All scheduled validation is complete; the three known UI path failures and
CSP visual differences above remain open.

## Imported tool-property presentation (2026-10-16)

The local CSP 5.0.4.0 executable retains SHA256
`2e08e084c7f2256d4bba1d6a5bfcdd3498b8cd026667e1952e116c56c9ac9a2a`.
This investigation used authorized read-only native analysis and direct UI
experiments on a duplicate sub-tool; it is not strictly behavior-only research.
Raw Ghidra output, private SUTs and SHA256 inventories remain in ignored
`target/rea-tools/csp/display-*` artifacts. Prism's implementation is independent.

Confirmed structure:

- `NodeVariantID` selects current display and brush settings; `NodeInitVariantID`
  selects initial settings. Grainy and another local pen have two corresponding
  rows. `Manager.CommonVariantID=44` has no matching exported row in these files;
  Prism does not fabricate or merge that absent row.
- `VariantShowParam` is a big-endian u32 array frame: header byte size 12, item
  count, element byte size 4, followed by the visible property IDs. Native writer
  `0x1429e9590` reserves/backfills this header. Reader `0x1429e8e90` applies the
  IDs as visibility flags on available property records and retains unknown IDs.
  It does not reorder known controls; writer emits their canonical order.
- `VariantShowSeparator` is the per-variant **Show Category** option. Key reader
  `0x1429e91c0` and writer `0x1429e98d0` bind it independently of the array.
- On a duplicate named Prism Display Research, turning only Brush Size's eye
  off removed ID 1000 and changed count 12 to 11. Turning Show Category on changed
  only the category scalar from 0 to 1. Export counters and archive timestamps
  also changed; those are not display controls.
- Changing Opacity from Show Slider to Show Indicator changed no Node/Variant
  fields in the exported SUT. Selecting original Grainy retained its own category
  and visibility but shared the indicator setting. Indicator style therefore
  belongs to app display preferences, not imported preset metadata. The original
  slider was restored after observation.
- Texture Density's plus button expands the Scale ratio child (ID 120); the
  collapsed view hides it even when it is present in ShowParam. The UI experiment
  restored the collapsed state. Arbitrary user reordering remains unverified.

Verified display properties include Brush Size 1000, Opacity 10, Composite Mode
30, Anti-aliasing 20, Thickness 1050, Amount of paint 1081, Density of paint 1083,
Color stretch 1085, Texture 100, Texture Density 110, Texture Scale 120,
Watercolor edge radius 1201, Stabilization 40, Adjust by speed 41 and vector
magnet power 1241. Property 1201 contains radius plus units; its UI checkbox also
needs the separate `BrushUseWaterEdge` flag. Grainy's mixing values 80/64/42 are
stored despite both watercolor-enable flags being zero, explaining disabled rows.
These mappings are supported by the existing native property-reader/writer traces,
not inferred only from UI order.

Prism stores explicit optional SUT provenance on the preset, outside BrushSettings:
original display membership/category, optional user override, input/output operator
IDs and an allowlist of source scalar values. Legacy and ABR presets have no SUT
metadata. Valid empty visibility means hide all; malformed/missing display framing
warns and falls back to size/opacity without rejecting an otherwise usable brush.
The 512-item display limit is Prism defensive policy, not a claimed CSP maximum.
Unknown IDs remain bounded and preserved. `PrismTextureScaleFactor` is Prism-owned
presentation metadata recording material downsampling, allowing the UI to show the
source scale percentage while retaining the renderer's bounded tile scale.

The original texture's display name is inside an encoded C2F material catalogue
not decoded by the current importer. `texture_name` stays empty for these files;
the UI must use a generic imported-texture label rather than invent a name. This
work does not establish every tool family's conditional control layout or implement
unsupported watercolor/magnet/stabilization rendering.

Control availability is not inferred from scalar-column presence: SUT Variant rows
can retain values for disabled or inapplicable controls. Import preserves operator
IDs exactly (including unrecognized families); missing IDs stay unknown rather than
being guessed as the known brush family. The initial presentation catalog groups
Ink mixing before Anti-aliasing and Brush Tip controls as observed in CSP. The two
original local visibility lists do not by themselves establish the relative order
of every hidden category, so no universal ordering claim is made for other operator
families. Unknown visible parameter IDs produce an explicit import warning while
remaining preserved in the original metadata.

For operator families not yet mapped, the panel still binds verified visible
property IDs to the imported runtime BrushSettings (size, opacity and other
implemented values). Showing stale source values here would disagree with actual
painting after a value edit. Only additional hidden-control availability is gated
on the verified operator family. The other local pen's seven-row layout was also
rendered separately from Grainy's twelve-ID layout; unknown extra settings remain
explicit rather than inferred from a name or the presence of a texture.

The local Grainy panel comparison uses the imported material at 15 px / 90%:

| CSP reference | Prism presentation |
| --- | --- |
| Brush Size 15, Opacity 90 | Actual brush values, editable with px / % units |
| Amount / density / stretch 80 / 64 / 42, disabled | Imported values with an inactive-CSP-settings explanation |
| Texture density 100, scale 25 under the expander | Actual texture values with percentage units and expandable scale |
| Watercolor edge enabled, radius 2.0 | Read-only source value and unsupported-effect explanation |
| Stabilization 10, adjust by speed enabled | Read-only source values and unsupported-effect explanation |
| Material texture title | Generic imported-texture label until its catalogue title is decoded |

Local offscreen evidence is `target/rea-tools/csp/prism-sut-settings-ko.png`,
`prism-sut-details-narrow-ko.png`, `prism-sut-settings-scrolled-ko.png`,
`prism-sut-categories-narrow-ko.png` and `prism-sut-other-layout-ko.png`.
The Korean narrow viewport is 460x680; the ordinary comparison is 1200x900.
These are real native UI renders. This display work does not establish pixel-identical
CSP strokes or implement the remaining unsupported rendering effects.

## Watercolor edge (2026-10-16)

Same CSP 5.0.4.0 executable (SHA256 above). Authorized read-only Ghidra analysis;
outputs `water-edge-pass1..5.txt` and `we6..we10.txt`, the private findings file
`water-edge-findings.md` and launch logs stay under ignored `target/rea-tools/csp`.
They are direct Ghidra observations, not REA Evidence records. Prism's
implementation (`crates/paint/src/csp_water_edge.rs`) is independent.

**Settings.** The property builder `0x142b80a20` reads enable 1200, radius 1201
(with unit), opacity influence 1202 and darkness influence 1203 (both /100),
process-after-drag 1204, and blur 1205 only inside the after-drag branch. Config
transfer `0x1422e5020` and the stroke setup `0x142566fc0` pass them to the edge
processor `0x1425c7f80`, which derives `R = r + 1`, window half-size `n = ceil(r)`,
`a = clamp(opacity, 0.01, 1)`, near amount `3a`, slope `10a/R`, darkness
`round(200 * darkness)` 8-bit levels, and enables blur only above `1e-8`.

**Rendering.** About sixty composite writers (`0x142650000`..`0x14266c...`), after
`mask * opacity` and the stroke texture and before the selection, call the
per-pixel edge functions (`0x1425c5e80` gray, `0x1425c6100` RGB, `0x1425c5d30`
alpha-only). For a covered stroke-mask pixel, `0x1425c7450`/`0x1425c7b50` find the
squared Euclidean distance `d2` to the nearest zero mask pixel in the
`(2n+1)²` window (initial value `(n+1)²`) and the window's maximum mask `M`. When
`0 < d2 <= R²`, with `d = sqrt(d2)`:

    f = (d > 1) ? (R - d) * 10a / R : 3a
    w = f * M * (0.95 + 0.0004 * bayer16[y mod 16][x mod 16])
    alpha = min(1, alpha + w)

The dither table at `0x1444ff8e0` (read by `0x142578ef0`) equals the standard
16×16 Bayer matrix; Prism generates it from the 2×2 base pattern (verified to
match all 256 entries). Darkness uses `share = w / (alpha_before + w)`: RGB scales
all channels by `(max - levels*share) / max` (zero when not positive); gray subtracts.

**Process after drag.** Without it the edge is live while drawing. With it,
`0x1425c5a40` runs once after the drag: `0x1425c6490` writes an 8-bit amount
`min(255, round(255 w))` for covered pixels; if blur is enabled, `0x1424b5740` →
`0x1424b3220` applies a separable integer Gaussian (horizontal then vertical, in
64-pixel aligned blocks). Kernel builder `0x1424b57d0`: `b = min(blur, 500)`,
`σ² = -b² / (2 ln(1/255))`, half-width `trunc(b)`, centre weight 65535 and
`trunc(65535 exp(-i²/2σ²))` taps; the 8-bit pass `0x1424b3c00` outputs
`floor(Σwv / Σw)` over taps inside the line. `0x1425c7250` then marks zero mask
pixels with a nonzero blurred amount (within `ceil(blur)` of the stroke) so they
composite, producing a faint halo; `0x1425c59b0` makes the writers add
`((E*257+1) >> 1) / 32768` instead of the live amount.

**Prism.** `BrushSettings.cspWaterEdge` is optional (old presets unchanged) and
bounded (radius ≤ 100 px is Prism's work policy; blur ≤ 500 px is the source
clamp). Live edges are recomputed for the dirty tiles plus neighbours within the
radius, so chunked painting equals the committed stroke at 8/16/32-bit (tested).
After-drag edges, blurred or not, apply only to the committed composite. The blur
field is limited to 64 Mi pixels (Prism policy; larger strokes commit the unblurred
edge). Coverage below one 15-bit step counts as empty. On a sparse 36 MP canvas
(diagonal 500-point 40 px stroke, release, medians of three) the live edge costs
53 ms against 40 ms without it, and the after-drag blur commit 64 ms against 9 ms
(`cargo run --release -p prism-paint --example water_edge_bench`).

**Known differences / not established.** Edge style, strength and vividness
columns have no identified consumer in this path and warn when nonzero style is
set. The per-pixel colour variant (`0x1425c6830`, used when both stroke colour
buffers exist) is not mapped; Prism darkens the stroke colour. The radius/blur
scale factor (`+0x110` of the stroke object) is assumed to be 1 for canvas-pixel
units, and non-pixel units warn. CSP excludes pixels outside the image from the
"empty" search; Prism's stroke buffer has no canvas rectangle, so it treats them
as empty.

**Live comparison.** Using the existing CSP capture `csp-live-15px-90.png` (same
nominal settings, unsynchronized input/random stream, so statistics only) and
Prism renders of the same horizontal path through `prism-cli`, alpha metrics over
x 100..409 (core rows 247..261 for the means):

| Measurement | CSP | Prism, no edge | Prism, edge | Prism, edge + 50% size |
|---|---:|---:|---:|---:|
| Maximum alpha | 1.000 | 0.902 | 1.000 | 1.000 |
| Core mean alpha | 0.717 | 0.653 | 0.867 | 0.710 |
| Core nonzero fraction | 1.000 | 0.833 | 1.000 | 1.000 |
| Core fraction above 0.95 | 0.607 | 0.000 | 0.752 | 0.596 |
| Vertical extent (px) | 26 | 20 | 34 | 26 |
| Rows with mean alpha > 0.4 | 248..259 | — | 245..262 | 248..259 |
| Faint pixels (0 < a < 0.1) | 4319 | 105 | 4157 | 4329 |

The halo decay outside the band matches closely. With the edge alone the band is
too wide. Grainy's `BrushSizeEffector` has active controls `0x30`: pressure plus
`0x20`, with a stored 50% field and a second curve `(0,1) (0.5,1) (0.8,0) (1,0)`.
If `0x20` is the tilt response whose input is 1 for a vertical pen or mouse (the
interpretation used by the separate in-progress `Dynamic.csp_tilt` work), mouse
strokes paint the spray area at 50% size. Rendering at 7.5 px reproduces every
measurement above, including the identical solid rows, which also supports the
earlier 240% particle thickness. This is a statistical match on one brush and one
path, not pixel identity; tilt mapping itself is not part of this change.
Images: `target/rea-tools/csp/water-edge-live-comparison.png` and the three
`prism-*water-edge*.png` renders.

## Effector velocity input (2026-11-15)

**Layout (from the tilt trace above).** Control `0x40` takes its minimum from header word 20
(`+0x20`) and its response from the third curve block (length in word 44). Every local velocity
curve is the default `(0,1) (1,0)`: the value falls from full at rest to the minimum at full speed.

**Measured: what speed reaches 1.** CLIP STUDIO PAINT 5.0.4 on Tablet PC, 밀리펜 (size 10, no
stabilization, `BrushSizeEffector` pressure minimum 80 % and velocity minimum 60 %), synthetic pen
strokes at pressure 1 and constant speed, line width as coverage summed per column over the middle
of each stroke, velocity input `v = (1 − width ratio) / 0.4`:

| Screen px/ms | 0.75 | 1 | 1.5 | 2 | 3 | 4 | 5 | 6 | 8 | 12 | 16 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `v`, view 57.4 %, 8 ms samples | 0.13 | 0.15 | 0.19 | 0.19 | 0.30 | 0.50 | 0.56 | 0.73 | 1.05 | 1.20 | 1.12 |
| `v`, view 100 %, 8 ms samples | | | | 0.29 | | 0.51 | | 0.88 | 1.02 | | |
| `v`, view 100 %, 16 ms samples | | 0.15 | | 0.32 | | 0.52 | | | | | |

- The same on-screen speed gives the same input at 57.4 % and 100 % view: the speed is in screen
  pixels, not canvas pixels (canvas pixels would have put the 57.4 % row near 0.9 at 4 px/ms).
- Twice the distance per sample at twice the interval gives the same input: it is a speed in time,
  not a distance per sample.
- A line through the origin fits all 16 points with `v = speed / 7.8` (RMS 0.05); Prism used
  `speed / 8` (`CSP_SPEED_FULL`, RMS 0.052), clamped to 0..1. Superseded: `v` here reads the
  width as linear in the brush size, which it is not; read through the size, full speed is
  9.3 px/ms (see Line width to brush size below).

**Prism.** `Dynamic.cspSpeed { minimum, curve }` multiplies the value by
`minimum + (1 − minimum) · curve(v)`, like `cspTilt`. `PathWalker` gives each step its segment's
speed in document pixels per ms times the zoom; the UI sends `pixelsPerPoint` with each stroke so
the speed is in physical screen pixels as in CLIP STUDIO (the zoom is in view points). Without
timestamps (`paint.stroke` points with equal times) the speed is 0 and the value stays full.
The same 16 strokes in the app at the same on-screen scale (zoom 0.383 × 1.5 pixels per point),
width relative to the slowest stroke:

| Screen px/ms | 1 | 2 | 3 | 4 | 5 | 6 | 8 | 16 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| CLIP STUDIO | 0.941 | 0.924 | 0.881 | 0.799 | 0.777 | 0.711 | 0.581 | 0.554 |
| Prism | 0.965 | 0.920 | 0.840 | 0.805 | 0.738 | 0.697 | 0.557 | 0.529 |

**Smoothing (measured the same day).** 밀리펜 at 100 % view, strokes that change speed at one input
point: 0.5 px/ms (4 px a sample) then 8 px/ms (64 px), the reverse, 0.5 then 4 px/ms, and the first
case again with 16 ms samples. Velocity input along the path (`v` from the width as above):

| Slow → fast, 8 ms samples, px past the switch | 0 | 16 | 32 | 48 | 64 | 96 | 128 | 160 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| CLIP STUDIO | 0.07 | 0.21 | 0.29 | 0.37 | 0.47 | 0.75 | 0.90 | 0.98 |
| two-segment mean, interpolated | 0.06 | 0.18 | 0.30 | 0.41 | 0.53 | 0.77 | 1.00 | 1.00 |
| Prism after the change (app, same strokes) | 0.01 | 0.12 | 0.26 | 0.39 | 0.51 | 0.81 | 1.09 | 1.13 |

- At each input point the input is the mean speed of the two segments before it: the first fast
  point reads 0.47 (mean of 0.06 and 1: 0.53), the next 0.90–0.98; slow then 4 px/ms reads 0.28 at
  its first point (predicted 0.28).
- It is two samples, not a time span: with 16 ms samples the first fast point still reads 0.48 and
  the second 0.92 (a 16 ms window would read 1 at once).
- Between two input points the value changes linearly along the path (the dab widths in between
  follow a straight line between the two points' values).
- At the stroke's start the first point reads 0 and the second 0.61–0.67 for a fast start; counting
  the missing earlier segment as rest gives 0.5, not counting it 1. Prism counts it as rest.

Prism's `PathWalker` keeps the last segment (on-screen length and duration) and the input at the
last point: each new point gets the distance over the time of its segment and the previous one
(the mean of the two speeds when the intervals are equal; see Stroke start for unequal ones), and
a step at fraction `f` of a segment gets `from + (to − from)·f`. A move without timestamps repeats
the previous segment. Prism's values above 1 at full speed are the width difference already seen
at constant speed (Prism's lines end slightly thinner at small sizes), not the speed.

**With stabilization (measured the same day).** 밀리펜 with Stabilization 15 (no Adjust by speed,
stickiness 0), 100 % view, five strokes from x 360: 4 px/ms and 8 px/ms throughout, 0.5 then
8 px/ms (switch at x 600), 8 then 0.5 px/ms (switch at x 936), and 0.5 px/ms. Each raw stroke ends
at x 1128–1176 and its pen-up frame (pressure 0) follows 8 ms later. `v` from the width as above,
which also counts thinning from pressure (pressure minimum 80 %):

| Stroke, x | CLIP STUDIO | Prism before | Prism after |
| --- | --- | --- | --- |
| 4 px/ms, 600 / 900 / 1050 / 1100 / 1150 | 0.40 / 0.48 / 0.77 / 0.88 / 0.95 | 0.38 / 0.42 / 0.43 / 0.43 / 0.43 | 0.51 / 0.51 / 0.71 / 0.82 / 0.95 |
| 8 px/ms, 480 / 600 / 900 / 1050 / 1120 | 0.95 / 1.07 / 0.96 / 1.26 / 1.36 | 0.75 / 0.83 / 0.81 / 0.84 / 0.95 | 1.09 / 1.10 / 1.10 / 1.37 / 1.45 |
| 0.5 → 8, 664 / 800 / 900 / 1000 | 0.40 / 0.77 / 0.91 / 0.98 | 0.36 / 0.67 / 0.73 / 0.73 | 0.37 / 0.66 / 0.95 / 1.24 |
| 8 → 0.5, 700 / 900 / 936 / 1170 | 0.98 / 0.35 / 0.23 / 0.43 | 0.80 / 0.34 / 0.17 / 0.01 | 1.11 / 0.46 / 0.24 / 0.41 |
| 0.5 px/ms, 1140 / 1150 / 1158 | 0.23 / 0.37 / 0.56 | 0.00 / 0.00 / 0.13 | 0.13 / 0.33 / 0.53 |

Mean difference from CLIP STUDIO over all 42 points (`v` capped at 1): 0.159 before, 0.041 after.

- The input is the speed of the stabilized brush, not of the pen: the 8 → 0.5 stroke slows before
  the raw switch reaches the brush (0.35 at x 900), as the averaged position does.
- At a steady speed the brush keeps the pen's speed even while the window grows (8 px/ms reads
  about 1 throughout). Averaging the position alone moves it at three quarters of the speed while
  the window ramps up by half a sample per input (Prism before: 0.75–0.84). Averaging the sample
  times with the same weights as the positions gives the pen's speed and matches every row.
- The pen-up catch-up thins the end of the line: a slow stroke, where the speed changes little,
  still thins over its last 20–30 px (0.5 px/ms row). Feeding the release sample again with
  pressure 0 (the pen-up frame's pressure) matches it; with the last contact pressure the end
  stays full until the last pixels (Prism before).
- With the times averaged and the release sample carrying the last contact time, the catch-up
  moves at the stroke's own speed (4 px/ms reads 0.5 plus the pressure thinning, 8 px/ms the
  thinnest line the pressure minimum allows). Catch-up samples with a fixed 8 ms interval would
  slow down towards the end, and samples all at one time would keep the last speed; both fit
  worse in an offline replay of the same strokes.

Prism: `Stabilizer::average` averages `time` like `x`, `y` and pressure, and after a moving stroke
`finish` feeds `{ pressure: 0, ..last }` (a stationary click keeps its pressure). Remaining
differences: the first 40–100 px of a stroke (see Stroke start) and Prism's line already being
slightly thinner at full speed. Not measured: Adjust by speed, stickiness above 0, and whether a
mouse's release sample also has pressure 0 (Prism applies it to every pointer).

**Stroke start (measured the same day).** 밀리펜 without stabilization, 100 % view, strokes from
x 360 that start moving at once (2, 4, 8 and 16 px/ms with 8 ms samples, 8 px/ms with 16 ms
samples, one 4 px slow sample then 8 px/ms) and the same after the pen rests 40 or 80 ms (samples
at the down position). `v` from the width against a 0.5 px/ms stroke, at the first input points:

| Stroke | First point | CLIP STUDIO | Two-segment mean | Distance over time, 8 ms rest |
| --- | --- | ---: | ---: | ---: |
| rest 80 ms, then 8 px/ms (8 ms samples) | x 424 | 0.51 | 0.50 | 0.50 |
| 8 px/ms with 16 ms samples, at once or after 40 ms rest | x 488 | 0.70–0.73 | 0.50 | 0.67 |
| 8 px/ms (8 ms samples) at once | x 424 | 0.67 | 0.50 | 0.50 |
| 4 px/ms at once: points 2–4 (peak), then steady | x 424–488 | 0.51–0.59 (0.63), 0.51 | 0.50 | 0.50 |
| 4 px/ms after 40 ms rest: points 2–4, then steady | x 424–488 | 0.44–0.49, 0.50 | 0.50 | 0.50 |

- A pen resting before it moves is a run of segments at speed 0: after 80 ms of rest the first
  fast point reads half its speed and the next the full speed. Prism's canvas dropped samples that
  did not move, so the first move's duration spanned the whole rest and its speed came out near 0
  (0.03 at x 424 after 40 ms). It now keeps them when a dynamic reads the velocity input
  (`BrushSettings::reads_speed`), as it already did for the airbrush.
- With unequal intervals the input is the distance over the time of the two segments, not the mean
  of their speeds: a 16 ms fast segment after an 8 ms rest reads 0.73 (two thirds: 0.67; the mean:
  0.5). The same holds at the stroke's start without a rest, so the missing segment counts as an
  8 ms rest (`CSP_REST_MS`): a 16 ms rest would read 0.5.
- Strokes that move at once read 10–25 % faster than their speed for about the first 30 ms (8 px/ms
  0.67 at the first point; 4 and 2 px/ms overshoot their steady value and settle by about the fifth
  sample), and not at all after a rest. This reads like CLIP STUDIO timing the first samples late
  (a stall when the stroke starts, then a burst), not a rule of the effector; Prism does not
  reproduce it. Inference, not traced.
- Within a segment CLIP STUDIO's value rises a little faster just after a point than a straight
  line (about +0.1 in the first 8–16 px of a stroke); with `v` read through the brush size this
  is the width's curve, not the input (see Between input points: withdrawn).

Mean difference from CLIP STUDIO over 34 points of each stroke (`v` capped at 1): the first seven
strokes 0.076 before, 0.048 after (resting 40 ms then 8 px/ms 0.184 → 0.031, 16 ms samples
0.088 → 0.047); the seven confirming strokes 0.066 with the resting samples kept but speeds
averaged, 0.043 with distance over time (16 ms samples 0.119 → 0.042–0.044). The stabilized
strokes above are unchanged.

**Between input points: withdrawn.** A fit of the shape between two input points (with `v`
read from the width as above) favoured `1 − (1 − f)^1.5` over a straight line (19 strokes:
0.040 → 0.032), and Prism shipped it briefly. Read through the brush size (next section) the
straight line fits best (the 10 strokes without the start burst: 0.021 for a line, 0.023 for
`^1.5`); the faster rise just after a point was the width's own curve, so Prism interpolates
linearly again.

**Line width to brush size (measured the same day).** Strokes of one size at a time, made with
pressure 1 or 0.02 and 0.5, 4 and 16 px/ms (밀리펜, 100 % view, the tool unchanged), and lone
taps. Width (coverage summed down a column) in pixels:

| Stroke | Brush size | CLIP STUDIO | Prism before |
| --- | ---: | ---: | ---: |
| pressure 1, 0.5 px/ms | 9.8 | 8.64 | 8.56 |
| pressure 0.02, 0.5 px/ms | 7.8 | 6.60 | 6.54 |
| pressure 1, 16 px/ms | 6.0 | 4.64 | 4.57 |
| pressure 0.02, 16 px/ms | 4.8 | 3.28 | 3.26 |
| pressure 1, 4 px/ms | | 7.15 | 6.83 |
| pressure 0.02, 4 px/ms | | 5.33 | 5.11 |

- At the same brush size the two apps draw the same width (within 0.08 px down to 4.8 px), so
  Prism's thin fast lines were not a rendering difference. Only the 4 px/ms rows differ: Prism
  read a higher velocity input there.
- The width is not linear in the size: it runs about 1.2–1.4 px below it (9.8 → 8.6, 6 → 4.6,
  4.8 → 3.3), so `v = (1 − width ratio) / 0.4` overstates fast strokes (16 px/ms read 1.15).
  Every `v` in the tables above is that proxy.
- Read through the size instead (a quadratic fit of width against size from Prism's own
  strokes of known size, RMS 0.04 px), CLIP STUDIO's velocity input is 0.04 / 0.25 / 0.42 / 0.86
  / 1.0 at 0.5 / 2 / 4 / 8 / 16 px/ms: linear from 0 and full at 9.3 px/ms (through the origin;
  2 px/ms is 0.035 above it). `CSP_SPEED_FULL` is 9.3 (was 8).
- Re-checked on true values: distance over time with an 8 ms rest still fits the stroke starts
  better than the mean of speeds (19 strokes: 0.030 against 0.039).

The same strokes in the app, mean width difference from CLIP STUDIO per column (px):

| Strokes | Full at 8, eased | Full at 9.5 | Full at 9.3 |
| --- | ---: | ---: | ---: |
| 7 confirming starts | 0.242 | 0.212 | 0.177 |
| 7 first starts | 0.336 | 0.239 | 0.200 |
| 5 speed steps | 0.310 | 0.115 | 0.111 |
| 6 single-size strokes | 0.216 | 0.075 | 0.078 |
| 5 stabilized strokes | 0.242 | 0.254 | 0.227 |
| all 30 | 0.270 | 0.182 | 0.160 |

**Stabilized strokes re-checked through the size (same day).** The five stabilized strokes,
CLIP STUDIO's widths read as brush sizes and compared with offline replays of the same input
(dab diameters; the replay of the shipped model matches the app's own strokes, 0.044 against
0.045). Mean difference in `v` (size difference / 4) per part of each stroke:

| Model | 4 px/ms middle, end | 8 px/ms middle, end | 0.5 → 8 ramp, end | 8 → 0.5 drop, end | 0.5 px/ms end | Mean |
| --- | --- | --- | --- | --- | ---: | ---: |
| shipped: time averaged, release at pressure 0 | 0.025, 0.086 | 0.017, 0.010 | 0.104, 0.130 | 0.014, 0.017 | 0.029 | 0.044 |
| release at the last contact pressure | 0.025, 0.292 | 0.018, 0.186 | 0.140, 0.096 | 0.014, 0.049 | 0.122 | 0.095 |
| time not averaged | 0.103, 0.131 | 0.197, 0.177 | 0.124, 0.109 | 0.128, 0.018 | 0.029 | 0.103 |
| both (the model before 2026-11-15) | 0.103, 0.342 | 0.202, 0.386 | 0.162, 0.373 | 0.128, 0.049 | 0.122 | 0.188 |
| the pen-up frame as one more sample (pressure 0, 8 ms later) | 0.025, 0.127 | 0.017, 0.134 | 0.116, 0.055 | 0.014, 0.017 | 0.030 | 0.055 |
| level 12 / 10 / 8 / 6 instead of 15 | | | 0.090 / 0.073 / 0.042 / 0.041 ramp | | | 0.049 / 0.053 / 0.056 / 0.065 |

- Both earlier conclusions hold on true values: the release at pressure 0 and the averaged time
  each halve the error.
- What is left sits in two places. The slow → fast stroke (60 slow samples, 9 fast, then pen-up)
  thins sooner in CLIP STUDIO (size 7.47 against 8.10 at x 756) and ends less thin (5.94 against
  5.32 at x 1172). The 4 px/ms stroke thins about 40 px sooner after pen-up (7.76 against 8.03 at
  x 996). A smaller window fits the ramp but breaks the 4 px/ms end, the drop and the slow end,
  so the window is not the cause. Both lines end at the same place (within 1–2 px of the raw end).
  With this brush the end's thinning is pressure and speed together, so these strokes cannot tell
  which of the two differs. A brush with only velocity on its size (or only pressure) would.
- The 8 px/ms stroke reads thinner in CLIP STUDIO between x 500 and 650 (size 6.21 against 6.64
  at x 564) and matches after that: CLIP STUDIO's start burst (Stroke start), delayed by the
  stabilizer. Not modelled.

**Pressure and velocity apart (measured the same day).** A copy of 밀리펜 (deleted afterwards,
밀리펜 itself untouched) with Stabilization 15 and its size effector on velocity only, then on
pressure only; the same five strokes, sizes read through the width as above:

| Velocity only, x | 788 | 812 | 860 | 980 | 1100 | 1172 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 0.5 → 8 px/ms, CLIP STUDIO | 7.33 | 7.25 | 7.25 | 7.25 | 7.25 | 7.25 |
| same, Prism | 7.97 | 7.86 | 7.63 | 7.08 | 6.67 | 6.69 |

- With velocity only the line keeps one width from the pen-up point (x ≈ 812, the same place in
  both apps) to its end, in every stroke: the catch-up adds no speed, and the velocity input
  stays at its value when the pen lifted. Prism's catch-up samples carry averaged times and read
  the stroke's own speed (thinning on to 6.67).
- With pressure only the two apps agree to 0.1 px on average (0.094 px), including the pen-up
  drain: the window (15) and the release at pressure 0 are right. CLIP STUDIO starts thinning
  about one sample (8–12 px) sooner after pen-up.
- What differs is the speed before the pen lifts in the slow → fast stroke: CLIP STUDIO reads
  0.69 at the lift, Prism 0.54. A uniform 15-sample window ramps 9/15 of the way in the 9 fast
  samples; CLIP STUDIO about 0.79 of the way, as a 12-sample window would, yet its lift point and
  its pressure drain match 15. The 4 px/ms stroke also reads faster stabilized (0.48) than
  unstabilized (0.42), likely CLIP STUDIO's start burst carried by the averaged times. Not
  explained.
- Tried in the app: freezing Prism's velocity at the lift (pen-up samples at the lift's time)
  makes it worse while the ramp differs (velocity only 0.154 → 0.175 px, 밀리펜 0.178 → 0.205),
  because Prism lifts at a lower speed. Not shipped; it belongs with a fix for the ramp.

**Stabilized velocity (same day).** Candidate filters for the velocity input, replayed against
the velocity-only strokes (mean size difference in px; the input held from the lift on):

| Velocity input | Mean | 0.5 → 8 ramp, end | 8 → 0.5 drop |
| --- | ---: | --- | ---: |
| speed of the stabilized path (shipped) | 0.199 | 0.52, 0.71 | 0.06 |
| raw speeds, uniform over the window | 0.211 | 0.52, 0.71 | 0.15 |
| raw speeds, weights `(W − k) / W` | 0.105 | 0.12, 0.03 | 0.19 |
| raw speeds, weights `(level − k) / level` | 0.095 | 0.12, 0.03 | 0.07 |
| the larger of the path speed and `(W − k) / W` | 0.092 | 0.12, 0.03 | 0.06 |

`W` is the current window, `k` a sample's age (0 = newest) and the raw speed each sample's
two-segment speed (distance over time with the 8 ms rest, as unstabilized). The single filter
weighted by the level fits as well as the two-filter maximum, and it is what Prism uses
(`Stabilizer::speed`): the k-th newest raw speed weighs `(level − k) / level`, over the same
fractional window as the positions, and the value holds from pen-up to the end. The path itself
is unchanged (uniform window, so the lift point and the pressure drain still match). The fit
rests on one stroke that separates the filters (slow → fast); the others agree with all of them.

In the app, mean size difference from CLIP STUDIO over the five strokes:

| Brush | Before | After |
| --- | ---: | ---: |
| velocity only | 0.154 | 0.089 |
| pressure only | 0.094 | 0.092 |
| 밀리펜 (both) | 0.178 | 0.124 |

The slow → fast stroke goes from 0.39 / 0.44 px (ramp / end) to 0.14 / 0.05 with velocity only.
Still open: with 밀리펜 the 4 px/ms end reads 0.34 → 0.40 (CLIP STUDIO drains pressure about
one sample sooner after pen-up, and its 4 px/ms speed reads 0.48 stabilized against 0.42
unstabilized). Unstabilized strokes are unchanged.

**The 4 px/ms end (same day, no change).** Sizes along the 4 px/ms stroke (25 samples) with
each brush, CLIP STUDIO / Prism:

| x | 540–680 | 756 | 852 | 972 | 1020 | 1092 | 1140 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| velocity only | 8.34 / 8.29 | 8.26 / 8.28 | 8.17 / 8.29 | 8.05 / 8.28 | 8.05 / 8.28 | 8.05 / 8.28 | 8.05 / 8.28 |
| pressure only | 10.09 / 10.03 | 10.09 / 10.03 | 10.09 / 10.03 | 9.99 / 10.03 | 9.26 / 9.45 | 8.65 / 8.74 | 8.33 / 8.29 |
| 밀리펜 | 8.35 / 8.29 | 8.25 / 8.30 | 8.17 / 8.29 | 8.02 / 8.30 | 7.44 / 7.91 | 6.84 / 7.30 | 6.65 / 6.94 |

- Velocity: after the start burst CLIP STUDIO reads the pen's speed (8.34, as unstabilized
  4 px/ms strokes do to their end), then speeds up slowly from x ≈ 700 to the lift (0.415 → 0.49)
  and holds that. x ≈ 700 is where the window has grown to 8.5 and starts growing by less than
  half a sample per input, but no rule tried reproduces the rise: averaging the raw speeds
  (uniform or weighted) gives a constant for a constant pen; the path's speed with raw times
  starts at three quarters and rises only to the pen's; a velocity window always as long as the
  level only lowers the start. Unstabilized strokes of 20–25 samples stay flat, so it is the
  stabilizer, not the stroke's length.
- Pressure: after pen-up CLIP STUDIO drops sooner and then more slowly (9.26 against 9.45 at
  x 1020, 8.65 against 8.74 at 1092) and ends the same. Averaging the pressure with the
  velocity's weights, `(level − k) / level`, reproduces that on the 4 px/ms, 8 px/ms and slow
  strokes (replay: 0.132 → 0.082, 0.201 → 0.102, 0.162 → 0.144 px) but doubles the slow → fast
  end (0.100 → 0.220), where CLIP STUDIO drains less than either model. Not shipped.
- On 밀리펜 the two add up: 0.07 of velocity input (about 0.3 px at this size) and the earlier
  drop give the 0.40 px. Both need a stroke that separates them better, such as a 4 px/ms stroke
  twice as long (the window full well before the lift) and a fast stroke that lifts at once.

**Stabilized velocity, revised (same day).** Read per stabilized sample, CLIP STUDIO's velocity
input over the pen's own speed follows how fast the window grows (`dW` per input), not the
window: about 1 while `dW` = 0.5 (up to a window of 8.5 at level 15), rising as the growth slows
(at 2 px/ms: 1.11 at `dW` 0.35, 1.18 at 0.23, 1.24 at 0), flat once the window is full. The
stabilized path, timed by the raw input, moves at `1 − dW/2` of the pen: 0.75 while the window
grows by half a sample. So the input is the path's speed over raw time divided by 0.75. Fitted
per sample over all eleven velocity-only strokes (mean `|Δv|`):

| Velocity input | All | 0.5 → 8 ramp | 8 px/ms, 5 samples | 2 px/ms, 55 samples |
| --- | ---: | ---: | ---: | ---: |
| raw speeds weighted `(level − k) / level` (shipped before) | 0.028 | 0.014 | 0.158 | 0.068 |
| stabilized path over raw time | 0.052 | 0.024 | 0.279 | 0.092 |
| stabilized path over raw time ÷ 0.75 | 0.015 | 0.009 | 0.073 | 0.028 |

Prism: `Stabilizer::speed` is now the two-segment speed of the stabilized outputs over their raw
input times, divided by `PATH_SPEED_SCALE` (0.75), held from pen-up. Why CLIP STUDIO divides by
0.75 is not known; it is measured at level 15 with 8 ms input only (Adjust by speed and sparse
input untested). In the app, mean size difference from CLIP STUDIO:

| Strokes | Before | After |
| --- | ---: | ---: |
| 6 long velocity-only (to the lift) | 0.277 | 0.129 |
| 5 velocity-only | 0.089 | 0.080 |
| 5 밀리펜 | 0.204 | 0.074 |
| 5 pressure-only (unchanged path) | 0.101 | 0.097 |

**Longer strokes (measured the same day).** The single-input copies of 밀리펜 again (deleted
afterwards), stabilization 15, six strokes: 2 px/ms for 55 and for 25 samples, 1 px/ms for 55,
3 px/ms for 37, 4 px/ms for 25 and 8 px/ms for 5. The window is full (15) from about the 43rd
sample. Velocity input read through the size, CLIP STUDIO:

| Pen speed | Unstabilized | Stabilized, window 6–8 | Stabilized, window 12.7 | Stabilized, window 15 |
| --- | ---: | ---: | ---: | ---: |
| 1 px/ms | not measured | 0.117 | 0.146 | 0.169 |
| 2 px/ms | 0.25 | 0.249 | 0.285 | 0.30 |
| 3 px/ms | not measured | 0.332 | 0.371 | (0.396 at 14.6) |
| 4 px/ms | 0.415 | 0.418 | 0.486 | |

- While the window is up to about 8.5 the stabilized input equals the unstabilized one (where
  that was measured: 2 and 4 px/ms). It then
  rises with the window, by 0.05–0.07 at 15 whatever the speed (not a fixed ratio: 1.44 at
  1 px/ms, 1.2 at 2–4, against the value at window 6–8), and stays there once the window stops growing (2 px/ms: 0.30 from the
  43rd to the 55th sample). Prism's weighted raw speed stays at the unstabilized value. No rule
  is known; it starts where the window's growth falls below half a sample per input.
- Pressure after pen-up: the same front-loaded drop on every stroke. The pressure weighted like
  the velocity input fits two strokes better and three worse (replay 0.146 → 0.130 px mean; the
  app 0.117), so it is not the rule either.
- Pen-down pressure: with pressure alone on the size, fast strokes start thin in CLIP STUDIO
  (8 px/ms: 8.89 px at x 380, 10.07 at 444; 4 px/ms: 9.40 at 380) and Prism does not. Taps
  earlier the same day agree: a tap at pressure 1 drew exactly what a tap at 0.02 drew (25.73
  units of coverage both; Prism 45.89 and 25.65). CLIP STUDIO appears to treat the pen-down
  sample's pressure as 0 (or not to read it); with stabilization that 0 is averaged into the
  first outputs. Measured with synthetic pens only, whose down frame carries the full pressure;
  a real pen's down frame is usually light. Taps modelled since; see Pen-down pressure.

**Pen-down pressure (same day).** Tried first: the pen-down sample of every pen stroke with a
CLIP STUDIO brush at pressure 0. Taps then matched, but moving strokes did not:

| Mean size difference from CLIP STUDIO at the start (px) | Before | Pen-down at 0 |
| --- | ---: | ---: |
| 7 unstabilized 밀리펜 starts (x 366–500) | 0.290 | 0.498 |
| 6 stabilized pressure-only starts (x 372–468) | 0.175 | 0.383 |
| 5 stabilized 밀리펜 starts (x 372–560) | 0.396 | 0.228 |

Prism carried the 0 along the whole first segment (pressure is interpolated between samples,
and the stabilizer's padding repeats the first sample), so an 8 px/ms stroke started at 7.9 px
where CLIP STUDIO starts at 9.4; stabilized, CLIP STUDIO is back to full pressure about two
samples after pen-down where Prism's window needed four. Shipped first: only a pen tap (a
stroke that never moves) is drawn at no pressure, the canvas zeroing its single sample's pressure
before the commit (`Drag::csp_pen`, set at pen-down for a CLIP STUDIO brush and a pen; a mouse
click and a ⇧-click line keep theirs). In the app a tap at pressure 1 now covers 25.43 units
(CLIP STUDIO 25.73, Prism before 45.89).

**In a moving stroke (measured the same day).** A copy of 밀리펜 with pressure alone on the size
and no stabilization (deleted afterwards): strokes at 2, 4 and 8 px/ms, 8 px/ms with 16 ms
samples, and 8 px/ms after a 40 ms rest, plus taps at pressure 1 and 0.5.

- Unstabilized, every stroke starts at full width from its second column on (8.71–8.92 px of
  coverage from x 360, like the middle of the line): the pen-down's 0 leaves no trace on a
  moving stroke. The tap at pressure 1 again covers 25.73. The second tap of each run reads 55.06
  (here at pressure 0.5, earlier at 0.02): its patch shows a ring around the dot, a mark of the
  second injection rather than of pressure, so it is left out.
- Replayed against the stabilized pressure-only strokes, the pen-down's 0 fits when it is a
  sample of its own before the pen's first sample (same place and time), not a replacement of
  it: mean size difference over x 364–516 0.197 → 0.120 px (six long strokes) and 0.228 → 0.123
  (five earlier strokes), the stroke starting back at full pressure after two to three samples as
  CLIP STUDIO does. Unstabilized it changes nothing (0.094 both): the next dab covers it.
- Prism: `csp_pen_down` (ui-egui canvas) puts that sample in front of a CLIP STUDIO brush's pen
  stroke, for the live stroke and the commit; a tap keeps only it, so taps are unchanged.

In the app, mean size difference from CLIP STUDIO at the start of each stroke:

| Strokes | Before | After |
| --- | ---: | ---: |
| 6 long stabilized pressure-only (x 364–516) | 0.179 | 0.116 |
| 5 stabilized pressure-only (x 364–516) | 0.213 | 0.123 |
| 5 stabilized 밀리펜 (x 372–560) | 0.396 | 0.334 |
| 7 unstabilized 밀리펜 (x 366–500) | 0.290 | 0.293 |
| 5 unstabilized pressure-only (x 364–516) | not drawn | 0.074 |

A pen tap still covers 25.43 (CLIP STUDIO 25.73).

## Effector tilt response (2026-10-16)

Same executable. Existing direct Ghidra outputs (`evidence/ghidra-effector.txt`,
`ghidra-flags.txt`, `ghidra-curves-3.txt`, `accumulation-pass2.txt`) settle the
second effector control. Reader `0x142cbf0d0` assigns header words in order: 4
supported, 8 active, 12 pressure minimum, 16 → `+0x18`, 20 → `+0x20`, 24 → `+0x24`,
then curve lengths at 32/36 and, for headers of at least 44 bytes, word 40 → `+0x1c`
(otherwise 100); 44 is the third curve length. Consumer `0x142cbf9d0` passes
`+0x18`/`+0x1c` (×0.01) and the second curve to setter `0x142572c80` when bit `0x20`
is supported and active (`0x40` uses `+0x20` and the third curve, `0x80` uses `+0x24`).
Evaluator `0x1425717f0` multiplies the pressure result by
`A + (B − A) · curve(input)` with `A` = word 16 and `B` = word 40, so the two
values need not be ordered and the response is independent of pen pressure.

Grainy's `BrushSizeEffector` has `A = 50`, `B = 100` and the curve
`(0,1) (0.5,1) (0.8,0) (1,0)`. The importer now maps active `0x20` onto the
existing `Dynamic.cspTilt` (input 1 = vertical pen or mouse, 0 = horizontal);
`CspTilt` no longer requires `minimum <= maximum`. Speed (`0x40`, imported since 2026-11-15, see Effector velocity input) and random
(`0x80`) still warn. The exact native altitude input for physical pens is not
traced here; the mouse value is supported by the comparison below.

Rendering the imported SUT unchanged (15 px, 90%, same path) now gives maximum
alpha 1.000 (CSP 1.000), core mean 0.710 (0.717), core fraction above 0.95 0.596
(0.607), vertical extent 26 (26), solid rows 248..259 (248..259) and 4329 faint
pixels (4319): byte-identical to the 7.5 px prediction above. Image:
`target/rea-tools/csp/tilt-live-comparison.png`. This remains a statistical match
on one brush and one unsynchronized path, not pixel identity.

**2026-12-31:** R4_SPARKS 2 stores a `BrushThicknessEffector` with `A = 52`, `B = 557`: the response
may pass 100 %, and was dropped by Prism's 500 % limit. The limit is 1000 % now (the largest
thickness), and thickness by pen input can stretch the tip as well as squash it.

## Stabilization and Adjust by speed (2026-10-16)

Same executable; direct Ghidra outputs `stab1.txt`..`stab12.txt` under ignored
`target/rea-tools/csp`, not REA Evidence. Prism's `crates/paint/src/csp_stabilizer.rs`
is independent.

**Settings.** Key reader/writer bind `FlickerReduction` to property `0x28` (integer),
`FlickerReductionBySpeed` to `0x29` (flag), `FlickerReductionBySpeedType` to `0x2a` and
`Stickness` to `0x32` (display IDs 40/41 are the first two). Reader `0x142b5b1b0`
(called by `0x1429a7f30`) returns the level, "speed type 0", "other speed type", the
stickiness and `0x413`; `0x1429a7f30` passes them to two input filters through setter
`0x141afbd40` (for device type 4 they are first scaled by 1.3 and 0.4). The setter
stores level `S`, stickiness `P`, start window `S` if `S <= 2` else
`clamp(min(S, P) >> 1, 2, 15)`, and for speed type 0 with `S > 2` the speed scale
`K = 2S + 100`.

**Filter.** `0x141afb2e0` appends each input (x, y, pressure, time in ms) to a
1000-entry ring and calls `0x141afb5c0`, which outputs the average of the newest `W`
samples with a fractional weight for the next older one; positions and pressure are
averaged, and missing or >1000 ms old samples repeat the oldest sample still used.
`W` is a double:

- at pen-down (state 0): the start window;
- without speed adjustment: `W += min(0.5, (S − W + 1)/S)` per input, up to `S`;
- with speed type 0 (from the second sample): `c = (K − d)/K` with `d` the distance from
  the previous raw sample, halved when positive; `W += c`, minimum 2, maximum `S`
  (start window while not yet drawing). A gap over 1000 ms passes the raw sample.

- with another speed type and `S <= 30` (setter flag `+0x3c`): over the newest
  `min(n, 30)` samples, the mean non-zero step length `v` (screen pixels) and the
  straightness `q` = bounding-box diagonal / path length; target
  `int(q·(2.5 − v)·20)` when `v < 2.5`, else `S`; at least `S` while drawing (the start
  window before); `W` moves a quarter sample per input towards it (snapping within a
  quarter) and stays within `min(n, 30)`, `n − 1` and 100. The 2.5 and 20 are the filter
  constructor's defaults (`0x141afade0`: `+0x44` = 25, `+0x40` = 200, both /10). Above
  level 30 the plain ramp applies. A second flag (`param_5`) that would use half-sample
  steps is not mapped.

**Pen-up** (`0x141afc580`, events 6/9) initially feeds the release sample again
`floor(W) − P` times. This is not the whole gesture-finalization path.

**2026-11-03 follow-up.** The actual bush-brush flick comparison exposed a missing
second phase: the existing direct-Ghidra `stab6/10/11.txt` outputs show the final
gesture route also draining the release through `0x141afc1e0` until its state ends.
Independent read-only PE constant checks on the same binary confirm the motion
threshold 2, minimum 0.5, coefficient 0.04, pressure fall threshold 0.02 and
negative pressure floor −0.2. Pressure reaching zero can interpolate the final
position; otherwise decelerating motion can end below the threshold. These facts
are recorded separately from the historical incomplete initial-repeat model;
no proprietary code or pseudocode is copied into the implementation.

Prism now independently adds a bounded release drain (at most 202 extra samples),
pressure-zero interpolation and deceleration termination, keeping stationary dot
pressure and making finish idempotent. The device-type scaling remains unverified.
The initial repeats of a moving stroke carry pressure 0 since 2026-11-15 (measured with a
synthetic pen, see Effector velocity input › With stabilization). Threshold distances use document pixels × zoom in Prism, pending
physical-pen comparison. The full live-preview policy is also not a CSP pixel oracle.
See [matched settings, timings and capture limits](brush-latency.md).

## Start and end (2026-10-16)

Same executable; direct Ghidra outputs `inout1.txt`..`inout8.txt` (private, not REA
Evidence). Prism's `crates/paint/src/csp_in_out.rs` is independent.

**Settings.** `BrushInOutType` 0x488 (0 length, 1 percentage, 2 fade),
`BrushInOutBySpeed` 0x489, `BrushInOutTarget` 0x48a, `BrushUseIn`/`InLength`/`InRatio`
0x492–0x494 and `BrushUseOut`/`OutLength`/`OutRatio` 0x49c–0x49e. Reader `0x142b6f9a0`
returns the lengths (unit-converted pixels, or ratio × 0.01). The target array is a
big-endian frame `[12, count, 12]` followed by `(effector property, enabled, value %)`
entries; applier `0x142cc1260` turns an enabled entry into evaluator control `0x100` with
minimum `value × 0.01`, and evaluator `0x1425717f0` multiplies the parameter by
`minimum + (1 − minimum) · factor`. Effector IDs in the observed arrays: 0x70 texture
density, 0x3e9 size, 0x3fd flow, 0x411 spacing, 0x41b thickness, 0x43a/0x43c colour
mixing, 0x445 blur, 0x44c sub colour, 0x450/0x452/0x454 hue/saturation/value,
0x46c/0x46e spray size/density, and six vector-related IDs.

**Taper.** The whole path is tapered after the fact (`0x1430cd8d0`, `0x142b8d050`):
percentages multiply the path length; with "by speed" each length is limited to the path
covered by its first (or last) `trunc(length · 0.04)` input segments (at least one); if
start + end exceed the path both are scaled to fit. `0x142495e50` inserts path points at
the boundaries and sets each point's factor to `sin(90° · s/start)` or
`sin(90° · d/end)` (a one-degree sine table with linear interpolation).

**Prism.** `BrushSettings.cspInOut` (mode, start/end, by speed, targets size, flow,
texture density, spray size and spray density). The taper is evaluated per dab from the
path distance with an exact sine. A committed stroke (`render_stroke`, symmetry commit,
`dabs`) resolves the lengths from the walked path after stabilization and smoothing;
a stroke being drawn knows only a pixel-length start, so the end appears on release.
Fade (type 2), non-pixel units and other targets (spacing, thickness, colour, blur)
warn. Both local SUTs have start and end disabled, so this is checked only with
synthetic settings, not against a CSP render.

## Color mixing (2026-10-16)

Same executable; direct Ghidra outputs `mix1.txt`..`mix7.txt` (private, not REA
Evidence). Prism's `crates/paint/src/csp_mixing.rs` is independent.

**Settings.** `BrushUseWaterColor` 0x43e, `BrushWaterColor` 0x438 (mixing type),
`BrushMixColor` 0x439 (amount of paint, display 1081), `BrushMixAlpha` 0x43b (density,
1083), `BrushMixColorExtension` 0x43d (color stretch, 1085), `BrushColorMixingMode`
0x43f, effectors 0x43a/0x43c. The builder `0x142b80a20` stores enable `+0x358`, type
`+0x35c`, amount/100 `+0x368`, density/100 `+0x3c8` and stretch/100 `+0x428`.
`0x1422e09a0` evaluates amount and density per dab through their effectors (capped at
1); with mixing off they are 1 and stretch 0.

**Pick-up.** While a dab is rasterized (`0x14264cb30` → `0x14261e9c0`), every footprint
pixel adds the layer pixel with the stroke coverage composited over it: alpha sum,
alpha-weighted colour sums and a pixel count (transparent pixels count). Before the next
dab, `0x14261e4f0` forms the mean alpha and alpha-weighted mean colour (white when no
alpha) and blends them into the picked colour with `k = 0.05 / (stretch + 0.05)`: the
first pick is taken directly; with no picked alpha the new colour replaces the old one
at alpha × k; an empty sample only fades the alpha by `1 − k`.

**Dab colour.** `0x142562f50` (type 0): dab opacity `(1 − d)·A + d`; for amount
`a < 1` the colour is `(brush·a² + picked·(1 − a²)·A) / (a² + (1 − a²)·A)` (the picked
colour itself at `a = 0`). The first dab has no pick and paints the brush colour.

**Compositing.** A mixing dab moves the pixels it covers towards its colour *and* its
alpha (`(1 − d)·A + d` times the dab opacity), weighted by the tip value, so paint can
lower the alpha of what it covers. Each dab lays over the result of the previous ones:
a later dab's colour and alpha replace earlier ones even where coverage is already full.
The first dab picks up what is under its own footprint (pen-down pick).

**Prism.** `BrushSettings.cspMixing` with per-dab `paintAmount`/`paintDensity`
(effector dynamics), a picked-colour reservoir in `StrokeRenderer`, and the layer's
pre-stroke pixels as the sampling source (commit, live and symmetry paths); without a
source only the stroke itself is picked up. The coverage map keeps each pixel's mixed
colour plus target alpha and, for mixing brushes, lets every dab paint over the stored
values (`paint_over`); compositing lerps colour and alpha towards them
(`csp_mixing::blend_towards`). Samples are taken after each dab is accumulated, over
the dab's whole tip square (`in_tip_quad`). Mixing types other than 0 (separate "running"
samplers) warn and use this blend.

**Pick-up footprint.** `0x14264cb30` walks every pixel of the dab polygon's scan spans and
passes each to `0x14261e9c0` with stroke coverage 0, so the pick-up counts the whole tip
square (the quad `0x142640510` builds from the dab centre and radius), transparent pixels
included, not only pixels the tip covers. `0x14261e9c0` adds the layer alpha and the
alpha-weighted colour (converted to the perceptual space first in that mode).

**Perceptual mode** (`BrushColorMixingMode` 1 → dab `+0x24`; property `0x440` → `+0x28`,
absent from both local SUTs, so 0). Pick-up sums (`0x142577960`), the reservoir blend
(`0x142577700`, `0x142577910`) and the amount-of-paint blend in `0x142562f50` all average
in one space built by `0x142577b00` from constants in the executable: RGB through a
per-channel curve, a 3×3 matrix to cone responses, then a PQ curve per channel; the
inverse uses the inverse matrix and curves. The matrix is the sRGB primaries' RGB→XYZ
(0.4124/0.3576/0.1805, …) followed by Hunt–Pointer–Estevez (0.38971, 0.68898, −0.07868 /
−0.22981, 1.18340, 0.04641 / 0, 0, 1), each cone normalised by the D65 white
(0.95047, 1, 1.08883). The PQ constants are m1 0.1593017578125, 1/m2 0.0126833…,
c1 0.8359375, c2 18.875, c3 18.6875, with white at 80 of 10000 cd/m² (`0x1425779b0`,
`0x142577a30`). The RGB curve is one of five tables filled by `0x1425772d0` with blend
parameters 0, 0.25, 0.5, 0.75, 1 of an sRGB-style curve (`0x142578ab0`: exponent
`1 + 1.4p`, offset `0.055p`, linear toe below 0.03928); index 0 (the default) is the
identity, so the RGB values are taken as linear. Prism: `csp_mixing::to_perceptual`.

**WaterColor2.** The writer `0x142b8fff0` stores property `0x43e` under both
`BrushUseWaterColor` and `BrushUseWaterColor2`; the second key is a mirror, not a
separate setting. Prism enables mixing from either.

**Live comparison.** A CSP-exported round mixing brush (size 50, amount 80, density 50,
stretch 100, automatic spacing type 3, perceptual mode on) drawn in CSP 5.0.4 across red
and yellow stripes on a transparent 512² canvas (private `csp-mix-live.png`) and
rendered by Prism from the same SUT: the alpha ramp along the stroke (131→237 in CSP)
is within ±2 at every sampled x; over the stroke core the mean |Δalpha| is 1.09 (p95 2)
and the mean |ΔRGB| ≈ 1. The match needed both the paint-over compositing and the
automatic spacing below (with the 10% fixed interval Prism plateaued at 225 instead
of 237). Private comparison `mix-live-comparison.png`.

With CSP's anti-aliasing (this SUT is weak, level 1), the whole-square pick-up and
perceptual mixing, the ramp matches to x = 140 (132/164/186/207/219 against
131/164/187/207/220) and the plateau is 231–235 against 237. Colours are closer (R 26
against CSP 26 at x = 260, RGB mode gave 30). The stroke edge differs: CSP's top and
bottom rows are 0.72 of the core and its coverage width is 49.4 px; Prism's hard 2×2
sampled tip gives 50.0 px with no partial rows. A pick-up square of 0.96·r would match
the plateau exactly, but nothing in the evidence gives that factor, so it is not used.
Neither gap can be settled without a controlled capture of a non-mixing round brush.

## Automatic spacing (2026-10-16)

`BrushAutoIntervalType` (sub-object `+0x200`) selects spacing: the equality check
`0x1422e5380` only compares `IntervalBase` (`BrushInterval`/100) when the type is 0, and
the dab-step function `0x1422e0db0` uses `IntervalBase` (with its effector) only for
type 0. Types 1–3 call `0x1422e4830(type, hardness, thickness)`: base 0.12 (type 1),
0.08 (type 2), 0.04 (type 3), times `3.5 − 2.5·max(hardness, 0.2)` and, when the
thickness is below 1, times `max(thickness, 0.01)`. Hardness counts as 1 for image tips
and at ≥ 0.99999999. The step is `2·max(radius, 0.1)·ratio`, i.e. the ratio is a fraction
of the diameter. Types 4 and 5 use a separate distance rule and warn in Prism (mapped
to type 2). A cap of 0.25 under an unidentified flag (`+0x78 & 0x8000`) and the minimum
step for soft tips are not reproduced. Prism: `prism-io` `sut::spacing`.

## Anti-aliasing levels (2026-10-16)

Direct Ghidra outputs `aa6`–`aa8` and `spray-aa3`–`aa5` (private). The dab renderer
`0x14264b860` stores the AntiAlias level (0 none, 1 weak, 2 medium, 3 strong; dab `+0x2c`,
forced to 0 by `0x1422e0db0` for a soft round tip wider than 25 px of falloff) and asks
`0x142526160` → `0x1425260a0` for the tip bitmap. Levels above 1 pick a reduced level from
the tip's mip chain (`0x1424b7aa0`: the smallest level whose scale is at least
`2r·100/N`, halved for strong, N the larger tip side); weak and none use the original.
The per-pixel sampler `0x142641180` then reads, for a level other than 0, four nearest
texels from two scanlines half a pixel apart, each stepping half a pixel (`0x142644ac0`
sets the step to 16384/32768), and divides their sum by 4·255; level 0 reads one nearest
texel at the pixel centre. There is no bilinear filtering at any level.

Prism (`render.rs`, `csp_aa`): level 0 samples once at the pixel centre; other levels
average 2×2 nearest samples at ±¼ pixel around the centre (the source starts its rows at
the pixel corner, but CSP's own stroke edges are symmetric, so the offsets are taken as
centred); sampled tips use mip level 0 for none and weak and `level_for(2d)` for medium and
strong (measured 2026-11-14, see Image tip anti-aliasing below; the earlier reading of the
trace, `level_for(d)` / `level_for(d/2)`, drew a blurred tip). A soft computed
round tip uses Prism's falloff. A hard computed round tip with anti-aliasing follows the
measured CLIP STUDIO rule (2026-11-14, `docs/pen-input-validation.md` › G-pen comparison).
Coverage is `clamp((R − d) / w)`: the edge stays at R and the ramp runs inward, with w =
1.5 / 2.5 / 3.5 px for weak / medium / strong, capped at R. It is evaluated once at each pixel
centre. The earlier 1 px / 2 px box filter kept the nominal diameter, which CLIP STUDIO does
not (a size-25 medium dab is 22.5 px across). `cspAntiAlias` is now a
level 0..3; older presets stored a boolean (false = 0, true = 1). Grainy Pen (level 0)
renders unchanged.

## 가을낙엽_낙엽 against CLIP STUDIO PAINT (2026-11-14)

The colour-tip spray brush 가을낙엽_낙엽 (nine 677×700 colour tips in random order, one particle
a step on the circumference of the brush area, random particle angle) was drawn in CLIP STUDIO
PAINT PRO 5.0.4 and in Prism with the same synthetic pen strokes
(`docs/pen-input-validation.md` › Synthetic pen injection; CLIP STUDIO on Wintab, so the strokes
arrive at full pressure; the brush has no pressure input). The sub tool as set in CLIP STUDIO:
brush size 17, particle size 78.2 (synchronized with the brush size, ratio 4.60), anti-aliasing
strong, gap Narrow. Screenshots at 100 % view against Prism's saved PNG. These are observations
of output; nothing below is traced in code.

**What already matched.** With gap Fixed (interval 100) both lay 16 leaves along 1200 px: the
step is the *particle* size times the interval, not the brush size. Leaf sizes agree by kind
(longest extent, px: ginkgo 46.0 / 45.3–46.8, red maple 47.4 / 46.6–47.5, large maple 67.1–68.1 /
67.8, CLIP STUDIO / Prism). Gap Narrow at 0.04 × particle size gives the same band: ink per
pixel of path 42.6–43.8 against 41.5–42.8, mean band height 55.0–55.7 against 52–55.6 px.

**What differed, and is fixed.**

- *Image tip anti-aliasing.* See the next section.
- *A later dab covers an earlier one.* Where leaves overlap, CLIP STUDIO shows every later leaf
  whole, with its outline. Prism kept the colour of the first dab to cover a pixel (its build-up
  only coloured newly covered area), so leaves merged and outlines vanished: pixels darker than
  luma 60 were 3.9 % of the ink against CLIP STUDIO's 13.7–14.2 %. A CSP brush whose dabs carry
  their own colour (colour tips, sub colour, colour jitter) now paints each dab over the stroke
  (`CoverageMap::paint_over`, as colour mixing already did): 12.0–12.9 %.
- *No pile of dabs at pen-up.* Prism laid three or four extra leaves on the end of every stroke:
  the stabilizer's pen-up samples repeat the last position while their pressure drains, and each
  pressure change in place laid a dab. On a pen with pressure size they shrink to nothing; on a
  brush without pressure input they are full size. CLIP STUDIO ends with the last spaced leaf.
  The stabilizer's pen-up samples no longer lay dabs in place.
- *A tap draws nothing.* A one-sample tap with this brush, and with 葉っぱブラシ (no spray; tip
  angle from the line direction, `BrushRotationEffector` 195), draws nothing in CLIP STUDIO; the
  G-pen (no direction input) draws its dab. Prism drew one leaf. A CSP brush whose tip or
  particle angle follows the direction of the line (flag 0x40) now waits for the pen to move
  before its first dab (`BrushSettings::csp_follows_line`, `PathWalker::wait_for_direction`).
  Inference: the rule is taken to be the direction input; spray without it was not tried.
  2026-11-15: the rule also needs post correction off. Chainmail 1 (`BrushRotationEffector`
  0xc3) and Chainmail 2 2-C (0x43), both with post correction, draw a tap's dab; Chainmail 1 with
  post correction switched off draws nothing (see Gray brush tips › Taps).
- *Tool Property.* A particle size synchronized with the brush size showed its stored value (30)
  instead of what it paints (78.2); it now shows the synchronized size, as CLIP STUDIO does.

**Not the same, by design or unknown.**

- The random streams are Prism's own: which leaf, its angle and its place differ dab by dab.
- A sub tool Prism imported before the importer read the particle angle (`angleJitter`) keeps its
  old settings until it is imported again. Imports read the material as downloaded, not the
  edits made in CLIP STUDIO (here: size 17, gap Narrow), which have to be set in Prism too.
- `BrushSizeUnit` / `BrushSpraySizeUnit` 2 on this material (stored 6.518 and 30): CLIP STUDIO's
  own display of the unedited material was not captured, so the import default size is unverified.
- Anti-aliasing weak on an image tip: CLIP STUDIO keeps more dark outline (11.3 % of ink below
  luma 60) than Prism (7.7 %); not investigated.
- Stroke-interior dark share is still a little lower in Prism (12.0–12.9 % against 13.7–14.2 %).

## Image tip anti-aliasing (2026-11-14)

Single leaves of 가을낙엽_낙엽 (a 700 px colour tip drawn 78 px across) at each anti-aliasing
level, gap Fixed, measured as the share of partly covered pixels ("soft": distance from white
8–128 over pixels above 128) and of outline pixels darker than luma 60, per ink pixel:

| Level | CLIP STUDIO soft / dark | Prism before | Prism now |
| --- | --- | --- | --- |
| none | 0.041 / 0.158 | 0.041 / 0.174 | unchanged |
| weak | 0.142 / 0.113 | 0.117 / 0.077 | unchanged |
| medium | 0.156 / 0.058 | 0.191 / 0.028 | 0.138 / 0.057 |
| strong | 0.127–0.150 / 0.051–0.063 (four rows) | 0.324 / 0.008 | 0.147 / 0.058 |

Prism read the trace above as "medium: the level at least as large as the dab; strong: at least
half as large", which upsamples a 44 px level at strong: a blurred leaf with a washed-out
outline. CLIP STUDIO's medium and strong look alike and keep the outline. Sampling the level at
least **twice** the dab's size for both (175 px here), still as the mean of 2×2 nearest texels
half a pixel apart, reproduces both numbers; four times the size (0.122 / 0.073) and one times
(0.191 / 0.028) do not. Whether medium and strong pick different levels at other sizes is not
measured. Ribbon tips keep their previous level rule.

## Tip rotation controls (2026-10-16)

The builder `0x142b80a20` stores `BrushRotation` (0x424) at `+0x268`, the
`BrushRotationEffector` flags (0x426) at `+0x270` and `BrushRotationRandomScale` (0x427) / 100
at `+0x278`. The dab step `0x1422e0db0` computes the angle only when flag 0x01 is set: the
base angle, plus an input angle at sample `+0x28` when 0x10/0x20 is set (else one at `+0x48`
when 0x40 is set), plus for 0x80 a random turn `(r·2⁻¹⁵ − 0.5)·scale·360°` from the stroke's
LCG (`×0x41c64e6d + 0x12d687`, bits 16..30), wrapped to 0..360°. Flag 0x02 does not enter
the angle. Observed values: 3 (base only), 19 (Gouache: base + direction), 131 (the Grainy
pens: base + random). Prism had mapped 3 to the line direction without evidence and ignored
131, so 거친 펜 (thickness 60%, random 100%) drew a smooth ellipse instead of CSP's rough
edge. Prism now maps 0x10/0x20 to the direction control and 0x80 to angle jitter
`scale / 2` (Prism's jitter spreads ±360°·j); 0x40 warns. The `+0x28` input is taken to be
the line direction from the 0x13 Gouache setting; it is not otherwise traced. *Superseded on
2026-10-19 (see Tip order, rotation input and colour tips): 0x10/0x20 are the pen's direction
and axis rotation, 0x40 the line direction.* Prism's
random stream is its own, so the individual dab angles differ from CSP's.


## Sub-tool operation IDs (2026-10-17)

A `.sut` holds one CSP *sub-tool*, and sub-tools are not only brushes: fill, selection,
gradient, text, figure, ruler and other tools export the same way. The shipped tool database
(`Settings/PAINT/Tool/<lang>/EditImageTool.todb`, a SQLite tree tool → group → sub-tool) gives
every default sub-tool's `Node.NodeInputOp`, `NodeOutputOp` and `NodeIcon`, which is what the
table below is built from (observed, not traced in code). The output operation decides the
family; the input operation only separates variants (31/51 enclose-and-fill vs 50/50 bucket).

| Output op | Family | Prism |
|---|---|---|
| 10 | brush (brush, airbrush, decoration, blend, sketch) | brush preset |
| 11 | pen / pencil | brush preset |
| 12 | eraser | brush preset (Eraser tool) |
| 13 | copy stamp | brush preset |
| 14 | dot pen | brush preset, 1 px, AA off |
| 20 | selection | Clip Studio workspace |
| 31, 50, 51, 53, 54 | fill (refer layers, enclose, lasso fill, close gaps) | Clip Studio workspace; 50/50 runs on Paint Bucket, 31/51 on the Lasso as enclose and fill |
| 52 | gradient | Clip Studio workspace (Gradient) |
| 30, 32, 33 | figure | Clip Studio workspace |
| 70 | text | Clip Studio workspace (Type) |
| 40, 42, 45 | operation / move | Clip Studio workspace |
| 41 | eyedropper | Clip Studio workspace |
| 60–65, 80–85, 90–93, 1–3, 100/110/120 | comic frame, correct line, ruler, view, other | kept, not runnable |

`0/0` (old or hand-made files without the columns) is treated as an unverified brush, as before.

`NodeIcon` tells apart sub-tools that share an operation: pen 101/103, pencil 102/113, brush
104/110/112, airbrush 105, eraser 106, blend 109/114, decoration 120–130, selection 200–205,
figure 210–218 (216 = lasso fill), fill 400/404–407, auto select 401, gradient 403,
eyedropper 300, operation 301/302/350, text 500. Values ≥ 10000 are user icons; placement then
falls back to the operation family.

The dot pen sub-tools carry no `BrushSize` even in CSP's own defaults, so Prism imports them
at 1 px with anti-aliasing off (inferred from the tool's purpose; the size source in CSP is
not traced).

Imported function sub-tools map their tool-property columns onto Prism's tool options
(inferred from the column names and the defaults, not traced): `FillReferMultiLayer` ≠ 0 →
sample all layers; `FillColorMargin` (percent) × 2.55 → tolerance; `FillContinuousPixel` →
contiguous; `FillAntiAlias` → anti-alias; `GradationShapeKind` 0 → linear, otherwise radial;
`GradationDither` → dither (`GradationReverseSaved` was mapped to reverse until 2026-10-21; see
Gradient data); `TextFontSize` → type size;
`TextVertical` → vertical type.

## Login redirects and an installed-app SUT bridge (2026-10-18)

The maintainer requested read-only REA investigation of CLIP STUDIO login,
account restriction risk, and using the installed app to obtain SUTs for Prism.
This extends the earlier SUT investigation to the launcher and its directly
related authentication/download paths. No account was signed into, no download
or purchase was requested, no session/cookie/login database was read, and no URL
handler or installed application was changed. This is static reverse engineering,
not a behavior-only investigation. No proprietary implementation is copied into
Prism. Product code was not changed.

### Evidence and limits

- Target: `C:\Program Files\CELSYS\CLIP STUDIO 1.5\CLIP STUDIO\CLIPStudio.exe`,
  version 5.0.4.0, 31,790,688 bytes; SHA-256
  `ddc382724fcc6b336911298b572b9d08da40e92635286136e339c4fa6624b4b8`.
  The independent local copy has the same hash.
- REA 6.4.0 `open_binary` succeeded for this launcher (unlike the earlier PAINT
  executable). `inspect_pe_resources` succeeded with evidence ID
  `ev_fd0b1d00c2bf9dc811916cfbbd87fd0b80c962aca14727e2063e98ad3dfe1d25`.
  Resource evidence proves inventory/identity, not authentication behavior.
- REA `xrefs` for the `materialdownload` literal timed out at its 90-second
  provider budget. Do not describe this as successful REA call-graph analysis.
- Direct Ghidra 12.1.4 focused decompilation of five candidate functions completed
  on the identical copy, with `-noanalysis -readOnly -deleteProject`; the import
  reported zero additional files loaded. This is separate from REA Evidence.
  Types and recovered control flow remain provisional; no live server behavior
  was verified. The first launcher attempt could not save Ghidra's global JDK
  preference; the successful invocation used the bundled Java directly and
  workspace-local settings/cache directories.
- Private evidence: ignored `target/rea-tools/csp-login/` contains REA requests and
  responses, `protocol-registration.json`, `static-strings.json`,
  `auth-strings.json`, `lea-candidates.json`, `focused.txt`, and logs. Raw binaries
  and decompiler output must remain ignored.

### What is established locally

Windows registers `clipstudio:` to the installed `CLIPStudio.exe -url "%1"`, and
`clipstudiopaint:` to `CLIPStudioPaint.exe -url "%1"`. The registration was read,
not invoked. This supports handing official links to their official owner; it
does not establish an authenticated callback to Prism.

Static inspection finds `materialdownload` at `0x1415e1c68`. Focused Ghidra
confirms references in `0x1400a80c0` (which also checks `clipstudio:`) and
`0x1400aa970`. This supports a native material-download dispatch path, but does
not establish a stable third-party URI parameter contract or a SUT output path.

The launcher also contains `/login/sessionhandover`, `/login/openurl`,
`/login/canceled`, `/login/closeview`, `login_sharing_code`, `auth_token`,
`DeviceTrustedToken`, and `X-CLIP-AUTH-TOKEN` literals. Ghidra confirms that
`0x140a934d0` looks up `login_sharing_code` among parameter entries and
`0x140a0f0a0` adds that named field to a request parameter structure before a
request-helper call. The header literal is initialized by `0x140036960`.
These are evidence of app-specific session sharing, not evidence that arbitrary
apps may reuse it. The code lifetime, server validation, accepted redirect
addresses, and anti-abuse rules are not established.

The inspected Prism engine/UI sources provide `brush.presets.importSut`, not
CLIP STUDIO authentication or ASSETS downloading. The importer supports local
SUT files/data with documented limits and fidelity warnings; it does not accept
an arbitrary downloaded material package as a SUT. Capability-restricted
MCP/control callers use bounded base64 `data`, not ambient filesystem `path`
reads (see [sut-brushes.md](sut-brushes.md)).

### Direct Prism sign-in and account risk

Opening the official site in the system browser is feasible. Returning an
account-authorized session to Prism is a different integration: a supported
third-party client registration/API and permission to download assets would
need to be established with CELSYS. No public registration/download API was
identified in the official sources reviewed. This is a search limitation, not
proof that no partner API exists. A website login redirect alone neither grants
Prism a token nor grants asset-download rights. For a future authorized OAuth
integration, [RFC 8252 section 8.4](https://www.rfc-editor.org/rfc/rfc8252#section-8.4)
requires registered native clients/redirects; follow external-browser and PKCE
practice. That standard is not evidence of CELSYS's particular implementation.

No defensible account-lock probability or failed-login threshold can be derived
from local binaries. The [CELSYS Terms of Service](https://www.celsys.com/en/information/celsys_terms/)
require the specified service usage methods, prohibit unauthorized access and
service disruption, and permit account suspension/termination for violations
or investigation of suspected unauthorized use. Accordingly, copying an app
session, impersonating its client, taking over its URI handler, or replaying
private requests should not be represented as a safe supported integration.
The reviewed sources do not say that simply opening an official page from Prism
causes a ban. Rate limits, authentication rejection, temporary security locks,
account suspension, and PAINT license activation restrictions are distinct.

### Feasible installed-app bridge

Proposed workflow (not implemented or verified end to end in this investigation):

1. Prism opens an official ASSETS page in the default browser.
2. The user signs in and chooses/downloads the material through the official
   website and CLIP STUDIO. Purchase confirmation stays in the official UI.
3. In PAINT, install the downloaded tool and export it as an individual `.sut`
   into a user-selected transfer folder. Download completion is not SUT export.
4. A native Rust Prism bridge can watch that folder, wait for a complete/stable
   file, apply existing size/format validation, deduplicate it, and call the
   existing importer. Import warnings and failures must be visible. Preserve
   the exported source and avoid silent library replacement on name collisions.

The [official ASSETS help](https://assets.clip-studio.com/en-us/help) requires
CLIP STUDIO for its download buttons. Downloaded materials appear in the app's
material library, as explained in the [save-location FAQ](https://support.clip-studio.com/en-us/faq/articles/20190005).
The [official tool manual](https://help.clip-studio.com/en-us/manual_en/150_tools/Importing_and_exporting_tools.htm)
documents exporting individual `.sut` files and separate `.sutg` groups; choose
individual SUTs for Prism's current importer. A usable PAINT installation with
export available is needed for this route; launcher installation alone is not
proof of that capability.

A semi-automatic bridge is technically credible and keeps credentials/download
requests inside the official client. Fully automatic download-to-export has no
verified public CLI/IPC contract here. UI automation could be researched, but
would require separate version-specific testing. Reading the internal material
store is another unverified format project; the app's library cannot simply be
assumed to be a folder of ready-to-import SUTs. The Windows evidence does not
establish macOS behavior, and this bridge requires a supported official app on
the host (no FreeBSD support was established).

### Material permission is separate from authentication

The [official usage FAQ](https://support.clip-studio.com/en-us/faq/articles/20190003)
allows exporting downloaded materials and prohibits giving them to other users.
However, the [ASSETS terms](https://assets.clip-studio.com/ko-kr/information/terms/detail)
(reviewed 2026-10-18; displayed revision August 19, 2026) limit import/use to
"specified software". The [Japanese terms](https://assets.clip-studio.com/ja-jp/information/terms/detail)
likewise say `指定のソフトウェア`. Export permission is therefore not sufficient
proof of permission to use all ASSETS brushes in Prism. Limited-license materials
have additional conditions. Official-app downloading does not remove that issue.

For product release, obtain CELSYS clarification/permission for this exact
third-party workflow and asset scope. A local import bridge can initially serve
self-authored brushes or independently supplied SUTs with rights permitting
Prism use; do not bundle or redistribute downloaded ASSETS materials. This is a
technical feasibility assessment with identified contractual uncertainty, not a
claim that CELSYS has approved Prism or that account restrictions are impossible.

Validation: installed/copy hash equality, successful REA resource/open responses,
Ghidra completion for five functions, registry reads, existing importer inspection,
and official documentation/terms cross-check. No runtime authentication test,
SUT export test, or Cargo tests were run because this change only records research.
The sibling `../craftrules/README.md` was unavailable in this checkout.

## Direct import from downloaded local materials (2026-10-18 follow-up)

The maintainer asked whether manual PAINT SUT export can be removed. **For the
observed local cache, yes: all ten downloaded brushes were reconstructed from
local databases and material files and accepted by the current Rust SUT parser.**
This is a private feasibility proof, not a shipped browser/import command or a
complete decoder for every downloaded `.tool` file. It supersedes the earlier
uncertainty about whether the local library has a usable export-free route.

### Scope and evidence

Only the local material catalog, tool settings/cache databases, referenced brush
materials, and installed PAINT executable were inspected. SQLite connections to
original databases used read-only mode and query-only operation. No login store,
cookie, token, download API, account request, application automation or export
command was used. Original files were not modified. Research outputs, including
asset-bearing reconstructed inputs, remain ignored under
`target/rea-tools/csp-local-materials/`; do not distribute or commit them.

The PAINT executable is still 5.0.4.0, SHA-256
`2e08e084c7f2256d4bba1d6a5bfcdd3498b8cd026667e1952e116c56c9ac9a2a`.
REA `inspect_pe_resources` succeeded again (the same deterministic evidence ID
`ev_b7218f56d145aa7dad019da09a7ff245516b2cf544aa9494dd342fc010e0ae12`).
`open_binary` still rejects this executable's overlapping PE header;
`inspect_binary_layout` reports its initial provider is Linux-x64-only. These
failures were retained, not counted as code-analysis success.

Direct Ghidra, separately from REA Evidence, completed five focused functions
using the unchanged installed binary, read-only/no-analysis/delete-project
options and workspace-local settings. The loader warned about overlapping
headers but successfully imported the program and reported zero additional
files loaded. Observations:

- `0x1402eec90` constructs a path using `EditImageToolDownloadTool.dtdb`.
- `0x142a49150`, `0x142a4a550`, and `0x142a4b7d0` access
  `DownloadToolVariantManager` and `ToolVariantNode` through database helper
  calls. The latter two also use the companion download-node records.
- `0x140110be0` initializes the `MaterialFile` table-name constant.

This corroborates that the observed download cache is an app-owned persisted
structure, not a guessed sidecar. It does not establish the complete cache
population/invalidation lifecycle or an export RPC. Raw decompilation is in
`focused.txt`; raw string hits and candidate references are identified separately
in `paint-strings.json` and `lea-candidates.json`.

### Local layout and identity mapping

The observed user data root is `%APPDATA%/CELSYSUserData/CELSYS` (Windows).
This is an observation, not a path to hard-code for every installation.

| Relative path | Observed role |
|---|---|
| `CLIPStudioCommon/MaterialDB/CatalogMaterial.cmdb` | SQLite material catalog; `MaterialModifier` joins `CatalogMetaData` through `_PW_ID`/`ModifierID` |
| `CLIPStudioCommon/Material/<bucket>/<bucket>/<catalog UUID>/<material UUID>/data/material_0.tool` | Downloaded brush payload, C2F-framed, not a plain SUT |
| `CLIPStudioPaintVer1_5_0/Tool/EditImageToolDownloadTool.dtdb` | Plain SQLite download tool cache, `ToolVariantNode` and `ToolVariant` |
| `CLIPStudioPaintVer1_5_0/Tool/EditImageTool.todb` | Plain SQLite current tool library, `Node` and `Variant` |
| `CLIPStudioCommon/Material/<bucket>/<bucket>/<tip UUID>/data/material_0.layer` | Referenced local tip image, accompanied by a thumbnail and material metadata |

The catalog has 422 metadata rows: ten `MaterialKind=brush, Downloaded=1` rows
and two downloaded catalog rows. All twelve have `DownloadNotYet=0` and
`NewDownloading=0`. A colon-separated catalog `Path` such as
`.:<bucket>:<bucket>:<catalog UUID>` resolves below `Material`; a brush's
`MaterialUuid` selects its child folder. The ten payloads all use C2F chunks
`HEAD`, `dATA` (5,130-byte encoded prefix), `dATA` (plaintext remainder), `TAIL`.
Finding an embedded SQLite signature does not establish a standalone SUT.
No complete C2F tool-prefix decoder was implemented.

The download cache holds eight matching `ToolVariantNode` rows and sixteen
`ToolVariant` rows (190 columns). The current tool library holds the other two
matching nodes and their variants (523 columns). `NodeVariantID` selects the
active row, avoiding a different/default variant. Join the catalog to those
nodes by `MaterialUuid == NodeMaterialUuid`, not by name or assumed equality of
content IDs: the observed catalog child `MaterialContentId` values differ from
the nodes' `NodeMaterialContentID` (which corresponds to their collection).
The ten recovered UUIDs exactly match the catalog's ten downloaded brush UUIDs.

`BrushPatternImageArray` and `TextureImage` use the already-observed bounded
reference framing. Their original paths resolve to separate local material
folders. Seventeen references across the ten brushes were resolved, including
one brush with six tips. Therefore, this route does not require decoding the
outer downloaded `.tool` container when complete usable cache records exist.

### Private proof and results

A temporary analysis script read each selected node and active variant, resolved
its material references, and created an independent SQLite SUT-shaped input
with `Node`, `Variant`, and `MaterialFile` tables. The material rows retain the
exact referenced path and contain a standard ustar package of the local original
`.layer` and its thumbnail. No proprietary implementation was copied. No
previous SUT export was used to build these ten inputs.

The temporary input is an implementation aid for this proof; a product adapter
could supply the equivalent data directly to a refactored Rust importer without
requiring a user-visible SUT export or permanent transfer file. Cache-based input
represents the cached/current tool settings, which may include user edits; it
must not be presented as necessarily identical to the original ASSETS download.

The current `prism-io` library was rebuilt with
`cargo build -p prism-io --profile fast --offline` (passed, 43.40 seconds; an
incremental-cache hard-link warning fell back to copying). A separate ignored
Rust harness linked that newly built library and called `sut::read_sut`:

| Check | Result |
|---|---|
| Reconstructed SQLite integrity checks | 10/10 `ok` |
| Actual current Prism parser acceptance | 10/10, one correctly named preset per input |
| Brushes without original-tip fallback | 6/10 |
| Brushes with explicit thumbnail fallback | 4/10; original raster layout unsupported by existing parser |
| Six-tip brush | All six tips recovered; ordering remains cyclic approximation |
| Previously exported `세모네모펜` reference | Full parsed `brush` value, including tip data, exactly equals local-cache result |
| Catalog and both source tool database hashes before/after | All three unchanged |

The comparison reference was the prior investigation's private `sut-0.sqlite`
(offset-zero copy of the old SUT export), SHA-256
`49f3e2c44e930baf1fb144b34d6f73893111d714d89b2a45ecef7b4db0447b45`.
It was used only after reconstruction to compare results. There was no new
manual or automated export. Equality here is of Prism's parsed brush data for
one existing reference, not a CSP pixel-render parity claim. Unmapped ribbon,
color-change, input control and display settings still produce existing warnings.

Evidence: `schema.json`, `downloaded-catalog.json`, `tool-files.json`,
`caches-and-chunks.json`, `proof-manifest.json`, `parse-results.json`,
`reference-parse.json`, and `verification.json`. Asset-bearing proof inputs and
serialized presets remain private in `proof/`. The parser harness does not
attach a preset store or change a running Prism session. No product source was
edited and no GUI feature was added. A full Cargo test suite was not run for
this research-only documentation update.

### Product recommendation and remaining gaps

Implement an explicit local-material import command: locate the selected CELSYS
material root, list completed downloaded brushes from a consistent read-only
catalog snapshot, resolve nodes/variants and all dependencies, then import the
selected brushes through the existing mappings. Retain origin UUID and source
revision/hash, deduplicate, show fidelity warnings and distinguish missing data
from unsupported material kinds. All application code should be Rust/native.
Read-only snapshot handling must account for SQLite WAL and concurrent app
writes; metadata flags alone do not guarantee a stable multi-file snapshot.
Canonicalize/junction-check references inside the permitted root and enforce
existing file, allocation, recursion and image limits. Never write to the CSP
catalog/tool databases.

The current evidence supports this PC's cached brushes. It does not prove that
a brand-new download has its tool cache and separate tips populated before
PAINT has processed it. Cache absence, stale cache, deleted/external references,
relocated user data, future schema versions and non-brush materials need explicit
handling. The initial feature should report missing cache data and request an
official-app refresh/import step where needed; do not claim that raw `.tool`
files alone are universally supported. A fully general cold-cache importer needs
additional C2F tool-container and dependency work. macOS was not tested.

The earlier material-permission caveat still applies: local technical access and
avoiding server requests do not establish permission to use every ASSETS material
in Prism. This proof needs no credentials, private API replay, URI interception,
or request impersonation; that removes those integration mechanisms from the
proposed local importer, but is not a guarantee about all account or policy risks.

### Product implementation (2026-10-18)

Implemented as `prism_io::sut::library` (list/import), engine commands
`brush.cspLibrary.list` / `brush.cspLibrary.import` and the Window › Extensions › CLIP STUDIO Materials panel.
It follows the recommendation above: one in-memory snapshot per call of the catalog and both
sub-tool databases read as bytes by the existing bounded Rust SQLite reader (extended for
UTF-16LE text, `INTEGER PRIMARY KEY` rowid aliases and rows written before columns were
added, which take their declared defaults); join by `MaterialUuid == NodeMaterialUuid`, the
download cache before the current library; material references resolved inside the canonical
material root (traversal and links out are rejected), packaged with their thumbnail and passed
to the unchanged SUT mapping. Missing caches, pending downloads, non-local materials and a
non-empty `-wal`/`-journal` are reported, not guessed; the `.tool` container is not decoded.
On this PC (2026-10-18): 10/10 listed as ready and imported; 6 original tips, 4 thumbnail
fallbacks (as in the proof); the three database files byte-identical afterwards (opt-in tests
`local_library_lists_and_imports_every_ready_brush`, `local_library_imports_ready_brushes_into_the_library`).
Still open: the cold-cache lifecycle for brand-new downloads, macOS paths, and the
material-permission question above.

Follow-up (2026-10-18, four new downloads): the catalog's `CatalogMetaData.MaterialKind` labels
each material (`brush`, `other_tool` for a fill sub-tool, `auto_action` for a `.laf`, `image`
for ruler/grid layers). A single-material download's `Path` is its own folder (no collection
child folder or collection row). Immediately after downloading through CLIP STUDIO, with PAINT
not started, neither tool database changed (mtimes Oct 16 / Jun 7), so the new brush and fill
tool have no cache and list as Not prepared; only `data/material_0.tool` exists. Whether PAINT
fills the download cache on start or only when the sub-tool is added is still to be observed.

## Direct `.tool` and `.laf` containers (2026-10-18)

The maintainer supplied three exact downloaded material paths. Read-only analysis used the
same installed PAINT 5.0.4 executable (SHA-256
`2e08e084c7f2256d4bba1d6a5bfcdd3498b8cd026667e1952e116c56c9ac9a2a`).
REA's PE-opening limitation documented above still applies. This follow-up used direct
Ghidra 12.1.4 and independent PE/RTTI/Capstone inspection; those observations are not
REA-generated Evidence records. Raw disassembly/decompilation, decoded files and temporary
analysis programs remain ignored in `target/rea-tools/csp-raw-import/`.

| Supplied material | Bytes | SHA-256 | Decoded contents |
|---|---:|---|---|
| NANAGOM PEN (`.tool`, internal name NANAGOM) | 114756 | `cdb5e090efaf32729e591000aa7c61aad6b5abdb039bbaf2d376f7ca12c9af7c` | 114688-byte material SQLite; 40960-byte nested tool SQLite |
| Enclose-and-fill tool (`.tool`) | 64580 | `487edb0f05dde6f426e8498d52a262c205ad166fecdc02be26e2afa1d45a88ae` | 64512-byte material SQLite; 14336-byte nested tool SQLite |
| Boundary cleanup (`.laf`) | 1034 | `0ef588e491a2201ebe905e601cdfd1cf66f74be09b7caa1c6dd370749ede639f` | 980-byte typed action-set value stream |

### Evidence and independent implementation

RTTI identifies `BlowfishWithCbcAndCtsDecrypting@C2F` and the related Crypto implementation.
The C2F decryption vtable is at `0x1447667c0`; direct Ghidra recovered its entry points,
including `0x14401f630`. Subsequent independent disassembly traced the material reader at
`0x143a111d0`, its C2F converter call at `0x14401dd10`, and the Crypto wrapper at
`0x144021e10`. The reader supplies a fixed material-format key, independent of the account.
The cipher implementation was not copied. Prism uses the MIT/Apache RustCrypto `blowfish`
crate, with independently written framing/CBC-CTS glue and bounds checks.

Observed framing: signature `89 43 32 46 0d 0a 1a 0a`; LE u32 length, four-byte tag,
payload, LE CRC32 of tag+payload. `HEAD`/`TAIL` are empty. `dATA` begins with LE u16
encoding: 0 is plain, 1 is an eight-byte IV followed by Blowfish CBC ciphertext with
ciphertext stealing. Blowfish block words use little-endian order (ordinary big-endian
Blowfish fails). The two tools encode their first 5120 bytes and leave the remainder plain;
the short LAF encodes its entire payload. Independent PyCryptodome verification recovered
valid SQLite headers and all four outer/inner SQLite integrity checks returned `ok`.
Synthetic vectors cover lengths 8, 9, 15, 16, 17 and 31, including CTS tails.

The outer tool database has `Material`, `ElemScheme`, `ParamScheme`, and `sqlite_sequence`.
Exactly one Material row supplies `MaterialToolVariantManager`, a complete nested SQLite
with `Node` and `Variant`. The importer follows that field rather than treating a raw
occurrence of the SQLite signature inside an overflow page as a standalone database.
The sampled tools have no external brush-tip or texture dependencies. NANAGOM uses
input/output 10/10 and brush size 25; the fill tool uses 31/51 and is not a paint brush.

The LAF value stream has a typed header and named fields. Observed values are UTF-8 strings,
unsigned integers with a byte-length prefix, and length-delimited arrays/objects (tags
0x48/0x49, BE u32 payload lengths). The reader bounds bytes, strings, entries and nesting,
checks exact frame consumption and rejects unknown types. The supplied set contains one
action with three enabled, noninteractive items:

1. `layeractionselectfromlayerstatusnew`, `referselected=0`: active-layer transparency.
2. `editactionclearoutofselectarea`: inverse selection, Clear, restore selection.
3. `selectactiondeselect`: deselect.

`actions.importLaf` compiles only this verified subset into Prism's existing commands,
installs the complete set atomically, and does not execute it. Unknown enabled steps,
parameters and interactive settings reject the whole import. Playback retains normal
command authorization and error handling. Disabled source steps are explicitly omitted.
This is command-level compatibility, not a CSP raster-parity claim.

**2026-10-18 Actions follow-up:** the initial adapter behavior above is superseded
by the common Photoshop-style action model. Set names, enabled flags, dialog flags
and source-step identities are now retained. Clear Outside Selection is one atomic
Prism command, so the three source steps remain three steps rather than five. Unknown
commands/parameters still reject the complete import. See [Actions](actions.md) and
the separate [Photoshop investigation](actions-analysis.md). (Superseded 2026-11-15: unknown steps import as blocking placeholders; see [Auto actions](#auto-actions-value-types-and-step-mapping-2026-11-15).)

### Product behavior and limits

File Open and drag/drop accept `.tool` and `.laf`. The SUT command also accepts downloaded
C2F tool bytes. Local catalog import falls back to the original material file when no PAINT
cache exists, supporting collection-child and single-material folder layouts. Direct raw
tool import does not yet resolve external dependencies through the catalog; missing required
tips fail, and unsupported optional texture handling retains existing warnings.

(Superseded by [Enclose and fill](#enclose-and-fill-2026-10-18): output 51 now runs.) The fill tool's mapped metadata is preserved with an explicit enclose-and-fill warning. Output 51
remains disabled by the existing Sub Tool capability map: parsing it is not implementation
of CSP's enclosure/close-gap/expand/color-reference fill behavior. The brush and boundary
cleanup action have executable mappings. No credentials, login/session databases, URI
registrations or server requests are used. No source material is redistributed.

### Local validation

The supplied two tools and LAF pass the opt-in readers directly from their original paths;
the original bytes are unchanged. The local catalog now lists 12 tools with readable sources:
the existing 10 cache-backed tools plus these two `materialFile` entries. All 12 import,
with existing fidelity warnings, and all three source databases remain byte-identical.
This counts successful parsing, not 12 fully implemented tool behaviors.

The synthetic IO suite passes 157 tests (6 private-oracle tests ignored by default).
Engine regression coverage includes cleanup at 8/16/32-bit depths, atomic rejection of
unsupported action steps, and preserving mapped non-brush metadata through the preset store.
`local_materials_import_paint_execute_and_persist` accepts `PRISM_TEST_CSP_MATERIALS`, a JSON
array of the two tool paths and the LAF path, to check actual imports, pen drawing, action
playback, distinct default groups, persistence and unchanged original bytes.

That full local engine test passes. The engine library passes 1010 tests (15 ignored),
and the adversarial command `panic_hunt` passes. Native offscreen snapshots verify the
imported NANAGOM strokes and the Japanese-named LAF entry in the Actions panel; captures
remain in the ignored analysis folder. The desktop `fast` build succeeds. Layers remain
valid (29 crates) and generated menu wiring remains 628/628; neither figure claims tool
behavior parity.

Across 98 compiled integration executables, the two GPU preview suites and MCP suite
initially failed under sandbox GPU/socket restrictions, then passed when rerun outside
those restrictions (GPU tests sequential). The application and automation library socket
tests also pass there. The UI library has 1435 passes, 13 ignored tests, and the three
previously documented Windows `save_ui` path failures. Strict workspace Clippy stops at
the pre-existing `prism-text/src/cjk.rs` nonminimal boolean expression. These are separate
from direct material decoding and the passing original-file integration test.
All-target `--no-deps` Clippy completes with existing engine/UI/example warnings and no
diagnostics in the material-reader/import changes. The original-file tests and IO corpus
checks use the optimized `fast` profile; they do not claim release-LTO validation.
The complete IO `corpus,heif` library/integration run passes, including the PSD mutation,
smart-object, TIFF and vector corpora. Final SHA-256 comparison again confirms all three
supplied material files are unchanged.

## Enclose and fill (2026-10-18)

Output operation 51 (input 31, for example 隙間無く囲って塗るツール) now runs in the Clip
Studio workspace. Evidence was limited to read-only inspection of the installed CLIP STUDIO
PAINT: the shipped tool database `Settings/PAINT/Tool/english/UXEditImageTool.todb` (SQLite,
`Node` joined with `Variant` on `NodeVariantID`) and the column-name string table in
`CLIPStudioPaint.exe`, plus the supplied enclose-and-fill `.tool` decoded earlier. No code was
disassembled or decompiled for this; nothing from CSP is copied.

### Observed settings

| Column | Default `Enclose and fill` (todb) | Supplied tool | Prism |
|---|---|---|---|
| `FillReferMultiLayer` | 1 | 1 | sample all layers |
| `FillColorMargin` | 30 | 20 | colour margin, percent × 2.55 → tolerance |
| `FillAntiAlias` | 1 | 1 | anti-alias |
| `FillUseCloseGap`, `FillCloseGap`, `FillCloseGapUnit` | 0, 50.0, 0 | 1, 5.0, 0 | close gap in pixels when enabled |
| `FillUseExpand`, `FillExpandLength`, `FillExpandLengthUnit`, `FillExpandType` | 1, 10.0, 0, 2 | 1, −1.0, 0, 2 | area scaling in pixels when enabled; only a negative value changes the fill (see below) |
| `FillSoakIntoNarrowArea` | absent | 1 | always on (soak back after close gap) |
| `CloseFillReferColorType` | 7 | 9 | target colour (list index, see below); not mapped |
| `FillNotRefer*`, `FillReferFrame`, `IncludeFill*` | various | various | not mapped |

Inferred, not traced: the length unit 0 is pixels (CSP's brush sizes in the same table read as
pixels). Observed in the CSP 1.5 Tool Property UI (2026-10-19): `CloseFillReferColorType` is
the index of the *Target color* list, not a bit set: 0 all colours, 1 only transparent, 2 area
surrounded by transparent, 3 only black, 4 area surrounded by black, 5 only white and
transparent, 6 area surrounded by white and transparent, 7 treat semi-transparent as
transparent (the default), 8 all enclosed areas except transparency, 9 all enclosed areas
including transparency. Prism implements the behaviour measured for 7 and 9 (below) whatever
the value. Paper, draft, text and locked-layer exclusions have no Prism counterpart
(Prism has no paper layer); the reference is the active layer or the visible composite.

### Prism behaviour (independent implementation)

`prism_algo::enclose_fill` and the command `paint.encloseFill` define it as follows:

1. Line art is any pixel whose ink, `alpha × (1 − luminance)` in 0–255, exceeds the colour
   margin; everything else (transparent, white, light colours) is open.
2. With close gap *g*, open pixels whose centre lies within (*g* + 1) / 2 of line art don't
   connect areas.
3. The outer space is every open, 4-connected area inside the lasso that touches a pixel
   outside it, soaked back into the pixels step 2 held back next to it (no further than that
   radius, paths never crossing line art), so it stops inside a sealed gap. The canvas edge
   inside the lasso closes areas (the lasso may extend past it).
4. Everything else inside the lasso is filled: the enclosed areas *and the line art*, so the
   colour runs under the lines. A line only partly inside the lasso is filled up to the lasso;
   a stroke that encloses nothing is filled too.
5. A negative area scaling shrinks the fill away from the outer space (not from the lasso or the
   canvas edge). A positive one changes nothing: there is no line art left to grow into, and the
   fill never enters the outer space. Nothing leaves the lasso.
6. The result is filled with the foreground colour like the Paint Bucket: one history step,
   written only to the target, clipped by the selection; no step when nothing is filled.

The lasso is the Lasso tool's outline (freehand, Alt for straight segments). In the Clip
Studio workspace the sub-tool selects the Lasso; closing the outline runs the fill instead of
selecting, and a press inside an existing selection draws rather than moving it.

Known differences: CSP's other target colours (0–6, 8), vector-centre reference, paper
exclusion and exact anti-aliasing are not reproduced.

### A/B against CLIP STUDIO PAINT (2026-10-19)

Up to this date Prism filled only the enclosed open areas (and grew into the lines by the area
scaling). A user's 隙間無く囲って塗るツール (gap 5, area scaling −1) then left a transparent ring
between the fill and the lines. Measured by driving CSP 1.5 on the same synthetic line art (two
18 px anti-aliased loops, one with a 4 px gap; an open C and a loop cut by the lasso) and
exporting the fill layer, then running `paint.encloseFill` with the same lasso and settings:

| Case | Prism before (IoU, alpha ≥ 128) | Prism after |
|---|---:|---:|
| 隙間無く囲って塗るツール (target 9, gap 5, −1) on the loops | 0.723 | 0.994 |
| Same tool, open C plus a loop cut by the lasso | — | 0.987 |
| Default 囲って塗る (target 7, margin 30 %, +10) on the open C and loop | — | 0.9999 |

CSP filled the lines under the colour in every case, including the open C, which encloses
nothing; with −1 it stopped one pixel short of the lines' outer edge and stayed flush with the
lasso cut; +10 never reached open pixels outside the lines. The remaining differences are edge
anti-aliasing (CSP leaves the default tool's edge hard) and the hand-drawn lasso position. The
test images and exports stay local (`target/ab-enclose/`).

## Every downloaded material, end to end (2026-10-19)

The maintainer asked for every CLIP STUDIO material in the local library to work. The opt-in
test `crates/engine/tests/csp_library_local.rs` (`every_local_csp_material_imports_and_paints`)
imports each of the 153 materials (151 brushes, 2 sub-tools) on its own, paints a pressure
stroke with every brush and writes contact sheets and a JSON report to `target/csp-check`.
`crates/io/src/sut/material_tests.rs` › `local_tool_materials_decode` decodes every tip and
texture package of every downloaded `.tool`. Evidence: read-only Python inspection of the
local material files (decoded copies under the scratch folder, nothing written to the CLIP
STUDIO folders); no executable was disassembled for this section.

Before: 134 of 153 failed to import (`SUT table MaterialFile is missing`), 107 tips fell back
to their thumbnails and 15 brushes painted nothing. After: all 153 import, all 302 tip packages
decode from their original rasters, every brush paints.

### Observed and fixed

| Finding | Evidence | Prism |
|---|---|---|
| Downloaded `.tool` containers keep tip and texture packages in the outer database's `ToolPatternInMaterial` (`RelativePath`, `FileData` ustar package), not in a `MaterialFile` table of the sub-tool database | 4 tips of Evergreens; references in `BrushPatternImageArray` equal `RelativePath` | `read_sut` falls back to that table, mapped to `MaterialFile` rows |
| The C2F cipher swaps the last two ciphertext blocks also when the encoded length is a whole number of blocks (CBC-CS3) | 45 of 302 `.layer` databases had a garbled tail on page 5 (`sqlite_sequence` schema) with plain CBC; 302 of 302 open with the swap | `csp_container::decrypt` undoes the swap; the 16-byte test vector is now in CS3 order |
| `.layer` files decode completely with the container cipher | as above | the material reader decodes the whole layer database first, the partial plaintext recovery stays as fallback |
| Colour layers: tile layout `[33, 1, 4, 5, 65536, 4, 1024, …]`, an alpha plane then four bytes a pixel | 28 tips (`LayerColorTypeIndex` 0); blue-green-red byte order inferred (Windows DIB order), not traced | read as Rec. 601 luminance and flagged as colour |
| Tips up to 14418 × 1244, 5703² and 706 × 12001 pixels | sizes from the tile headers | sources up to 16384 px a side and 64 M pixels, area-averaged while decoding to 4 M pixels a tip (less when a sequence would exceed 16 M) |
| Layer opacity below 256 | one tip at 225 | alpha × opacity / 256 |
| Tiles may cover only the stored extent (`width − 1`): a material stores 2048 with 8 tile columns | Rock Edge / Layer / Crack Painter | the uncovered last column is transparent |
| Effector control `0x80` is random with its minimum in word 24 (already traced, see Effector tilt response) | 57 size, 53 flow, 50 spray-size effectors | `Dynamic.cspRandom`: a per-dab factor between the minimum and 1, multiplied with pressure and tilt (uniform distribution inferred) |
| `BrushSpraySizeSyncBrushSize`: the particle size keeps its ratio to the brush size | Sparkle-Lei 500 → 100, crystal sparkles 150 → 47.407…, an odd value consistent with proportional resizing | `CspSpray.sizeRatio`, resolved against the current brush size before rendering |

### Colour brush tips (inferred)

The 15 CHERU hair-highlight tips are colour layers drawn in pure white with
`BrushChangePatternColor` = 0. Read as darkness they are empty, yet the brushes are sold to
paint highlights, so CLIP STUDIO must draw colour tips in their own colours unless *Change brush
tip colour* is on (inference, not traced). Prism's tips are density masks painted in the brush
colour, so a colour tip now uses its alpha as the shape, and the import warns
(`COLOUR_TIP`) when CLIP STUDIO would keep the tip's colours. Gray tips kept
`alpha × (1 − gray)` until 2026-11-15; see Gray brush tips. With *Change brush tip colour* on, Prism already does what CLIP STUDIO does,
so that setting no longer warns.

### Still open (measured on the local library)

- ~~`BrushRibbon` (51 brushes: highlights, bushes, braids, chains)~~: implemented on 2026-10-19,
  see Ribbon.
- ~~Rotation flag `0x40` (39 brushes)~~, ~~tip order types 1–3 (33 brushes)~~ and ~~colour tips
  (28 brushes)~~: implemented on 2026-10-19, see the next section.
- Smaller items: particle angle input controls (6), colour mixing type 2 (5), ~~dual brush
  (3)~~ (2026-10-20, see Blending modes, colour jitter and dual brush), spray size unit 2 (3),
  speed control `0x40` (1), fade start/end (1).

## Tip order, rotation input and colour tips (2026-10-19)

Same CLIP STUDIO PAINT 5.0.4.0 executable (SHA-256 above). Authorized read-only direct Ghidra
decompilation (`-readOnly -noanalysis`, a copy of the `Persist` project in the session's scratch
folder) plus string inspection of the installed language resources
(`resource/<language>/742DEA58-ED6B-4402-BC11-20DFC6D08040`) and the shipped default sub-tools
(`Settings/PAINT/Tool/english/EditImageTool.todb`, read through a copy). These are not REA
Evidence records; no decompiled code is copied into Prism.

### Tip order (`BrushPatternOrderType`, property 0x42f)

Evidence:

- Reader `0x142b79920` stores `BrushPatternOrderType2` into property 0x42f when that key is
  present, else `BrushPatternOrderType`.
- Builder `0x142b80a20` reads 0x42f with the tip array (0x42e) and the flip settings (0x432,
  0x433) and passes them to `0x142e64720` → `0x1424aafa0` → `0x142573f90`, which stores the
  order at tip-source `+0x78` and the flip bits at `+0x7c`.
- The per-dab selector `0x1425744a0` (called from the dab step `0x1422e0db0` through tip source
  `+0x298`) takes the stroke's LCG state and a dab counter, with `c` tips: order 0 → `n mod c`;
  1 → `k = n mod (2c − 2)`, mirrored to `2c − 2 − k` from `k ≥ c − 1` (it also reports the
  return half for flip mode "on reversed strokes"); 2 → `min(n, c − 1)`; 3 → `⌊r·c + 10⁻⁸⌋` with
  `r` = LCG bits 16..30 × 2⁻¹⁵ (constants `0x144349010` = 1e-8, `0x1444ea8a8` = 2⁻¹⁵);
  4 → `n` while `n < c`, then no tip (the dab is skipped); 5 → an explicit per-stroke index list.
  The counter advances once per dab. A single tip ignores the order (except 4/5 after the
  first dab).
- The English resource labels the choice *Set how brush tip shapes repeat*: Repeat, Reverse,
  Do not repeat, Random, matching codes 0–3. Codes 4 and 5 have no label and are not stored by
  any local brush.

Prism (`CspTipOrder`, `BrushSettings.cspTipOrder`): codes 0–3 as above; other codes repeat with a
warning. Prism draws the random index from its own counter-based stream (`stream::TIP`), so
individual random picks differ from CSP's, the distribution does not.

### Tip rotation input (`BrushRotationEffector` 0x10 / 0x20 / 0x40)

Evidence:

- The dab step `0x1422e0db0` adds sample `+0x28` when 0x10 or 0x20 is set, else sample `+0x48`
  when 0x40 is set (see Tip rotation controls). The pen sample layout follows from the effector
  evaluator `0x1425717f0`: `+0x10` pressure (control 0x10), `+0x18` tilt (0x20), `+0x20` speed
  (0x40), `+0x30` the input of control 0x100.
- The vector-stroke input request `0x1422e9ff0` (read by `0x142e85450`) asks for an extra per-point
  input when rotation flags `& 0x30` are set (or the spray's), next to the pressure, tilt, speed
  and fade inputs the effectors need. It asks for nothing for 0x40: that angle can be derived
  from the path.
- The resources list the direction choices in this order: None, *Direction of pen* (Japanese
  ペンの向き, "faces the direction the tablet pen is tilted, when it can be detected"), *Pen axis
  rotation* (ペン軸の回転, "follows the twist of the pen around its axis, when detected"),
  *Direction of line* (線の方向), *Direction of whole spray*, *Spray toward center*. The spray
  particle angle code (`0x1422e8d70`, and the particle step in `spray-pass4.txt`) tests 0x100 (an angle passed in for the
  whole spray), 0x40 (sample `+0x48`) and 0x200 (`0x141a94240`: the angle from the spray centre
  to the particle, i.e. toward the centre), so the choices map to 0x10, 0x20, 0x40, 0x100 and
  0x200 in order.
- Shipped defaults agree: Pencil, Mechanical pencil, Charcoal, Chalk, Gouache, Oil paint store 19
  or 147 (0x10); Flat marker, Flat watercolor brush, Thick oil paint, Brush pen store 35 (0x20);
  Crayon, Kneaded eraser, Cherry, Bloodstain store 67 or 195 (0x40).

Inference: 0x10 is the pen's tilt direction, 0x20 its barrel rotation, 0x40 the line direction.
Both pen angles read the same sample field; which one CSP writes there when both bits are set is
not traced (no brush stores 0x30).

Prism: 0x10 → `Control::PenTilt` (the tilt azimuth), 0x20 → `Control::Rotation` (barrel
rotation), 0x40 → `Control::Direction`, with the random turn unchanged. This replaces the earlier
mapping of 0x10/0x20 to the line direction: Gouache and the other 0x10 brushes no longer turn
with a mouse, as in CSP, where a mouse has no tilt direction. Spray particle angle controls are
unchanged (still warned).

### Colour tips

Evidence: property 0x44e is `BrushChangePatternColor` (reader `0x142b79920`); the builder sets dab
flag 0x20000 and reads 0x44f/0x450 with it. That a colour tip without it keeps its own colours
remains an inference from the 15 white CHERU highlight tips (see Colour brush tips).

Prism: the material decoder keeps the colour layer's straight RGB (blue-green-red bytes,
alpha-weighted when the material is reduced); `BrushSettings.cspTipColors` holds it per tip
(8-bit RGB, base64 in JSON). The renderer samples premultiplied colour planes exactly like the
tip's shape (same level, transform, anti-aliasing) and lays the colour per pixel into the stroke
buffer, so Normal and other blend modes, opacity, flow and textures work as for a coloured dab.
Ribbon slices sample the planes trimmed like their tip. Colour mixing holds one colour a dab, so
there a colour tip mixes its alpha-weighted mean colour; `COLOUR_TIP` warns only when a tip has
several colours (none of the local brushes: the 15 CHERU highlight brushes, which mix and lay
ribbons, have pure white tips). The preset store writes the planes as 8-bit tip files
(multi-tip sequences now go to tip files too, so large CSP brushes stay under the 16 MB group
file limit). Not reproduced: erasing ignores colours, Dual Brush tips are alpha only, a Pencil
(aliased) ribbon lays the mean colour, and the tip thumbnails stay grayscale.

### Measured on the local library

`csp_library_local` (153 materials, 151 brushes): 0 import errors, 0 empty strokes; brushes with
warnings 33 → 18. The tip order (33), rotation by pen input (39) and colour tip (28) warnings are
gone; what remains is listed under Still open (particle angle input 6, colour mixing type 2 5,
dual brush 3, spray size unit 3, one each of water edge unit, emphasize density, speed control,
fade start/end). Sheets: 茂み1–3 and 茂み下 paint their greens, the 木目 grain brushes their
grays; the highlight brushes paint white (checked on a black layer). This is a check that the
settings are carried through, not a pixel comparison with CLIP STUDIO.

## Ribbon (2026-10-19)

Same CLIP STUDIO PAINT 5.0.4.0 executable (SHA-256 above). Authorized read-only direct Ghidra
decompilation of the `Persist` project (`-readOnly -noanalysis`, script `PrismFocused.java`) plus a
raw byte scan for `test byte [reg+0x78], 0x20`. Outputs under `target/rea-tools/csp`:
`builder-ribbon.c` (the settings builder, cut from `texture-pass5.txt`), `rb1.txt`…`rb5.txt`
(SHA-256 prefixes f35eec17, f25175ca, 035af6cd, c9e1d191, 9d793d76), `ribbon-scan.py`,
`fstart.py` (function bounds from `.pdata`), `rdd.py` (constants). Not REA Evidence records;
no decompiled code is copied into Prism.

### Evidence

- `BrushRibbon` is property 0x456 (id 1110, `display-properties.json`). The builder
  `0x142b80a20` reads it only when spraying (0x46a) is off and a tip image was loaded (0x431 with
  a non-empty 0x42e), and then sets configuration flag 0x20 at `+0x78`. With that flag it resets
  colour mixing type 1 (`+0x35c`) to 0.
- Seven instructions test the flag. `0x142566130` sends a stroke to `0x142562240` with it (the
  dab path `0x142567790` without it); `0x1422e48a0` skips the spacing-based quality estimate;
  `0x1425ad530`/`0x1425adb00` skip the per-dab tile loops.
- `0x142562240` runs once per step and keeps the previous step's state (`+0x180`: position, size,
  angle, …). Its geometry step `0x1422e1410` takes the radius `r` (pressure-scaled size, at least
  0.1) and the thickness: without vertical thickness (`+0x78` flag 0x40) the width is `r·t`,
  with it the along-axis scale is `t`. It snaps the tip rotation `+0x268` (`BrushRotation`,
  read whatever the rotation effector flags; +180° on one tip-selector output) to a quadrant:
  < 45° → 0, < 135° → 1, < 225° → 2, < 315° → 3, else 0 (constants 45/135/225/315/180/360).
  For quadrants 0 and 2 the tip's height (`+0x64`) runs along the stroke and its width (`+0x60`)
  across, for 1 and 3 the reverse.
- It advances the tip position by `4·cross / (2r·t_along)` texels for a step of 4 document pixels
  (constant `0x144360e48` = 4.0). Where that passes the tip's end it shortens the step to the
  rest of the tip and flags the next step to fetch the next tip from the tip selector
  `0x1425744a0` (the same one the dab path uses), starting at its first row. Without a tip the
  step is 10⁶.
- The quad job `0x142618d40` → `0x142617380` → `0x142640510` builds the slice from the previous
  step's centre and half-width (corners `P₀ ∓ n₀·w₀`) to this step's (`P₁ ± n₁·w₁`), resamples the
  tip so its cross axis spans the width (`0x1425261e0` picks the axis by quadrant) and maps the
  tip rows `[u₀, u₁]` (×0x8000 fixed point) onto it.

Inference: the cross directions are the stroke normals at each step; quadrant 1 shows the tip
upright on a stroke drawn to the right. Checked against the 50 local ribbon brushes: every
`BrushRotation` ≈ 90° brush (bushes 2709 × 1345, rocks 2049 × 440, wood grain, runes, the CHERU
highlights at 100°) has a wide tip and every 0° one (lightning 1036 × 3008, braids 496 × 8443) a
tall tip, so the long side always runs along the stroke. The sign of each axis (which side the
tip's first column lies on) is not traced; Prism rotates the tip by quarter turns, never mirroring
it.

### Prism (independent implementation)

`BrushSettings.cspRibbon` (`CspRibbon { quarterTurns }`, `crates/paint/src/csp_ribbon.rs`):

- Import: `BrushRibbon` with tip images and without spraying, quarter turns from the raw
  `BrushRotation` (read whatever the rotation flags, though no local ribbon brush depends on it);
  ribbon brushes no longer warn and colour
  mixing type 1 is treated as 0. 50 of the 51 flagged local brushes qualify (RushLines# 3 sprays).
- Dynamics: in ribbon mode `DabBuilder` steps every 4 px (shorter at a tip's end), ignoring
  spacing, scatter and angle; each step emits one dab carrying a `RibbonSlice` (both
  cross-sections, the tip rows, the tip index) with the step's size, flow, opacity, colour and
  texture depth. A sequence moves to its next tip (cyclically) when one runs out.
- Render: `BrushContext` locates each pixel centre in the slice by inverting its bilinear map
  (half-open along the path, so neighbouring slices share their edge without overlap or gap),
  samples the tip with bilinear mip filtering (nearest for anti-aliasing off) and applies noise,
  per-tip texture and flow like a dab. The along axis clamps to the tip's end texels so copies
  join; one fully transparent last line along the ribbon (the column CSP materials leave
  uncovered when their tiles stop short of the stored width) is trimmed, since an odd mip chain
  would weight it like content and print a seam at every join.
- Not reproduced: CSP's tip order types for the next tip (cyclic), the +180° selector case, fixed-point sampling; no
  matched CSP stroke was compared, so this is behavioural, not pixel, parity. Colour tips on
  ribbons: see Tip order, rotation input and colour tips.


## Blending modes, colour jitter and dual brush (2026-10-20)

Same CLIP STUDIO PAINT 5.0.4.0 executable (SHA-256 above). Authorized read-only direct Ghidra
decompilation (`-readOnly -noanalysis`, a copy of the `Persist` project in the session's scratch
folder), the installed English and Korean resource labels and the shipped default sub-tools
(`EditImageTool.todb`, read through a copy). These are not REA Evidence records; no decompiled
code is copied into Prism. Raw outputs stay in the session scratch folder.

### Brush blending mode (`CompositeMode`, property 30)

**Evidence.** CLIP STUDIO's ABR import converts Photoshop's blend-mode key to the brush's property
30 in `0x142f09ff0` (called from the ABR bridge `0x142f0b9d0` with `0x1e`). Its 32 string
globals are initialized at `0x140111510`–`0x140111ae0` from these literals; the conversion gives:
`Nrml` 0, `Drkn` 1, `Mltp` 2, `CBrn` 3, `linearBurn` 4, `Sbtr` and `blendSubtraction` 5,
`darkerColor` 6, `Lghn` 7, `Scrn` 8, `CDdg` 10, `linearDodge` 12, `lighterColor` 13, `Ovrl` 14,
`SftL` 15, `HrdL` 16, `vividLight` 17, `linearLight` 18, `pinLight` 19, `hardMix` 20, `Dfrn` 21,
`Xclu` 22, `H   ` 23, `Strt` 24, `Clr ` 25, `Lmns` 26, `Clar` 27, `Bhnd` 29, `blendDivide` 36
(`Dslv` is initialized but not converted). The same bridge sets 33 or 32 for the two ABR tool
kinds that carry an exposure (dodge and burn). The brush settings builder `0x142b80a20` stores
property 30 at `+0x2a8` and treats 27 and 35 as erasing (`(mode - 27) & ~8 == 0` skips the
colour-jitter block); it also resets the mode to 0 when colour mixing (`0x43e`) is on and the
mixing type (`0x438`) is not 2.

**Inference.** Every linked code matches the position of its label in the resource list that
starts with Unknown (Normal 0 … Brightness 26, Erase 27, Dissolve 28, Background 29, Through 30,
Replace alpha 31, Black burn 32, White burn 33, Compare density 34, Erase (compare) 35, Divide 36),
so the unlinked codes 9, 11, 28, 30, 31, 34 and 35 are taken from that order. CLIP STUDIO maps
Photoshop's Color Dodge to Glow dodge (10) and Linear Dodge to Add (Glow) (12), so its own Color
dodge (9) and Add (11) differ from Photoshop's; Prism approximates them with a warning. The
shipped sub-tools agree: the erasers use 27, the watercolour brushes 2, Textured pen 31.

**Prism.** `crates/paint/src/csp_blend.rs` holds the table. Mapped codes set
`BrushSettings.mode`; Erase sets the new `cspErase`, so the brush erases with any tool
(`resolve_brush`); Through and Black/White burn paint in Normal with a warning; unknown or
non-integral codes paint in Normal with a warning. The builder's colour-mixing reset is applied.
Tool Property shows the mode list for mapped codes and the CLIP STUDIO name otherwise.

**Stroke modes (2026-10-21).** Background (29), Replace alpha (31), Compare density (34) and
Erase (compare) (35) set the new `BrushSettings.cspStroke` and composite in the stroke commit
(`csp_blend::stroke_native`, called from `StrokeRenderer::composite`). The installed resources
have only the labels ("Change blending mode to …"), no help text, and the per-pixel compositing
was not traced, so **every formula is inferred** from the label and the builder's erase test. With
stroke alpha `k` (coverage × opacity × selection), pixel alpha `d`, source colour `s`:

- Background: the pixel over the stroke, `a = d + k·(1 − d)`, colour `(c·d + s·k·(1 − d)) / a`.
- Replace alpha: the brush colour at the stroke opacity `o` replaces the pixel, weighted by the
  coverage `w = k / o` (premultiplied interpolation: `a = d·(1 − w) + o·w`). Textured pen (31)
  is the only shipped user.
- Compare density: `a = max(d, k)`, the colour of the denser one (the stroke's when `k > d`).
- Erase (compare): `a = min(d, 1 − k)`; it also sets `cspErase` (the builder's erase test covers
  35), so it erases with any tool and skips colour jitter, and repeating a stroke erases no more.

Locked transparency keeps the alpha (Background and Erase (compare) then change nothing; Replace
alpha and Compare density only recolour). Formats without alpha are opaque, so only Replace alpha
changes them. Colour mixing ignores the mode, as the builder resets it.

### Colour jitter

**Evidence.** In `0x142b80a20`, when `BrushChangePatternColor` (0x44e) is on, hue 0x44f is stored
divided by 360, saturation 0x451 and luminosity 0x453 divided by 100, the sub-colour blend 0x44d
divided by 100, with the effectors 0x450, 0x452 and 0x454 (and 0x44c for the sub colour by
the same pattern, not read in the decompiled part). The per-dab evaluator
`0x1422e09a0` returns the value unchanged without an effector and the value times the effector's
output with one. The shipped effectors' random minimum is stored as a signed −100 (word 24), so
the random factor runs from −1 to 1: a symmetric spread of ±value. `0x142b62a10` gates the
per-stroke group on `BrushChangeStrokeColor` (0x4f6).

**Inference.** The per-stroke amounts (`BrushStrokeHueChange` 0x4f7 … `BrushStrokeSubColor`
0x4fa) are taken as the same symmetric spread once a stroke (not traced). Which colour
`BrushChangeColorTarget` 2 varies is from the help text.

**Prism.** Color Dynamics: hue jitter `2·|h|/360` (Prism spreads ±180°·j), saturation and
brightness jitter `|v|/100` (±), foreground/background jitter the sub-colour amount, per tip or
(per stroke only) once a stroke. A random minimum above −100 keeps its spread width and warns that
CLIP STUDIO's range is one-sided; other inputs on a jitter warn; a jitter without the random input
is a constant shift Prism can't apply (warning, dropped). Erasing brushes skip colour jitter.

2026-11-15: the sub-colour blend without the random input is the blend itself (`cspSubColor`), and
with pen pressure or tilt on its effector (0x44c) it is scaled per dab by that response
(`cspSubColorDynamic`: the amount times minimum + (1 − minimum)·curve(pressure), as the evaluator
multiplies a value by its effector's output). Chainmail 2 2-C and Chainmail Interlocked 2-C use
pressure with a falling curve (100 % at pressure 0, 0 from 0.39): a light touch paints the sub
colour, a firm one the main colour. They import without warnings. The SUT panel's Sub color row
switches the pressure response and edits its minimum, and draws the imported curve read-only.

**Per-stroke sub colour has no input.** CLIP STUDIO's tool database (`Variant`) has
`BrushSubColorEffector` but no effector column for `BrushStrokeSubColor` (0x4fa) or the other
per-stroke amounts, so per-stroke colour change is random only; there is no pressure to import.

**Measured against CLIP STUDIO PAINT 5.0.4 (2026-11-15).** Chainmail 2 2-C at size 170, main
(190,100,100), sub (39,35,153), white 1600×900 canvas, both at 57.4 % view; one synthetic Windows
Ink stroke (doc x 150→1450, pressure 0→1 linear, 8 ms samples) in each app, CLIP STUDIO on Tablet
PC for the run. Sub-colour share per pixel (median, solved against white for coverage):

| Pressure | 0.05 | 0.15 | 0.25 | 0.35 | 0.45 | 0.55 | 0.75 | 0.95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| CLIP STUDIO | 0.59 | 0.46 | 0.36 | 0.29 | 0.22 | 0.18 | 0.10 | 0.08 |
| Prism | 0.55 | 0.42 | 0.31 | 0.22 | 0.15 | 0.10 | 0.03 | 0.00 |
| amount × curve | 0.54 | 0.38 | 0.22 | 0.06 | 0 | 0 | 0 | 0 |

Direction and scale match: the sub colour at a light touch, the main colour as pressure rises.
Both trail the curve (stabilization 7 and overlapping tips 170 px wide). CLIP STUDIO trails a
little further and keeps sub-coloured parts where tips overlap (upper quartile 0.19 at pressure
0.95, Prism 0.00). The cause is the next section, not pressure lag.

### Gray brush tips draw their gray in the sub colour (measured 2026-11-15)

Same setup, with strokes at **constant** pressure (doc x 150→1450 at 1.0 and at 0.3) and single
taps, on a transparent layer (Chainmail paints Compare density, which leaves an opaque layer
alone). Sub-colour share per pixel, solved against the white paper:

| Constant pressure | CLIP STUDIO p10 / median / p90 | Prism |
| --- | --- | --- |
| 1.0 | −0.01 / 0.08 / 0.29 | 0.00 / 0.00 / 0.00 |
| 0.3 | 0.26 / 0.32 / 0.49 | 0.26 / 0.26 / 0.27 |
| 1.0 and 0.3, *Change brush tip color* off | −0.01 / 0.08 / 0.29 (both) | — |

- The lower bound equals Prism's amount × curve exactly, and start, middle and end of each stroke
  read the same, so the pressure response itself matches and nothing lags.
- The extra sub colour sits at the ends of every arc, the same place in every dab. The tip images
  are gray materials (pixel kind 17): opaque (alpha > 200) with gray 0 in the middle rising to
  about 0.5 at the arc ends. With *Change brush tip color* off the arc ends stay sub-coloured and
  both pressures look the same, so this is not part of colour jitter.
- **Inference (measured, not traced):** CLIP STUDIO draws a gray tip's coverage from its alpha and
  its gray as a blend from the drawing colour (black) towards the sub colour (white). With the
  sub-colour blend `t` on, the pixel's sub share fits `t + (1 − t)·g` (0.26 + 0.74 × 0.3 ≈ 0.48
  against the measured 0.49). Prism reads a gray tip as density `alpha × (1 − gray)` (Colour brush
  tips, above), which is indistinguishable while the sub colour is white over white paper, and
  wrong as soon as either is not.
- **Prism (2026-11-15).** A primary tip from a gray material with visible gray (at least 1 % of its
  pixels with alpha ≥ ½ at gray ≥ 8/255) imports as its alpha, with its gray in every channel of
  `cspTipColors` and `cspTipGrays` set for it; this holds whether or not *Change brush tip color* is
  on. The renderer lays it through the colour-tip path and blends each pixel from the dab colour to
  `background` (the sub colour) by the gray. Erasing and colour mixing lay one colour, so they keep
  the old density `alpha × (1 − gray)`; so do alpha-only and thumbnail materials, and dual brush tips
  (not measured). Same strokes rendered again in Prism: 0.00 / 0.08 / 0.28 at pressure 1.0 and
  0.26 / 0.32 / 0.48 at 0.3, against CLIP STUDIO's −0.01 / 0.08 / 0.29 and 0.26 / 0.32 / 0.49.
- 29 of the 159 local sub tools have gray tips with at least 5 % of their opaque pixels at gray
  ≥ 32: the lace, scallop and ribbon brushes, both lightning brushes and Ikazuchi ×2 (all-gray
  tips), 茂み下白黒, SMOKE 1, 爆発, Sparkle-Lei D - sub glow and the Chainmail 2-colour brushes.
- **Two more gaps on the same brush, silently dropped by the import:** `BrushIntervalEffector`
  (spacing by pressure, minimum 40 %: CLIP STUDIO spaces the 0.3 row about twice as densely) and
  `BrushThicknessEffector` (thickness by pressure, minimum 75 %). Locally 15 sub tools use an
  active spacing effector and 22 a thickness effector; neither is imported or warned about.
  **Imported since 2026-11-15:** `cspSpacingDynamic` scales each step's spacing by the response
  (at most 1), `cspThicknessDynamic` (with the axis, `BrushVerticalThicknes`) scales the thickness
  axis of `cspTipScale` per dab (at most 1). The other inputs of these effectors warn like the other
  pressure effectors (velocity 0x40 on 세모네모펜, Crystal sparkles and R4_SPARKS; R4_SPARKS 2's
  thickness tilt limits are out of range). Chainmail 2 2-C rendered again: ink runs crossed by four
  scan lines over doc x 600–1000 at constant pressure 0.3 are 37/27/36/26 (CLIP STUDIO 36/23/37/27;
  21 each at pressure 1 in both), band height 170 px in both.
- **Taps.** A single-sample pen tap paints a dab in CLIP STUDIO, at a lower effective pressure
  (sub share 0.21 for a tap at 1.0, 0.46 at 0.3). In the live Prism app the same tap leaves a
  history step but no pixels; `paint.stroke` with one point does paint (`local_csp_render_one`).
  **Cause (2026-11-15):** `csp_follows_line` held back the first dab of any
  brush whose tip follows the line direction until the pen moved, a rule taken from 葉っぱブラシ and
  가을낙엽_낙엽, which have post correction off. Measured in CLIP STUDIO with the synthetic pen on
  Tablet PC: Chainmail 1 (direction and random, post correction on) draws its taps at pressure 1
  and 0.5; with post correction switched off it draws neither. So a tap is held back only without
  post correction, and Prism now does the same: Chainmail 2 2-C and Chainmail 1 tap a dab
  (`paint.stroke` and an injected pen tap in the app), 葉っぱブラシ still draws nothing.

### Smaller brush options

- `BrushContinuousPlot` (0x413, Continuous spraying): Build-up on, at Prism's default rate (CLIP
  STUDIO's timer is not traced).
- `BrushSizeSyncViewScale` (0x3ea): the new `cspSizeByView`; a stroke at zoom z paints
  `size / z` (the label and help text; the formula is inferred). The cursor outline does not
  follow yet.
- `BrushUseRevision`/`BrushRevision` (0x47e/0x47f, post correction) and `BrushUseReferLayer`
  (0x4e2): warn (Prism's Smoothing is a tool option, not a preset setting; there is no reference
  layer). Every shipped brush stores `BrushRevision` 10 with post correction off.
- `BrushBlur` (0x444) and `BrushBlurLinkSize` (0x443): the running-colour blur of colour mixing
  type 1 (help text), already covered by the type-1 warning.

### Dual brush

**Evidence.** CLIP STUDIO's ABR dual-brush mode converter `0x142f0a3f0` returns `Mltp` 1,
`Drkn` 4, `Ovrl` 7, `CDdg` 8, `CBrn` 9, `linearBurn` 10, `hardMix` 11, `linearHeight` 12 (1 by
default) for `DualBrushCompositeMode`. **Inference:** 0, 2, 3, 5, 6 from the dual mode label order
(Normal, Multiply, Add (Glow), Subtract, Darken, Lighten, Screen, Overlay, Color dodge, Color
burn, Linear burn, Hard mix, Height (Linear)), which matches every linked code. Normal, Add
(Glow), Lighten and Screen add the second brush's opacity outside the first (help text: "the
opacity of the second brush will be applied"); `DualSize` behaves as pixels (shipped values track
the main size after rescaling, e.g. 60.000000000000050 for a 60 px brush). **Inference
(2026-10-21):** how the opacity adds is not traced; Prism takes each label's alpha formula with
the stroke coverage `c` and the dual coverage `t`: Normal and Screen `1 − (1 − c)(1 − t)`, Add
(Glow) `min(1, c + t)`, Lighten `max(c, t)`, before the stroke opacity.

**Prism.** `crates/io/src/sut/dual.rs`: masking modes map onto Prism's Dual Brush (Multiply,
Subtract, Darken, Overlay, Color Dodge, Color Burn, Linear Burn, Hard Mix, Linear Height); the
adding modes (2026-10-21) set `DualBrush.cspAdd`, and the renderer composites the union of both
coverages: dual-only pixels and tiles paint too (`coverage_at`, `dense_coverage`, the bounds and
the incremental dirty tiles include them), in the brush colour. Tip images (`DualPatternImageArray`, colours unused) or a round tip with
`DualHardness`; size; spacing through the main brush's spacing rules on the `Dual*` keys;
thickness as roundness (turned a quarter for a squashed width); rotation; spray as particle size
plus scatter `area / particle` on both axes and count `DualSprayDensity` (≤ 16). Not run (one
warning names them): flow, size/flow/spacing/thickness/spray dynamics, rotation inputs, texture,
ribbon, continuous spraying, blend by darken, vertical flip, tip order, spray deviation, fixed
spray, units.

### Measured on the local library

`csp_library_local`: 153/153 materials import, 151 brushes paint, 0 failed strokes. Warnings
changed from 18 materials to 46: the three "UseDualBrush is not supported" became one dual brush
running with named exceptions (Crystal sparkles) and two adding-mode warnings (D/Kaminari,
D/Raigeki); new warnings are post correction (22), Compare density (12, the Chainmail and lightning
brushes) and a constant sub-colour blend (11, the "sub blend" Sparkle-Lei and 2-C brushes). Coverage
differs from the previous run only for Crystal sparkles (21 → 28) and one brush within 3 %.

2026-10-21, with the stroke modes and adding dual modes running: 153/153 import, 151 brushes paint,
0 failed strokes; materials with warnings 46 → 44. The Compare density warning is gone from all 12
(Chainmail ×8, Ikazuchi ×2, D/Kaminari, D/Raigeki), and so is the adding-mode warning for
D/Kaminari and D/Raigeki; their dual brush now reaches its tips and stops at "some referenced SUT
dual brush tips are missing" (the download cache lacks those materials), so it is still off there.
No stroke coverage changed: the check paints on an empty layer, where Compare density equals Normal.

## Gradient data and font names (2026-10-21)

Read-only copies of the installed `Settings/PAINT/Tool/<language>/EditImageTool.todb` (english,
japanese, korean) and the user's own tool database were read with SQLite; no executable code
was decompiled for this. Prism's decoder is an independent implementation
(`crates/paint/src/csp_gradient.rs`); its tests use synthetic blobs, not CLIP STUDIO's data.

### Gradient data (`GradationData`, Tool Property 5400)

A blob of 80–448 bytes in the 12 default gradient sub-tools. Observed layout, all big-endian:

| Part | Content |
|---|---|
| header, 6 × u32 | header size (24), stop record size (28), stop count, curve point size (16), then 1 and 3 (meaning unknown; same in every default) |
| stop record, 7 × u32 | red, green, blue, opacity (32-bit, `0xFFFFFFFF` = full; colours repeat the byte, `0x73737373`), flags, position (`0x8000` = the end of the bar, `0x4000` the middle), number of curve points |
| curve points, after all stops | for each stop in order, its points as two f64 (x, y), both 0..1 |

Flags: the low nibble picks the colour (0 the stored colour, 1 the main drawing colour, 2 the sub
drawing colour; *Foreground to background* is 1 → 2, *Foreground to transparent* is 1 → white at
opacity 0); `0x10` is set on stops that have curve points. A stop's curve shapes the segment to
the next stop: x is the fraction along it, y the share of the next stop's colour. Observed shapes:
`(0,0) (1,0)` holds the first colour to the next stop (the *Stripe* tools' hard edge, with
`GradationRepeatType` 1 repeating it), `(0,0) (1,1)` is straight, and 3–4 point curves bend the
sky and sunset gradients. How CLIP STUDIO interpolates between the points is **not traced**;
Prism uses a monotone cubic (inference). The decoded 12 defaults look as CLIP STUDIO's bar shows
them (black → red → orange → yellow for *Sunset*, a seven-colour *Rainbow*).

`GradationReverseSaved` is 1 in every default (and in the user's database), while every default's
first stop is the colour CLIP STUDIO draws at the drag's start (main colour for *Foreground to
transparent*). So it is not the flip state; it may record that stops are saved in the current
orientation (unverified). Prism no longer maps it to the Gradient tool's Reverse.

### Font names (`TextFontName`, `TextFontUniqueName`, `TextRubyFontName`)

The text writer stores these keys (executable strings at file offsets 72555280 and 72555536 sit
with the other text keys), but every default text sub-tool, in every language and in the user's
database, stores NULL for all three: CLIP STUDIO falls back to its default font. Their stored
type when set is not observed; Prism reads SQLite text and UTF-8 blobs, keeps at most 256
characters without control characters, and reports anything else as a warning.


## Spray particle angle input and missing dual tips (2026-11-04)

No new decompilation; this applies the evidence already recorded under *Tip rotation input*
(the spray particle angle code tests 0x100, 0x40 and 0x200, and the resource choice list maps
the inputs to 0x10, 0x20, 0x40, 0x100, 0x200 in order) and *Particle rotation is separate from
the area rotation* (stored `BrushRotationEffectorInSpray=3` with Random 100 is inactive).

### Spray particle angle input (`BrushRotationEffectorInSpray`)

Prism (`CspSpray.angleInput`, `CspSpray.angleJitter`): with flag 0x01 set, one input angle is
added to the base particle angle `BrushRotationInSpray`: 0x10 pen tilt direction, 0x20 barrel
rotation, 0x40 line direction, 0x100 the whole spray's angle (the brush area's evaluated
rotation), 0x200 the direction from the spray centre to the particle. 0x80 adds a random turn
of `(r − 0.5) · BrushRotationRandomInSpray% · 360°` from Prism's own `stream::SPRAY_ANGLE`.
Without 0x01 none of these apply (the stored-3 case above is unchanged). 0x02 is kept silent.
Several input bits apply the first in choice order with a warning; other bits warn.

Inferences, not traced: 0x10/0x20 for particles read the same pen fields as the tip rotation;
0x01 gates the particle inputs as it does the tip rotation; 0x200 points outward (centre →
particle) rather than inward; the random amount uses the tip rotation's scale. A matched CSP
capture of a 0x200 and a 0x80 spray brush would settle them.

### Missing dual brush tips

A downloaded brush can reference dual tips its cache lacks (D/Kaminari, D/Raigeki in the
2026-10-21 run). Before, any missing tip switched the whole dual brush off. Now the dual brush
runs with the tips that are present, or with a round tip of `DualHardness` when none are, and a
warning names how many are missing. Unreadable reference blobs and ambiguous material paths
still leave it off (a broken file, not a missing asset). What CLIP STUDIO itself paints when a
dual tip material is missing was not observed.

**2026-11-15:** the round stand-in now applies only to masking modes. Both lightning brushes use
dual mode 0 (Normal), an adding mode, where the second brush paints its own tips in the brush
colour: the stand-in laid solid `DualSize` discs (746 px for D/Kaminari) over the stroke and,
in the local contact sheet, over the neighbouring cells. With every tip missing an adding dual
brush is now left off ("the adding dual brush is not applied") and the first brush (a
Compare-density ribbon of the bolt image) paints alone. Test:
`adding_dual_brush_without_any_tip_is_left_off`.

**2026-12-30:** the cache never lacked them. Both dual tips are ordinary material files
(`.:16:18:…`, `.:47:86:…`) that `DualPatternImageArray` names; Prism's library reader collected
only `BrushPatternImageArray` and `TextureImage`. It now reads the dual tips too when the dual brush
and its image tips are on. Stamped at the dual spacing, the second bolt printed dozens of overlapping
copies, so `DualRibbon` is applied too: `DualBrush.cspRibbon` lays the dual tip with the brush's own
ribbon code (width `DualSize`, `DualRotation` snapped to quarter turns, only with tip images and
without spraying). That the dual ribbon follows the same rules as the brush's own is an inference; it
was not traced, and no matched CSP stroke was compared. Its pen input, colours and flips came a day
later (next section). Tests: `dual_brush_tips_are_read_from_the_material_folder`,
`dual_ribbons_need_a_tip_image_and_no_spray`, `a_dual_ribbon_is_laid_like_the_brush_s_own`.

### The second brush as a brush of its own (2026-12-31)

- **Observed:** a SUT stores every setting of the second brush under a `Dual*` key with the name and
  layout of the first brush's `Brush*` key (effectors included). Three of the 154 local brushes use
  one: Crystal sparkles (Multiply, spray, random flow and particle size, density by pressure, turned
  with the line), D/Kaminari (Normal, size by a pressure curve, ribbon, horizontal flip, Apply RGB
  value, blend tips with darken) and D/Raigeki (Normal, size by pressure, ribbon, Apply RGB value).
- **Prism:** `sut/dual.rs` maps those keys with the first brush's own readers onto
  `DualBrush.cspBrush`, a `BrushSettings` of its own; `BrushSettings::csp_second_brush` completes it
  (tip, size, hardness, spacing, angle and ribbon stay in `DualBrush`) and the dab builder and
  renderer run it like any brush. This replaces the approximation by roundness, scatter and count
  (≤ 16): flow, size/flow/spacing/thickness/spray dynamics, rotation inputs, fixed flips, tip order,
  anti-aliasing, spray deviation and darken now apply. A Photoshop Dual Brush is unchanged.
- Apply RGB value (property 1913), for the adding modes: the second brush lays its tips' own colours,
  a gray tip blending the drawing colour towards the sub colour as in the first brush. Both bolts are
  gray tips, a white core in a black glow; with it the strokes show the white bolts of the materials'
  own previews. **Inference:** the second brush's colours lie over the first's by its opacity, and
  that a second brush follows the first one's rules at all; no matched CSP stroke was compared.
- Not run, named in one warning: a texture on the second brush, continuous spraying, Apply RGB value
  in a masking mode, size units other than pixels; and the fixed spray size.
- `SyncDualBrushSize` 1 (Crystal sparkles) makes the second size follow the brush size at their stored
  ratio (`DualBrush.cspSizeRatio`), like a synchronized particle size; the two bolts store 0.
- Tests: `csp_dual_tests` (each setting paints what the same brush paints by itself), `dual/tests.rs`.

### Input rate (2026-11-04)

The stabilization window now spans the time of that many samples at 125 Hz when input is
sparser (a frame-rate Windows mouse). This is Prism's substitute for the untraced device-type
scaling, not CSP behaviour; see docs/brush-latency.md › Mouse lag.

### Still open from the 2026-11-03 audit

Post correction, spray size unit (`BrushSpraySizeUnit`, value semantics not traced), colour
mixing type 2, dual input/random dynamics and rotation, size effector control 0x40, water
edge units, emphasize texture density and start/end fade type 2 are unchanged.

### UI labels and length unit 2 (2026-11-14)

Observed in CLIP STUDIO PAINT PRO 5.0.4 (English UI), Advanced Tool Settings of 茂み1, driven
by screen pixels (the palettes expose no accessibility tree). Captures are local
(`target/sut-experiments`, ignored).

Evidence (read from the UI): 1003 "At least 1 pixel" (Brush Size); 1022 "Adjust brush density
by gap" (Brush tip, under Brush density); 1120 "Blend brush tips with Darken" (Stroke); 1230
"Enable snapping" (Correction); 1913 "Apply RGB value" (2 - Brush shape, under Dual brush ›
Mode); 1250 "Do not cross lines of reference layer" (Anti-overflow, beside Fill up to vector
path, Tolerance, Area scaling, Scaling mode); 1151 "Post correction" (a checkbox with a
five-step level; children Adjust by speed, Adjust by scale, Bezier curve). Spacing is "Gap"
(Fixed / Wide / Normal / Narrow) and tip order is "Repeat method".

Evidence (measured): a length with unit 2 is in pixels whatever the document resolution
(茂み1, `BrushSize` 100, `BrushSizeUnit` 2: about 75–100 px tall at 72 and 350 dpi on
512 × 512 px documents; docs/sut-experiment-materials.md › 2). Every non-zero unit in the
local library is 2, so the pixel reading of brush size, spray size, water edge radius and
start/end length stands.

Inference (built from the labels, pixels not compared with CSP): 1022 as
`1 − (1 − flow)^spacing`; 1120 as a per-channel darken of the stroke's stored colour; 1151 as a
windowed average of the path (0.6 screen px per level each side); 1250 as a flood fill from
the path bounded by reference pixels with alpha above 0.5.

Unknown: fade type 2, colour mixing type 2, emphasize density, what 1230 snaps to besides
rulers, 1510, and the Korean UI labels (the UI language was not changed).

Post correction, snapping, darken, density by gap and reference-layer lines are no longer in
the open list above; spray size and water edge units are settled as pixels.

**2026-11-15:** the importer now treats unit 0 and 2 alike as pixels without a warning for the
spray particle size, watercolor edge radius/blur and dual size/particle size (it already did for
start/end lengths); other unit codes still warn with their code. Seven local brushes lost a
false warning (local library: 13 → 6 materials with warnings). Test:
`length_unit_2_is_pixels_without_a_warning`.

### Fade, Smear and texture labels (2026-11-14, second session)

Evidence (UI): start/end "How to specify" is Specify length / percentage / **Fade** for
`BrushInOutType` 0 / 1 / 2; in Fade the Starting row and "Starting and ending by speed" are
disabled. Colour mixing is **Blend / Running color / Smear** for `BrushWaterColor` 0 / 1 / 2;
Smear disables Density of paint and enables Blending mode. Texture rows are "Invert texture"
(113), "Emphasize density" (114), "Texture mode" (102) and "Apply by each plot" (101); 1087 is
"Mixing mode" (Standard / Perceptual) with a "Brightness correction" child.

Evidence (measured, docs/sut-experiment-materials.md): Fade lowers the targets from full to
their minimum over the Ending length from the start of the stroke, by distance, and holds the
minimum; Smear paints as Blend with the density of paint at 100 % whatever is stored; Running
color picked nothing up in the same setup.

Inference: the fade's curve (the quarter sine of the other modes). Unknown: the amount of
Emphasize density (CSP calls it emphasizing the texture's contrast; not measurable with a
mouse), Running color, Brightness correction.

## Auto actions: value types and step mapping (2026-11-15)

All 13 auto-action sets in the local library (65 actions, 792 steps) were read without
running CLIP STUDIO: the C2F container was decoded as documented above and the value stream
parsed by an independent script, then by `prism_io::laf`. Before this, 12 of 13 failed with
"unsupported value type 19" (one with 20). No executable was analysed for this work; values
come from the files and the meaning of each step from its observed parameters.

### Auto-action value types

| Tag | Layout | Evidence |
|---|---|---|
| 6 | UTF-8 string, length-prefixed integer | names, layer names (`下描き`, `_M`) |
| 7 | bytes, length-prefixed integer (≤ 644 bytes seen) | `colortype`, gradient-map `gradation`; kept as `{"$bytes": hex}` |
| 17 | unsigned integer: byte count then big-endian bytes | flags, counts |
| 19 | signed integer, value ≥ 0, same layout | `hue 180`, `steps 20`, colour channels |
| 20 | signed integer, value < 0, stores the magnitude | `saturation` 20 01 64 = −100 in "make white transparent"; colour channel 20 01 01 = −1 = 0xFFFFFFFF (white) |
| 21 | f64: byte 8 then eight big-endian bytes | lengths (`40 59 00…` = 100.0), scales, rotation |
| 72 / 73 | array / object (unchanged) | |

Colour channels are 32-bit, all ones = full: `-858993460` is 0xCCCCCCCC (0.8 gray),
`3813008197` 0xE345E345. Lengths are `{unit, value}`; unit 0 is pixels (the canvas sizes and
layer moves match the canvases they build). Unit 2 is millimetres (the Mosaic step stores
`input100` 14.1 in unit 2 next to the text "mm"); it becomes pixels at the document's resolution when
the step runs (`step_lengths`).

### Step mapping

`crates/engine/src/laf_mapping.rs` maps all 68 step kinds seen (50 until 2026-12-31), each only when every
parameter is understood; anything else stays in the action as `actions.unsupportedLafStep`
with its source parameters, and playback refuses that action before its first step (the
Photoshop-import rule). Labels CLIP STUDIO users add between actions (no steps, repeated
names such as dashes) now import; a repeated name gets " (2)".

Observed, with the evidence that fixed the meaning:

- Canvas size `basepoint` is 1-based (1 top left, 5 centre): the 1280 px checkerboard
  action grows a 10 px canvas from the top left and moves copies right and down.
- Transform `positiontype` is 0-based (0 top left, 4 centre): a scale with move −0.5 uses 0,
  rotations about the middle use 4. `transformtype` 0 and 1 are the Transform tool
  property's modes; a mode-1 step may carry a scale too (Isometric 30° L: `scalex` 58 with
  `rotation` −30), so both are read as one affine scale-then-rotate.
- Transform `rotation` is in degrees, positive **clockwise on screen**, and a step's scale is
  applied along the frame's own axes before its rotation. Observed in CLIP STUDIO PAINT
  (2026-11-15, Edit › Transform on a 1600×900 filled layer, Tool property *Rotation angle*):
  +23.4° turned the rectangle clockwise; with W 6 % and +23.4° the result was a narrow
  rectangle turned clockwise, not a parallelogram, so scale comes first. The downloaded
  Isometric 30° L/R actions agree: −45°/+45° then 58 % with ∓30° gives vertical edges and
  30° slopes, a left face for L and a right face for R only under that convention.
- `remainoriginal` 1 keeps the source under the moved copy (seamless tile actions).
- Composite mode codes are the brush blending mode codes (`prism_paint::csp_blend`); 30 is
  Through (folders).
- `selectfromlayerstatusmultiply` intersects; `layername` names the source layer.
- Recorded drag moves carry fractions (511.87 for a 512 px move); they round to whole pixels.
- Level Correction (`layeractionlevelnew`, `layeractionlevelsettings`) stores per channel
  `input {low, mid, high}` and `output {low, high}` on the tone curve's 0..65535 scale. Evidence:
  the normal-map action sets its layer to Multiply (code 2), which halves the neutral 0.5 to 0.25,
  then a level layer with red and green input high 32638 (127/255) brings it back to 0.5; read
  on a 0..32768 scale that level would do almost nothing. `mid` sits at the middle (16318 for
  0..32638, one unit low) in every local step.
- A Gradient Map layer's `gradation` bytes are the gradient tool's `GradationData` layout (see
  Gradient data) with a four-word header (16 bytes: header size, stop record size 28, stop count,
  curve point size 16; no trailing two words). The CMYK separation set's four maps decode to
  K (36, 24, 21), cyan (0, 161, 233), magenta (230, 0, 127) and yellow (255, 242, 0), each to
  white over 11 straight stops: the inks the action's name promises.
- Convert Layer (`layeractionconvert`): `layerkind` 2 is an image material layer (the set named
  "画像素材化", make an image material, uses it, and the misregistration set converts its plates
  with it and says to tile them by hand), 0 a raster layer (the CMY/K separation actions run tone
  curves and Convert brightness to opacity on the result, which only a raster layer takes).
  `leaveoriginal` keeps the source, `layername` and `compositemode` set the result. `colortype`
  `00000000 00000001 00000001` with `channelorder` 33 is in every colour action;
  `00000001 00000001 00000000` with 1 only in the brush-material variant. The three words are read
  as expression colour, black and white, like a layer's `LayerColorTypeIndex`,
  `LayerColorTypeBlackChecked` and `LayerColorTypeWhiteChecked`: gray with black alone.
  Prism converts to a pixel layer or a smart object (its nearest to an image material layer;
  no tiling). Layer kind 1 and the other values are not seen.
- With a folder selected, a new raster layer or folder goes inside it at the top: the CMY/K
  separation actions make a folder, add a layer, then select the layer below it inside the folder
  (the converted copy); the manual does not say. Prism's `layer.new.layer`/`layer.new.group` take
  `into`.
- `selectactiondeselect` runs before anything is selected in Pixel Perfect Outline, so it maps to
  `select.deselect {"ifAny": true}`, which does nothing without a selection.
- Layer Color, Tone and Border effect (`setuselayercolor`, `setlayermaincolor`, `setusetone`,
  `settoneline`, `settoneangle`, `setuseedge`, `setedgecolor`, `setedgewidth`) name themselves; the
  values are plain. Prism keeps them as live layer styles (`csp_layer_cmds`: `layer.layerColor`,
  `layer.layerTone`, `layer.borderEffect`).
- Two filters are stored by the id of the plug-in that provides them: `FFD22A25-…` is
  `GaussBlur.dll`, `EAB74AE0-…` `Mosaic.dll`.
- `selectactionexpand` `expandtype` 1 is the round shape: the action that rounds a selection's
  corners shrinks and expands with it.
- `editactionbordering` type 0 draws outside the selection (Sticker Outline).

Inferred, not verified against CLIP STUDIO output:

- Convert brightness to opacity: alpha × (1 − Rec. 601 luma), colour black. CLIP STUDIO's
  own feature is documented as monochrome output, and the colour-separation actions refill
  colour after it with transparency locked; the luma weights are not known.
- `detailpaint` (Edit › Fill with options) with target colour 3 and colour margin 0 fills only what
  is transparent (`edit.fill` mode `behind`). The CMYK separation ends with it after dividing by
  black; filling everything there wiped the plate. With the full margin, and for the other targets,
  it fills the whole layer or selection: an action holds no seed point.
- `selectactionselectcolor` picks by the colour of the visible picture, exactly at margin 0
  (`select.byColor`); a wider margin is approximated.
- Convert Layer to gray with black alone turns brightness into opacity; with white too it desaturates.
- Setting a layer colour also turns Layer Color on (the CMYK plates are coloured with that step alone).
- `editactionbordering` types 1 and 2 are centre and inside, in the dialog's order.
- The blur filter's strength is taken as Gaussian Blur's radius; Tone draws round dots by brightness.
- Merging with one folder selected merges the folder in place (`layer.mergeLayers`), not into the
  layer beneath it: the separation's plates need the original layer left alone.
- A layer selected by a name that no step of the set gives comes from the author's document. That
  step is skipped when the document has no such layer (`ifFound`; `actions.play` lists it in
  `skipped`). A name the set does give stays an error: an earlier action has to run first.
- Draft layers have no Prism equivalent: the step is skipped with a note.
- A level `mid` off the middle becomes a Photoshop gamma `ln r / ln 0.5` (`r` its place between
  low and high), the gamma that sends that input to the middle of the output; no local step has
  one.
- Hue/Saturation/Luminosity uses Photoshop's Lightness; Brightness/Contrast clamps contrast to
  Prism's −50..100; transform quality 1 = nearest, others bicubic.

Not mapped (none in the local files): transform modes other than 0 and 1, lengths in units other
than pixels and millimetres, conversion to other layer kinds, bordering with other types, gradient
maps whose stops follow the drawing colours or are not opaque.

### Local result

**2026-12-31:** all 65 actions are ready (18 were blocked). Of the 57 that run
on a 64 px test drawing, given the selection or colour some expect, 56 play to the end; GLOW FIRE
stops because it copies from the layer it was recorded on. Results were looked at on a 512 px
drawing (separations, outlines, tone, glow, brush material), not compared with CLIP STUDIO's.

2026-11-15: all 13 files import; 47 of 65 actions are ready (9 of them labels without steps). Of the 38
ready actions with steps, 32 play to the end on a 64 px test drawing
(`every_local_downloaded_laf_imports`, ignored test; until 2026-11-15 it ignored a step failure
reported in `failed`, so earlier "all play" counts were too high). Six of the seven that stop
need what the drawing lacks: a selection (2) or layers named in the author's file ("RorC",
"GorM", "Layer 1 2 2"; 4). Colored Outline clears outside the selection on the Tone Curve layer
it has just made; Prism applies that to the layer's mask (adding one), as Photoshop's Delete
does with an adjustment layer targeted. Inference: CLIP STUDIO limits the correction layer the
same way (the action would otherwise do nothing there); not compared with its output. The checkerboard and seamless-tile actions produce the expected tiles, and the
four Isometric actions turn a 100 px square into the top face (142×82, a tan 30° ratio), the
left and right faces and the 2:1 diamond; no result has been compared pixel for pixel with
CLIP STUDIO.

## Gradient materials (2026-11-15)

Read-only inspection of the five gradient materials in the local download folder (the catalog's
`MaterialKind` `gradation` ×3 and `gradation_set` ×2, one of the sets not on disk). No executable
code was decompiled. Prism's reader is `crates/io/src/sut/gradient_material.rs`; its tests use
synthetic data.

- `gradation` is a gradient **sub-tool**: `data/material_0.tool`, the C2F container of the usual
  tool database. The outer `Material` row's `MaterialToolVariantManager` holds the sub-tool
  database; its `Node` names the sub-tool (`NodeName`, e.g. "hueshift cool tones") and points at
  a `Variant` (`NodeVariantID`) carrying `GradationData` (216 bytes, the 24-byte-header layout of
  *Gradient data*), `GradationRepeatType`, `GradationDither` and `GradationReverseSaved`.
- `gradation_set` is a **gradient set**: `data/material_0.colorset`, a C2F container holding the
  typed value records auto actions use (*Auto actions: value types*), with an empty root
  `typename`: `gradationSetArray[] → {gradationSetName, gradationItemArray[] → {gradationName,
  gradationData}}`. Each `gradationData` is the 16-byte-header layout Gradient Map layers use
  (the CMYK set's first four items are the same K/C/M/Y maps as the CMYK separation action).
- Prism imports both into the Gradients panel (`gradient.presets.importCsp`): a set as a group
  named after it, a sub-tool's gradient into its collection's group. Curves between fixed
  colours become sampled stops that match them; a curve between a drawing colour and another
  colour runs straight (warned). The sub-tool's repeat, dither and reverse settings belong to
  the tool, not the gradient, and are not kept.
- Local result: all 5 listed; the 4 on disk import (14 + 18 set gradients, 3 sub-tool
  gradients). Rendered beside CLIP STUDIO's thumbnails they show the same colour runs
  (metallic golds and silvers, the hue-shift blues, rainbow and warm tones, the ink plates).

## Colour set materials (2026-11-15)

Read-only inspection of the two `color_set` materials in the local download folder; no
executable code was decompiled. Prism's reader is `crates/io/src/sut/color_set.rs`; its test uses
a synthetic database.

- `data/material_0.colorset` is a C2F container holding a **SQLite** database (unlike a gradient
  set's `.colorset`, which holds typed value records). Its one table:
  `colorsetmaterial(_PW_ID, colorsetitemname, colorsetitemred, colorsetitemgreen,
  colorsetitemblue, colorsetitemtransparent)`. Rows are the palette in `_PW_ID` order; names were
  empty in both sets.
- Channels are 32-bit with the byte repeated (`0xDCDCDCDC` = 220), as CLIP STUDIO's other colours;
  `colorsetitemtransparent` 1 marks the transparent colour (none locally; Prism swatches are opaque,
  so it is left out with a warning).
- Prism imports a set into the Swatches panel as one group named after the material
  (`swatches.importCsp`); unnamed colours take their hex value as the name. Both local sets (Hue
  Shifting Palette 15, Retro24 Pixel Art Palette 24) match their thumbnails colour for colour and
  in order, and the first matches the user's CLIP STUDIO Color Set palette.

## Pose materials (2026-11-15)

Read-only inspection of the two local `pose` materials (百合ポーズ１ and ２ of one collection);
no executable code was decompiled and no CLIP STUDIO figure model is used: Prism poses its own
procedural mannequin. Reader: `crates/io/src/sut/pose.rs` (tests use synthetic data); renderer
`crates/algo/src/figure3d/`; commands `crates/engine/src/figure_cmds.rs`.

- `data/material_0.pose` is a C2F container holding SQLite with `Material` (`MaterialName`, often
  the default "新規ポーズ_0", so Prism names figures after the catalog entry) and `File`, whose
  `FileData` is an XML `.pep`: `<celsysdocument><pose version="1.0.14" bone_mapping_version="0">`
  with one `<node name="root_group_" rotquat="w x y z" trans="x y z">` tree of 67 nodes: hips,
  three spine joints, neck, head, shoulders, arms, forearms, hands with five four-joint fingers,
  up legs, legs, feet, toes and `*_end_bb_` tips.
- Observed: `trans` is the joint's position in its parent's frame in centimetres (hips about
  96 cm up, Y up); children lie along the parent's local ±X (left side +, right side −), so bone
  lengths come from the file. `rotquat` is the full local rotation, `w` first: the root rotations
  `0.906 0.210 0.354 −0.094` and `0.643 0 −0.766 0` keep both figures upright only read that way.
- Verified against CLIP STUDIO's thumbnail: rendered from the side of the line between the two
  figures, Prism's pair shows the same composition (facing each other, heads together, one arm on
  the other's shoulder, the other hand at the waist). A figure facing +Z has its left on +X, so
  its front is (left hip − right hip) × up; the pair faces each other under that rule.
- Inferred, not verified: `bone_mapping_version` 0 means CLIP STUDIO's standard figure
  skeleton; other skeletons (versions, custom 3D models) are read the same way and posed by
  joint name, which may not match their meshes.

### Right side and hand setup (2026-11-15)

Read-only inspection of the `.pep` files CLIP STUDIO PAINT installs under
`Settings/PAINT/3D` (`default_pose_ver2.pep`, `handsetup_gu00..03.pep`, `handsetup_pa00..01.pep`)
and of its Object tool › Hand pose UI on a scratch canvas. Nothing from these files is shipped:
Prism's hand shapes are its own angles (`crates/algo/src/figure3d/hand.rs`).

- Observed, right side: the default pose stores the same `rotquat` on both sides and mirrors only
  `trans.x`. Read as plain forward kinematics its fingers come out up to 6.5 cm asymmetric (the
  thumb on the back of the right hand); negating `trans.y` and `trans.z` of every right-side
  joint below the shoulder and thigh makes it exactly symmetric (0.000 cm over all 67 joints).
  `rightshoulder_bb_` and `rightupleg_bb_` carry the half-turned frame. Prism's reader applies
  that flip, so its skeleton stays plain FK.
- Observed (2026-12-30), two storage forms: poses saved from a figure (`<info tool="CLIP STUDIO
  SERIES 1.5.0">`, the local downloaded pose materials) store the right side's `trans` as it lies,
  `y` and `z` opposite the left's (right index base `-6.58 0.06 -1.50` against the left's
  `6.58 -0.06 1.50`), while `default_pose_ver2.pep` copies the left's `y` and `z`. Flipping the
  first kind turned every right hand half a turn about the forearm (the wrist then held about
  170° of twist). Prism's reader lets each file's own left/right twins decide
  (`pose::right_side_copied`) and flips only copied offsets. Figures saved by earlier builds hold
  the flipped offsets, so opened documents get the same test (`Figure::restore_right_side`):
  twins that agree in `y` and `z` in CLIP STUDIO's frames can only come from that misreading.
- Prism, carrying a pose onto its body (`figure3d::retarget`): the upper arm, thigh and shin are
  also turned about themselves until the bone they swing (forearm, shin, foot) folds the way the
  pose's does, so the fold lies on the elbow's and knee's hinge and the wrist keeps only its own
  small twist (measured on the two local poses: within 8° at every wrist, from up to 172°).
- Observed, fingers: segments 2 and 3 of every digit rotate about local Z only, curling about −Z
  (both hands, same quaternions); segment 1 adds a little local Y (the spread); segment 4 (the
  tip) never bends anything below it. The thumb's base carries most of its turn about its own
  axis. Bone lengths differ between files, so a hand setup changes rotations only.
- Observed, UI: an inverted triangle. Top left a flat hand, fingers together; top right a spread
  hand; bottom a closed hand picked from four buttons (fist, cat paw, a grip round a tube, a
  tight grip). The pointer's position blends the three. Five lock toggles above it (thumb first)
  keep a finger as it is. With the whole figure selected both hands follow.
- Prism: `layer.figure.setHand {weights:[flat,spread,closed], closed, side, locked}` and Properties
  › Hand Pose. Curl hinges come from each hand's rest geometry (bone × palm normal, the palm being
  the side the thumb's base is on), which yields CLIP STUDIO's −Z on its skeleton and the right
  axes on Prism's standing figure.
- Not verified: whether CLIP STUDIO blends linearly inside the triangle; Prism does.

### Hand pose materials (2026-11-15)

- Observed: CLIP STUDIO's own hand poses (`handsetup_*.pep`, "tool=Celsys PoseStudio", tags such
  as `hand_pose` or `左手`) hold no figure: the `<pose>` element's top nodes are one hand's finger
  chains (`lefthandmiddle1_bb_` with 2–4 nested, the thumb, index, ring, pinky), each `trans` in
  the hand's frame. CLIP STUDIO's manual: with the whole figure selected a hand-only pose goes on
  both hands, with one hand selected on that hand only, and a pose registered from either hand
  works on both.
- Verified (2026-11-15) on a free ASSETS collection, "Common Hand Poses [5.0 Version]"
  (content 2257326, 26 poses, downloaded through CLIP STUDIO for this check and kept local):
  every hand pose is a `pose` kind material (`MaterialKind` "pose", like whole figures), so
  Prism tells them apart by content: `brush.cspLibrary.list` reads each pose file (up to 256)
  and reports `hand: "left" | "right"`; all 26 list as left hands.
- Observed, CLIP STUDIO 5.0 layout: those poses list every joint as a top node, flat, each
  `trans` in the frame of the segment before it, and add palm bones `<side>hand<digit>0_bb_`
  (index, middle, ring, pinky; offsets from the hand) before the knuckles; there is no tip (`4`)
  joint. Prism rebuilds the chains by name (`hand → 0 → 1 → 2 → 3`), places the palm by the
  knuckles' rest positions (offsets added along the chain), and on a figure without palm bones
  folds each palm bone's turn into its knuckle (both frames lie along the hand at rest).
- Observed, whole-figure poses on a placed figure (scratch canvas, Ver.2 drawing figure moved and
  turned with its object launcher, 百合ポーズ１ dropped on it, three facings): the figure stays
  where it was and keeps its own facing; the pose file's `root_group_` turn (−100° about Y here)
  is not applied, only the joints below it. Prism's `layer.figure.applyPose` does the same: the
  figure's root joint stays, everything below is the pose's (bone lengths included).
- Compared with CLIP STUDIO on its own base left hand model: "Thumbs Up: Upright", "Finger Count:
  3" and "Point at something" give the same finger shapes in Prism (raised and folded fingers,
  thumb direction and bend); applied by id through `layer.figure.applyHandPose` in the app they
  land on the chosen hand.
- Prism: `prism_io::sut::pose::read_any` gives `Pose::Hand` (the chains under a made-up hand
  joint); `layer.figure.applyHandPose` carries each finger rotation from the pose's palm frame
  to the target hand's (mirrored for the other hand, re-aimed for Prism's figure whose fingers
  lie along −Y), keeping the target's bone lengths. A left and a right pose together go to their
  own hands, one pose to both. CLIP STUDIO's six installed hand poses, put on Prism's standing
  figure this way, match its fist, cat paw, tube, grip, flat and spread hands
  (`local_hand_poses_render`, ignored; reads them in place).
- Observed (2026-12-30, the maintainer's screenshot of "Thumbs Up: Upright" put on an empty canvas):
  CLIP STUDIO adds a hand by itself, not a figure: the left hand upright, its back to the viewer
  (the material's picture is taken from another side), ending in a stump of forearm. Its canvas
  shows the outline and the hand's own buttons, no controller discs and no floor shadow. Prism
  cuts the same from its own body (`figure3d::hand_model`, 7 cm of forearm, the cut capped).
- Observed in passing: `handsetup_pa00` ("パー") keeps the fingers almost parallel and
  `handsetup_pa01` ("平手") fans them, the reverse of what their names suggest.

## 3D character materials (2026-11-15)

Read-only look at CLIP STUDIO's installed 3D files and the local material database; nothing was
decoded beyond the container.

- Observed: the 3D object files (`Settings/PAINT/3D/*.cs3o`, `.c3dd`) are SQLite with one
  `object3d(catalog_id, catalog_data)` row; `catalog_data` starts with the length-prefixed text
  `CLIP_STUDIO_3D_DATA2`, a `catalog_object` tag and an id, then data at 8.0 bits per byte that no
  standard compression (zlib, raw deflate, LZMA) opens: encrypted. Installed 3D head materials
  keep only XML and a 20-byte stub on disk. No 3D character material is downloaded here.
- Decision: Prism does not read CLIP STUDIO's 3D models (that would mean breaking their
  protection). It reads open formats instead: VRM 0.x / 1.0 and glTF 2.0 characters
  (`crates/io/src/model/`), drawn with their textures and posed through their humanoid bones,
  which take Prism's (CLIP STUDIO's) joint names, so pose and hand-pose materials apply.
- Observed, for retargeting CLIP STUDIO poses onto characters (the two local poses): a pose
  head's local +X runs up the head (world-up 0.92–1.00) and its local −Z points out of the face
  (dot with the body's facing 0.92–1.00). Prism carries a pose onto a character bone by bone
  (each shared bone points where the pose's does, the character keeps its lengths, root place
  and facing), and turns the hips, chest, head and hands about themselves to match the thigh
  line, shoulder line, face direction and knuckle line.
- Not verified: how CLIP STUDIO itself retargets poses onto imported VRM characters; the head's
  pitch on a VRM character looks a little higher than the mannequin's in the same pose.

## Asking CLIP STUDIO to download one material (2026-12-29)

Requested by the maintainer; read-only analysis of the installed CLIP STUDIO 5.0.4 launcher and
CLIP STUDIO PAINT (macOS, arm64). No server request, login data or CLIP STUDIO file was read or
changed by Prism's side; the launcher does the download. Prism uses it on macOS
(`crates/io/src/sut/download_request.rs`, `crates/ui-egui/src/csp_download_ui.rs`), with the guide as
the fallback.

Evidence (read from the binaries):

- PAINT talks to the launcher by opening a small command file (extension `lipcommand`) with it.
  The launcher handles it where it handles `clipstudio:` links.
- The file is a binary dictionary. Integer: one length byte, then that many big-endian bytes.
  String: integer length, then bytes. Dictionary: attribute count and attributes (may be 0), entry
  count, then name and value. Value: a type byte (`06` string with an integer length, `49`
  dictionary with a 4-byte big-endian length), then the data.
- The outer dictionary has one entry, `lipcommand`, itself a dictionary with `commandtype` =
  `export` and `outputfilepath` = the command text.
- The command text is `CloudSyncDownload,<id>,<0|1>`. PAINT sends `1` in the branch read. The
  implementation reached from it does not use the last value.
- `<id>` is never the material's `MaterialUuid`: the two differ in all 1573 rows of the catalog
  checked. A request with the wrong one downloaded nothing and showed nothing; by the reading
  below it took the not-found path, which was not observed directly.
- `<id>` is looked up in the local catalog's `CatalogUuid` (the folder name, and `<key>` in
  `cloud.xml`). When found, the launcher queues it with the function its own material views use.
  When not found, it takes another path that builds a signed-in web request.

Observed (one command per material, launcher already running and signed in, `open -g`):

- Strawberry ribbon arrived about a second later (04:14:06); undownloaded materials 525 → 524.
- Two more sent back to back both arrived within 0.5 s of the second command; 524 → 522.
- No confirmation, no click, and the front app stayed in front. The command file was not deleted.

- One of each other kind that was still undownloaded, six commands together (51 MB): 3D object,
  room, character, skysphere, 3D primitive and pose all arrived, the last after 18.0 s.
- 20 image materials, one `open` per command: all arrived in 5.3 s. 20 more in a single `open`:
  all arrived in 6.2 s. Undownloaded 522 → 476 over the three runs; no other material changed and
  the front app stayed in front.
- Launcher closed: one command started the launcher and its material arrived after 6.2 s; its
  window came to the front afterwards. Twenty commands in a single `open` were not safe: only the
  first arrived and 19 were dropped without a message (watched for 50 s). Sent again to the
  running launcher, the 19 arrived in 3.0 s. One command first, then 19 once it had arrived, lost
  none (5.8 s, then 2.6 s). So a sender must wait for the first arrival, and resend what is missing.

- Launcher running but signed out (its side bar showed the sign-in entry): one image material
  arrived in 0.4 s, with no sign-in prompt or message. These bundled materials need no account.

Unknown: Windows; offline; closed and signed out at the same time; more than 20 at once; kinds
with nothing left to download here (brushes among them); other launcher versions (this is not a
documented interface). An id missing from the catalog was not tried, and must not be sent. `clipstudio://…/materialdownload/` takes
pairs of values and looks meant for ASSETS content (inference); it was not run.

### Windows check (2026-12-29)

Windows 11 Pro 26200, CLIP STUDIO 5.0.4, signed out. The full table is in
`docs/superpowers/specs/2026-12-29-csp-material-download-design.md`.

- Observed: bundled materials need no download on Windows. The user folder holds only their catalog files
  (no `data/`, no `cloud_husk.dat`); the content is installed under
  `C:\ProgramData\CELSYS\CLIPStudio\Common\Material\Install`, same folder names, for all 394 bundled rows
  (331 image, 36 frame template, 27 3D). CLIP STUDIO shows no cloud button on the one opened (`レースリボン`).
  Prism now looks there for `.:Install:` / `.:Install2:` references missing from the user folder; before, it
  listed the 331 images as needing a download.
- Observed: all 619 image materials of the library, the 331 installed ones included, decode.
- Observed: Manage materials opens on `Download`, where searching a bundled name finds nothing;
  `All materials` must be selected first.
- Observed: `CatalogUuid` equals the folder name and differs from `MaterialUuid` in all 394 bundled rows.
- Observed: the `clipstudio:` link opens Manage materials with the launcher closed and with it on Home.
- Observed: an unregistered link type still reports success (Windows shows its app picker), so Prism
  cannot tell that CLIP STUDIO is missing.
- Observed: `.lipcommand` has no file association. One command passed as `CLIPStudio.exe <file>` to the
  running launcher exited with -1 and nothing arrived within 20 s. The launcher contains the command's
  strings; how Windows PAINT hands it over is unknown.
- Observed: with a file growing over 10 s in a copied library, Prism kept waiting until it was complete, then
  marked it ready and moved to the next name.
- Unknown: how a real cloud download writes its files on Windows; none was available.
