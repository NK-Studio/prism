# Control protocol

## Pen input diagnostics

`ui.penTrace {"enabled":true,"clear":true}` enables a bounded, in-memory pen trace
(4096 samples maximum). It is off by default. `ui.penTrace {}` reads it and
`ui.penTrace {"enabled":false}` stops recording. Each event records its source
(`windowsInk` or `eguiTouch`), device/contact identity, document coordinates,
pressure validity, pressure, pose, phase and millisecond time. Inspect
`pressureValid` before interpreting a constant pressure as a device reading.
`pressureSupported:false` explicitly identifies an unsupported-pressure device
using constant mouse pressure; `null` means capability is still unknown.
Diagnostics record the selected canvas; they are not a system-wide input logger.

`ui.frameTrace {"enabled":true,"clear":true}` enables a bounded per-frame log (4096 frames,
about a minute at 60 fps), off by default. `ui.frameTrace {}` reads it and `{"enabled":false}`
stops it. Each frame records `startMs` (ms since launch), `uiMs` (CPU time building the UI),
`samples` and `pushMs` (pen or pointer samples handed to the live stroke and the time in
`LiveStroke::push`), `refresh`, `refreshPx` and `refreshMs` (canvas refreshes: kind of the last
one, pixels and composite + upload time) and `command` / `commandMs` (commands run through the
app, such as the stroke's commit). Gaps between `startMs` show frame pacing; pair it with
`ui.penTrace` and the synthetic pen (`pen_inject`) to measure a stroke.

`ui.pointer` accepts optional per-event `time` in milliseconds and `kind:"cancel"`.
Cancel drops the uncommitted painting preview without adding history. Existing
requests without time keep their previous format. Batches are bounded to 4096
events and validated before dispatch; pressure must be finite and within 0..1.
Recorded tip-contact events can be replayed through `ui.pointer` on the same
document with matching tool/brush settings. Filter barrel-button gestures out
of a painting replay; they belong to the separate secondary-button UI path.

## Connection and authentication

The desktop app listens on `127.0.0.1:<port>` (loopback only). Start it with a token file so the credential is not exposed in the process command line:

```sh
prism --control 7878 --control-token-file /private/path/prism-control.token \
  --automation-read-root /work/project --automation-write-root /work/project
```

If the file does not exist, Prism creates it with a fresh 256-bit token. On Unix the new file is mode `0600`; on Windows, protect it with an appropriate user-only ACL. An existing file is reused. If neither a token nor token file is configured, Prism generates a token for that launch and writes it to standard error. `PRISM_CONTROL_TOKEN` and `PRISM_CONTROL_TOKEN_FILE` are the environment-variable equivalents.

The first request on every TCP connection must authenticate. No other method is dispatched before this succeeds:

```json
{"id": "auth", "method": "auth", "params": {"token": "<64 hexadecimal characters>"}}
```

After the successful authentication reply, each request is one JSON line:

```json
{"id": 1, "method": "ui.inspect", "params": {}}
```

Each reply is one JSON line with the same `id`:

```json
{"id": 1, "ok": true, "result": { ... }}
{"id": 2, "ok": false, "error": "unknown tool `foo`"}
```

The desktop server waits up to 60 seconds for a reply. A request still queued at that deadline is rejected before dispatch; a timeout does not cancel work that has already started.

The transport is `apps/prism/src/control_server.rs`, and the handlers are in `crates/ui-egui/src/control.rs`. The MCP server (`prism-cli mcp --bridge 127.0.0.1:<port>`, crate `prism-automation`) wraps this same protocol. See [MCP bridge](#mcp-bridge) below.

## Methods

`ui.inspect.shapeCorners` reports the selected live rectangle's `layer`, `rect`, corner
`radii` and four `handles` in document coordinates (top-left, top-right, bottom-right,
bottom-left), or `null` when unavailable. With Rectangle, Path Selection or Direct Selection,
drive a handle using `ui.pointer`: `down` at its position, then `move` and `up`. The default
drag changes all radii; `alt: true` at `down` changes only that corner. The `drag` field reports
the captured gesture. Preview leaves the document/history untouched; release applies one
`shape.edit`, Enter commits, and Escape or focus loss cancels. Held gestures are never restored
from saved UI state. Numeric corner controls remain available in Properties.

- `engine.execute {command, params}`: run any engine or UI command by id. Engine commands run directly with their default params and never open a dialog. Use `ui.menu.invoke` for menu-click behaviour, which opens a command's dialog when no params are given. `params` must be a JSON object (omit it or pass `null` for none); an array, string, number or boolean is an error naming the command, in every transport (control channel, `serve`, MCP and the CLI)
- `engine.commands`: list commands with enablement
- `ui.inspect`: full UI state (tool, panels, views, dialogs, windows, window size). `update` is the software update state: `status.state` (`idle`, `checking`, `upToDate`, `available`, `downloading`, `ready`, `failed`, with `offer`, `received`/`total` or `message`), `manual` and `installOnExit`. `help.checkForUpdates` starts a check and opens its dialog; `ui.dialog.confirm` on that dialog downloads (`available`) or quits to install (`ready`). The menu tree is not included; use `ui.menu.list`. `brushPicker` is `null` while closed and `{pos: [x, y], list: {collapsed, filter, view, renaming}}` while the Brush Preset picker is open (coordinates in screen points). `view` holds the View/Window/Type preferences: `screen_mode`, `extras`, `show` and `snap_to` flags, `flip_horizontal`, `arrange` (Window › Arrange layout), pixel aspect, font preview size, language options. `perf.timings.gpuInfo` holds the graphics adapter, backend, driver, the backend chosen at launch and why, the canvas renderer (`gpu`/`cpu`) and, after a device loss, `lost` (`help.systemInfo` returns the same as `info`)
- `ui.set {tool?, panels?, dockTabs?, dock?, dockWidth?, colorPanel?, toolSliders?, tools?, maskTarget?, vectorMaskTarget?, selectionMode?, zoom?, center?, rotation?, fit?, theme?, brushSize?, brushSection?, brushTab?, brushesView?, brushPicker?, brushPickerView?, gradientBlendMode?, gradientClassic?, typeFontFilter?, arrow?}`: change UI state; any other field is an error, checked before anything changes (`theme` is `pro`, `proMedium`, `studio`, or `studioLight`; `selectionMode` is the selection tools' options-bar mode, 0 New, 1 Add, 2 Subtract, 3 Intersect; `brushSection` indexes the Brush Settings sections, `brushTab` 0 = Brush Settings, 1 = Brushes (it selects that tab in whichever panel group holds it, without showing or hiding anything; Window › Brush Settings / Brushes show them); `brushesView` and `brushPickerView` are `list` or `grid` for the Brushes panel and the Brush Preset picker; `brushPicker` is `[x, y]` in screen points to open the Brush Preset picker there (as a right-click with a painting tool does) or `null` to close it, and picking a preset in it is `tools.setBrush {"preset": name}`; `dock` is `{order: ["layers", …], heights: {"properties": 180}, collapsed: ["color"]}`, the right-dock groups top to bottom, their heights in points and the groups collapsed to their tab strip; `dockWidth` sets the right dock width in points, clamped to 250..520; `colorPanel` is `{background, mode}`, whether the Color panel edits the background colour and its presentation (`hueCube` by default, `brightnessCube`, `colorWheel`, or `hsbSliders`); `toolSliders` is `{dock, column, row, floating}`, where Window › Tool Sliders sits (`floating`, `left`, `right`, `panels` (right beside the panel groups, between them and the icon rail), `top` or `bottom`), the width of a left/right column, the height of a top/bottom row and the floating window's `[width, height]` in points and `pos`, its `[x, y]` top-left corner (dragging its tab strip near a canvas edge snaps it there and docks it on release) (taller than wide lays the Size and Opacity sliders out vertically); `tools` is `{dock, pos}`, where Window › Tools (the toolbar) sits: `left` (default), `right` (between the canvas and the panel dock) or `panels` (right beside the panel groups, between them and the icon rail; at the canvas' right while ⇧Tab hides the dock) (vertical docks only; there is no top or bottom dock) or `floating` with its window's top-left corner `pos` as `[x, y]` in points; omitted members keep their defaults)
  - `typeTransform` is `null` outside a temporary Ctrl/Cmd Type-tool drag. During a drag it reports its source document/revision, original affine, oriented `frame` (layer, local bounds, document-space corners and pivot), and captured `gesture`. Drive it with `ui.pointer` and `command: true` at `down`; `move`/`up` may release the modifier. The document/history remain unchanged during preview, and `up` applies one `type.edit` within `textEdit`'s session. Pressing Escape during the drag cancels only the preview. This pointer state is never restored from saved UI state.
- `ui.set {actions: {selected?, selected_step?, expanded?, collapsed_sets?}}` controls the Actions panel's selected indices and expanded rows/sets. Definition edits, playback, pauses and native action forms use the commands described in [Actions](actions.md).
- `ui.menu.invoke {id, params?, wait?}` / `ui.menu.list`: activate a menu item by id; list the menu tree. A menu item that starts a background job (a filter without a dialog, such as Blur More) replies with the job's result once it has been applied; with `"wait": false` the reply is `{job, pending: true}` at once
- `ui.dock {drop?, toggle?, show?, close?, iconic?}`: Photoshop-style panel docking (see `docs/ui-design.md` › Panel docking). With no fields it replies with the layout (`dock`, `dockTabs`) and last frame's `rects` (`groups`: `{group, rect}`, `strips`: `{group, tabs: [{panel, rect}]}`, `icons`: `{group, panel, rect}`; rects are `[x, y, w, h]` in screen points), which every call also returns. `drop: {payload, target}` moves things: `payload` is `{"tab": {"group", "panel"}}`, `{"group": "layers"}`, `{"float": id}` or `{"panel": "toolSliders"}`; `target` is `{"tabs": {"group", "index"}}` (join a group's tab strip, or reorder within it), `{"stack": {"anchor", "after"}}` (a group of its own above/below `anchor`), `{"column": {"side": "left"|"right"|"bottom", "index"}}` (a new dock column, 0 = outermost) or `{"float": {"pos": [x, y]}}`. Groups are `color`, `properties`, `character`, `navigator`, `history`, `brush`, `layers` or `g<n>` for groups made in the dock; panels are `layers`, `channels`, `paths`, `color`, `swatches`, `gradients`, `patterns`, `properties`, `adjustments`, `character`, `paragraph`, `navigator`, `histogram`, `info`, `history`, `actions`, `layerComps`, `brushSettings`, `brushes`, `toolSliders`. `toggle: <panel>` (with optional `show`) is Window › <panel>; `close: <panel>` closes one tab; `iconic: {main: true | column: id | float: id, on}` collapses a column or floating window to icons (an icon list's `iconWidth`, `mainIconWidth` for the main column, is its width in points; omitted = icons only). The Tools panel is not a dock panel (it is `ui.set {tools}`). `ui.set {dock}` also accepts the whole layout: besides `order`, `heights` and `collapsed` (the main column), `tabs` (group → panels), `active` (group → selected panel), `columns` (`[{id, side, groups, size, iconic, iconWidth?}]`), `floats` (`[{id, groups, pos, size, iconic}]`), `hidden`, `mainIconic`… are the same fields `ui.dock` reports.
- `ui.cspTool {tool?, subTool?}`: the Clip Studio workspace (Window › Workspace › Clip Studio, or `prefs.set {"path": "workspace.style", "value": "clipStudio"}`). `tool` picks a CSP tool by name (`pen`, `pencil`, `brush`, `airbrush`, `decoration`, `eraser`, `blend`, `fill`, `gradient`, `figure`, `text`, `selection`, `autoSelect`, `eyedropper`, `moveLayer`, `hand`, `zoom`, or its label) and applies its remembered or first sub-tool; `subTool` picks one of the current tool's sub-tools by name (imported `.sut` sub-tools Prism cannot run yet are refused). The reply has `active`, `tool`, `subTool`, `subTools` (`[{name, usable}]`) and `prismTool`, the Prism tool running it.
- `ui.set {cspLibraryOpen: bool}` shows (listing again) or hides the Window › Extensions › CLIP STUDIO Materials panel (`window.extensions.clipStudio`, dock panel `clipStudio`); its state is `ui.csp_library` (checked material ids in `selected`, the last `brush.cspLibrary.list` result in `listing`, `error`, `search`, `filter` `all|brushes|subTools|layers`, chosen user `tags` (all must match a material's own or its collection's tags), `tagsOpen`, `view` `list|grid` (one column or two), chosen data folder `root`, folded `collapsed` collections, `licenseOpen`); `ui.set {cspLibraryView: "list"|"grid", cspLibraryFilter: "all"|"brushes"|"subTools"|"layers", cspLibraryFolder: "<CLIP STUDIO folder path>"|"favorite"|null, cspLibraryTags: [tag, …]}` switches it between a list and a grid of tiles, picks the kind filter, the folder (paths as in the listing's `folders`, e.g. `ダウンロード:Isometric ruler and grid-1758445`; a folder holds its subfolders; null = all materials) and the tag filter. Its state also has `folder`, `expanded` (open tree folders) and `treeWidth`. A panel at least 520 pt wide shows the folder tree beside the materials, a narrower one a folder menu. Dragging a ready material onto any document's canvas (or double-clicking it) uses it there: a layer material lands centred on the drop point, a brush or sub-tool is imported and selected. Agents can call `brush.cspLibrary.list {root?}` and `brush.cspLibrary.import {uuids, root?, group?, replace?, select?}` directly; see `docs/sut-brushes.md`. Layer materials (images and special rulers, the listing's `layers`) go into the open document with `layer.cspMaterial.import {uuid, root?} | {path}`; see `docs/csp-special-rulers.md`.
- `brush.cspLibrary.download {uuids?}` (a UI command; default: the checked materials that are `inCloud`) asks CLIP STUDIO for the materials and adds them to `ui.csp_library.waiting` → `{waiting:[uuid], asking:true}` (macOS, default data folder; if it does not answer, the guide dialog opens and they keep waiting). Elsewhere it opens CLIP STUDIO's Manage materials, copies the first name and adds the materials to `ui.csp_library.waiting` → `{waiting:[uuid], copied}`. CLIP STUDIO downloads them, there on the user's click; each arrival moves to `selected`, never imported by itself. `brush.cspLibrary.cancelDownload {uuids?}` stops waiting (default: for all).
- 3D characters: `layer.figure.importModel {path|data, fileName?, layer?, at?}` reads a VRM (0.x, 1.0) or glTF 2.0 file into a 3D figure layer (or adds it to `layer`); opening such a file, dropping it on the canvas or File › Place Embedded does the same. Its humanoid bones take Prism's joint names, so `setJoint`, `reachTo`, `applyPose` (retargeted onto the character's own bones), `applyHandPose`, `setHand` and `resetPose` (back to the character's rest pose) work on it; only humanoid joints get canvas handles.
- 3D hands: `layer.figure.new` with only hand poses (`{uuid|uuids|path|data}`) makes a hand by itself for each pose, not a whole figure: upright on a stump of forearm, its back to the viewer, joints `root_group_` > `leftforearm_bb_` (the cut) > `lefthand_bb_` > fingers (or `right…`). `applyHandPose`, `setHand`, `setJoint`, `dragJoint` and `moveFigure` work on it, `resetPose` puts it at ease, `flipPose` makes it the other hand; `applyPose` (a whole figure's pose) is refused.
- `ui.inspect.figureHandles` lists the 3D figure joints live now (Move tool, View › Extras on, the active layer is a 3D figure layer): `[{figure, joint, parent, x, y, end, finger, depth}]` in document coordinates (`depth`: centimetres from the camera). Only finger joints (`finger: true`) show as dots and are grabbed as handles (where dots overlap, the nearest is grabbed); the body's joints show none, as in CLIP STUDIO, and a press there pulls the body part under the pointer or its controller disc. A hand's finger joints (`finger: true`, `lefthandindex1_bb_` … `4_bb_`) are listed only while that hand is at least 90 screen points long (zoom in on it). With `ui.pointer` (`down`, `move`, `up`): on a finger handle, the bone ending there turns in the picture plane (`shift: true`: twists about itself; `cmd`/`ctrl` on a fingertip, `end: true`: two-bone IK reach); elsewhere the camera orbits (`shift`: moves the figures, `alt`: dollies). Each gesture is one history step (`layer.figure.setJoint` / `reachTo` / `setCamera` under one `coalesce` key, drafts while moving, full quality on `up`). While a drag turns the camera or a whole figure, the canvas shows a grid on the floor behind the figures (`ui.inspect.figureControls.floorGrid` is `true`); it is an overlay, never part of the layer. A click (`down` and `up` less than 3 screen points apart) on a body part picks its figure, on a hand or one of its fingers that hand, as a selection does in CLIP STUDIO; a click on empty canvas drops the pick. `ui.inspect.figurePick` is the pick, `{layer, figure, hand: "left" | "right" | null}`, or `null`: a single CLIP STUDIO pose imported or dropped from the panel then goes onto the picked figure (`layer.figure.applyPose`; it keeps its place and facing), hand poses and Properties › Hand Pose onto the picked hand (both hands of a picked figure).
- `ui.inspect.specialRulerHandles` lists the special ruler handles live now (Move tool, View › Extras on, the active layer owns shown rulers): `[{ruler, point, kind: anchor|angle|point, x, y}]` in document coordinates. Drag one with `ui.pointer` (`down` on it, `move`, `up`): an `anchor` moves that direction's guides, an `angle` handle turns the direction and its guides around the anchor (`shift: true` steps by 15°), a `point` moves a converging vanishing point. Each drag is one `layer.specialRuler.edit` history step.
- `ui.set` also accepts `gradientBlendMode` (a layer blend mode name, such as `Difference`) and `gradientClassic` (boolean) for the Gradient tool options bar.
- On an adjustment layer the paint commands (`paint.stroke`, `paint.pencil`, `paint.bucket`, `paint.gradient` and the retouching brushes) paint its mask when their params name no `"target"`, as the paint tools do on the canvas; the layer gets a mask if it has none. `"target": "pixels"` is refused there.
- Each painting tool keeps its own brush, as in Photoshop: `tools.setBrush` and `ui.set {brushSize}` change the active tool's brush, and switching tools swaps in that tool's own (size, hardness, mode, opacity, flow, dynamics, smoothing). A tool used for the first time starts from the brush in hand. The colours, the erase flag and the stroke seed stay shared. So `ui.set {tool: "eraser", brushSize: 12}` sets the Eraser's size, and `ui.set {tool: "brush"}` afterwards brings the Brush's own size back.
  Both gradient modes use the current preset, including its opacity stops. Select `Foreground to Transparent` through `gradient.presets.select`, or pass custom `stops` and `transparency: [[0,100],[1,0]]` (location 0..1, opacity 0..100). Use `applyToLayer: false` to edit only the tool preset. Classic gradient drags dispatch `paint.gradient` without overriding them.
- `ui.dialog.open {kind, fields?}` (kinds `newDocument`, `about`, `layerStyle {effect?}`, `colorPicker {target: foreground|background|shapeFill}`, `command {command}`) / `ui.dialog.set {dialog, field, value}` / `ui.dialog.confirm {dialog, wait?}` / `ui.dialog.cancel {dialog}` / `ui.dialog.focus {dialog}` (native command windows only). Like `ui.menu.invoke`, `ui.dialog.confirm` waits for a background job its command starts (a filter dialog's OK) and replies with the result; `"wait": false` replies `{job, pending: true}` at once


Document tabs and floating document title bars share an ordered context menu: Duplicate,
Image Size, Canvas Size, File Info, Print, followed by close and detach/attach actions.
`ui.inspect.documentContextMenu` reports its stable document ID, source window, ordered items
and enabled states; `ui.context.choose {id}` chooses an enabled document action too.
Duplicate, Image Size and Canvas Size open native modal windows. Dialog inspection adds
`presentation` (`embedded` or `native`), `sourceDocument` and `sourceRevision`; `window`
continues to identify the originating document window. Confirm validates that document and
revision, retaining the window, fields and `__error` on failure. Enter confirms; Escape,
Cancel or the native close button cancels. An open dropdown consumes Escape first.

`ui.click`, `ui.move`, `ui.drag`, `ui.key`, `ui.type`, `ui.pointer`, `ui.resize` and
`ui.screenshot` accept an optional `dialog` ID as an alternative to `window`. Both together
are an error; omitting both preserves the main-window target. Pointer coordinates for a
native dialog are local screen points. `ui_pointer` and `ui_screenshot` in MCP bridge mode
accept the same targets. Native command windows block document editing input.

Image Size stores pixel `width`/`height`, ppi `resolution`, `resample` (including `auto` and
`none`), and `scaleStyles` (default true). UI-only fields `__widthUnit`, `__heightUnit` and
`__resolutionUnit` select the independent display units. Automatic uses Preserve Details
when enlarging, Lanczos when reducing, and Bicubic for equal or mixed-axis sizes. Canvas
Size uses pixel dimensions or deltas with `relative`, a nine-position `anchor` and
`extensionColor`. Columns use Preferences > Units & Rulers column width and gutter.
Duplicate fields are `name` and `mergedOnly`. Duplicates made from a floating document
open in a new detached window with the source camera and size; tab duplicates open a tab.

For an editable shape layer with a solid fill (or no fill), double-click its thumbnail or invoke
`layer.layerContentOptions` to open the solid-colour picker. Agents can also open it with
`ui.dialog.open {"kind":"colorPicker","target":"shapeFill"}`. Setting its `color` field to a
six-digit hex colour previews the fill on the canvas and thumbnail without modifying the document.
Confirm dispatches one `shape.edit` with the original alpha; Cancel/Escape restores the original.
An unchanged confirmation adds no history. The picker is bound to its source document revision:
if that document changes or ceases to be active, reopen the picker. Rasterized layers retain their
regular Layer Style action; gradient/pattern shapes retain the Appearance controls.

Every colour swatch in a panel or dialog (Layer Style, Fill, Preferences, Properties…) opens the
same Color Picker as a dialog with `fields.__colorPicker == "swatch"`. Its `color` field edits the
swatch live (the next frame); `ui.dialog.confirm` keeps it, `ui.dialog.cancel` or Escape puts the
swatch's colour back. Its component radio (`__mode`: `h s v r g b lab-l lab-a lab-b`) is remembered
for the next picker.
  - Layer Style (`layerStyle {effect?}` opens on that effect kind): the fields hold the dialog's whole state, so agents read and drive it like a user. `effects` lists every effect instance in the layer's order as `{id, kind, on, params, fx}` (`fx` is the effect snapshot the dialog loaded; OK edits that snapshot with `params`, so anything the dialog doesn't model survives). `selected` picks the page (`blendingOptions` or an instance id), `preview` (default on) gates the live canvas preview, `p:blendingOptions` edits blend mode/opacity/fill opacity, and `patternList` names the usable patterns. OK replaces the layer's effects in one step (`layer.layerStyle.replace`); Cancel discards. "New Style…" saves the pending state via `style.presets.new {effects}`, a swatch click applies a style preset, and Make/Reset Default use `layer.layerStyle.makeDefault` / `layer.layerStyle.defaultFor`
  - Preferences (`ui.menu.invoke {id: "edit.preferences.interface"}`) exposes the sections in its `values` field. Apply (`ui.dialog.apply`) and OK (`ui.dialog.confirm`) on Preferences are refused over control because automation denies whole-preferences updates and filesystem-bearing preference sections. A refused `ui.dialog.apply` returns an error and keeps the dialog open; a refused `ui.dialog.confirm` returns an error but closes and removes the dialog. `ui.dialog.cancel` closes the dialog without saving. Individual safe preferences can instead be changed with `engine.execute` using `prefs.set` (e.g. `{"command": "prefs.set", "params": {"path": "interface.showTooltips", "value": false}}`). Settings marked for the next launch still require a restart.
  - Alerts: an edit the target layer can't take ("Could not use the brush tool because the layer is locked.") or a selection command that selects nothing opens a small dialog with `fields.__alert` (`refused`, `warning` or `background`) and the English `message`. `ui.dialog.confirm` is OK; for `background` it converts the Background to a normal layer. `engine.execute` never opens one: the same text is the reply's error. See `docs/refusal-messages.md`.
  - Edit › Clear (`edit.clear {layer?, target?}`) follows the target: with `"target": "mask"`, `{"channel": i}` or `"quickMask"` (or with that target active) the selected part is filled with the background colour instead of the layer's pixels turning transparent. An adjustment layer always clears its mask. Edit › Cut (`edit.cut {target?}`) follows it the same way, puts what it takes from a mask or channel on the clipboard as a grey image, and drops the selection. Edit › Copy (`edit.copy {target?}`) copies a targeted mask or channel where there is a selection, else the layer; a `"target"` in the params always counts. Edit › Copy Merged (`edit.copyMerged`) needs a selection (`select.all` for the whole canvas) and copies the composite, or its one targeted colour channel as a grey image; it is unavailable on an alpha channel and in Quick Mask mode.
  - Edit › Fill… (`ui.menu.invoke {id: "edit.fill"}`, Shift+F5, Shift+Backspace) opens the Fill dialog; its fields are `edit.fill`'s params (`contents`, `color`, `pattern`, `colorAdaptation`, `mode`, `opacity`, `preserveTransparency`), and OK remembers them in the preferences (`dialogs["edit.fill"]`). `edit.fill` and the fill keys (`edit.fillForeground`, …) take `"target": "mask"` on any layer with a mask; an adjustment layer always fills its mask, and gets one if it has none.
  - Layer › New › Layer… (`ui.menu.invoke {id: "layer.new.layer"}`, Ctrl/⌘+Shift+N) opens the New Layer dialog; its fields are `name`, `color` (a layer colour id), `clipped`, `mode`, `opacity` (0..100) and `fillNeutral`, and OK runs `layer.new.layer` with them (`blend`, `opacity` 0..1). `layer.new.layerNoDialog` (Ctrl/⌘+Alt+Shift+N), the Layers panel button and `engine.execute` make the layer at once with the defaults; Alt-click on the panel button opens the dialog.
  - A pixel tool pressed on a type, shape, Smart Object or fill layer (e.g. through `ui.pointer`) opens the "Rasterize?" prompt instead of painting: a dialog with `__rasterize` (`type|shape|smartObject|fill`), `message`, `layer`, `tool` and `at`. `ui.dialog.confirm` runs the `layer.rasterize.*` command and then paints at `at` (two history states, `{"rasterized", "painted"}`); `ui.dialog.cancel` does nothing.
- `ui.window.open {document?}`: an additional editable view of a shared document.
- `ui.window.detach {document?}` / `ui.window.attach {window}` / `ui.window.focus {window}`: float a main tab, return it at the end of the main strip, or focus its native window. Detaching preserves pixels, path, Undo and camera. `ui.inspect` reports `windows[].kind` (`additional` or `detached`), `activeWindow`, `mainDocument` and `dockedDocuments`.
- `ui.window.close {window}`: close an additional view, or close a detached document through the same Save/Discard/Cancel guard as File › Close.
- `ui.click`, `ui.move`, `ui.drag`, `ui.key`, `ui.type`, `ui.pointer`, `ui.resize` and `ui.screenshot` accept optional `window` (an open window ID). Omission targets the main window. Screen coordinates are points relative to that window's client area; `ui.pointer` remains in document coordinates.
- `ui.drag {from:[x,y], to:[x,y], window?, phase?}`: a primary-button drag through the same hit-testing as physical input. Drag a document tab at least 24 pt out of its strip to float it; drag its child-window title bar or tab onto the main strip to return it at the shown insertion position. An eligible drop outlines the document workspace in blue and reduces the entire dragged native window to 55% opacity (without darkening its pixels); detaching shows an empty document frame in the current theme’s chrome colour until release. `ui.inspect.documentDrag` reports the stable document ID, source window and `moving`/`detaching`/`docking` phase (`null` when idle). Esc cancels and restores the floating window's starting position. `phase` defaults to `complete`; use `start`, `move`, then `end` to hold the pointer for inspecting or capturing the transient preview. Floating document windows stay above the main editor while Prism is active and return to the ordinary desktop stack when another application takes focus.
- `ui.pointer {events: [{kind: down|move|up, x, y, pressure?, tiltX?, tiltY?, rotation?}], tool?, modifiers?, button?}`: drive the active tool in document coordinates (pressure 0..1, tilt in degrees -90..90, barrel rotation 0..360: a simulated pen). Modifier flags (`shift`, `alt`, `command`, `ctrl`, `space`) go either at the top level or grouped under `modifiers`; when `modifiers` is present, top-level flags are ignored. `space: true` holds Space (the Crop frame, marquee, lasso or shape being drawn then moves instead of growing). `button: "right"` (or `"secondary"`) is the right button: with the Move tool (or `command: true` with any tool) it opens the canvas layer menu (`layerMenu` in `ui.inspect` lists the layers there, topmost first; select one with `layer.select`); with Marquee, Lasso, Magic Wand, Object Selection, or Pen it opens a tool context menu (`canvasToolMenu` in `ui.inspect`, with ordered command ids, separators, and enabled states); with a painting tool it opens the Brush Preset picker, or erases with Preferences › Tools › Right-click with painting tools = erase. The menus open at the screen position of the pressed document point. Use `ui.context.choose {id}` for enabled tool-context actions. The Pen menu is documented in `docs/context-menu-parity.md`. With a Color Picker as the top dialog, `down` and `move` sample the image into its new colour instead (its eyedropper, like a click on the canvas) and the tool is not driven.
  - Magnetic Lasso (`tool: "magneticLasso"`): a `down`/`up` pair is a click. The first sets the first fastening point (its modifiers set the selection mode); later clicks fasten a point, or close the border on the first point. `move` events trace the border with or without a button held, fastening points by themselves; with `alt: true` a click draws a straight segment and a drag a freehand one. `ui.inspect` shows the border in progress under `magnetic` (`path`, `anchors`, `live`, `mode`). `ui.key` Enter closes it along the edges, Backspace removes the last fastening point, Escape cancels. To select along edges in one call instead, use the `select.magneticLasso` command with rough points around the shape.
- `ui.click {x, y, button?, count?}` / `ui.move {x, y}`: synthetic pointer input in screen points (`button`: `left` (default), `right` or `middle`). `count` (default 1, `2` for a double-click) is at most 256; a larger one is an error and queues nothing
- `ui.key {key, command?, shift?, alt?, ctrl?}` (flags may also be grouped under `modifiers`): press and release a key, e.g. `{"key": "ArrowLeft", "shift": true}`
  - Crop: Enter commits the pending rectangle through `image.crop`; another Enter dismisses the unchanged canvas frame. Escape cancels the preview and removes its frame/shield, preserving pixels, selection, canvas size, camera and history. A fresh drag or tool activation restores the frame.
- `ui.type {text}`: type text (goes to the focused widget, or to the canvas while the Type tool is editing)
- `ui.resize {width, height, window?}`: resize the selected native window
- `ui.gpu.simulateLoss {error?}`: act as if the wgpu device was lost (or reported an error with `error: true`). The app switches to the CPU image compositor for the rest of the session and shows the same recovery warning as on a real loss. `gpuFallbackNotice` in `ui.inspect` contains the reason while the warning is open. Keep Using CPU saves CPU compatibility for the next launch; Retry GPU saves GPU mode and asks the user to save and restart. The window renderer still requires a working graphics or software adapter. Returns `wasActive` and `gpuInfo`. For testing the fallback
- `ui.screenshot {path?, focus?, window?}`: capture the selected native window (PNG). With no path the reply contains
  base64 PNG data; a path is relative to the automation write root. Raises the window first
  (default) because occluded macOS windows stop rendering. A window that isn't on screen may never
  deliver its capture: after 10 seconds the reply is an error
- `ui.focus`: bring the main window to the front
- `app.open {path}` / `app.save {path?}`: relative file I/O through the configured automation roots (`app.open` reads under the read root, `app.save` writes under the write root; absolute paths, `..` and paths escaping the root are refused, and both fail closed when no root was granted). Both reply with `warnings` (import/export notes such as "adjustment layer flattened"; `[]` when none), also shown to the user in the status bar and as a notice (`notices` in `ui.inspect`); `app.open` also returns the `path` and document `name`, `app.save` the `path` written. `app.save` without `path` writes back only to the document's own PSD, PSB or `.prism` file, like File › Save. Automation opens and saves never fire script events. Use these two rather than `file.open`, `file.save`, `file.saveAs` or `file.saveACopy`, which the control channel refuses (see [Engine commands](#engine-commands))
- `app.quit`: quit after the save guard has asked about every dirty document.

## Engine commands

While ordinary Free Transform is open, `edit.transform.rotate180`, `edit.transform.rotate90Cw`,
`edit.transform.rotate90Ccw`, `edit.transform.flipHorizontal` and `edit.transform.flipVertical`
change the current preview about its pivot. Each call is one session Undo/Redo step; no source
pixels change until confirmation. Without a session they retain their immediate engine behavior.
`ui.pointer` with `button: "right"` opens the same transform menu as a physical right-click,
including in a detached view targeted by `window`; choose a row with `ui.context.choose {id}`.
Handle drags and stale or changed targets reject presets without changing the preview.

Change the UI language without restarting with `prefs.set`:
`{"path":"interface.language","value":"fr"}`. Supported codes and preview/apply behaviour
are documented in [UI localisation](localization.md). `prefs.get` and the existing preference
store expose and persist the same setting; scripts keep using canonical command IDs.

`engine.execute` runs any command by id. `engine.commands` (or the engine command `command.list`) lists them all, with labels, menu paths, shortcuts, a parameter description, and whether each is currently enabled. Examples:

| Command | Params |
|---|---|
| `file.new` | `{"width":1920,"height":1080,"mode":"rgb","depth":8,"background":"white"}` |
| `layer.new.layer` | `{"name":"Ink"}`; the New Layer dialog's options: `{"color":"red","clipped":true,"blend":"Multiply","opacity":0.5,"fillNeutral":true}` |
| `layer.select` | `{"layer":id,"mode":"replace\|toggle\|range\|add"}`: ⌘-click = toggle, ⇧-click = range; `document.inspect` reports `selectedLayers` and a per-layer `selected` flag |
| `channel.target` / `channel.setVisible` | Channels panel target and eyes (`"composite"`, colour name, alpha index or name, `"quickMask"`). `document.inspect` (and `channel.list`) report `channels`: composite/colour/alpha rows with visibility, channel options, `quickMask`, `target`. Pixel commands without a `target` param follow the targeted channel |
| `layer.setProps` | `{"layer":id?,"name":…,"visible":…,"opacity":0..1,"blend":"Multiply"}` |
| `layer.setExpanded` | `{"layer":id?,"expanded":bool?,"all":bool?}`: open/close a group in the Layers panel (no `expanded`: toggle; `all`: every group). A view change saved with the document (PSD open/closed folder), not an undo step; `document.inspect` reports `expanded` on groups |
| `layer.newAdjustmentLayer.hueSaturation` | `{"hue":30,"saturation":10}` |
| `paint.stroke` | `{"points":[[x,y,pressure],…],"size":20,"color":"#ff0000"}` |
| `select.rect` | `{"x":0,"y":0,"width":100,"height":50,"mode":"add","ellipse":false}` |
| `document.inspect` | `{}`: layer tree, history, selection bounds |
| `document.pixel` | `{"x":10,"y":10}`: composite RGBA |
| `document.presets.list` | `{}` → `{presets:[{name,settings}]}`: saved New Document configurations |
| `document.presets.save` | `{"name":"Product square","settings":{"width":1600,"height":1600,"background":"transparent"}}`: save a snapshot; names are trimmed, 1–255 characters, and ASCII case-insensitive duplicates are rejected |
| `document.presets.get` | `{"name":"Product square"}` → `{preset,params}`: fetch settings; pass `params` to `file.new` to create a document, optionally adding a document `name` |
| `document.presets.delete` | `{"name":"Product square"}`: delete the named saved configuration |
| `type.hitTest` | `{"layer":id?,"x":px,"y":px}`: character under a document point. No `layer` picks the topmost visible type layer there. Result `{"layer","index","line","inside"}` |
| `type.caret` | `{"layer":id?,"index":char}`: caret segment in document pixels, `{"index","line","segment":[[x,y],[x,y]]}` (rotated and vertical type included) |
| `type.navigate` | `{"layer":id?,"index":char,"move":"wordPrev\|wordNext\|linePrev\|lineNext\|lineStart\|lineEnd\|start\|end","x":px?}`: neighbouring caret. `x` keeps the column across line moves. Result `{"index"}` |
| `actions.list` | `{}` → `{actions:[{name, steps}], recording}` (the name being recorded, or null) |
| `actions.get` | `{"action": name or index}` → `{name, steps:[[id, params], …]}`, the shape `file.automate.batch` and droplets take |
| `actions.importAtn` | `{path:"file.atn"}` or `{data:base64}`, optional `replace:true`. Imports version-16 Photoshop action sets without execution; reports unsupported steps and per-action readiness. Restricted callers use inline data. Open/drop on the desktop routes `.atn` here. See [Actions compatibility](actions.md#importing-photoshop-files). |
| `actions.record` | `{"name":"Red"}` starts a new action (default name `Action N`). `{"action": name or index}` appends to one that exists |
| `actions.stop` | `{}` → `{action, steps}`. Copies replayable journal entries since `actions.record` (queries and action-editing commands omitted) |
| `actions.play` | `{"action": name or index, "from": step?}`. `from` and `failed.step` are 0-based. Returns `{action, ran, failed?:{step, id, error}}` and still returns ok when a step fails, so a partial run is reported. Leaves one history step per step that ran. Supports nested action calls up to 16 levels, rejecting cycles. While recording, playing another action appends one named `actions.play` step instead of its expanded commands. On an untrusted session each step is authorized the same way as a top-level command |
| `actions.move` | `{"action": name or index, "step": index?, "to": index}` moves a step within its action, or moves the whole action when `step` is omitted. `to` is the final zero-based index. Pending steps can be reordered while recording; invalid moves leave the list unchanged. |
| `actions.delete` | `{"action": name or index, "step": index?}`. With a zero-based `step`: `{action, deletedStep, steps}`, also allowed while recording. Without `step`: `{deleted}`, refused while recording |

The Actions panel shows replayable steps immediately while recording. Click an individual
step to select it, then use the trash button to remove that step; selecting the action
heading instead targets the whole action. Step deletion also works during recording
and does not undo the document edit. The control equivalent is
`actions.delete {"action": "Name", "step": 0}` (zero-based). Omitting `step` deletes
the whole action, which still requires recording to be stopped.

Desktop actions also record and replay View › Fit on Screen (`view.fitOnScreen`),
100% (`view.actualPixels`), Zoom In and Zoom Out through their menu commands or shortcuts.
Select an action and press Record to append steps; the plus button starts a new action.
A final `["view.fitOnScreen", {}]` step fits the resized document when the canvas is laid out.
Headless playback reports unsupported view commands as failed steps.

In the desktop Actions panel, right-click an action to assign a function key (F1–F12),
or choose None to remove it. The binding follows the action name, regardless of the selected
row, and is saved in preferences. For example, the existing `edit.keyboardShortcuts` command
accepts `{"set":{"actions.play:My action":"F6"},"allowUnknown":true,"removeConflicts":false}`.
A named action takes precedence over the ordinary menu shortcut while it exists and is bound;
removing its binding or deleting it restores that menu shortcut. The panel moves a key away
from another action when assigning it. Action playback still checks each nested command's
automation permissions.

UI-level commands (`view.zoomIn`, `window.theme.pro`, `edit.search`, …) are also accepted by `engine.execute` and `ui.menu.invoke`.

Commands that read or write files by path, instead of through the automation roots, are refused with "automation command `…` uses ambient filesystem paths and is disabled; use capability-scoped document methods". That covers every `file.*` command except `file.new`, the `file.close*` commands and a few path-free ones such as `file.fileInfo`, so `file.open`, `file.save`, `file.saveAs` and `file.saveACopy` always fail here: open and save with `app.open` / `app.save`. Path parameters of other commands (`layer.exportAs {path}`, `filter.distort.displace {mapPath}`, preset imports, and plug-in install/reload) are refused the same way. `prefs.set` rejects whole-preference updates and file-backed sections (`colorSettings`, `scriptEvents`, `historyLog`, `plugIns` and `scratchDisks`) so automation cannot configure ambient file access indirectly. The desktop app also refuses `image.mode.*`, which can load the colour profiles set in its preferences. The rules are in `crates/automation/src/workspace.rs`.

`type.editText` starts inline editing of the active type layer and selects all its text, like
double-clicking its thumbnail in Layers. Text input, Commit and Cancel use the existing Type tool
editing session; non-type layers return an error without changing the tool or document.

### Background jobs (#210)

Long commands (every `filter.*`, `edit.contentAwareFill`, `edit.contentAwareScale`, `file.automate.photomerge`, `brush.presets.importAbr`, `brush.presets.importSut`) and file opens run as background jobs in the desktop app: the window keeps drawing, the status bar shows progress with a Cancel button, and jobs that lock the active document show a modal progress dialog (Esc cancels). `engine.execute`, `ui.menu.invoke` and `ui.dialog.confirm` still wait for the result by default; pass `"wait": false` to get `{job, pending: true}` at once, then poll `jobs.list` (`state`: running, done, failed, cancelled; `progress` 0–1; the result or error) and stop it with `jobs.cancel {job}`. A cancelled or failed job leaves the document unchanged. While a job runs, commands that would edit its document fail with "… is still running on this document". `ui.inspect` reports `jobs` (running jobs, opening files). Set `PRISM_INLINE_JOBS=1` to run everything inline.

## Preferences

Preferences (Edit › Preferences, grouped like Photoshop's dialog sections) live in the engine, so
the same commands work in the app, the CLI and headless MCP. Paths are dotted camelCase keys:
`<section>.<key>`, with sections `general`, `interface`, `workspace`, `tools`, `historyLog`,
`fileHandling`, `export`, `performance`, `scratchDisks`, `cursors`, `transparencyAndGamut`,
`unitsAndRulers`, `guidesGridAndSlices`, `plugIns`, `type`, `enhancedControls`, `rawDefaults`,
`integrations`, plus `shortcuts.<command id>`, `menus` (`hidden`, `colors.<id>`), `toolbar`
(`hidden`, `order`) and `colorSettings` (Edit › Color Settings).

| Command | Params |
|---|---|
| `prefs.get` | `{"path":"performance.historyStates"}`; no path returns everything |
| `prefs.set` | `{"path":"cursors.painting","value":"precise"}` or `{"values":{"unitsAndRulers.rulers":"cm","guidesGridAndSlices.gridColor":"#ff8800"}}`. Values are validated (choices, ranges, `#rrggbb` colours, shortcut syntax); a batch applies all or nothing. A section path takes an object and merges it key by key |
| `prefs.reset` | `{"path":"performance"}` (a section or key); no path resets everything. An individual `shortcuts.<id>` or `menus.colors.<id>` reset removes the override and returns `null`, including when it is already absent |
| `edit.preferences.<section>` | the section's values; in the app (no params) it opens the Preferences dialog on that section |
| `edit.keyboardShortcuts` | `{"set":{"edit.fill":"Cmd+Shift+F"},"reset":true\|["id",…],"removeConflicts":true,"filter":"blur","list":false}`: returns overrides, matching commands and conflicts. A shortcut moved to another command is removed from its old owner unless `removeConflicts` is false. `""` removes a shortcut, `null` restores the default. The held temporary tools are bindable too: `tools.temporary.hand` (Space; also repositions a selection being drawn), `tools.temporary.zoomIn` (Cmd+Space), `tools.temporary.zoomOut` (Cmd+Alt+Space); they list with `"hold": true`. In the app it opens Keyboard Shortcuts and Menus |
| `edit.menus` / `edit.toolbar` | `{"hide":["edit.fade"],"show":[…],"color":{"edit.fill":"red"},"reset":false}` / `{"hidden":["Sponge"],"order":[…]}` |
| `edit.colorSettings` | `{"workingRgb":"display-p3","workingCmyk":"coated-cmyk","workingGray":"sgray","policyRgb":"preserve\|convert\|off",…,"askOnMismatch":false,"intent":"perceptual","bpc":true}`; honoured when opening files (`file.openAs`, the app's File › Open) and by Image › Mode and "working" profile specs. `color.profileMismatch {"action":"preserve\|convert\|discard\|assignWorking"}` answers the mismatch prompt |

Values the app honours live: history states (every open document), effect-cache budget, interface
theme, canvas colour and border, checkerboard size and colours (CPU and GPU canvas), gamut warning
colour and opacity, guide/grid/smart-guide colours and styles, grid spacing and subdivisions, ruler
units (rulers, Info panel, Image Size default unit), image interpolation (Image Size default),
painting and other cursors, zoom with scroll wheel, Use Shift Key for Tool Switch, keyboard
shortcuts, hidden and coloured menu items, autosave interval and crash recovery, and the history
log text file. GPU on/off and the GPU tile size apply at the next launch.

The desktop app stores them in `preferences.json` in the platform config directory (macOS
`~/Library/Application Support/Prism`, Windows `%APPDATA%\Prism`, FreeBSD
`$XDG_CONFIG_HOME/prism`; override with `PRISM_CONFIG_DIR`); autosaves go to its
`Recovery` folder, and the window size and position, the dock width and floating-panel geometry
to `ui.ron` beside it (a file holding values that would crash startup is discarded). In portable mode (a `portable.txt` or `Prism.portable` file beside the
executable, as in the Windows portable zip) that directory is `PrismData` next to the
executable instead. A save writes only the values
this instance changed since it last loaded or saved them over what storage holds now, so a second
browser tab (or app window) never reverts the other's changes; for a value changed in both, the
latest save wins. A failed write stays pending and is retried (after 2 s, doubling up to 30 s, and
sooner after a further change); the status bar reports the first failure and a notice a
persistent one.

User and imported (`.abr`) brush presets live in the config directory's `Presets` folder: one
`.pcbrushes` JSON file per preset group, content-addressed tip bitmaps under `tips/`, and an
`index.json` with the group order and deleted built-ins (see `prism_engine::preset_store`).
The store loads in the background at launch and syncs after every brush preset change; built-ins
are never written. The Actions list is `actions.json` in that same folder and survives a restart.
Headless CLI/MCP sessions keep brush presets and the action list for the session
only, unless a store is attached. Gradient presets (including imported `.grd` groups) persist with
the preferences.

Named New Document presets also persist with preferences (`presets.documents`) on desktop and
web. File › New › Save Preset… saves the current form; the Saved tab selects a configuration or
deletes it. Selection only fills the form: Create still runs `file.new`, and the document name
is independent of the preset name. Settings include pixel width/height, resolution in ppi,
mode, depth, background, and display `unit` (`px`, `in`, `cm`, `mm`, `pt`, `pica`) and
`resolutionUnit` (`in`, `cm`). The defaults match File › New. Background Color captures the
toolbox colour as `backgroundColor: [r,g,b]` (0..1), so reusing it does not follow later toolbox
changes. Up to 256 presets are kept. Invalid saved entries are skipped independently; other
presets and preferences still load. Automatic Recent configurations are separate follow-up work.

## Snapping

With View › Snap on, tool gestures snap to the View › Snap To targets (guides and grid while they
are shown, layer edges and centres, document bounds and centre, selection edges) within 8 screen
pixels: Move tool drags (the moved layers' bounds), marquee, crop, shape, type-box and pen points,
Free Transform handles and drags inside the box, and guides. Holding Ctrl disables snapping for
the drag. With View › Show › Smart Guides on, the Move tool also snaps to other layers and draws
magenta alignment lines. `ui.pointer` drives the same code, so agents get identical results.

## MCP bridge

`prism-automation` provides an MCP server built on the official Rust SDK (`rmcp`). It runs in one of two modes:

- **Headless** (`prism-cli mcp`): an in-process `prism_engine::Session`. There is no window.
- **Bridge** (`prism-cli mcp --bridge 127.0.0.1:7878 --control-token-file <path>`): every tool is forwarded to a running `prism --control 7878 --control-token-file <path>` over this protocol, so agents see and drive the live app.

The bridge keeps one authenticated TCP connection open. A transport failure while sending a request or waiting for its reply, including a reply timeout, drops the connection and reports that the operation may have completed; inspect the document before retrying an edit. It never automatically resends the failed request. The next separate call reconnects and authenticates, and reply lines whose `id` does not match the request are skipped. It only accepts loopback addresses, because the app only listens on loopback. Supply its bearer token with `--control-token-file`, `--control-token`, `PRISM_CONTROL_TOKEN_FILE`, or `PRISM_CONTROL_TOKEN`:

```sh
prism-cli mcp --bridge 127.0.0.1:7878 \
  --control-token-file /private/path/prism-control.token
```

How each MCP tool maps onto control methods in bridge mode:

| MCP tool | Control method |
|---|---|
| `command_run {id, params, wait?}` | `engine.execute {command: id, params, wait}` |
| `jobs_list` / `jobs_cancel {job?}` | `jobs.list` / `jobs.cancel {job?}` |
| `command_list {filter?, enabled_only?}` | `engine.commands` (filtered by the MCP server) |
| `doc_new {…}` | `engine.execute {command: "file.new", params}` |
| `doc_inspect` | `engine.execute {command: "document.inspect"}` |
| `doc_open {path}` | `app.open {path}` |
| `doc_save {path?}` / `doc_export {path}` | `app.save {path?}` |
| `doc_render_preview {max_side?}` | `ui.screenshot`, returned directly as PNG image content |
| `session_list`, `ui_inspect` | `ui.inspect` |
| `ui_screenshot {max_side?}` | `ui.screenshot`, returned as PNG image content |
| `ui_pointer {events, modifiers?, button?}` | `ui.pointer` (other arguments are an error) |
| `ui_menu_invoke {id}` | `ui.menu.invoke` |
| `ui_set {fields}` | `ui.set` |
| `control_call {method, params}` | any method, passed through unchanged |

Bridge previews capture the app window; passing `index` is an error. Headless `doc_render_preview` supports `index` without changing the active document.

`doc_select` and `doc_close` work only in headless mode. The `ui_*` tools and `control_call` work only in bridge mode; in headless mode they return a tool error that explains how to start bridge mode.

**Security note:** TCP control uses a bearer token, not client identity or general per-method
authorization. A client that possesses the token receives the non-filesystem control surface,
including UI input, command execution, and application control. Keep token files private, do not
commit or log tokens, and do not pass a token directly on a shared system where process command
lines are visible. The protocol is unencrypted and must remain on loopback; do not tunnel or proxy
it to an untrusted host.

Filesystem access fails closed unless launch-time read and/or write roots are granted with
`--automation-read-root` and `--automation-write-root`. The environment-variable equivalents
(`PRISM_AUTOMATION_READ_ROOT` / `PRISM_AUTOMATION_WRITE_ROOT`) are supported by
the desktop `prism` process, but not by headless `prism-cli mcp` or `serve`;
for those CLI modes, supply the flags explicitly. In MCP bridge mode, configure roots on the
desktop process rather than on the bridging CLI. Request paths must be
non-empty, forward-slash relative paths beneath the applicable root. Absolute paths, parent
traversal, alternate separators, drive/device/stream prefixes, malformed components, and link
escapes are rejected before file effects. Read and write authority are independent; the parent of
a new output file must already exist. Engine commands that still use ambient filesystem paths are
disabled for automation until they are migrated to the same capability interface. Interactive
desktop file pickers retain normal user-selected access.

## Headless server

`prism-cli serve` keeps one headless engine session (no window, no GPU) and answers the same
JSON-lines envelope on stdio, or on `127.0.0.1:<port>` with `--port <port>` (loopback only; each
authenticated connection shares the session). TCP uses the same first-frame `auth` exchange and
token options as desktop control. Stdio does not require this TCP handshake because access is
inherited from the process pipe. It is the fastest way for a script or agent to make many edits:
no MCP framing, no app start-up per command. Configure its file access with the same
`--automation-read-root` and `--automation-write-root` flags. Implementation:
`crates/automation/src/rpc.rs`.

| Method | Params |
|---|---|
| `engine.execute` | `{command, params?, wait?}`: any engine command (`wait: false` starts a long one as a background job: `{job, pending}`) |
| `jobs.list` / `jobs.cancel` | `{}` / `{job?}`: background jobs; cancel one or all. Every request (and MCP tool call) first applies the jobs that finished, so `doc.save`, `doc.inspect`, `doc.render` and `session.list` include a finished job's result without polling `jobs.list` first |
| `engine.commands` | `{filter?}`: registry with params docs and enablement |
| `session.list` | open documents and the active index |
| `doc.open` / `doc.new` | `{path}` / `file.new` params |
| `doc.save` | `{path?, format?, quality?, index?, tiffLayers?}` (`.prism` native, else export by extension; set `tiffLayers: true` to preserve TIFF layers rather than exporting a flattened TIFF). Without `path` only a PSD, PSB or `.prism` document is written back to its own file, in its own format; anything else is an error and the file is left unchanged. A successful layered save (PSD, PSB or `.prism`) records the current revision as saved and makes the file the document's path, so `session.list` reports `dirty: false`; a flat export is a copy and leaves the document dirty |
| `doc.inspect` | `{index?}`: same JSON as `document.inspect` |
| `doc.render` | `{index?, maxSide? (1024; 0 = full), path?}`: PNG to `path`, else `{mime, base64}` |
| `doc.select` / `doc.close` | `{index}` / `{index?}` |
| `batch` | `{steps: [{command, params?, wait?} \| {method, params?}], stopOnError? (true)}` → `{completed, failed, results}` (a step with `wait: false` starts a long command as a background job, like `engine.execute`) |
| `methods` | the list above |

```sh
printf '%s\n' \
  '{"id":1,"method":"doc.open","params":{"path":"in.jpg"}}' \
  '{"id":2,"method":"batch","params":{"steps":[{"command":"image.adjustments.invert"},{"command":"filter.blur.gaussianBlur","params":{"radius":3}}]}}' \
  '{"id":3,"method":"doc.save","params":{"path":"out.png"}}' | \
  prism-cli serve --automation-read-root /work/project --automation-write-root /work/project
```

The MCP server has the same batching as the `command_batch` tool (`{steps:[{id, params, wait?}], stop_on_error}`),
in headless and bridge mode. A step with `wait: false` returns `{job, pending}` at once, as `command_run`
does; later steps that edit the same document fail with a message naming the job until it ends.

## Transport limits

The desktop and headless TCP listeners currently enforce:

- a 1 MiB maximum encoded request line;
- an 8 MiB maximum encoded JSON reply, including the newline;
- at most 16 simultaneously serviced connections per listener;
- a 30-second socket read/write timeout;
- at most 256 steps in a headless `batch` or MCP `command_batch` request.

An oversized line, excess connection, unauthenticated request, or unauthorized filesystem path is
rejected before command dispatch or file effects. The headless JSON-lines stdio server also
enforces the request and reply byte ceilings; MCP over stdio (`prism-cli mcp`) does not
cap request bytes, because the MCP SDK reads its own request lines (only MCP tool results are
checked). A TCP connection is closed after an oversized
line; on stdio an oversized or non-UTF-8 line gets one error reply (`id: null`), the rest of that
line is skipped without being dispatched, and the session and its open documents keep serving. MCP tool results are checked as encoded JSON,
including the text/image content envelope, and the MCP bridge bounds incoming desktop replies.
A `batch` or `command_batch` stops at the first step whose result no longer fits the reply budget
(that step may have run; later ones do not). MCP charges each result at its size escaped inside
the text content, so the reply still lists `completed`, `failed` and every result so far, ending
with the budget error.

Headless automation previews (`doc.render` / MCP `doc_render_preview`) allow a maximum requested
edge of 2048 pixels and a source document of at most 67,108,864 pixels. `maxSide: 0` (MCP
`max_side: 0`) still means full size, but fails if the document's longest edge exceeds 2048.
PNG results are capped at 5 MiB before base64 encoding or writing a rendered file. Preview
dimension/source checks run before compositing; the encoded-PNG check runs after encoding.
Explicit trusted-local CLI rendering keeps its existing behavior.

Batch replies have an aggregate byte budget with space reserved for the outer reply and ID.
Exhausting it stops later steps even when `stopOnError` is false. A result can exceed the reply
budget after an edit has run: the error says the operation may have completed. Earlier steps
are not rolled back; inspect state before retrying. The MCP bridge drops an oversized incoming
reply without automatically retrying the operation. Bridged screenshots are decoded with
8192-pixel edge, 16,777,216-pixel, and 64 MiB allocation ceilings, even without downscaling.

These ceilings do not implement explicit JSON-depth policy, total session/document-memory
accounting, compositor scratch-space accounting, command cancellation/duration limits, or
general per-method capabilities. Desktop screenshot capture/encoding and document import/export
still need their own operation budgets; the desktop reply ceiling applies after the UI creates
its response. A bounded output does not imply bounded command cost.

### Rendering modes

`performance.renderingMode` accepts `auto`, `gpu`, or `cpu`. Automatic is the default for new
settings; older `useGpu: false` or `gpuBackend: cpu` preferences continue to select CPU mode
until an explicit mode is saved. Changes apply at the next launch. Automatic and GPU both
fall back on graphics errors rather than risk documents. CPU compatibility composites images
on the CPU and prefers software window adapters, when available. macOS still uses Metal for
the window. A failed window renderer initialization retries once in CPU compatibility mode;
a driver process crash is detected by the startup marker on the next launch.

### Camera Raw dialog

On the desktop the dialog is a window of its own (title bar, moved and resized like any window), as Adobe Camera Raw is; the main window is dimmed and takes no input while it is open, and closing the window is Cancel.

**Screenshots:** `ui.screenshot` defaults to the main window, so while Camera Raw has its own window the PNG shows the dimmed main window. The optional `window` parameter selects document windows; Camera Raw is not a document window. Read the dialog's state through `ui.inspect` (`cameraRaw`: params, histogram,
zoom, control rectangles) and drive it with the `ui` params below. To *see* it, render offscreen
(`cargo run -p prism-ui-egui --example snapshot -- --script '[["ui.menu.invoke", {"id": "filter.cameraRaw"}]]'`
or an `egui_kittest` harness): those embed
viewports, so the dialog is drawn over the main window and appears in the image.

`ui.menu.invoke {"id":"filter.cameraRaw","params":{}}` opens Camera Raw on the active
RGB/Grayscale layer. `params: {"smartFilter": {"layer": id, "index": i}}` opens it on an existing
Camera Raw smart filter instead (as double-clicking the filter in the Layers panel does): the
stored settings over the pixels below that filter, previewed through the filter mask; commit
then runs `layer.smartFilter.setParams` with every setting. `params.ui` accepts `set` (filter settings), `before`, `scope`, `view`, `commit` and
`cancel`. All parts of one request are validated before any is applied; a rejected request
leaves the settings, view state, preferences and document unchanged (and closes a dialog it
opened). Unknown `ui` or settings properties, non-boolean `before` / `commit` / `cancel`, and
`commit` together with `cancel` are errors. Point curves (`pointCurve`, `pointCurveRed`,
`pointCurveGreen`, `pointCurveBlue`) are empty or 2–16 finite points in 0–255 with inputs at
least one level apart. Commit dispatches one `filter.cameraRaw` engine command; a failed commit
keeps the dialog open for correction. Nothing else writes document history.

**Opening a raw file.** An interactive open (File › Open, Open Recent, drag and drop, the
command line) of a camera raw developed from its sensor data shows this dialog first, titled
"Camera Raw (name)", with **Open** and **Cancel**, as Photoshop opens raws in Adobe Camera Raw.
`ui.inspect.cameraRaw.openingRaw` is then `{name, path}`. Commit (Open) re-develops the raw when
Temperature, Tint or Exposure changed (as-shot white-balance gains and develop exposure on the
sensor data; without an as-shot white balance, or without the file's bytes, they stay RGB
adjustments), applies the remaining settings as one `filter.cameraRaw` step and leaves the
document unmodified; its result is `{document, redeveloped, filter?}`. Cancel closes the
document. `app.open` and other automation opens never show the dialog. The preference
`rawDefaults.openInCameraRaw` (default `true`) turns it off.

Imported PSD Camera Raw filters whose processing settings are all mapped or neutral use this
same editor. `params.__cameraRawPsd` is reserved import/export metadata: preserve it when editing
stored parameters. Other processing fields or versions remain opaque Photoshop filters. See
[PSD Smart Filters](camera-raw-histogram.md#psd-smart-filters) for the supported settings and export
limits.

The response and `ui.inspect.cameraRaw` contain:

- `histogram`: `source` (`before` | `after`), `size`, `approximate`, 256-bin `red` / `green` /
  `blue`, `samples`, `transparent`, `invalid`, per-channel `underflow` / `overflow`, and exact
  endpoint counters `shadows` (≤0) / `highlights` (≥1). Counts describe the bounded preview
  proxy in its RGB sample domain, not full-resolution or ICC display-gamut statistics.
- `previewRevision` (advances only when the proxy is re-developed), `renderMs`, `histogramMs`
  (CPU only; zero on WebAssembly).
- `curveState` (`selected`, `drag`) and `curveRect: [left, top, right, bottom] | null` (null while
  the Curve section is closed). Changing `set.pointCurve` cancels a stale gesture.
- `scope` (the view state below), `hasScopeSelection`, `vectorscope` (`bins`, `samples`,
  `before`, `selectedRegion`) or null, `scopeMs`, `scopeRevision`, `overlayRevision`.
- `pointerReadout` and `samplerReadouts`: `position`, `space` (`rgb` 0–255 in the preview sample
  space, or `lab` through the document ICC profile → D50), `values`, `alpha`; null on invisible
  pixels.
- `hoverSample`: `position`, `rgb` (histogram domain) and `hueSaturation` (turns, 0–1; only
  while the vectorscope is shown), or null.
- `hoveredZone`, `previewRect`, `scopeRect`, `vectorscopeRect`.
- `view` (`zoom: null` for fit, or a numeric factor where 1 = 100%, `center: [u,v]`,
  `hand`), `zoom` (effective factor, null before layout), `sourceSize`, `viewportRect`.
  At 100%, one source pixel maps to one physical display pixel, including on HiDPI displays.
- `previewApproximate`, `detailPending`, `detailError`: whether the visible image still uses
  the proxy, whether full-resolution refinement is running, and any refinement error.

`params.ui.view` changes navigation only: `zoom: "fit" | 0.0001..=16`, `center: [u,v]`
(finite coordinates in 0..=1, clamped to keep the image within view), `hand: bool`. Fit recentres
and follows window resizing; navigation resets when opening a different Camera Raw dialog.
Invalid mixed requests are atomic, just like scope and filter settings. View requests do not
re-develop the proxy or change filter parameters/history.

With the Zoom tool (Z), click toggles Fit / 100%; click-drag right/left scrubs in/out.
Ctrl-drag (Command on macOS) fits a rectangular region. H selects Hand; Space temporarily pans,
including while placing colour samplers. Alt/Option + wheel zooms at the pointer; an unmodified
wheel pans. Pinch zooms. Ctrl/Command +/- zoom, 0 fits, and Alt/Option + Ctrl/Command + 0 shows
100%; Ctrl/Command+Shift-click also selects 100%. Right-click opens Fit / 100% / preset
percentages. Tool double-clicks fit the image.
Text fields retain their keys and wheel gestures over the settings panel still scroll it.

The proxy remains the fast path while changing settings. Where more source pixels are needed,
Camera Raw lazily refines with the **same engine Camera Raw pipeline** at pixelScale=1 and the
same selection/filter-mask coverage. Native refinement runs off the UI thread (one revision at
a time); stale results are discarded. Only a bounded visible crop is uploaded to the GPU, and
pan/zoom reuse developed pixels. Before and neutral settings read the original pixels directly.
Absurd proxy domains (over 512 MP, including distant sparse off-canvas pixels) are rejected
before reading pixels. Full-resolution refinement is capped at 64 MP to bound the existing full-image engine pipeline;
above that it explicitly reports unavailability and keeps the proxy. Oversized viewport crops
also retain the proxy. Without a browser worker, wasm explicitly retains the filtered proxy
rather than block its UI; Before and neutral settings still crop the original source pixels.
The histogram and vectorscope continue to analyse the bounded proxy; readouts and clipping
warnings use the full-resolution pixels once refinement is visible.

`params.ui.scope` changes presentation only: `shadows` / `highlights` (clipping warnings, U / O),
`lab`, `samplerTool` (S), `vectorscope`, `selectedRegion` (requires a document selection),
`redRight`, `hideSkinLine`, `floating`, `floatingRect: [left, top, right, bottom]` (200×150 to
4096×4096 points), `sample: [u,v] | null`, and the probe list: `samplers: [[u,v], …]` replaces it,
or `clearSamplers: true`, `removeSampler: index` and `addSampler: [u,v]` edit it, applied in that
order (the two forms can't be combined). Coordinates are normalized to the displayed proxy; at
most nine probes. `tone: {zone: "blacks|shadows|exposure|highlights|whites", delta}` adjusts the
same parameter as a histogram drag (`reset: true` sets it to 0); Exposure clamps to ±5 stops, the
others to ±100.

Hover, probe movement, theme changes and panel resizing never re-develop the image; Before/After
and region changes rebuild only the dependent analysis. Display options and the floating panel
geometry persist in preferences `dialogs["filter.cameraRaw.scope"]`; probes and vectorscope
visibility reset when the dialog opens. HDR scopes are not implemented. See
[camera-raw-histogram.md](camera-raw-histogram.md).

### Editing and composing actions

Creating an action scrolls its row into view; newly recorded steps are revealed immediately.
Drag a step above or below another step in the same action to reorder it. Drag an action header
to reorder the action list. The insertion line marks the drop position; dragging near the rows'
top or bottom scrolls the list. Reordering is saved with the actions and does not undo image edits.

While recording, press a function key assigned to another action (or play it from the panel).
The recorder adds **Play Action: <name>** as one step, and the called action still executes.
Playback resolves the name each time, so editing or moving the called action does not freeze or
retarget the caller. Reassigning F6 later does not change an already recorded named call.
Missing actions, recursive calls and nesting beyond 16 levels fail visibly; a child failure stops
the parent before its next step. Every nested command retains the normal automation permission check.
Existing recordings containing expanded commands remain unchanged; remove those steps and record
the named call again if desired.

`ui.inspect.cursorResource` reports the optional local cursor resource from the current viewport's last completed pass, or `null` for original/dynamic/widget cursors. It does not report the operating system’s final pointer appearance.

### Local fonts and favorites

`type.fonts` lists bundled and OS-installed families. `type.importFont` takes
`{"data":"<base64 TTF/OTF/TTC/OTC>"}` (64 MiB maximum) and returns
`{"families":[...],"scope":"process"}`. It registers a local font until Prism exits,
without installing it into the OS or embedding it in documents. The Type picker
provides **Load Font File…** through the native file dialog.

`type.favoriteFont` takes `{"family":"Inter","favorite":true}` (or `false` to
remove it). Favorites persist in `type.favoriteFonts` through preferences and
appear first in both the options-bar and Character-panel font pickers. Clicking
the star keeps the menu open and leaves the document's current font unchanged.

The Type font picker displays Korean family names from the font’s OpenType `name` table when available (typographic family first, legacy family second). It searches both Korean and original names. Commands, document styles, and favorite preferences continue to use the original family identifier; fonts without Korean metadata keep their original display name.

### Installed font catalog and previews

`type.fonts` preserves `families` (or `faces` with `family`) and accepts
`details:true` to add `items` containing `family`, `displayName` and `supportsKorean`.
The family identifier remains the document/favorite key; Korean display names come from
font metadata. Korean support tests the normal face nearest weight 400 against
`가나다라마바사아자차카타파하한글서체견본`.

`ui.set {"typeFontFilter":"all"}` (default) or `"korean"` controls both font menus.
The serialized value is `toolOptions.type_font_filter` in `ui.state`.
Search/filter precede favorite → Korean-capable → remaining family ordering.
Visible rows render exact-face samples without fallback; previews are cached and
invalidated on font import or display-scale changes. macOS discovery includes versioned
MobileAsset Font stores in AssetsV2 and PreinstalledAssetsV2/InstallWithOs.

### Annotation arrow tool

`ui.set {"tool":"arrow","arrow":{"width":3,"headSize":16,"headAngle":60,"rounded":true}}`
selects the straight, open-head arrow in the U tool group. Arrow settings merge atomically;
width is 0.1–1000 px, headSize (each wing’s length) is 0.1–10000 px, headAngle (included angle) is 10–160 degrees, and rounded is a boolean. Omitted headAngle defaults to 60 degrees, including older native files.
The serialized state is `toolOptions.arrow`. Colour uses the current foreground
(`tools.setColors`); drag from tail to head, Shift snaps to 45°, Escape cancels.

`shape.create {"kind":"arrow","from":[20,80],"to":[180,40],"headSize":16}`
defaults to no fill and a 3 px foreground round-cap/round-join stroke.
`shape.edit {"headSize":24,"headAngle":90,"stroke":{"width":5,"cap":"butt","join":"miter"}}`
changes the active arrow. Set both cap/join to `round` for rounded corners.
`shape.info` returns the live arrow geometry and the existing stroke fields.
Native `.prism` files retain live geometry; PSD retains the open vector paths and stroke
as an ordinary editable vector shape. Similarity transforms preserve live arrows;
nonuniform scale/shear and perspective distortion retain vector paths but remove parametric arrow metadata.

Selected live arrows expose canvas handles with Arrow, Move, Path Selection or Direct Selection:
squares move the tail/tip (Shift snaps 45°), circles at wing ends adjust both wing lengths,
and a diamond beyond the first wing adjusts the included angle. Hidden/locked/mask-targeted
layers expose no handles. A Move-tool translation temporarily hides handles until release; direct handle editing stays visible. Dragging previews without changing document history; release or
Enter commits one `shape.edit`, Escape cancels. Viewport/document switches cancel the gesture.
`ui.inspect.arrowHandles` returns document-coordinate handle positions, their ordered roles
(`tail`, `tip`, `length`, `length`, `angle`), live preview geometry and gesture state.
`ui.pointer` drives these same handles, preceding snap and path-node selection.

### Line tips

`ui.set` accepts `lineRoundTips` (boolean, default `false`) for the Line tool.
`shape.create` with `kind: "line"` and `shape.edit` accept `roundTips` (boolean).
`shape.info.live.roundTips` reports the saved setting. Square tips preserve the legacy filled bar;
round tips extend each endpoint by half the line weight. Native documents retain editable tips.
PSD exports rounded lines as ordinary vector paths to preserve their exact geometry.
