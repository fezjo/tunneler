# Proboj

`tunneler-proboj` is the competition front-end of the simulation. Each tank is a
separate process that talks to the server over stdin/stdout. The same binary runs
as the game server under the official Go runner, or starts the bot processes
itself with `--spawn`.

This document is the definitive specification for Proboj match behaviour, fog,
scoring and the protocol. `docs/rules/en.md` is the public-facing rules
page; where it simplifies a detail, this document is authoritative for the
server.
<!-- doc:internal -->
Bots stand alone. Competitors do not get the game source and may use their own
routing instead of the route library, so the bot libraries in `proboj/bots/lib`
depend only on the text protocol, with the route library as an optional extra.
Constants and tables that also exist in the Rust crates are deliberate copies;
do not import them.
<!-- /doc -->

## Your first bot

A bot is a program that reads blocks from stdin and writes blocks to stdout.
Every block is a list of lines ending with a line that is just `.`.

1. The first block is `INIT`. Remember it and do not reply.
2. Every later block is one turn: your view of the game. Read until the `.` line.
3. Answer with `ACTION <move> <fire>`, for example `ACTION ne 0`, then a `.` line,
   and flush. `<move>` is one of `none n ne e se s sw w nw`; `<fire>` is `0` or `1`.
4. Repeat until stdin closes. Always reply, even when your tank is dead.

Never write anything else to stdout; log to stderr. Keep your terrain knowledge
between turns, because `TERRAIN` only sends changes. Each turn has a short time
budget, and a bot that is too slow too often is stopped; see
[Timeouts](#timeouts-and-inactive-tanks). When the deciding round ends you get no
more turns; just keep reading until stdin closes.

Build the server and the scrim tool once:

```
cargo build --release -p tunneler-agent
```

Copy a starter inside `proboj/bots/` and edit it: `pynimal.py` for Python (no
build step) or `cinimal.cpp` for C++ (scrim compiles it with `g++`). Both are
described under [Starter bots](#starter-bots). The copy must stay in that
folder, because it imports the bot library next to it, and scrim only sees bots
listed in `proboj/bots/roster.json`: add an `{id, name, file}` entry for it.
Play your bot against the others with scrim, which plays a series of matches
without the Go runner:

```
./target/release/tunneler-scrim --matches 20 --bots proboj/bots \
  --setup "p p" --no-record
```

`--setup` lists the teams, separated by spaces, with team members separated by
commas. A token is an entrant number or a unique name prefix: `p` matches
`pynimal`. Up to 16 teams, at least two. Each match prints the winner, points and
one row of statistics per bot. See [Scrim series](#scrim-series) for the rest.

To watch a bot in the browser, start the server, open the lobby, and add bots
from `proboj/bots` to a room. The bots run on the server.

## The match

A competition match has one process per tank and two teams. The server splits
the player list in half: the first half is team 0 and the second half is team 1.
The tournament schedules only 1v1 and 3v3. The same bot may appear more than
once, but never on both teams.

The competition preset `proboj` is one round of up to 5000 turns on a 768x384
map. The map is generated once for the match. It contains empty ground, dirt,
rock, base walls and the solid map border; there are no mines, water or lava.
Homebase damage is on. Shots stop on a teammate without hurting it. Each team gets
three respawns per bot, shared by the team: 3 in 1v1 and 9 in 3v3. Both teams
get the same amount.

A team with two or more tanks only brings a tank back while a teammate is alive:
losing the last living tank drops its pending respawns and decides the match. A
dead tank returns at its base after 4 seconds with full energy and shield, and
is invulnerable for 2 seconds.

A bot makes one decision per turn and holds it; turns run at 18 per second.
A held direction moves one world pixel per turn and a bullet moves four pixels
per turn.

The match ends when one team is eliminated. From turn 1500, it is stopped early
as a draw if the last 1000 turns contained no shot that removed shield. At the
5000-turn cap it is also a draw. There is no respawn or kill tiebreak at the
cap.

### Energy, shield and weapons

`energy` and `shield` are integers in `0..1000`; `1000` is full. A tank dies
when either reaches zero.

- Idle drain is about 3 energy per second. Moving and digging cost a little
  more; shooting costs much more.
- Your own base restores about 126 energy and 63 shield per second. An enemy
  base restores about 47 energy per second and no shield.
- A shot removes about 157 shield, roughly 15.7% of a full bar.
- The gun has a two-turn cooldown and at most six bullets in flight.
- Homebase damage warns after ten seconds in your own base, then from fifteen
  seconds drains energy and shield for eight seconds: energy down to half and
  shield down to just above one shot. Ten continuous seconds outside clears the
  meter.

## Score

The server reports one `player score` line per player after the match. The score
is individual. In 3v3 the credited score is 60% your own and 20% from each
teammate; in 1v1 it is your own score. Scores are floored at zero after the 3v3
weighting.

| Component | Points |
| --- | --- |
| Win / draw / loss | 500 / 250 / 0 |
| Kill | 100 |
| Assist | 50 |
| Death | -100 |
| Damage | 1 point per 2% of shield, capped at one shield bar per engagement |
| First enemy base visit | 150 in 1v1, 300 in 3v3 |
| Dirt destroyed | 0.025 per cell |
| Flawless win | 100 |

An assist is credited to another enemy tank that dealt at least one third of a
shield bar to the victim before the killing shot. All components score in a
draw; the match result is simply 250 instead of 500.

Damage points accumulate for the whole match. An engagement between an attacker
and a victim ends when either of them respawns, and the cap of one full shield
bar (50 points) starts over. Points already earned are kept. Energy drain alone
never scores.

Dirt destroyed counts cells dug by the tank itself and cells cleared by its shot
craters and explosions.

## What the bot sees

The bot's view is fully normalized:

- Your team number is `0`; your player number is `0`.
- Every position is relative to the centre of your own base, which is `(0,0)`.
  `x` grows east and `y` grows south. Coordinates can be negative and are not
  bounded by the world size.
- You are not given bot names. Teammates are known by player number. Enemies are
  known by team and player number only.
- All durations are in turns.
- `energy` and `shield` are sent on a `0..1000` scale, where `1000` is full.
- Terrain is simplified to one letter per terrain type.

Every turn, the server sends:

- your team's players, including the dead and respawning ones;
- every player on every team you have discovered, every turn, even when that
  player is not currently inside a pane;
- terrain cells that are new or changed for you;
- bullets inside a pane you share;
- mines the first time you see them;
- messages from your teammates.

Undiscovered teams send no player or terrain information. Bullets and mines are
visible when they enter a shared pane; they do not discover a team by
themselves. Once a team is discovered, its player updates continue every turn,
and enemy position, direction, shield and energy are exact.

Each pane is the same 76x71 window a human player sees. It is centred on a
living tank and clamped to the world. In Proboj the solid map border keeps tanks
away from the edge, so a pane does not clamp in practice. The bot derives a
pane from the tank's position; the pane size is sent once in the initial block.

## Protocol

Every exchange is one block: lines ending in `\n`,
followed by a line containing only `.`. Read stdin until that `.` line. Write the
reply block, then `.` on its own line, and flush.

The server sends one initial block to each bot:

```
INIT 1
SIZE <world_w> <world_h>
VIEW <pane_w> <pane_h>
MAX_TURNS <turn_cap>
BASE 0 0 0
```

`SIZE` is the world size, not a coordinate. `VIEW` is the pane size and is sent
once per match. `BASE 0 0 0` is your own base. The initial block is sent once;
do not reply to it.

Every turn the server sends, in this order:

```
WARN <text>
TURN <turn number, from 1>
ROUND <round number, from 0>
WINS <team0 wins> <team1 wins> [...]
MSG <from player> <text>
RESPAWNS <team0 left> <team1 left> [...]
DISCOVERED_BY <team>
BASE <team> <x> <y>
PLAYER <team> <number> <status> <x> <y> <dir> <energy> <shield> <bullets_available> <bullet_cooldown_turns> <mine> <turns_till_burn_start> <turns_till_burn_reset> <respawn_turns>
BULLET <team> <x> <y> <dir>
MINE <x> <y> <arm_turn>
MINE_EXPLODE <x> <y>
TERRAIN <type> <x>_<y> <x>_<y> ...
```

- `WARN` lines only appear before `TURN`, one per invalid line in the previous
  reply. They are capped per turn.
- `ROUND` and `WINS` appear only on the first turn of a round.
- `WINS` and `RESPAWNS` list every team, discovered or not, in normalized team
  order: your team first, then the other teams. Both are public information.
- `MSG` is the previous turn's messages from teammates.
- `DISCOVERED_BY` goes only to the newly discovered team. `BASE` goes only to
  the discovering team.
- `PLAYER` covers your team every turn and discovered enemy teams every turn.
- `BULLET` lines appear only inside a shared pane.
- `MINE` is sent only the first time you see a mine. `arm_turn` is the remaining
  turns before it arms, or `0` if it is already armed. Mines stacked on one cell
  send one line each.
- `MINE_EXPLODE` is sent when a mine you know about disappears inside a pane you
  share, one line per mine. A mine that disappears outside every shared pane is
  never reported.
- `TERRAIN` carries deltas only. A line carries one terrain type and up to 512
  `x_y` pairs; the server repeats the tag for a large batch.

The reply is:

```
ACTION <movement> <fire>
SAY <number|all> <text>
DBG_PATH_LONG <x> <y> [<x> <y> ...]
DBG_PATH_SHORT <x> <y> [<x> <y> ...]
DBG_TARGET <x> <y>
DBG_POINT <x> <y> <rgba>
DBG_TEXT <text>
TIMING <think_us> <decide_us>
```

A missing `ACTION` means stop and do not fire. `movement` is one of
`none n ne e se s sw w nw`; `fire` is `0` or `1`.

`TIMING` is written by the bot libraries, not by the bot: `think_us` is the time
from receiving the turn block to just before writing the reply, `decide_us` is
the part spent in the bot's own `decide`, both in microseconds. The debug
overlay shows them above the server's own measurement of the reply time.

`ACTION` takes exactly the movement, then the fire value. Any other form is
warned and ignored, so the tank stops and does not fire.

`SAY <number> <text>` sends one message to one teammate. The number is the
target's number in the sender's view. `SAY all <text>` broadcasts to every
teammate. `SAY` text is opaque to the server. The total text of all `SAY`
messages in one reply is capped at 512 bytes of UTF-8, tags and target numbers
excluded. Messages that would exceed the limit are dropped and warned.

Teammates are numbered `1..` in the sender's view; `0` is the sender. A `SAY`
target that is not a teammate is dropped and warned.

Unknown tags warn. Malformed known tags warn and are ignored. A reply block
over 65536 bytes is ignored whole, as if the bot sent no lines.

The `DBG_*` lines fill the host's bot debug overlay. Positions use the same
base-relative frame as every other line. `DBG_PATH_LONG` and `DBG_PATH_SHORT`
append interleaved `x y` pairs; repeating either tag extends that route.
`DBG_TARGET` sets the goal cross. `DBG_POINT` draws one pixel; `rgba` is
`0xRRGGBBAA` in hex or a decimal integer. `DBG_TEXT` adds one text line, in
order. The overlay is replaced every turn: a tag you omit is cleared. The server
keeps at most 256 route points per route, 1024 points and 8 text lines of 120
characters.

### Player numbering

Every bot sees itself as team `0`, player `0`. Its teammates are team `0`,
players `1..` in a stable order. Enemy teams are numbered `1..` in match order;
players within an enemy team are numbered `0..` in that team's stable order.

`MSG` carries the sender's number in the recipient's view. A message from a
teammate is never numbered `0`; `0` is always the recipient.

Proboj matches are always two teams.

### Fields

`status` is `A` alive, `R` respawning, or `D` dead and out of respawns.

`energy` and `shield` are integers in `0..1000`. `1000` is full; `2%` of a
shield bar is `20`. The internal simulation scale is not sent.

`bullets_available` is how many more bullets the tank may fire before reaching
the six-in-flight cap. `bullet_cooldown_turns` is the number of turns until the
gun can fire again, or `0` when ready. Both are sent for every player.

`mine` is `1` while the tank carries a pickup mine, which stops it from firing.
Mines are off in Proboj; the field exists for normal play.

`turns_till_burn_start` is the remaining grace before homebase damage starts,
even while the tank is outside its base. `turns_till_burn_reset` is the
remaining outside turns before the camp meter clears, or `0` while inside. When
homebase damage is disabled, `turns_till_burn_start` is `1000` and
`turns_till_burn_reset` is `0`. Homebase damage is on in Proboj.

`respawn_turns` is the number of turns until a dead tank returns, or `0` while
it stays down.

`dir` is one of `n ne e se s sw w nw`.

### Terrain

| Letter | Terrain | Notes |
| --- | --- | --- |
| `E` | empty | passable, shots pass |
| `D` | dirt | both dirt shades; diggable, shots stop here |
| `S` | stone | rock and other solid stone; blocks tanks and shots |
| `W` | water | all water shapes; blocks tanks, shots pass |
| `L` | lava | all lava shapes; passable, shots pass, drains shield |
| `H` | home | every base wall, regardless of team |

Base walls are all `H`; the `BASE` line tells you which team owns a base. Your
own base is `BASE 0 0 0`. An enemy base arrives in `BASE` when you discover that
team. Cells outside the map are never sent; the visible solid rock border is
ordinary `S`. The internal `Border` sentinel is not sent.

### Warnings

A malformed line in the reply produces a `WARN` line in the next turn's block,
subject to the per-turn warning cap. The bad line is ignored, defaults apply,
and the match continues. Warnings cover:

- unknown tags;
- an `ACTION` that is not exactly a movement token and a `0/1` fire value;
- a `SAY` target that is not a teammate, including the sender itself;
- `SAY` text that would exceed the 512-byte total;
- malformed `DBG_*` coordinates, colours or text;
- too many route points or text lines.

Warnings are capped at 16 per turn so a broken bot cannot flood itself.

## Discovery and fog

At the start, the bot knows neither the terrain nor any enemy position. The first
turn reveals the terrain visible to its whole team, not just its own tank.

A team is discovered when you see:

- any visible part of one of its living tanks, not only the centre pixel;
- any part of one of its base walls;
- any cell one of its tanks first cleared, including dirt cleared by shots or
  explosions.

The first tank to clear a cell is remembered. A cell that is already empty has
no second dig.

Discovery is permanent and team-wide. On first discovery:

- the discovering team receives `BASE <team> <x> <y>`, the discovered base
  centre in the discovering team's frame;
- the discovering team receives the discovered team's historical terrain map,
  plus every team and base that team had already discovered;
- the discovered team receives `DISCOVERED_BY <team>`;
- from then on, the discovering team receives the discovered team's living
  tanks' panes and every player update for that team.

The transferred terrain is the discovered team's remembered map, not a fresh
world snapshot; it can be stale. Sharing is transitive. If team B knew team C,
discovering B also tells you about C, and C receives `DISCOVERED_BY A` when A
learns about it through B. Discovery is not necessarily mutual: the discovered
team is notified, but does not learn the discoverer's base or receive the
discoverer's views.

Teammates always share their panes. Bullet impacts and bullet lines are visible
only inside a shared pane. Rock hides nothing inside a pane.

The historical terrain transfer can be large. The server sends at most 1024
historical cells per team per turn and spreads the rest over later turns; the
discovery itself, `BASE`, `DISCOVERED_BY` and the player updates are sent
immediately. Normal pane deltas are not limited by that cap.

## Timeouts and inactive tanks

Bots this repository starts — the `--spawn` command, scrim, and the bots the
server hosts in a room — share one budget rule. A turn's base budget is the
timeout the host passes: `timeout_ms` under `--spawn` (default 1000 ms), the
scrim timeout (default 100 ms), or 100 ms in a server room. The separate Go
competition runner keeps its own per-language limits, 100 ms for Python and
50 ms for other bots. A reply may arrive later than the base budget, up to a
hard wait: ten times the budget on turn 1, four times on turns 2-50, and twice
after that.

A reply after the hard wait kills the process; its tank stops acting, is not
brought back when it dies and costs its team no respawn, and the match
continues. A reply after the base budget but within the hard wait is a miss, but
it is still used. Misses count from turn 51: five in a row, or more misses than
one in ten turns, kills the process the same way. A new process starts for the
next match.

Every bot gets its view at the same moment and the budget clock starts after the
last view is sent. An extra reply left unread when the next view is sent is
dropped.

## Starter bots

`proboj/bots/pynimal.py` is the Python starter. It explores a ring around its
base, returns to recharge when energy is low, and marks a 7 px radius around
visible enemies as routing danger. It does not shoot.

`proboj/bots/cinimal.cpp` is the C++ starter. It uses the header-only
`proboj/bots/lib/cpp/botlib.hpp` and the Rust planner through `route/capi/`.
Scrim and the lobby compile it with `g++`; the binary is kept in `proboj/.build`
and rebuilt only when the source or a header next to it is newer. For the
official runner, compile it yourself and point the player command at the binary.
The binary loads `libtunneler_route_capi` from `route/capi/`,
`route/target/release/` or `route/target/debug/` under its working directory, or
from `TUNNELER_ROUTE_LIB`.

The shared Python layer is `proboj/bots/lib/py/`: `protocol.py` handles framing
and wire tags, and `botlib.py` provides the base-relative terrain grid, the
route planner, tank footprints and the debug overlay. A bot subclasses
`BaseBot` and implements `decide`. The header-only C++ library is in
`proboj/bots/lib/cpp/`. See `proboj/bots/README.md` for the starter layout and
`proboj/bots/lib/py/README.md` or `proboj/bots/lib/cpp/README.md` for the
library API.

The judge provides the `tunneler_route` planner after submission. Do not include
`route/` in a bot archive. A submitted C++ bot finds the judge's library through
`TUNNELER_ROUTE_LIB` or under `route/` in its working directory. You may modify
`lib/` and include it.

## Scrim series

`tunneler-scrim` plays a lineup of bots over consecutive seeds without the Go
runner. It reads `proboj/bots` in path order, or `roster.json` when present.
Prefixes survive adding bots to the folder; numbers follow the printed order.
Tokens in `--setup` may repeat.

`--matches` sets how many matches to play; seeds increment from `--seed`.
Without `--seed`, the first match draws a random seed. Each match prints the
winner, round wins, points and one row per bot with score, kills, assists,
deaths, shots, hits, dug cells, travelled cells and mine counters. It ends with
wins, win rate, mean score, mean kills and mean deaths. With `--json` stdout
holds only one JSON line per match: `seed`, `winner` (team or null), `rounds`,
`points`, `stats` (one object per slot), `exits` (`slot` and `kind`, one of
`timeout`, `input`, `exited`) and `recording` (path or null). A match that fails
mid-play prints `error` and `exits` instead. Tournament harnesses read this line.

`--record-dir` keeps `.tun` recordings; `--no-record` disables them. The default
recording directory is `proboj/matches`. `--preset` defaults to `proboj`;
`--turns` defaults to 5000 and `--timeout-ms` to 100. `--homebase-damage` is
only needed for the other presets. `--help` lists every argument.

## Running a competition

This section is for the people who run the tournament.

### Spawn mode

`tunneler-proboj --spawn` starts the bots itself. `--player` takes one
`name=command` per tank and the command is run through a shell. The name is for
logs and scheduling; bots never see names. Without `--seed`, the server draws a
random seed and prints it.

```
./target/release/tunneler-proboj --spawn \
  --player 'alpha=python3 proboj/bots/pynimal.py' \
  --player 'bravo=python3 proboj/bots/pynimal.py' \
  --seed 7
```

The full six-player match adds four more `--player` lines.

### Game arguments

Under the Go runner the game arguments are `key=value` lines in the game's
`args` string in `games.json`. `--spawn` takes the same settings as flags
(`--seed`, `--preset`, `--rounds-to-win`, `--turns`, `--timeout-ms`,
`--homebase-damage`); `--help` lists them.

| Key | Default | Meaning |
| --- | --- | --- |
| `seed` | random | Map and match seed. The same seed reproduces the same match. |
| `preset` | `proboj` | `proboj`, `default` or `faithful`. |
| `rounds_to_win` | `1` | Round wins that take the match. `proboj` forces one round. |
| `turns` | `5000` | Turn cap for the whole match. |
| `timeout_ms` | `1000` | Base per-turn budget in `--spawn` mode. |
| `homebase_damage` | `true` in `proboj` | Drain a tank that camps in its own base past the grace. Other presets opt in. |

A value that does not parse, or a number that is zero, ends the match with an
error; an unknown key is ignored with a note on stderr. If no seed is supplied,
the server draws one and logs it. The tournament
scheduler always supplies a seed, so a scheduled match is reproducible. The
scheduler also decides the roster order before handing it to the server; the
public rules describe this as a random division.

### Go runner

The Go runner is a separate program from
[`ksp-proboj`](https://github.com/trojsten/ksp-proboj):

```
git clone https://github.com/trojsten/ksp-proboj
cd ksp-proboj
go build -o runner ./runner
```

The runner supplies `CONFIG` on stdin, the space-separated player list followed
by the `args` lines, and starts the server with no arguments. Run it from the
repository root, because it resolves `server` and every player `command` against
its own working directory:

```
./ksp-proboj/runner -config proboj/config.json -games proboj/games.json
```

`proboj/config.json` points at `./target/release/tunneler-proboj` and
`./proboj/bots/pynimal.py`. The runner creates `proboj/matches/match/`, writes
the player and server logs there, and writes the final scores to `score.json`.
`proboj/games.json` plays one six-player game with `seed=1 turns=5000
preset=proboj`; remove `seed` to let the server draw one.

To enter, change a player's `command` in `config.json` or add a new player, then
list that name in the game's `players` in `games.json`. The order there decides
the teams. Commands in `config.json` are executed directly, not through a shell,
so the bot must be executable; use an absolute path for an interpreter.

The runner does not use the timing in
[Timeouts and inactive tanks](#timeouts-and-inactive-tanks); its per-language
`timeout` setting caps each decision.
