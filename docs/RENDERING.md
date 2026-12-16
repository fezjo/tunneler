# Rendering

How the browser client turns a match into pixels. `docs/DESIGN.md` covers what is
drawn; this file covers how it is scaled and composited.

## Views

Everything the game shows during a match is a *view*: one tank's window, one
half of the classic screen, the live map overview. Each view is a canvas of its
own, inside a frame box that the client sizes to the window. Packed views and a
single replay view keep a one-pixel gap to their neighbours and to the frame
edge; the classic screen's halves touch, because they are one picture.

A view shows `viewW x viewH` tiles of the world — the original's 76x71 window,
widened by the zoom cheat and capped to the map — and always the same window as
every other tank view, so a larger view only magnifies it.

The view's bitmap is one pixel per tile, or finer where the art needs it (see
sub-pixel detail below). Its canvas is displayed at its slot in the frame, so the
number of screen pixels per tile is the content size divided by the tile count.
Nothing is stored per tile besides the bitmap pixels themselves.

| view | bitmap | why |
| --- | --- | --- |
| tank window | `viewW x (viewH + 6)`: 76x77 at one pixel per tile, up to eight times that per side with remote interpolation | one pixel per tile plus the 6-row E/S meter strip |
| classic pane | 320x400 (80x100 x 4) | the DOS screen draws its logical pixels on a 4x4 pixel grid and the dither patterns live there; four pixels per DOS pixel keeps them, as far as the screen size allows |
| live overview | 144x72 | the whole map, down-scaled to fit |
| replay | `viewW x (viewH + 6 + 5)` | one pixel per tile, plus the optional input strip |
| capture view | `viewW x viewH` times `tilePx`, plus the chrome rows | see [Capture view](#capture-view) |

When a tank view is displayed smaller than its bitmap (the zoom-out cheat, or a
window too small for the layout), the bitmap shrinks to the size it is shown at
and the renderer samples the map per destination pixel instead of stamping
tiles.

## Sub-pixel detail

A view can draw finer than one pixel per tile. Two functions in
`web/src/layout.ts` carry that, and they answer different questions:

- `bitmapScale` is the *density*: how many bitmap pixels make one view pixel. A
  compact view draws one per tile, raised to the detail factor the caller asks
  for; a classic pane asks for four per DOS pixel. Both are capped by the device
  pixels the view is shown at. The renderer multiplies every drawing coordinate
  by it, and compares it with one to decide whether a view is shown smaller than
  its bitmap and must sample the map instead of stamping tiles.
- `bitmapSize` is the *bitmap*: its width and height in pixels, the view's
  content size times that density, rounded, with the quarter turn swapped. The
  renderer uses it to allocate the bitmap and size the canvas; the tests use it
  to pin each view's resolution.

Three things ask for a detail factor:

- **the classic screen**, always: the DOS screen is 160x100 logical pixels drawn
  on a 4x4 pixel grid, so a classic pane asks for four pixels per DOS pixel and
  its checker, panel dither and glyphs are drawn on that grid. A classic pane's
  density is also capped by the device pixels it is shown at, rounded down: at
  two or three device pixels per DOS pixel it draws that many and resamples the
  4x4 mask; below that it draws one, where the checker collapses to solid black;
- **the debug grid's labels**, while the grid is on: a compact pane asks for
  three bitmap pixels per tile, so a 3x5 font cell is a third of a tile across
  and the labels stay small instead of covering whole tiles. A classic pane
  draws them at its four per DOS pixel, and a pane with remote interpolation at
  eight;
- **a packed pane with remote interpolation**, when the renderer has a remote
  pose: eight bitmap pixels per tile, so a remote tank can be drawn between tile
  centres.

Everything else draws at one pixel per tile. Neither function returns a density
finer than the view is shown at, so a zoomed-out view samples instead of carrying
pixels the screen cannot show, and a finer detail factor only costs drawing work
and memory proportional to its square.

## The frame and the scale

One scale drives everything:

```
availW, availH   the visible box in device pixels (viewport x devicePixelRatio,
                 minus the status bar)
w, h             the layout box in layout units (unit = one small-pane pixel),
                 gaps included
k                = min(availW / w, availH / h)   device pixels per layout unit
frame            w*k by h*k device pixels
view slot        its layout rectangle times k, edges on whole device pixels
view content     the slot inset by PANE_GAP on each side
```

The frame is a plain box; the views are absolutely positioned inside it. A view
slot's edges are rounded from the same expressions for neighbours, so two views
share a slot edge exactly.

`PANE_GAP` is one CSS pixel, resolved to `round(devicePixelRatio)` device pixels
(1 at dpr 1, 2 at dpr 2). Every view that is not part of the classic screen is
inset by it: between two neighbours the frame's black shows through two gaps,
and a lone view is inset from the frame edge as well. The gap is layout, not
content: the bitmap is untouched.

## Knobs

Everything that decides how large a view's pixels are:

| knob | where | what it does |
| --- | --- | --- |
| `VIEW_W`, `VIEW_H` | `layout.ts` | tiles in the world window (the DOS 76x71) |
| `zoom` | the "Zoom out panes" cheat and its "Zoom factor" (2-10) | widens the window, capped to the map |
| `VIEW_METER`, `INPUT_METER` | `layout.ts`, `art.ts` | rows of the E/S strip and the replay input strip |
| `PANE_GAP` | `layout.ts` | gap between views, in CSS pixels |
| `RATIO_MIN`, `RATIO_MAX`, `RATIO_MAX_NUM` | `pack.ts` | how much larger a local pane may be than a remote one |
| `DOS_SCALE` | `layout.ts` | bitmap pixels per DOS pixel; also the classic whole-scale quantum |
| `GRID_DETAIL`, `GRID_STEP` | `art.ts` | debug label detail and grid spacing |
| `OVERVIEW_W`, `OVERVIEW_H` | `layout.ts` | the live overview's bitmap |
| `integerScale` | SETTINGS, the "integer zoom" cheat, `?integer_scale=1` | floors the scale to whole pixels |
| `bitmapScale`, `bitmapSize` | `layout.ts` | per-view bitmap density and size (see sub-pixel detail) |

The box a layout is fitted into and `devicePixelRatio` come from the browser;
`Layout.q` is the ratio denominator `packLayout` chose, which the whole-number
floor uses.

Fractional `k` is normal: tiles are then N or N+1 device pixels, never a
different multiple. That variation is the only resampling in the pipeline.

## Whole-number scaling

`integerScale` (SETTINGS "integer scaling", the cheat "View › Integer zoom",
`?integer_scale=1`) floors the magnification so every view draws identical
squares, and a view takes the largest whole multiple of its bitmap that fits its
inset slot:

- a packed grid floors `k` to a whole multiple of the pane ratio's denominator
  `q`, so every pane's pixels per tile is a whole number, and the packer
  re-runs its ratio search with that whole scale in mind;
- the classic screen floors `k` to a whole multiple of its four-pixel grid, so
  every dither dot is a whole number of screen pixels.

A view's whole multiple must divide its bitmap, so a view that asked for finer
detail is drawn a step smaller than its slot when the density does not divide
the whole scale. Only the debug grid asks for a detail factor on a packed pane,
and it is a debug aid.

The panes carry the gap in their slots, so the whole multiple is chosen from the
inset content: at a whole scale the canvas is exactly its bitmap times the
scale, and the gap costs only its own device pixels, never a resampled pane. The
game is then shown smaller than the window and centred; the price is the
letterboxing, the gain is exact pixels.

## Placement and rotation

Slots are positioned in device pixels and converted to CSS pixels through
`devicePixelRatio`. `viewPlacement` in `web/src/layout.ts` does the arithmetic.
A view is placed in its slot inset by the gap, centred, at the largest whole
multiple of its bitmap that fits.

The classic screen has no gap between its halves, and neither do the two halves
of a face-to-face layout: each pair is one picture, so the halves meet at the
seam.

Rotation is a CSS quarter turn about the canvas centre: the four face-to-face
arrangements turn each player's pane so they read it upright, including its
panel and meters. The bitmap is never rotated by the renderer. A quarter turn of
a pixelated canvas placed on whole device pixels maps a device pixel to a device
pixel, so it stays exact at whole scales.

## What is drawn inside a view

In order, clipped to the view's window:

1. terrain, one block per tile, with liquid animation, stains and the shaded
   table for liquids and team walls;
2. the darkness veil, either dimming still-visible terrain or hiding it;
3. the optional debug grid;
4. bot plans, when shown: each bot's route and debug points as translucent dots
   in its tank colour, in its own pane only;
5. particles (fragments) in bullet red;
6. tanks in team or chosen colours, the viewer's own tank drawn even outside the
   darkness cone;
7. pickups and planted mines, with a burying mine kept out of non-own panes
   under mine secrecy and an armed one blinking for its team in own panes;
8. bullets with their trail, then, when bot plans are shown, a cross on each
   bot's goal in its tank colour, drawn over the tanks in every pane;
9. low-energy static, or the dead tank's crack web over a dimmed static;
10. the meters, or the capture view's chrome.

Latency labels, the plan text, tank names and speech bubbles are not part of a view; see
[The overlay canvas](#the-overlay-canvas).

A view whose tank is dead keeps drawing the world under static, so the player
can watch the round.

## Panels and meters

Two kinds of E/S meter:

- **compact** — two 2-pixel bars in the 6-row strip under the window, yellow for
  energy and cyan for shield. Used by packed views. The strip is cleared to black
  each frame, and each bar cell is one tile wide, which is `k` bitmap pixels.
- **panel** — the classic DOS panel: a 68x25 recessed box with dithered borders,
  a 6x5 E or S glyph and a 44x4 bar. Used by the classic layout, and by
  face-to-face, which is a classic pane per player.

The classic screen is 160x100 logical pixels: two 80x100 halves, each with its
76x71 window at (2,2), its panel at (6,74) and the blue/black checker filling the
rest. 80 is a multiple of the checker's 4x4 grid, so the two halves line up
across the seam. The whole screen's logical resolution is one pixel per tile;
the browser enlarges it once.

## The map overview

The live overview is one more view: a 144x72 bitmap showing the whole map
down-scaled, with each base outlined in its owner's colour and tanks marked.

## The overlay canvas

One extra canvas sits over the frame at the frame's device resolution. It is
not a view and never takes part in layout.

- The "show map overview" cheat hides the views and draws the map on it,
  enlarged to fill the box.
- Latency labels, bot plan text, tank names and speech bubbles are drawn on it in
  screen pixels, each over its own pane and turned with the pane. The canvas is
  cleared every frame and hidden when there is nothing to show. The plan text
  appears only in the bot's own pane. A speech bubble is a message in a white box
  edged in the speaker's colour, above the tank and its name, wrapped to 22
  characters and 3 lines. The replay viewer sets the bubbles from the recording's
  messages.

Detail that is not part of a view, such as text that must stay readable at any
zoom, belongs here.

## Capture view

The rules-page capture tool (`web/src/rules/capture`) draws views with
`DetailRenderer`, a `Renderer` subclass in `detail.ts`. A `DetailView` fixes the tiles shown
(`viewW`, `viewH`), the bitmap pixels per tile (`tilePx`), the heights of the
meter and input strips in bitmap pixels, the gap and optionally a fixed camera.
Views sit side by side and keep the tank window's draw order.

Its chrome replaces the compact meters: below the window, an E bar and an S bar
with their glyphs, each a black bar filled in the meter colour, then a row of
input glyphs. The chrome is drawn at fixed bitmap sizes, not per tile.

## Replay

The replay viewer draws a recorded round the way a match draws it, in its own
frame and views: the same classic screen or packed panes, whichever the round's
tank count calls for. Its views carry the gap like a live match, and a replay of
the classic screen keeps its halves touching.

The viewer shows the buttons each tank held: its views grow by five rows, under
the compact meters or under a classic pane's panel. The between-round best-play
player draws one view with `replayLayout`, following the tank the clip follows.

## Drawbacks of this model

- **Detail is capped by the bitmap.** A view draws one bitmap pixel per tile
  unless it asks for a detail factor, as the classic screen (four per DOS
  pixel), the debug grid's labels (three per tile) and remote interpolation
  (eight per tile) do. A larger factor costs drawing work and memory
  proportional to its square, and the bitmap is never finer than the view is
  shown at, so detail the screen cannot show is not rendered. Detail that is not
  part of a view at all belongs on the overlay canvas.
- **One resample per view.** At a fractional scale a tile is N or N+1 device
  pixels. Whole-number scaling removes it at the cost of area.
- **One canvas per view.** Up to sixteen composited layers, each uploaded per
  frame. The bitmaps are small (76x77), but it is more layers than one canvas.
- **A gap costs a little area.** The layout fit includes the gap, so a tightly
  fitting window can lose a whole scale step to it; the loss is never more than
  the gap around the views.
