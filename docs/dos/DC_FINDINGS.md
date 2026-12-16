# Decompilation findings

Mechanics read out of the Ghidra decompilation of the original; the generated C
is not part of this repository. Where a value also has an in-game measurement,
that measurement is in `RE_FINDINGS.md`; the two agree.

Function names below are the decompiled ones (`FUN_<seg>_<off>`).

## Match and round loop

- `FUN_1000_2d0b` is a whole **match**, not one round. Its outer loop runs a
  round, tallies the wins (first to **3**), and resets for the next. Per round
  it calls `FUN_1000_24b6`, which puts both tanks on their base centres,
  restores energy/shield to `0x2c88` = **11400**, frees all bullet slots and
  clears the fragment pool.
- The inner loop spins on the BIOS tick at `0040:006c`, so it iterates at
  **~18.2 Hz** — one iteration per tick. A one-pixel step per iteration is
  therefore **~18 px/s**, the figure the movement measurements resolve to.
- The **sound sequencer cursor** is the word at `0x1361b` (frame `-0x26ad`).
  `FUN_1000_0eaa` advances it one slot per call, and the loop calls it **three
  times a frame**, so it runs ~55 steps/s. A capture that reads a 16-bit word at
  `0x1361a` (one byte below the cursor) sees the cursor's low byte as the word's
  high byte, so that word steps by **256 per sequencer step** (~15 000/s). It is
  not a frame clock; the frame is the BIOS tick.
- Each player's energy and shield are capped at **0x2c88 = 11400**.
- A frame, per player: fire, move/dig, energy, low-energy static. Then bullets
  move and draw, both viewports blit, bullets erase, fragments advance, the
  shield bars are patched and the energy bars update (see Dashboard meters).

## Movement, digging and energy

- A frame's candidate position is the tank position plus the held direction's
  one-pixel step (two direction keys = diagonal). `FUN_1000_0f5c`
  (`footprint_hardness`) returns the **hardest** cell under the tank's sprite at
  the candidate, reading `DS:0xa3` for the map value under each sprite pixel
  (`FUN_1000_0f1e`, `FUN_1000_0514`). The move is refused when that hardness is
  `>= 3`, and is skipped when the other tank is within `Distance` 5.
- **Facing changes in two places** (`FUN_1000_2d0b`:128–130 and :153). The
  in-place gate tests the sprite at the **current** position facing the held
  direction; if it holds `< 3`, `facing` changes immediately. The moving block
  tests the sprite at the **candidate** (current + the held one-pixel step):
  hardness `1` digs and leaves `facing` alone, while a clear or masked
  candidate moves and sets `facing` at the new position. The first held frame
  only sets `moving`, so a tap that cannot turn in place does nothing.
- A tank facing along a wall can therefore dig away from it without ever
  turning into it: the in-place gate refuses the turn (the rotated sprite
  overlaps the wall), the held direction digs the bars ahead with the old
  facing, and the move then turns the tank at the cleared position.
- **Hardness** (`DS:0xa3`, indexed by map value): empty `0`, dirt (`6`/`8`) `1`,
  a bullet or fragment (`12`) `2`, base walls (`9`/`10`) `3`, rock (`7`) `4`.
  Hardness `> 2` blocks and plays the blocked sound; `== 1` means "dirt ahead";
  `0` or `2` moves.
- **Dirt ahead (hardness 1):** carve the footprint (`FUN_1000_12c5` clears dirt
  in a three-deep bar in the held directions), energy **-2**, and set the move
  cooldown to `1`. The next frame the cooldown skips the move; the frame after
  the cleared cell is entered. Digging therefore advances **1 px per 3 frames**
  ≈ **6 px/s**.
- **Tunnel (hardness 0 or 2):** move one pixel, energy **-2**. The cooldown set
  by the last dig skips one frame first, so free movement is ≈ **18 px/s**.
- **Fast digging is dirt *masking*, not a cleared path.** The gate takes the
  footprint **maximum**, so one colour-12 cell (hardness `2`) anywhere in the
  footprint raises the max to `2` and hides the dirt (`1`) around it: `h != 1`,
  so the tank moves even though it is still overlapping dirt. A shot's fragments
  (`FUN_1000_1f9c`) paint colour `12` into the cells they pass through every
  frame, keeping a firing tank at tunnel speed while it ploughs through dirt
  (`RE_FINDINGS.md` → Movement speeds: fast digging ≈ free movement ≈ 3×
  digging). Stop firing and those cells revert to dirt-ahead and the tank drops
  to digging speed. A firing tank also moves over dirt-ahead while its barrel's
  next cells are clear, so a shot-free turret in a pre-dug corridor fast-digs
  even with the shot budget spent (`PERSONAL_FINDINGS.md` → Firing while
  moving).
- **Idle drain is unconditional:** energy **-2 per frame** at the top of each
  player's block (≈ -36.5/s). Digging costs -4 on a dig frame and -2 on the
  skipped frame (≈ -61/s); moving costs -4/frame (≈ -73/s). Firing adds
  **-0x3c = 60** per shot, with a one-frame delay between shots. Energy or
  shield below 1 explodes the tank.
- **Base recharge** (each frame): within **15 px** of the own base centre,
  energy **+0x50 = 80** and shield **+0x28 = 40**; within 15 px of the *other*
  base, energy **+0x1e = 30** and no shield. Shield refills only at home.
- **Low-energy static:** below **0xc80 = 3200** energy, `Random(energy) < 0x19`
  (25) starts a `Random(4)`-frame noise burst; below **0x578 = 1400** it is
  `Random(energy) < 0x50` (80) and `Random(5)` frames. The flag makes
  `FUN_1000_0404` blit noise instead of the map.
- **Tanks are solid:** the other tank within 6 px (`Distance`) refuses the move,
  matching the measured 6 px stop.

## Map generation

`FUN_1000_376e` runs before the round, driven from the entry: the entry sets
`DS:0x1323 = -2` and calls it in a loop until the state becomes -1, animating
the drawing. The state lives in `DS` (`0x131d`–`0x132b`), not the round frame.

- **State 1** builds a **472-byte** buffer (values `6`/`8` chosen 50/50 per
  pixel, i.e. **944 dirt pixels**) and copies a per-row random rotation of it
  into rows `y 40..471`, bytes `0x14..0x1ec` = `x 40..983`. That is exactly the
  measured dirt bbox **944x431**.
- **State 2** seeds state 3's two boundary walks at `0x6000` (x = 96).
- **State 3** walks `y 40..471`. Two independent walks give the left edge
  `pos1>>8` and the right edge `0x3ff-(pos2>>8)`; each step adds
  `Random(600)-300` to a velocity, occasionally `±Random(500)`, and the position
  is clamped to `[0x2800,0x6000]` = **x 40..96**. It paints rock on both edges,
  fills the row outside them with rock, and with probability ~2/30 drops a
  **rock blob** (`FUN_1000_3613`, radius 6..27) at `left + Random(140)`.
- **State 4** walks `x 40..983` the same way for the top/bottom edges (velocity
  clamped to `±0x500`, position to the same `[0x2800,0x6000]` = **y 40..96**),
  drops a blob with probability ~2/35, and fills rows 0..39 and 472..511 solid
  rock.
- Simulating the two walks reproduces the rock/dirt split; its edge means land
  within ~20 px of the measured ones (top ~86, bottom ~82, left and right
  ~108), the residual being the Turbo Pascal RNG and the blob placement — a
  faithful port needs the original `Random`. The deep spikes (isolated columns
  reaching y ~240..421) are the state-3 blobs biting into the band. The dirt
  dither is a rotation of one 472-byte pattern per row, not fully independent
  rows.
- **Base centres** (`FUN_1000_23d7`): uniform `x = Random(0x2c0)+0xa0` =
  160..863, `y = Random(0xc0)+0xa0` = 160..351, re-rolled while the pair's
  `Distance` is `< 0x65` = 101. They are stored in the frame at `0x13659`/
  `0x1365b` (x) and `0x1365d`/`0x1365f` (y); the tanks spawn there.

## Bullets

- **Storage.** Each player has **6** slots holding `x`, `y` (16-bit) and a
  direction byte; `x = -1` marks a free slot. They are locals of the round
  routine (`FUN_1000_2d0b`), not data-segment variables — so they will not show
  up as a coordinate word in a RAM dump.
- **Rendered into the map.** A bullet is one pixel plotted into the terrain map
  in colour **12** with a 1 px trail in colour **4** (`FUN_1000_1864` draws,
  `FUN_1000_15fd` erases); nothing bullet-specific touches the CGA surface.
- **Plot order.** Each frame the tank sprites go into the map, then the bullets,
  then the viewports blit; fragments advance after the blit, so the next frame's
  sprites cover them. Bullets are plotted after the sprites, but a shot is never
  *drawn* on a tank: within 3 px of the shooter it is stepped over, and a hit
  removes it before the draw.
- **Motion** (`FUN_1000_1981`): up to **4 pixel steps** per iteration along
  `dx = [0,1,1,1,0,-1,-1,-1]`, `dy = [-1,-1,0,1,1,1,0,-1]` (one pixel per step,
  symmetric). At ~18.2 Hz that is ≈ **73 px/s**. A diagonal shot steps in both
  axes, so it is √2 faster in absolute speed.
- **Fire** (`FUN_1000_171a`): uses the first free of the 6 slots, spawns at the
  tank *centre* with the tank's facing, costs **0x3c = 60** energy, and arms a
  per-player delay so the next shot waits one iteration. The same iteration then
  steps it (`FUN_1000_1981`) before either viewport blits, so a shot is never
  *plotted* on the tank — it first appears at the muzzle, 4 px out.
- **Collision.** After each step the map cell is read (`FUN_1000_0514`); a cell
  that is neither empty (0) nor colour 12 **and is more than 3 px from the
  shooter** is a hit. A closer cell is ignored and the bullet keeps stepping, so a
  shot passes through dirt right in front of its muzzle. A bullet therefore stops
  on dirt (6/8), **rock (7) and base walls (9/10)** past 3 px, and **passes
  through other bullets** (all colour 12).
- **Hit resolution.** An impact damages a tank only when it is **> 3 px from the
  shooter** and within **4 px (8-way `Distance`) of the other tank**: shield
  **−0x700 = 1792**, death below 1. A bullet can never hurt its own tank.

## Fragments

- `FUN_1000_0fd5` spawns a burst: a **count** of particles and a **life** in
  iterations, at a start position with a random ±spread velocity; the pool is
  **30** bursts of 0x147 bytes.
- `FUN_1000_1f9c` advances each particle a pixel per iteration and plots it into
  the map; a particle that meets a non-clearable cell (not 0, 6, 8 or 12) dies.
- Counts / life: terrain impact **7** / 3 iterations; tank hit **20** / 7; the
  death spawns four bursts of **40** / 24, 20, 16, 12.
- The terrain **7** matches the in-game ~6.8 dirt px deleted per shot
  (`RE_FINDINGS.md` → Impact fragments).

## Dashboard meters

- `FUN_1000_21f4` patches one bar of the instrument panel and `FUN_1000_235d`
  is the per-frame tick that drives it. Each player has an energy and a shield
  meter:
  - Energy bar: **yellow** (palette 14) at y **79..82**.
  - Shield bar: **light cyan** (palette 11) at y **90..93**.
  - Both bars run x **22..65** for BLUE and x **102..145** for GREEN (the
    per-player offset is 0x50).
- A meter's drawn length is the **high byte** of its value, i.e. `value / 256`
  (0..44 px = the 44-pixel track). Each meter keeps a "shown" copy four bytes
  after the value (`energy_shown` 0x13411/0x13413, `shield_shown`
  0x13409/0x1340b) holding the length currently on screen. When the high byte
  differs, 21f4 draws the changed run in the bar colour if the bar **grew**, or
  erases it to **black** if it shrank, then copies the value into the shown
  copy. A length of 0 is drawn as 1.
- The **shield** bars are patched directly from the round loop whenever the
  shield changes and is > 0. The **energy** bars are patched by 235d, which
  alternates players on a phase (`0x133ef`, 1..2) — one player's energy bar per
  frame — because energy drains every frame while shield changes rarely. A
  bullet hit sets the phase to 2.

## Sound

The speaker is driven by the runtime's `FUN_16f4_0311`/`033e`; the game's own
sequencer is `FUN_1000_0cc6` (select an effect) and `FUN_1000_0eaa` (play one
step). `SOUND.md` has the driver, the effects and the extracted audio.

- A ring of **256** word slots sits at frame `-0x28ad` (physical
  `0x1341b..0x1361a`); the cursor word at `-0x26ad` (`0x1361b`) is the slot in
  play. `FUN_1000_0eaa` clears the slot it leaves, advances the cursor by one
  (wrapped to a byte), and plays the slot it enters, so a written tone lasts
  exactly one step. `sound_on` is the frame byte `-0x28de` (`0x133ea`).
- `FUN_1000_0cc6(id)` writes frequencies a few steps ahead of the cursor:
  - **0** terrain hit: `cursor+2i` = `0x32 + 0x14i`, i = 1..4 → 70, 90, 110,
    130 Hz.
  - **1** dig: `cursor+1` = 40 Hz.
  - **2** tank hit: four groups of 7 notes at random strides (up to 0x350),
    starting `cursor+1`: `0x28 + 0xfk`, k = 1..7 → 55..145 Hz; then 1000 Hz.
  - **3** death: 0x28 groups of 22 notes at random strides (up to 0x400):
    `(Random(1024) >> 7)*k + 40` → 40..194 Hz; then 1000 Hz.
  - **4** fire: `cursor+1` = 5000 Hz.
  - **5** blocked: `cursor+2i` = 40 and `cursor+2i+1` = 45, i = 1..3.
- Triggers: 4 on firing, 0 on a terrain impact, 2 on a non-fatal tank hit, 3 on
  death, 1 on digging, 5 on a blocked move.

## Title and statistics screen

`FUN_1000_405a` draws the title screen; the entry calls it at start-up and again
after each match (through `FUN_1000_5a7c`). `DS:0x132f` is a vertical origin: 0
for the plain title, **−0x14** after a match, and only the non-zero value adds
the statistics panel under the menu.

- The panel reads the match counters in `DS` (all words, indexed `[p]`, p = 1
  BLUE / 2 GREEN): `0x1264` rounds, `0x1266` BLUE wins, `0x1268` GREEN wins,
  `0x126a` shots fired, `0x126e` hits, `0x1272` dug, `0x1276` travelled, and
  the alive flags `0x127a`/`0x127b`.
- Rows: "Statistics"; BLUE/GREEN column headers (the winner's header colour
  gets **+0x80**); "shots fired", "shots hit", "percent hit" =
  `hits*100 / shots` with shots clamped to 1, "meters dug", "meters travelled";
  and, if the two alive flags differ, "The winner is BLUE/GREEN.".
- "meters" are the raw pixel counters: one dig frame or one move adds **1**.
  They are separate from the 256-units-per-pixel distance counter at `0x12215`.

## Drawing surface, dashboard and bases

- **The screen surface** is the video segment `0xb800` addressed as a 160x100
  4-bit cell buffer with **row stride 0xa0 = 160 bytes**. `FUN_15ea_008e(c, y,
  x)` writes one cell (odd `x` is the high nibble of the byte);
  `FUN_1000_0342(hi, plane, lo, y2, x2, y1, x1)` fills a rectangle with the
  16-bit word `(plane<<12)|(hi<<8)|lo`, one word (two cells) per step, so its
  `x` counts cell pairs (cells `2*x1 .. 2*x2+1`); `FUN_1000_03ce(hi, lo, y, x)`
  sets one such word. `FUN_1000_0342(1,0,0xb0,...)` is the dotted background.
- **Text** goes through the graphics unit: `FUN_16f4_0260` sets the cursor,
  `FUN_175a_16ad/15f2/160b` write a string, `FUN_175a_164f`/`1738` write a
  character/number, `FUN_16f4_02a4` sets the colour. The two cursor
  coordinates are passed in the binary's own order.
- **Dashboard scores** (`FUN_1000_2862`, once per round): clears the top box,
  draws a round box holding "`\xb3 ROUND n \xb3`", prints `BLUE` (colour 9) and
  `GREEN` (colour 10) with the win counts `DS:0x1266`/`0x1268` (`DS:0x1264` is
  the round), then a short six-colour dash animation (`DS:0x62`, delay
  `FUN_16f4_02e9(0x28)`) before the mode set clears it.
- **Instrument-panel legend** (`FUN_1000_1c48`): clears to the dotted
  background, then per player (offset 0 and 0x28) draws the panel body and a
  light/dark bevel in the panel grey — **13** on the MCGA/VGA adapters, **8**
  on CGA (`DS:0x1332` is 2 or 9 for those) — the two recessed black meter
  tracks (energy rows 79..82, shield rows 90..93), and the `E` (yellow 14) and
  `S` (light cyan 11) glyphs at x 10..15 (+2 times the panel offset), y 79..83
  and 90..94.
- **Bases** (`FUN_1000_2634`): for each player, clear a 33x33 interior to empty
  and draw a 35x35 wall ring in the hull colour (9 BLUE / 10 GREEN) with a
  **7 px opening** at the top and bottom centre. Drawn into the terrain map.
- **Viewport blit** (`FUN_1000_0404(noise, dst, row, col)`): copies a **76x71**
  window (38 map bytes per row) from map row `row`, byte column `col`, to
  `0xb800:dst`; map stride 0x200, screen stride 0xa0. When the low-energy
  static flag is set it reads the source from segment 0 at
  `Random(30000)` instead — DOS machine memory, dominated on the original by the
  program's own machine code. Segment 0 has no meaning in the port, so the port
  fills the pane with nibbles drawn from that memory's measured distribution in
  the 16-entry palette.
- **Tank sprite** (`FUN_1000_056b`): blits a 7x7 sprite into the terrain map,
  sprite byte `0x10` transparent, 4bpp packing (row stride 0x400 px).
  `FUN_1000_05f9(orientation, player, y, x)` picks the sprite at
  `DS:0xabc + player*0x188 + orientation*0x31` and blits it centred on (x, y).
  The 8 orientations x 2 players are built by `FUN_1000_0632` from two source
  bitmaps (`DS:0x00` diagonal, `DS:0x31` north) plus their silhouettes.

## End-of-match overview (FUN_1000_2a66)

After a player reaches three wins the round loop calls this. It re-sets the
graphics mode and replaces both viewports with one down-scaled world picture:

- **Sampler:** for `wy` 0..0x48 and `wx` 1..0x90 (145 columns) it plots
  `map_read(wy*7, wx*7)` at cell `(wx+7, wy+5)` — every seventh world pixel,
  so cells x 8..151, y 5..77. Base-wall values (9/10) are drawn as empty;
  everything else (0, 6, 8, 7, 12) is drawn as-is.
- **Bases:** a 5x5 ring in the hull colour around the scaled centre
  `((base_x+3)/7+7, (base_y+3)/7+5)`: side walls at x centre±2 for y
  centre±2, plus pixels at x centre±1 on the top and bottom rows, leaving the
  1 px opening in the middle.
- **"PRESS ANY KEY":** a blue bar (cells x 44..115, y 85..93) and a 5x56
  asterisk bitmap (`'*'` yellow 14, blank blue 1) at DS:0xb4, rows 0x39 apart,
  centred horizontally. Then it blocks on a key and restores text mode.

## Instructions and information screens

`FUN_1000_4b48` (F2) and `FUN_1000_549f` (F3) are text pages. The strings are
the binary's own literals (section headers in colour 11/10, body in 3/14); the
runtime's Write advances the cursor. The instructions end with the control
diagram and the two "digging speed"/"energy cost" paragraphs; the information
page prints the author's address (the Brown University box before 1992, the
Hidden Hill Lane box from 1992, chosen from the system date), then a product
catalogue ("Low-res 16 color graphics" `$6`, "Turbo Pascal 4 LORES unit"
`$16`). `FUN_1000_4638`/`FUN_1000_45f1` add the shared bottom line
"` Press <ESC> for main menu.`".

## Start-up and menu helpers

- **`FUN_1000_0632`** builds two tables once at start-up: the 11x11 8-way
  distance lookup at `DS:0x127c` (`trunc(sqrt(i*i+j*j))`, with the runtime's
  real-number routines), and the tank sprite/orientation table at `DS:0xabc`.
- **`FUN_1000_09b2`** allocates the terrain map: 512 rows of 0x200 bytes,
  storing the far pointers in the table at `DS:0x444`; row 0's pointer is
  copied to `DS:0x438/0x43a` for the sprite blit. A failed allocation raises
  abort code 3.
- **`FUN_1000_0a1c`** prints "(checking...)", scans the loaded image up to
  `DS:0x1317` accumulating runs of printable characters, and sets `DS:0x1319`
  when the total is **0x27a2**. The entry aborts with code 4
  ("This is a bad copy of TUNNELER.EXE") otherwise.
- **`FUN_1000_017c`** is the abort printer installed as the runtime's error
  handler: "Error: " plus a message chosen by `DS:0x1311` (1 unexpected, 2 bad
  video card with the detected adapter, 3 out of memory, 4 bad copy), then
  "Program TUNNELER aborting...".
- **`FUN_1000_0000`** polls the keyboard (BIOS int 16h) during the "world
  ready" wait.
- **`FUN_1000_5a7c`** draws the title, prints "(creating world)" and sets the
  world-gen state `DS:0x1323 = -2`; **`FUN_1000_5a15`** redraws the menu after
  a page; **`FUN_1000_5ad3`** is an empty exit hook.
