# Refusal and warning alerts

Photoshop answers an edit the target layer can't take with a small alert that names what was tried
and what stands in the way. Prism does the same. This file records what Photoshop does, what Prism
shows, and where the two differ on purpose.

## Method

Photoshop 2026 (Windows, English) was driven on throwaway documents on 2026-12-12: commands through
ExtendScript (16 kinds of target layer × 22 commands, plus special cases) and, for what only the
user interface does, the Delete key, a press with each tool and arrow-key nudges. Only the alerts'
text and buttons were read. This is observation of behaviour; no code was looked at.

"Greyed" below means the command is unavailable: the menu item is dimmed and its key does nothing.

## Wording

"Could not {action} because {reason}."

| Reason | When |
|---|---|
| the target layer is hidden | the layer, or a group around it, is hidden |
| the layer is locked | pixels or everything locked |
| no layers are selected / more than one layer is selected | painting and reading tools need exactly one |
| the pixels in a group cannot be edited without merging the group | painting, Clear or Cut on a group |
| the target is a group | Magic Wand, Color Replacement |
| the pixels in a type layer cannot be edited without first rasterizing the layer | Clear on type |
| the content of the layer is not directly editable | Clear on a shape or fill layer |
| the smart object is not directly editable | Clear on a smart object |
| the pixels in a fill layer / type layer cannot be modified without first rasterizing the layer | Layer via Cut on a shape / Layer via Copy with a selection on type |
| the selected area is empty | Copy, Cut, Layer via Copy/Cut of nothing; a filter on an empty layer; an adjustment with a selection over nothing |
| the active layer is empty | an adjustment on an empty layer |
| the initial bounding rectangle is empty | Free Transform on an empty layer |

| Action | What |
|---|---|
| use the {tool} | a press with a tool: "the brush tool", "the pencil", "the eraser", "the magic eraser", "the background eraser", "the paint bucket", "the clone stamp tool", "the pattern stamp", "the spot healing brush", "the history brush", "the Mixer Brush tool", "the Color Replacement tool", "the red eye removal tool", "the blur / sharpen / smudge / dodge / burn / sponge tool", "the magic wand", "the Quick Selection" |
| use the ellipse tool, the rectangle tool, the type tool | Clear on that kind of layer: the tool that edits it |
| clear | Clear on a fill layer or a group |
| nudge the data | an arrow key on a position-locked layer |
| complete the command / complete the {name} command | menu commands; filters and Equalize by name |

## Other alerts

- **Painting on a shape, type, smart object or fill layer** offers to rasterize it
  (`rasterize_prompt.rs`; the questions follow Photoshop's).
- **Clone Stamp and Healing Brush without a source** say to Alt-click one first. This is checked
  before the layer is.
- **Dragging the Background with the Move tool** explains what a Background can't do and offers
  *Convert to Normal Layer*.
- **"Warning: No pixels are selected."** (with *Don't show again*) after a selection command that
  leaves nothing selected: Inverse of everything, a feather that vanishes, intersecting or
  subtracting to nothing, a marquee wholly outside the canvas.
- **"Warning: No pixels are more than 50% selected. The selection edges will not be visible."** when
  the result is fainter than the marching ants show.

## What Clear, Cut and Copy act on

Clear acts on what is targeted. Measured with a selection on a white document:

| Target | Clear |
|---|---|
| layer pixels | transparent (the Background: the background colour) |
| an adjustment layer | its layer mask, which it targets by itself |
| the layer mask of any layer or group | filled with the background colour's grey: black hides, white reveals |
| an alpha channel, the Quick Mask, a single colour channel | filled with the background colour's value |
| the mask of a hidden, pixel-locked or fully locked layer | greyed (a position lock doesn't matter) |

With no selection the command is greyed, and the Delete key deletes the targeted layer mask, or the
layer when its content is targeted.

Cut follows the same targets: the selected part goes to the clipboard as a grey image (a single
colour channel too), opaque where the selection is, and its place is filled as Clear fills it. It is
greyed where Clear is, and the selection is dropped afterwards. Copy takes the same grey image, also
from the mask of a hidden or locked layer, and keeps the selection. With no selection Copy takes the
whole layer, whatever is targeted.

Copy Merged takes the composite, or that channel of it as a grey image when a single colour channel
is targeted; a targeted mask makes no difference. It is greyed without a selection, on an alpha
channel and in Quick Mask mode.

Edit › Fill and the fill keys also fill the mask of an adjustment layer, and a targeted mask of any
layer or group, with the grey of the contents at the mode and opacity given. They are greyed on a
hidden layer and on one without a mask, and refused when the layer is fully locked ("Could not
complete the command because the layer is locked"); unlike Clear, they take the mask of a layer whose
pixels alone are locked.

The paint tools (brush, pencil, eraser, paint bucket, gradient, and the retouching brushes) on an
adjustment layer paint its mask, which it targets by itself. The live gradient paints that mask
classically instead of adding a gradient fill layer, and Free Transform still moves the whole layer.
A hidden adjustment layer refuses them ("Could not use the brush tool because the target layer is
hidden"); asking for its pixels (`"target": "pixels"`) still says its content is not directly
editable.

On any layer, the paint tools refuse its mask when the layer is hidden or fully locked, directly or
through a group ("Could not use the brush tool because the layer is locked"). Locked pixels alone
leave the mask paintable.

## In Prism

- `crates/engine/src/refusal.rs` decides and words refusals. They run before a command's own
  precondition, so every caller gets the same sentence as the command's error.
- `crates/ui-egui/src/alert_ui.rs` shows them, raises the selection warnings, and checks for empty
  layers before a filter or adjustment dialog opens. The text also stays in the status bar.
- `engine.execute` never opens an alert: agents and scripts get the error. `ui.menu.invoke` and
  synthetic pointer or key input behave like the user's own (`docs/control-protocol.md`).
- Preferences › General › *Reset All Warning Dialogs* brings back an alert silenced with *Don't show
  again* (stored as `dialogs["alert.noPixelsSelected"]`).
- Korean puts the reason first: the action and the reason are catalogued separately under the
  `refusal` context of `ko.tsv`. A message with an uncatalogued part is shown whole in English.

## Differences kept on purpose

- Where Photoshop greys a command and its key does nothing, Prism's key explains why when the layer
  is what stands in the way: Clear, or Fill on a mask, on a hidden or locked layer, Cut and Layer via Cut on a layer
  without pixels, Delete Layer on a locked one. Other unavailable commands only use the status bar.
- Clear on a smart object says "Could not clear"; Photoshop says "Could not fill".
- An adjustment layer without a mask gets one when it is cleared, filled or painted: Photoshop makes adjustment layers
  with a mask, Prism only when something is selected.
- Delete with no selection deletes an adjustment layer unless its mask thumbnail is the target;
  Photoshop targets that mask by itself, so its first press deletes the mask.
- Content-Aware Fill on a mask is an error; Photoshop runs it on the mask. Preserve Transparency makes
  no difference on a mask, where Photoshop can't be given it.
- Edit › Clear and Cut with no selection take the whole target.
- A cut or copied mask pasted as a layer keeps its values. Photoshop converts them from its Gray
  working space: with the default settings 128 pasted as 150.
- Copy with no selection takes the layer's pixels. Photoshop copies the layer itself, so there it
  also works on an adjustment layer.
- The Move tool and arrow keys refuse a hidden layer (#571); Photoshop nudges it.
- Layer via Copy with a selection works on type and on locked layers; Photoshop refuses both.
- The engine runs a filter or adjustment on an empty layer as a no-op, so actions and scripts don't
  stop on one; only the menus and shortcuts alert.

## Not measured

- The names Photoshop gives the gradient, patch, Content-Aware Move, healing brush, polygon and line
  tools in these sentences follow the pattern of the others.
- Clear on a shape without a live kind (drawn with the Pen) says "Could not clear".
- Which of two reasons wins when a layer is both hidden and locked (Prism: hidden).
- Alerts in documents with channels or Quick Mask targeted.
