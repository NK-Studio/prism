# Bit depth: 32-bit behaviour

What Image › Mode › 8 / 16 / 32 Bits/Channel does in Prism, from screenshots of Photoshop 2026
(Korean UI) and Photoshop's documented 32-bit model. No binary analysis was used.

## Observed in Photoshop

- **32-bit Color Picker** ("Color Picker (Foreground Color, 32-bit)"): a strip of preview stops
  -3 … +3 with the new and current colour in the middle, "Preview Stop Size", "Relative to
  Document", 32-bit R G B values, an Intensity slider in stops, a colour field with hue strip,
  and H S B / R G B fields.
- **Lowering a 32-bit document** opens **HDR Toning**: Preset, Method (Local Adaptation), Edge
  Glow (radius 23 px, strength 0.52, Smooth Edges), Tone and Detail (gamma 1.00, exposure 0.00,
  detail +30 %), Advanced (shadow 0, highlight 0, vibrance 0, saturation +20 %), Toning Curve and
  Histogram.
- A document with several layers is first asked whether to merge them; "Don't Merge" keeps the
  layers and skips HDR Toning.

## What Prism does

- **Pixels are linear light** in a 32-bit RGB or Grayscale document (linear profile). Converting
  to 32 bits linearises pixels and layer colours; the look on screen does not change.
- **Tool and parameter colours stay screen colours** (sRGB-encoded, values above 1 allowed). A
  linear document decodes them on the way in (`depth_cmds`), and everything that shows a stored
  colour encodes it on the way out: eyedropper, pickers, swatches, thumbnails, previews, layer
  style and shape panels. Masks and channels hold coverage and are never converted.
- **Exports**: EXR, HDR and TIFF keep linear values. Other formats (PNG, JPEG, TGA, BMP, …) write
  sRGB-encoded pixels, with a warning. `.prism` preview images are sRGB-encoded too.
- **Down-conversion** methods: Exposure and Gamma, Highlight Compression, Equalize Histogram,
  Local Adaptation. Only Exposure and Gamma can keep layers.
- **Gradients are not dithered** in float documents: there is no banding to hide, and one 8-bit
  step of noise in linear light is visible grain in the shadows.

## Estimates and limits

- The picker's colour field shows the base colour at intensity 0 (final = base × 2^stops). That
  Photoshop draws its field this way is inferred from the screenshot, not measured.
- Local Adaptation is Prism's own implementation of the documented controls; it is not measured
  against Photoshop's output.
- Swatch pickers and colour pickers opened by commands are still the 8-bit picker.
- Gradient fill layers created at 8 or 16 bits keep their dither flag after conversion to 32.
- Pattern pixels and unmodelled colours of library layer styles are not yet linearised.
- The desktop control channel does not allow `image.mode.*` (existing policy), so agents drive
  these dialogs with `ui.dialog.open` and `ui.click`.

## Checked outside Prism (2026-12-26)

**Photoshop 27.4.** A 32-bit PSD written by Prism opens as RGB/32 with the linear profile, layer
names, blend modes and opacity (PSD stores it in 8 bits, so 50 % reads as 50.2 %). Photoshop's own
flattened composite equals Prism's to four decimals, values up to 25.31 included. Solid colour,
gradient and shape fills, type, Color Overlay and Stroke give the same pixels after Photoshop
draws them again from their settings. Colour numbers in a 32-bit PSD's layer settings are linear
× 255: that is what Photoshop writes and renders for a 32-bit fill made in it, so Prism stores them
as they are.

**Unity 7000.0 beta, URP, Linear colour space.** `.exr` and the 32-bit `.psd` import as RGBAHalf
with the same linear values (peak 25.31). Every 8- or 16-bit PNG peaks at 1.0. With a Bloom volume
(threshold 1) the halo 20 px under the 4/2/1 patch is 0.00 / 0.99 / 0.99 at intensity 0 / 1 / 3
for the EXR and 0.00 / 0.01 / 0.04 for the 8-bit PNG.
