# 3D Figure Body Mesh Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Draw the default 3D figure as a smooth human body mesh (CC0 base mesh, rigged to Prism's joints) instead of capsules and ellipsoids.

**Architecture:** A Blender script turns the CC0 base mesh into a compact binary bound to the joints of `prism_doc::figure::standing_figure`. `prism_algo::figure3d::body` embeds and parses it once into a `mesh::Model`; `render`, `bounds` and `frame` use it for every figure without a character model, through the existing skin + raster path. A broken asset falls back to the capsule mannequin.

**Tech Stack:** Rust (`prism-algo`), Blender 5.1 Python (asset build only, outside the Cargo build).

**Spec:** `docs/superpowers/specs/2026-12-29-figure-body-mesh-design.md`

## Global Constraints

- Rust only; no `unsafe`; non-test code never panics (`get()`, `checked_*`, `Result`).
- No CLIP STUDIO model, shader or asset. The mesh is Blender Studio "Human Base Meshes" v1.4.1 (CC0).
- The license file sits next to the asset and `ATTRIBUTION.md` gets a row in the same change.
- Document format unchanged: `Figure::model == None` still means "the default figure".
- Joint tree, joint names (67, CLIP STUDIO naming), poses and handles unchanged.
- Out of scope: female body, body-shape sliders, textures, face expressions.

## Review Focus

- Truncated or corrupt `body.bin` → `body::parse` returns `Err`, the renderer draws capsules. (Task 2 test)
- A figure whose bone lengths differ from the standing figure (imported `.pep`) → mesh follows the joints, stays finite. (Task 3 test)
- A figure missing some joints (hand-edited scene) → those vertices stay at rest, no panic. (Task 3 test)
- 16-bit and 32-bit float documents render the body, not only 8-bit. (Task 3 test)
- Draft render time of one figure on a 4000 × 4000 canvas stays interactive; record before/after. (Task 5)

---

### Task 1: Build the body asset in Blender

**Files:**
- Create: `tools/figure-body/build_body.py` (Blender script: import, fit, rig, export)
- Create: `tools/figure-body/README.md` (how to rebuild; source URL and sha256 of the bundle)
- Create: `crates/algo/assets/figure/body.bin`
- Create: `crates/algo/assets/figure/LICENSE-human-base-meshes.txt` (CC0 notice from the bundle)
- Modify: `ATTRIBUTION.md` (row for `body.bin`)

**Interfaces:**
- Produces `body.bin`, little-endian:
  - `b"PRBD"`, `u32` version = 1, `u32` joint count J, `u32` vertex count V, `u32` triangle count T
  - J names: `u8` length + UTF-8 bytes (Prism joint names, e.g. `leftforearm_bb_`)
  - V × `[f32; 3]` positions (centimetres, Y up, facing +Z, left on +X, rest = standing figure)
  - V × 4 × (`u8` joint index, `u8` weight; weights of a vertex sum to 255)
  - T × `[u32; 3]` triangle indices (counter-clockwise seen from outside)

- [ ] **Step 1:** Download `https://download.blender.org/demo/asset-bundles/human-base-meshes/human-base-meshes-bundle-v1.4.1.zip` (50.6 MB, `Prism-dev` User-Agent) into its own empty scratch directory; record its sha256; unzip; list the objects of the `.blend` with `blender -b --disable-autoexec`.
- [ ] **Step 2:** Write `build_body.py`: load the realistic male body, decimate to 18–24 k triangles, scale so the soles are at y = 0 and the crown at y ≈ 163; fit a temporary armature to the mesh's own pose; pose it onto the standing figure's joint positions (arms down); apply; bind to an armature with the standing figure's joints (auto weights, max 4 influences, normalized, smoothed); export `body.bin`.
- [ ] **Step 3:** Render front / side / three-quarter views in Blender, plus a bent-elbow and bent-knee pose; look at the PNGs; fix joint placement and weights until limbs bend without collapsing.
- [ ] **Step 4:** Copy the license, add the `ATTRIBUTION.md` row, write the README.

### Task 2: Embed and parse the body (`figure3d::body`)

**Files:**
- Create: `crates/algo/src/figure3d/body.rs`, `crates/algo/src/figure3d/body_tests.rs`
- Modify: `crates/algo/src/figure3d/mod.rs` (`pub mod body;`), `crates/algo/src/figure3d/mesh.rs` (`Model::matte`)

**Interfaces:**
- `pub fn parse(bytes: &[u8]) -> Result<Model, String>`: reads the format above; normals are area-weighted vertex normals computed from the triangles; `rest` = `standing_figure().root`; one default material; `matte = true`; ends with `Model::validate`.
- `pub fn builtin() -> Option<Arc<Model>>`: `parse(include_bytes!(..))` once (`OnceLock`), `None` when it fails.
- `Model` gains `pub matte: bool` (default `false`): drawn in the scene's `FigureLook::color` with the mannequin's lighting.

- [ ] **Step 1: failing tests** in `body_tests.rs`:
  - `the_builtin_body_is_a_valid_model`: `builtin()` is `Some`; 5 000 < vertices < 40 000; every joint name is a joint of `standing_figure()`; `matte`; bounds within x ±60, y −2..170, z ±30.
  - `the_body_stands_on_the_standing_figure`: for `leftforearm_bb_`, `rightleg_bb_`, `head_bb_`, at least one vertex lies within 9 cm of the joint and the vertices weighted mostly to `head_bb_` are all above y = 135.
  - `a_damaged_body_is_an_error_not_a_panic`: `parse` of every prefix length in `0, 1, 7, 20, 21, len/2, len-1` and of the file with each count field set to `u32::MAX` returns `Err`.
- [ ] **Step 2:** run `cargo test -p prism-algo figure3d::body`; expect compile failure.
- [ ] **Step 3:** implement `parse` and `builtin`.
- [ ] **Step 4:** run again; expect pass.

### Task 3: Draw the body for figures without a model

**Files:**
- Modify: `crates/algo/src/figure3d/mod.rs`, `crates/algo/src/figure3d/raster.rs`
- Test: `crates/algo/src/figure3d/tests.rs`

**Interfaces:**
- Consumes `body::builtin()`.
- `fn with_body(models: &Models, n: usize) -> Vec<Option<Arc<Model>>>` (private, `mod.rs`): for each of the scene's `n` figures, its model, else the built-in body, else `None`. `render`, `bounds`, `all_joints`/`frame` call it first, so `solids` only builds capsules when the body is unavailable.
- `Meshes::shade`: a `matte` model is coloured `scene.look.color` and lit `0.30 + 0.62·diffuse + 0.12·toward-viewer` (the capsule figure's formula); other models keep the toon light.

- [ ] **Step 1: failing tests:**
  - `the_default_figure_is_drawn_as_the_body_mesh`: render `standing_figure()` at 8-bit, 16-bit and 32-bit float RGB; the surface is non-empty; the pixel between the legs at knee height (document point of world `[0, 45, 0]`) is transparent (capsule thighs of 8 cm at ±9 cm also leave it clear, so additionally assert the pixel at world `[0, 150, 0]` projected is opaque and at `[11.5, 150, 0]` transparent: a human head is narrower than the 0.40 × 21 cm … use the measured body width from Task 1 here).
  - `a_figure_with_other_bone_lengths_still_renders`: scale every joint offset by 1.3; render succeeds and bounds are 1.2–1.4× taller.
  - `a_figure_missing_joints_still_renders`: remove both hands' children; render succeeds.
- [ ] **Step 2:** run `cargo test -p prism-algo figure3d`; expect the first test to fail.
- [ ] **Step 3:** implement `with_body` and the matte shading.
- [ ] **Step 4:** run again; fix existing tests whose expectations named capsules (e.g. `mannequin` solids count stays valid; render-size expectations may shift by a few pixels).

### Task 4: Look: matte grey like a drawing figure

**Files:**
- Modify: `crates/algo/src/figure3d/raster.rs` (lighting constants only), possibly `crates/doc/src/figure.rs` (`FigureLook::default` colour)

- [ ] **Step 1:** render with `cargo run -p prism-ui-egui --example snapshot` or a small `prism-algo` example writing PNGs: front, three-quarter, a seated pose from the tests.
- [ ] **Step 2:** look at the PNGs; adjust light direction/ambient and outline so muscles read softly without harsh terminator lines; no outline noise inside the body.

### Task 5: Verify and record

- [ ] `cargo test -p prism-algo -p prism-engine -p prism-ui-egui` (figure tests), `cargo clippy -p prism-algo --all-targets -- -D warnings`, `cargo xtask layers`.
- [ ] `cargo test -p prism-engine --test panic_hunt -- --ignored` (figure commands render through the new path).
- [ ] Time a draft and a final render of one figure on a 4000 × 4000 canvas before and after (release); record in `log/devlog.md` with what landed and what is open (female body, body-shape sliders).
- [ ] Real app check: build and run through RustRover, new 3D figure layer, `ui.screenshot`.
