# The icon column: how Photoshop does it, and how Prism follows

Observed on Photoshop 2026 (27.4, macOS, Korean UI) on 2026-12-26, on a throw-away workspace
that was deleted afterwards. Sizes are screen points, measured from screenshots (±2 pt).

## What the narrow column is

It is not a separate rail. It is an ordinary **dock column collapsed to icons**, sitting left
of the expanded panel column:

```text
canvas … scrollbar │ « │ »                     │
                   │ ⣿ │ Color | Swatches | …  │
                   │ ⧉ │                       │
                   │ ▶ │ Properties | …        │
                   │ ▬ │                       │
                   │ ── │ Layers | …           │
                   │ ⣿ │                       │
```

- About 36–38 pt wide; icons only. Each panel is one icon (about 28 pt per cell).
- Each **panel group** has its own grip (a row of short vertical lines) and a gap below it.
- The bar on top holds `«` / `»`: expand the whole column, or collapse it again.

## Observed behaviour

| Action | What happens |
|---|---|
| Click an icon | The group opens in a flyout beside the column (about 257 × 389 pt), with **all the group's tabs**, the clicked one selected, `»` and the panel menu on its tab strip, and a grip at the bottom to resize it. The icon gets a darker rounded box. |
| Click elsewhere | The flyout **stays** (Preferences › Workspace › Auto-Collapse Icon Panels is off by default). |
| Window › panel | Opens that panel's flyout. |
| Drag an icon out | It becomes a small **floating icon window** (`×`, `»`, grip, icon), not an expanded panel. The other icons move up. Clicking it opens the panel beside it. |
| Drag a group by its grip | The same, with all its icons stacked. |
| Drag over a gap between groups | A blue horizontal line across the column: a new group there. The dragged window turns translucent. |
| Drag over a group | The group is boxed in blue with its grip row filled: join that group. |
| Release elsewhere | It stays floating. |
| Remove every icon | The column **disappears** and the canvas takes its width. |
| More icons than fit | The column **scrolls** (a thin scrollbar at its right edge). The expanded column beside it squeezes groups to their tab strips. |

Documented by Adobe but not observed here: dragging an icon column's edge wider shows each
panel's name beside its icon; dropping at a column's side edge shows a blue vertical line and
makes a new column; floating windows accept drops the way docked columns do.

## What Prism had wrong

1. A fixed rail of five icons (Properties, Navigator, Color, Layers, History) at the far
   right, outside every column. Photoshop has no such thing; it could not be rearranged,
   emptied or dragged from.
2. No icon column in the default workspace.
3. An icon column was 132 pt wide with names, without grips.
4. The flyout closed on any click outside it.
5. A dragged icon became a full-size floating panel.
6. Dropping onto an icon group could only stack above or below it, never join it.
7. A long icon list was clipped with no way to scroll.

## What Prism does now

- The rail is gone in the Photoshop (Pro) layout. The Studio layout keeps it: that layout is
  Prism's own, and floats Properties.
- The Essentials-style workspaces put an icon column left of the panel column: History |
  Actions | Layer Comps, then Brush Settings | Brushes, then Character | Paragraph. A layout
  saved before this keeps its own arrangement until Window › Workspace › Reset Workspace.
- Brush Settings and Brushes are dock panels: they join tab groups, sit in an icon column, and
  float. The Brush Settings flyout and floating window open wide enough for the section list
  beside the controls; in a dock column the list is stacked above them. Both widths are Prism's
  own numbers, not measured from Photoshop.
- Icon columns are 36 pt with grips per group, resizable to show names, and scroll.
- The flyout stays until its icon or `»` is clicked. Auto-Collapse Icon Panels is now a
  working preference: with it on, a click elsewhere or Esc closes the flyout too.
- Drags from an icon column or icon window stay icons; groups can be joined or stacked with
  the blue box or line; an emptied column disappears.

Still missing next to Photoshop: Prism has no Plug-ins or Comments panels.
