ONLY EDIT THIS IF YOU ARE REVERSE ENGINEERING THE ORIGNAL DOS GAME!


# Tunneler (DOS) — findings and next steps

Reference material: the original `TUNNELER.COM` (1992) under DOSBox-X, the
authoritative instruction text embedded in the binary (`strings TUNNELER.COM`),
and the author's site and screenshots.

---

## Verified findings (safe to rely on)

### Display
The screen is a native **640x400**; each logical **160x100** cell below covers
**4x4** native pixels (`start_round.world.png` is a 160x100 nearest-cell
down-sample of a 720x400 window and aliases the fine textures away — measure the
textures on a 640/720x400 capture). Layout in logical cells:

| Region | Extent (x, y) |
|---|---|
| background border | x 0..1, 158..159; y 0..1, 73 |
| left viewport (BLUE) | x 2..77, y 2..72 |
| gap | x 78..81 |
| right viewport (GREEN) | x 82..157, y 2..72 |
| dashboard | y 74..98 (panels x 6..73 and 86..153); y 99 background |

The background (everything terrain and the HUD do not cover) and the HUD's
bevel edges are built from two 4x4 sub-cell textures (`#` = foreground):
- `dots` = `...#` / `.#..` / `...#` / `.#..` (25%): blue `(0,0,182)` on black
  fills the whole background, so the border/gap/margins read as blue dots on
  black.
- `checks` = `#.#.` / `.#.#` / `#.#.` / `.#.#` (50%): black on grey.

Dashboard panels (grey body, 68x25 at x 6/86, y 74..98): `dots` in light grey
(154,154,154) on the top row (y 74) and left 2 columns (x 6..7); `checks` in
black on the bottom row (y 98) and right 2 columns (x 72..73). `E` glyph
(yellow) at x 10..15, y 79..83 and `S` glyph (cyan) at x 10..15, y 90..94; both
6x5, `E` = `######`/`#.....`/`######`/`#.....`/`######`, `S` = `######`/`#.....`/
`######`/`.....#`/`######`. Each meter is a recess x 18..69, y 77..84 (energy) /
88..95 (shield): `dots` light-grey on the top row and left 2 columns, `checks`
black on the right 2 columns (x 68..69) and bottom row (y 84 / 95). Inside is a
black track x 22..65 (44 px) filled from the left with the meter's colour —
**energy yellow (14), shield light cyan (11), the same for both players** — by
`value/256`. Measured from a paused frame, the yellow energy fill is exactly
x 22..65, y 79..82, and for GREEN x 102..145; the shield fill is y 90..93. The
game redraws only the changed run, in `FUN_1000_21f4` (see `DC_FINDINGS.md` →
Dashboard meters).

Palette (VGA/MCGA variant the game selects under `svga_s3`), as rendered:
empty/border `(0,0,0)`; dirt `(186,89,4)`+`(195,121,48)`; grey `(101,101,101)`,
light grey `(154,154,154)`; yellow `(243,235,28)`; cyan `(40,243,243)`; BLUE
hull/wall `(44,44,255)`, track `(0,0,182)`; GREEN hull/wall `(0,255,0)`, track
`(0,170,0)`; bullet `(255,52,8)`; impact `(186,0,0)`.

### World and base
- Terrain is per-pixel.
- Base: outer **35x35**, 1 px wall in the player's hull colour, solid left/right
  walls, **7 px opening** centred top and bottom, **33x33** empty interior.
- Both tanks spawn at their base centre: BLUE facing East, GREEN facing West.

### Map storage (RAM)
The terrain is one **1024 x 512** buffer of 4-bit colour indices at linear
`0x15DD0` (`0x15DD0..0x55DD0`). Two pixels per byte, **low nibble = the even/left
x**, row stride **512 bytes** (1024 px). Pixel `(x, y)` (world coords) is byte
`0x15DD0 + y*512 + (x >> 1)`. The buffer is not rotated — `x`/`y` are world
pixels, so a tank coordinate indexes it directly.

Verified against the rendered screen: decoding with low nibble = left makes the
random dirt dither match the viewport pixel-for-pixel (100%); the high-nibble
reading only reaches 74%, and a base off by 48 bytes (= 96 px) does not line the
bases up with the tank coordinates.

| Value | Meaning |
|---|---|
| `0` | empty (tunnels, base interior) |
| `6`, `8` | dirt — independently random per pixel (the dirt dither) |
| `7` | rock; also fills everything outside the dirt band |
| `9`, `10` | BLUE / GREEN base wall |

- Dirt fills rows ~49..446; the rows outside are rock, and rock also forms the
  borders and veins inside. `6`/`8` come out ~50/50 and independent of their
  neighbours, so the dither is a random per-pixel choice made at map generation.
- Digging and the tank's per-frame erase write `0` into this buffer; a dig's RAM
  diff touches exactly these bytes and nothing else except the small state block.
- A viewport is a 76x71 window centred on its tank, so its top-left map pixel is
  `tank - (38, 35)`. The base-wall centre lines up exactly with the tank
  coordinate for both players.

The 16 colours are 6-bit RGB triples at linear `0x11181` (48 bytes, ending right
before the ASCII `"CGA"` at `0x111B1`). Mostly the standard CGA order, with
indices 6, 8, 13 remapped to the terrain colours:

| idx | colour | idx | colour |
|---|---|---|---|
| 0 | black | 8 | dirt dark (186,89,4) |
| 1 | blue (0,0,182) | 9 | blue hull/wall (44,44,255) |
| 2 | green (0,170,0) | 10 | green hull/wall (0,255,0) |
| 3 | cyan (0,170,170) | 11 | light cyan (40,242,242) |
| 4 | red (186,0,0) | 12 | bullet (255,52,8) |
| 5 | magenta (186,0,186) | 13 | rock grey (101,101,101) |
| 6 | dirt light (194,121,48) | 14 | yellow (242,234,28) |
| 7 | light grey (153,153,153) | 15 | white (255,255,255) |

The map stores `6`/`8` for the two dirt shades and `7` for rock; on screen both
dirt shades and rock are drawn solid in their colour (rock = light grey
`(154,154,154)`). Indices 1-5 and 11-15 are palette entries for the tanks,
bullets and dashboard, never terrain.

### Tank footprint (matches `PERSONAL_FINDINGS.md`)
Facing East: hull 10 px, tracks 6 px on each of two rows, barrel 4 px
(`docs/dos/PERSONAL_FINDINGS.md` has the full shape and the diagonal). The
barrel is drawn in the yellow palette entry, not the tank's hull colour.

### Tank position (RAM)
Four 16-bit words per pair; each viewport keeps its own tank at a fixed spot and
scrolls 1:1, so the view shifts by exactly `-Δposition` (verified against the
tank's own base on screen, `exp/successful/exp_pos2.py`, `exp/successful/exp_pos4.py`, `exp/successful/exp_pos5.py`):

| Low | High | Meaning |
|---|---|---|
| `0x13668` | `0x13669` | BLUE x |
| `0x1366A` | `0x1366B` | GREEN x |
| `0x1366C` | `0x1366D` | BLUE y |
| `0x1366E` | `0x1366F` | GREEN y |

`+x` is East (screen right), `+y` is South (screen down). Reading only the low
byte makes the value wrap at 256 and look jumpy; the high byte is what makes it
continuous. BLUE=(652,188) & GREEN=(773,255) in one map, so the world is larger
than 256 in both axes. The byte at `0x13667` stays zero (movement is whole
pixels).

The two **base centres** are four more 16-bit words, confirmed from a paused
dump against the drawn base walls (the tank spawns here and the wall centre
lines up with the value):

| Low | High | Meaning |
|---|---|---|
| `0x13659` | `0x1365A` | BLUE base x |
| `0x1365B` | `0x1365C` | GREEN base x |
| `0x1365D` | `0x1365E` | BLUE base y |
| `0x1365F` | `0x13660` | GREEN base y |

### Vitals (RAM)
Eight 16-bit cells start at `0x13405`. They are four source/copy pairs: the game
refreshes the cell at `+4` from its source, so the copy can lag a frame. Read the
source, not the copy.

| Source | Meaning | Copy |
|---|---|---|
| `0x13405` | BLUE shield | `0x13409` |
| `0x13407` | GREEN shield | `0x1340B` |
| `0x1340D` | BLUE energy | `0x13411` |
| `0x1340F` | GREEN energy | `0x13413` |

Energy and shield both cap at `0x2C88` = 11400, a plain 16-bit count; the
dashboard bar shows `value / 256` (44 px at full). `0x12215` is distance
travelled at 256 units/pixel (digging 38 px writes 9728 there).

Only a bullet hit moves shield: it never leaks while idle and is not drained by
firing. One hit takes 1792 from the target's shield (`0x13407` when BLUE fires at
GREEN, `0x13405` in the reverse), so `11400 / 1792 = 6.36` hits empty it, matching
`PERSONAL_FINDINGS.md`'s "≈6.5 bullets".

Energy drains both while idle and per activity; measured outside the base:

| Activity | raw/s | %/s | seconds to empty |
|---|---|---|---|
| idle | −36.9 | −0.32 | ~309 |
| digging | −61.2 | −0.54 | ~186 |
| moving through a tunnel | −74 | −0.65 | ~154 |
| shooting (held fire) | −590 | −5.2 | ~19 |
| fast digging (dig + fire) | −610 | −5.4 | ~19 |

Base recharge (poke a cell low, sit still; own base): energy `+1600/s` (full in
~7 s), shield `+810/s` (full in ~14 s). Opponent's base: energy `+560/s` (full in
~20 s), shield `+0/s` — shield refills only in the owner's own base. All of these
agree with the approximate times in `PERSONAL_FINDINGS.md`.

### Teleport and memory-write pitfalls
- `SMV <addr> <b0> <b1> ...` writes **all** given bytes. One SMV per coordinate
  (`SMV <low> <lo> <hi>`) writes the whole word; a second SMV at the high byte
  also writes the next coordinate's low byte (e.g. writing at `0x13669` hits
  `0x1366A`, GREEN x).
- An `SMV` line takes at most **~82 payload bytes**; longer lines are silently
  truncated there. Only **one** `SMV` line in a pause reliably lands — extra
  lines issued before the next `RUN` are lost (8 lines of 32 bytes in one pause
  left only ~115 bytes written). Clear memory one ≤80-byte line per `RUN`/pause
  cycle and verify; this is what made early lane-clearing silently fail.
- Coordinate words are consecutive, so writes always land next to another
  player's coordinate. Never assume a byte is free.
- The game erases the tank footprint from the map and redraws the tank once per
  frame at the current cell. A write that lands before that erase can leave the
  previous sprite on screen (a ghost); the tank itself still ends up at the
  target. `Game.teleport` sets both axes in one pause (no target → old → target
  dance), so a ghost is possible after a teleport; the RAM coordinates are the
  reliable reading.
- Erasing writes the tank footprint into the map as empty, so teleporting leaves
  a tank-sized tunnel at the old position — the same tunnel normal movement
  leaves, not an artefact.
- Teleporting into rock, dirt, or outside the drawn map is accepted; the tank
  stands there. Cells are read back exactly afterwards; no rejection or clamp was
  observed.
- `MEMDUMPBIN` only refreshes while the debugger holds the prompt. The dump must
  be taken after `pause()` and before `resume()`, otherwise the file is stale and
  a read returns the previous instant.
- Calling `pause()` while a previous `RUN` is still pending desynchronises
  `Box.paused`, which then silently skips the pause and makes later writes land
  while the emulation runs (they are lost). Call `resume()` before `pause()`.

### Emulator / process
- The frame work sits in a tight loop at `CS=0x0824`, IP `0x341F..0x342E`
  (a CGA pixel writer to segment `0xB800`). The code is Turbo Pascal 4 with
  hand-written assembly far-calling a Pascal runtime in segment `0x75a`; live game
  data sits in that Pascal data segment around `0x13600`.
- Screen and RAM come from the same pause: `drive.capture` (grim, window rect from
  niri) returns the live 160x100 frame at full brightness while the emulation is
  stopped.

### Measured movement and drains
- Fast digging (hold direction **and** fire) east through dirt: **~70 px / 4 s ≈
  17.5 px/s** (`exp/successful/exp_pos5.py`), consistent with the ~40 px / 2 s of `exp/successful/exp_nav1.py`.
- Digging up out of the base: ~38 px / 5 s ≈ 7.6 px/s.
- Energy while firing + fast-digging: **≈ −2.5/s** (44.5 → 0 in ~16.5 s), then the
  tank explodes and **respawns at its own base centre with energy restored to the
  spawn value (44.53)**.

### Shooting (measured, `exp/successful/exp_bullet_speed.py`, `exp_fire.py`)
- Bullet speed **≈ 75 px/s**, i.e. the **4 pixel steps per ~18 Hz frame** of
  `FUN_1000_1981`; the 8 px gap between bullets fired 0.1 s apart is the
  two-frame fire delay. Measured from a 529 px flight, cross-checked against the
  bullet's paused screen positions.
- The timing source `0x1361A` in the harness is **not** the game frame: it is
  the sound-sequencer cursor read one byte low, so it counts **256 per sequencer
  step** (hence ~14 400–15 400 units/s, i.e. ~3 steps per 18.2 Hz frame). A
  bullet's `0x1361A` *delta* is still linear, so the px/s it gives is correct;
  only the "per frame" figure derived from 256/frame is wrong.
- Fire cadence **10.0 shots/s** (one bullet every 0.1 s, i.e. every second
  frame) while the button is held; a single ~0.05 s tap emits exactly one bullet.
- Held-fire energy drain **≈ 599 raw/s** (matches 19 s to empty); **≈ 56 raw
  (0.22 dashboard px) per shot**.
- Up to **6** bullets in flight per player (from the original's instructions; at
  the 8 px spacing six bullets span the 38 px half-viewport).
- The bullet's own RAM record was not found: it is not a moving coordinate word in
  the data segment, so speed/cadence come from paused frames and the frame clock.

### Movement speeds (measured, `exp/successful/exp_move.py`)
- Digging through dirt **6 px/s**; fast digging (direction + fire) **18 px/s**;
  free movement in a dug tunnel **18 px/s** — exactly 3× digging.
- Diagonal (two keys) moves 6 px/s in each axis = **8.5 px/s**, √2 × a cardinal dig.

### World and map generation (measured, `exp/successful/exp_world.py`, `exp_mapgen.py`, `exp_mapshape.py`)
- Terrain is the 1024×512 buffer. The dirt is a **single irregular blob**, not a
  rectangle: its bounding box is **944×431** (x 40..983, y 40..471) but the
  boundary wanders tens of pixels, with narrow spikes and rock inlets. Rock is one
  connected region wrapping the blob (96% of all rock); the blob is 99.6% of all
  dirt. The split is per-map structure, not a per-pixel random field.
- Almost nothing is rock inside the dirt: a few small specks (largest several
  hundred px). Dirt is a random ~50/50 dither of values 6/8, independent per pixel.
- The boundary is a fine random walk: over 25 maps the top edge averaged
  **~86 px** in from y 40, with per-column steps mostly ±1–2 (`|step|` ≈ 1.8;
  ~22 steps >5 and ~13 >10 per map) and isolated columns reaching y ~240–314.
  The profile's Hurst exponent is ≈0.42 and the boundary perimeter ≈12.1×√area.
- The dirt is ~298 k px in ~33 connected components: the main blob is 99.6% and
  the rest small islands (median 1 px, up to ~2800). The dirt also holds ~25
  thin rock veins (median 145 px, largest ~2500, ~6.4 k px total) within a few
  px of the edge. (`exp_mapimage.py`)
- The only empty pixels are the two base interiors (2 × 33 × 33 = 2178).
- Bases are 35×35 with a 33×33 interior. Over 226 maps the base centres fall in
  x 160..861, y 160..351. The minimum is exactly 160 on both axes, so the
  placement rectangle is the 1024×512 map inset by **160 px** — x 160..863,
  y 160..351 (equivalently the dirt region inset 120 px). The two centres are
  **≥ ~110 px apart** (minimum observed 110; unconstrained points in that rectangle
  would sit ~12 px apart, so there is a rejection rule). BLUE always faces East,
  GREEN West.

### Low-energy static and death (measured, `exp/successful/exp_static.py`)
- Rainbow static starts around **14–16% of full energy** (~1600–1800 raw) and its
  frequency rises as energy falls (≈6/30 frames at 12%, 13/24 at 4%).
- At 0 energy the tank explodes and the round ends (see *Death explosion and round
  flow* below): both tanks reappear at their own base centres.

### Impact fragments (measured, `exp/successful/exp_frag.py`, `exp_frag_dir.py`, `exp_frag_grid.py`)
- A bullet stops at the first dirt pixel along the facing; the impact cell itself
  is destroyed only sometimes.
- `exp_frag_grid.py` isolates one shot per fresh central site: the tank is
  teleported in, a 1 px channel is carved from the barrel tip to the wall, and one
  bullet is fired into solid dirt. 30 shots per facing × 8 facings, each at its
  own site so no shot sees an earlier shot's tunnel -- the pattern a terraformed
  11×11 square with a 1 px channel gives, without rewriting the whole map.
- Deleted dirt is **5.7–7.7 px per shot** (mean ≈6.8). Fragments reach at most
  ~3 px sideways/ahead and ~4–5 px diagonally back (a few 5–7 px outliers), with
  almost nothing straight ahead: the reach is short and biased
  **back/sideways**, matching `PERSONAL_FINDINGS.md`. Its prose (6 fragments of
  2–3 px) is consistent with the clearing.
- Pooled facing-relative deleted counts over 240 shots (rows = forward, columns =
  lateral, relative to the collision cell). The lateral-0 column behind the wall
  is the carved channel, empty on purpose, so it cannot be observed:

  | fwd\lat | −4 | −3 | −2 | −1 | 0 | +1 | +2 | +3 | +4 |
  |---|---|---|---|---|---|---|---|---|---|
  | +2 | 0 | 0 | 6 | 5 | 20 | 6 | 14 | 0 | 0 |
  | +1 | 0 | 7 | 16 | 40 | 28 | 49 | 11 | 7 | 0 |
  | 0 | 4 | 2 | 51 | 54 | **122** | 50 | 54 | 5 | 4 |
  | −1 | 0 | 20 | 24 | 131 | 0 | 140 | 32 | 23 | 0 |
  | −2 | 8 | 8 | 61 | 48 | 0 | 59 | 84 | 4 | 9 |
  | −3 | 0 | 21 | 10 | 102 | 0 | 104 | 10 | 29 | 0 |
  | −4 | 3 | 0 | 27 | 7 | 0 | 7 | 36 | 1 | 4 |

  The impact cell (0,0) is destroyed in **122/240 ≈ 51%** of shots; the tunnel
  frontier therefore advances ~0.5 px per shot on average.
- The clearing is **asymmetric up/left vs down/right**: the impact cell is
  destroyed in only ~20–37% of E/SE/S/SW shots but ~53–83% of NE/N/NW/W shots,
  and the crater is longer and jaggier to the up/left. This is the original's bug
  (`PERSONAL_FINDINGS.md`); the remake does not replicate it.

### Death explosion and round flow (measured, `exp/successful/exp_deathcrater.py`, `exp_round.py`)
- A death clears a dirt crater around the death point of ~460–530 px within a
  radius of **~28 px** (three explosions: max 27.6 / 23.3 / 21.0). The areal
  density falls off steeply — most cleared pixels lie at 5–14 px, tapering to
  zero by ~24 px — so the fragments are strongly biased toward short distances.
  Direction is uniform.
- The death ends the round: after **~4 s** both tanks are back at their own base
  centres, facing their default direction, energy reset to the spawn value (when
  BLUE died, GREEN was teleported home and refilled 11.6 → 44.5). The map is not
  regenerated.

### Tank-versus-tank collision (measured, `exp/successful/exp_tankcol.py`)
- The other tank is solid. Driving BLUE straight into GREEN stops it at a **6 px**
  centre distance (barrel tip +3 meets the other's +3); GREEN is not pushed and
  takes no damage.

### End-of-match screens (measured from the author's captures)
Sources: the site's `Tunneler-Map.png` and `Tunneler-Main.png` (640x400 native = 160x100x4 cells).

- **Overview map.** After the third death the two viewports are replaced by one
  down-scaled picture of the whole world, logical **x 8..151** (144 px). The
  vertical extent measures **y 5..77** (73 rows), but the world is 2:1, so the
  intended box is 144x72 (≈1/7.1 of each axis); the extra row is unexplained.
  Rock is a **flat** light grey `(154,154,154)` (not the in-game dither); dirt
  keeps both shades; empty pixels (tunnels, base interiors) are black.
- Each base is a **~5 px outline** in the owner's hull colour (35 px / 7.1),
  with a **1 px gap at the top and bottom centre** — the 7 px openings — and a
  black 3x3 interior. No tanks are drawn on the overview.
- A blue `(0,0,182)` bar **x 44..116, y 85..93** holds "PRESS ANY KEY" in yellow.
- **Statistics page.** The title screen (`FUN_1000_405a`) with a statistics
  panel added: after a match the layout origin shifts up 20 px and the panel
  appears below the menu. `BLUE` and `GREEN` columns hold shots fired, shots
  hit, percent hit, meters dug and meters travelled, and "The winner is
  BLUE/GREEN." when the match was decided. The winner's column header is drawn
  in the highlight colour. The counters live in `DS`; the "meters" are the raw
  pixel counters (one per dig/move frame) — see `DC_FINDINGS.md` → Title and
  statistics screen.
- The down-scale sampler was not measured from RAM (the screen only appears
  after three deaths) but is decoded (`DC_FINDINGS.md` → End-of-match overview):
  every seventh world pixel is sampled (`map_read(y*7, x*7)`) into cell
  `(x+7, y+5)`, base walls are dropped, each base is a 5x5 ring around its
  scaled centre, and "PRESS ANY KEY" is a 5x56 asterisk bitmap on the blue
  bar. This reproduces the observed ring, opening gaps and dirt dither.

### From the binary's own instructions
- BLUE: `W/X/A/D`, `CTRL` fires. GREEN: arrow keys, `ENTER` fires. `F1` start,
  `F2` instructions, `F3` information, `F10` exit. Two direction keys = diagonal.
- First to **3 round wins**; a round ends when a tank blows up (shot or out of
  energy). End of match: overview map, then a stats page (shots fired/hit,
  percent, meters dug/travelled), then the winner.
- "Movement in tunnels is three times as fast as normal digging"; firing while
  moving gives "fast digging".
- Gun points in the last movement direction; energy < digging < shooting cost.

---

## Method

The measurements came from a harness that drives the original under DOSBox-X: it
sends keys to the window, captures the 160x100 frame, and uses the DOSBox-X
debugger to dump and write RAM. The harness and its experiments are not part of
this repository.

Screen and RAM work happen in the **same** (debugger) session, so a pause can
yield a RAM dump and a screen grab of the same instant.

---

## TODO for the next agent

1. **Navigation.** `exp_goto.py` drives the tank to a chosen position using x/y
   feedback; `exp_nav1.py` digs out of the base and east while firing. Reuse
   them as the starting point:
   - Travel fast: hold a direction **and fire** (fast digging), and move
     **diagonally** when both axes are needed.
   - Work in short bursts (~0.5–1 s), read the position (verified cells above),
     detour perpendicular on stall, then resume.
   - **Read x/y as 16-bit words.** Reading only the low byte makes the value wrap
     at 256; that artefact explains the old "x jumped 235 → 9" report.
   - Aim using the two tanks' positions.
2. **Method rule:** verify each result against what is on screen (or have the
   user look). Things that can fake a number: the debugger pausing the emulation,
   the 6-bullets-in-flight cap, a tank being stuck. Do not trust pauses in the
   timing, and confirm an action actually happened (the tank moved / the bar
   changed) before using its number.
3. **Still unmeasured** (taken from the original's prose, not from the game):
   - In-flight bullet cap: "6" is from the instructions; a clean count was never
     obtained because bullets leave the 38 px half-viewport before they bunch.
   - Death explosion fragment *count* (claimed 120): the crater reach and radial
     density are measured, but overlapping fragments cannot be counted from the
     crater.
   - Match flow beyond one round: the ~4 s reset is measured and the best-of-3
     (first to 3 wins) and the title+statistics screen are decoded
     (`FUN_1000_2d0b`, `FUN_1000_405a`), but a full match was not played through
     to watch the screens in order.
   - Static schedule over time (the prose's ~245 s / ~275 s flickers); only an
     energy threshold and a coarse frequency curve were measured.
   - A bullet hitting its own tank, and bullets vs rock/base walls.
