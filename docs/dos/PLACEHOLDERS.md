# Simulation placeholders

Values the simulation and client use that are **not measured** from DOS
Tunneler. They live in `crates/tunneler-core/src/` and `web/src/`.

Measured values name their DOS original at the constant and in
`docs/dos/RE_FINDINGS.md`. This file records only what is still a guess, so the
fidelity gaps stay visible.

## Map generation

`map::generate` calls the decompiled DOS generator (`mapgen::classic` → `FUN_1000_376e`,
the decompiled `mapgen.c`), so the dirt shape, the rock blobs and the
dither are the original algorithm rather than a tuned approximation. The one
free choice is the RNG: DOS draws from Turbo Pascal's `Random`, the port from
`Pcg32`, so a seed does not reproduce a specific DOS map, only its statistics
(dirt ~298 k px, ~33 components, ~99.6% main blob). The same substitution maps
the fragment `Random(32)` velocities and the sound effects onto `Pcg32`.

Base placement is measured: centre uniform in x 160..863, y 160..351, rejecting
`Distance < 101` (`FUN_1000_23d7`). At that range `Distance` is
`max(|dx|, |dy|)`, which is what `MIN_BASE_SEPARATION` tests.

Water and lava are modern terrain, so every number is chosen. Each family gets
one puddle per `PUDDLE_AREA` (90 000) px² of world, one lake per `LAKE_AREA`
(260 000), and `RIVERS` (2) meandering rivers, with puddles 3..7 px in radius,
lakes 12..22 and rivers 3..6 (`map.rs`). `LIQUID_BASE_CLEAR` keeps a pool
`2 * BASE_HALF` from a base centre. A bridge is `BRIDGE_HALF` (9) px half-wide
with `BRIDGE_RAILS` (3) px rock rails each side, a `BRIDGE_BOW` (6) px bow, a
`BRIDGE_APRON` (2) px cleared skirt, a `BRIDGE_APPROACH` (8) px reach onto each
bank, a `BRIDGE_ENTRY_HALF` (1) px safe centre line and a 19x11 px landing pad
(`LANDING_HALF` 9, `LANDING_DEPTH` 11), roughly one bridge every
`BRIDGE_SPACING` (150) px of water river (`mapgen/terrain.rs`).

## Mines

A new feature, not in DOS; every number is chosen, not measured. A loose mine
waits in each base's up-left interior corner and reappears 20 s after it is
taken (`mine::PICKUP_RESPAWN_SECONDS`). Any tank that drives over it carries it
and cannot fire. A fire press plants it only where it is more than
`mine::PLANT_ORIGIN_CLEARANCE` px from the base it was taken from (the base
half-size plus five times the mine size); nearer that base, fire does nothing.
Any other base is fair ground outside its walls: fire does nothing within
`mine::PLANT_BASE_CLEARANCE` (the base half-size) of its centre. A cheat-given
mine has no home base and is planted anywhere. A planted mine is
`MINE_SIZE` (5) px across with a `MINE_HITBOX` (3) px trigger, buries over `ARM_SECONDS`
(4), then arms and hides. With `Rules::mine_secrecy` on, a burying mine
is hidden from panes this client does not drive. With
`Rules::mine_hints` on, every 7 s each armed mine gives its team a brief
ping, out of step with the other mines.
Planted mines stay in the dirt between rounds, unless the map is regenerated.
The first tank to touch an armed mine loses half its maximum shield, and the
mine bursts into the death explosion at half the lifetimes (`MINE_LIVES`).

## Tanks and rounds

A short tap only turns the tank, so a fresh turn holds movement for
`TURN_GRACE_TICKS`, about 67 ms (`tank.rs`). The homebase rule is
modern: sitting in the camp zone, the Chebyshev square of
`BASE_CAMP_RADIUS` (19) px around the own base centre, banks time up to
`HOMEBASE_GRACE_SECONDS` (15), and only `HOMEBASE_RESET_SECONDS` (10) clear of
it empties the bank; the cue blinks over the last `HOMEBASE_WARN_SECONDS` (5)
at `HOMEBASE_BLINK_HZ` (4) whole cycles a second. Past the grace the burn
drains the tank over `HOMEBASE_DRAIN_SECONDS` (8) to `HOMEBASE_SHIELD_FLOOR`
(one and a quarter shots) and `HOMEBASE_ENERGY_FLOOR` (half), then holds there.
`BASE_CAMP_RADIUS` reaches 2 px past the wall while recharge stops at
`BASE_RECHARGE_RADIUS`, so that ring punishes without recharging. A respawned
tank ignores bullet and mine damage for `RESPAWN_INVULNERABLE_SECONDS` (2).
Standing on lava takes `LAVA_DRAIN_PER_SECOND`, 3/8 of a full bar each second,
off the shield.

## Bots

`BOT_TURN_TICKS` (4) is the bot command period, four 72 Hz sim ticks, shared by
the Proboj and scrim front-ends (`tuning.rs`).

## Client

The modern palette entries are chosen: `WATER` [0,170,170], `DARK_RED`
[110,0,0] below lava's `BULLET` and `YELLOW`, and the mine's `MINE` [130,44,24]
body with a `MINE_PIN` [70,20,12] centre (`web/src/palette.ts`). The hue table
adds 14 colours after DOS blue and green for teams three and up, dark tones are
`DARK` (0.62), a team's third and fourth tanks take `SECOND_HUES`, and the
fifth and later spawn white (`WHITE_FROM_SLOT` 4).

Unseen terrain is a blue checker veil, `VEIL_DIM` (22% blue) and `VEIL_LIT`
(44%), the outside-cone veil dims at `VEIL_ALPHA` (0.5), and a dead tank's pane
at `DEAD_STATIC_ALPHA` (0.5) (`web/src/render/art.ts`). A stain is the owner's
colour lightened by `STAIN_LIGHT` (0.4) and laid at `STAIN_ALPHA` (0.5). The
debug grid labels draw in `GRID_COLOR` cyan, one line per `GRID_STEP` (10)
tiles at `GRID_ALPHA` (0.4), with `GRID_DETAIL` (3) bitmap pixels per font cell
and a 4x5 glyph (`GLYPH_W`, `GLYPH_H`). The input overlay uses one 5-row glyph
(`INPUT_GLYPH_H`) per `INPUT_STEP` (6) px cell.

Liquid textures are all chosen (`web/src/liquid.ts`): a 4x4 Bayer threshold,
water speckle at 12% + 55% coarse noise, lake blotches at `LAKE_BLOTCH` (10) px,
river flow mixing a 0.5 sine band with 0.5 of 12 px noise, lava cores of
heat³·0.3 yellow over heat²·0.8 bullet over `DARK_RED`, veins above ridge 0.8,
and molten flow at period 3.2, 3 px noise and amplitude 3. A killed tank's pane
cracks use `CRACK_SPOKES` (4, plus 0..2), `CRACK_EPICENTERS` (3) and
`CRACK_LINKS` (2), each epicentre at 0.28..0.72 of the pane with 0..2 kinks
(`web/src/cracks.ts`).

The replay highlight is chosen, not measured (`web/src/replay/replay.ts`):
kills by one tank within `STREAK_SECONDS` (5) form a chain; a clip starts
`BEFORE_SECONDS` (3) before the first kill, ends `AFTER_SECONDS` (2) after the
last, pads to `MIN_SECONDS` (5) and caps at `MAX_SECONDS` (15). A TURNAROUND
badge needs `BRAVE_THRESHOLD` (0.35), LOW HEALTH needs `LOW_SHIELD` (0.25),
POINT BLANK `CLOSE_RANGE` (12) px and LONG SHOT `FIRE_RANGE` (64);
`DISENGAGE_RANGE` (80) px drops an engagement. The between-round screen is
modern: it holds `ROUND_SCREEN_MS` (15 000) ms in all, the last `PRE_ROUND_MS`
(1500) showing the pre-round title, and a fire press skips
`ROUND_SCREEN_SKIP_MS` (1000) ms of the summary (`web/src/match.ts`).
