# Magic Wand behaviour

How Photoshop 2026 (macOS) selects with the Magic Wand, as observed on 2026-12-25, and where
Prism's `prism_algo::selection::wand_select` follows it. Behaviour only: no binary, code or asset
was analysed.

## Method

Small RGB and RGBA images generated for the purpose were opened in Photoshop through
ExtendScript, clicked with the `set selection` event at chosen points, tolerances and checkbox
states, and the resulting selection was saved out as a mask and compared pixel by pixel.
The larger Sample Sizes were measured with real mouse clicks, because the event ignores that
option.

## Observed

- **Distance.** With ΔR, ΔG, ΔB from the sampled colour,
  `d = max(0, ΔR, ΔG, ΔB) − min(0, ΔR, ΔG, ΔB)`, and a pixel is selected when `d ≤ tolerance`.
  So +16 red with −16 green is 32 away, while +32 on all three is also 32. No mismatch on 808
  probes.
- **Alpha.** Partial alpha is ignored. A fully transparent pixel matches only a transparent
  click, whatever RGB it stores; a transparent click selects all transparent pixels.
- **Contiguous** is 4-connected: a diagonal neighbour alone is not reached.
- **Anti-alias.** Selected pixels stay at 255. Every unselected pixel among the **eight**
  neighbours of a selected one gets partial coverage `round(255 · (1 − e/N))`, or 0 when `e ≥ N`:
  - `e = ceil((d − tolerance) / 2)`, and 0 for a matching pixel that Contiguous did not reach
    (a diagonal), which therefore comes out whole;
  - `N = min(2 · m + 1, 128)`, where `m` is the mean of `e` over those neighbours, **rounded half
    down** (4.5 → 4, 4.75 → 5);
  - in the mean, `e` is at most 127, and a transparent neighbour counts as 127 while staying at 0;
  - nothing two pixels away changes, and a transparent click keeps a hard edge.
- **Sample Size** offers Point Sample and 3, 5, 11, 31, 51 and 101 squares. The menu calls them
  averages, but the wand does **not** average. Over the opaque pixels of the square it keeps the
  lowest and highest of six quantities: R, G, B, R−G, R−B and G−B. A pixel's distance is the
  most it falls outside any of those ranges, which for one sampled colour is the formula above.
  - So at tolerance 0 a square holding greys 100 and 200 selects every grey in between, and a
    grey square does not reach a tinted colour that lies within each channel's range.
  - Partly transparent pixels count with their colour; fully transparent ones are left out.
  - Clicking a clear pixel with painted ones in the square selects from their range, the clear
    pixel excluded, also with Contiguous on.
  - Anti-alias measures its neighbours' distance from the same ranges.
  - Measured with real clicks at 3 x 3 (tolerance 0 and 10) and 5 x 5 (tolerance 0); Prism
    matches those selections to the pixel.
- A scripted `set selection` click always samples one pixel, whatever Sample Size is set to.

## Where Prism differs from the measurements

Checked against 72 saved selections: 55 match to the level.

- For a neighbour 129 or more levels away, Photoshop's `e` is sometimes one less than
  `ceil((d − tolerance) / 2)`, depending on how the difference is split between channels. The
  coverage differs by 1 to 3 levels.
- Around a U-shaped selection Photoshop's ramp was `N` = 25 where Prism computes 23 (coverage up
  to 18 levels apart). How Photoshop counts a pixel that touches several selected ones is unknown.

## Assumed (not yet measured)

- 11 x 11 and larger follow the same rule as 3 x 3 and 5 x 5.
- A square holding only transparency counts as a transparent click.
- Where a clear click's painted pixels do not touch it, Contiguous starts from all of the
  square's matching pixels.
- The mode button lights while Shift or Alt is held.
- The Tolerance label scrubs when dragged.

## Known differences left in Prism

- Paint Bucket and Magic Eraser still use the older per-channel match.
- The Eyedropper does not share the Sample Size setting.
- Tolerance, Anti-alias and Contiguous are one setting across those tools; Photoshop keeps them
  per tool.
