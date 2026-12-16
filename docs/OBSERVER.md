# Observer recordings

A recording is a plain-text `.tun` file holding one or more blocks, each ended by
a final `.`. A bot match is one block; the server and the browser write one block
per round.
The server also sends the block through the Go runner's `TO OBSERVER` channel,
whose terminating `.` ends the block, so `observer.gz` holds the same text with
or without that last line. The importer accepts both.

## Format

One block:

```
OBSERVE 1
INPUT_MODE filter
ROUND <round number>
TANKS <number of tanks>
START <first tick covered>
TICKS <number of ticks covered>
CONFIG <base64 of the pb::Config protobuf bytes>
STATE <base64 of encode_state() at START>
SETUP <key=value> ...   (optional)
NAMES <n> <name> ...   (or NAMES <n>, then one NAME <name> line per tank)
KILLS <n> <tick> <killer> <victim> <mine> ...   (optional)
PLANS <base64 of the pb::BotPlanLog protobuf bytes>   (optional)
SAYS <base64 of the pb::BotSayLog protobuf bytes>   (optional)
INPUTS <base64 of TICKS*TANKS bytes, one button byte per tank per tick>
.
```

`INPUT_MODE filter` is optional. Without it, the recorder's inputs are replayed
with `set_input_direct`, which is right for bots and scripts. The browser writes
`filter` because its human round inputs went through the DOS key filter, so
replaying them uses `set_input`; the server's room recorder writes it too. A
mixed round also writes `DIRECT <mask>`, one bit per tank, for the AI slots that
bypassed the filter; absent, every slot is filtered.

`ROUND` is optional and names the round inside a multi-round match file. Without
it the round is the block's position in the file.

`NAMES` may carry the names on the same line, separated by spaces, or end after
the count with one `NAME <name>` line per tank. The server and the browser write
the second form so a name can contain spaces.

`CONFIG` is the protobuf config the match ran with, encoded the same way as the
browser's start message, so a client can build the match with
`Game.from_config`. Server recordings carry the lobby's tank colours; bot
matches write `0xff`, which tells the client to pick each colour from the tank's
team. `STATE` is the core state at `START`.
`INPUTS` holds each tank's button byte after every tick. Bit 128 marks a seat that
has left the match, from the turn it left: its tank is not brought back when it
dies. `KILLS` is optional: the server, the browser, the Proboj runner and
`tunneler-scrim` add one quadruple per kill for the replay's kill markers.

`PLANS` is optional and holds the bots' debug overlays, written by the Proboj
runner and `tunneler-scrim`. Each `BotPlanLog` entry is a `BotDebug` for one
turn, carrying the turn's first tick and only the bots whose overlay differs
from their previous one. A bot whose overlay is empty has a blank plan, which
clears its drawing. Cells are map cells, already shifted from the bot's
base-relative frame. A bot's plan at tick `t` is its last entry at or before `t`.
Recordings without the line replay without plans.

`SAYS` is optional and holds the teammate messages the runner accepted, one
`BotSay` per message: the first tick of the turn it was sent in, the sending
tank, the receiving tank (absent for `SAY all`) and the text. Messages dropped
for a bad target are not listed. `SETUP` is optional and lists the runner's
arguments (`preset`, `rounds_to_win`, `turns`, `ticks_per_turn`, `timeout_ms`,
`homebase_damage`) as the Proboj runner reads them; the seed is in `CONFIG`. The
viewer shows it as the round title's tooltip. Both lines are written by the
Proboj runner and `tunneler-scrim`.

## Recording

Under the Go runner the server always records the match and sends the block
before `SCORES` and `END`.

To record a match locally, name the file with `--record`:

```
cargo run -p tunneler-agent --bin tunneler-proboj -- --spawn \
  --record match.tun \
  --player "a=python3 proboj/bots/pynimal.py" \
  --player "b=python3 proboj/bots/pynimal.py" \
  --seed 3 --turns 60
```

`tunneler-scrim` records every match into
`proboj/matches/match-<unix ms>-<seed>.tun` and prints the path when the match
ends.

### Server-hosted rooms

The server records every match played in a room it hosts. It watches the room's
authoritative sim: at the start of each round it keeps the state and config, then
appends the inputs it broadcasts every tick. The round is written when it is
decided, or when the host stops the match mid-round, as one block appended to
`match-<unix ms>-<room code>.tun` under `TUNNELER_RECORDINGS` (default
`recordings`). One match is one file. The newest 100000 files are kept; the oldest
are deleted when a match starts a new file. AI and external bot slots are
listed in `DIRECT`.

The server never lists, serves or deletes these files. Collect them from the
directory. Recordings keep the broadcast buttons but not the
per-slot rewind lag, so a round where a client's latency made the server rewind
hits does not replay exactly.

### The browser

After every completed round the browser appends the round to a game it keeps in
IndexedDB (`tunneler-replays`, store `games`). This covers every game its own
player took part in: local splitscreen, server rooms and direct peer rooms. At
most 100 games are kept, the oldest dropped first. `DELETE GAME` removes one and
`CLEAR YOUR GAMES` removes all of them.

## Watching

Open the replay section in the browser client. Imported files appear under
`IMPORTED FILES` and games stored by this browser under `YOUR GAMES`. Each list is
ordered newest first, and each heading folds its list.

Press `IMPORT FILE` (pick one or more recordings) or `IMPORT FOLDER` (pick a
directory of them). A folder contributes files ending in `.tun`,
case-insensitive, plus the runner's `observer.gz`, which the client gunzips.
Unreadable files are skipped. A folder pick keeps each file's relative path, so
several `observer.gz` files from different game folders do not overwrite each
other, and nested folders are included.

The browser keeps the newest 200 imported recordings in its own storage, so they
are still listed after a reload. `CLEAR IMPORTS` removes them. Where the browser
supports the directory picker, the picked folder is remembered and rescanned while
the replay section is open, so recordings written after the pick appear without
importing again; a file whose size and modification time are unchanged is not read
again. If the browser drops the folder permission, press `IMPORT FOLDER` and pick
it again.

The viewer has buttons for play, rewind, speed, single ticks and the previous and
next kill. The backtick key opens the cheat palette over the viewer with the same
actions plus go to a kill, go to a time and skip, and any of them can be bound to a
key in the settings. Toggles show or hide the bots' plans, the player names, the
say bubbles, a zoomed-out view, the live map pane and the full map. `FULLSCREEN`
hides the game list and enters browser fullscreen. `STAR` marks a round with a `*`
in the game list and `NOTE` attaches a line of text to it, shown under the round;
both are kept in the browser, also reachable from the palette, and not shown in
fullscreen. In the Proboj build, and with
`?proboj=1`, names and plans start on, and the zoom and map pane follow the Proboj
settings.

## Sharing with one team

A recording holds every bot's plans and messages. `proboj/replay_filter.py` keeps
only the named bots' `PLANS` and `SAYS` entries and leaves the rest of the block
alone:

```
python3 proboj/replay_filter.py match.tun --keep alpha --keep beta > own.tun
```

The arena API runs the same filter on every replay a contestant downloads, keeping
the bots of the downloading team. A debug line that cannot be parsed is dropped,
as is any line that is not part of the format above. A block whose tank names
differ from the game's keeps no debug output at all.
