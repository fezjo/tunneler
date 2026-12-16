# Python bot library

`botlib.py` is the public facade. A bot subclasses `BaseBot` and implements
`decide()`:

```python
from lib.py.botlib import PRICE_BALANCED, BaseBot

class Bot(BaseBot):
    def decide(self):
        found = self.route((200, 0), price=PRICE_BALANCED)
        if found:
            self.act(self.step_along(found[0]))

Bot().run()
```

- `protocol.py` reads one server block and writes one reply block. It knows
  nothing about strategy.
- `timing.py` records per-phase turn times.
- `botlib.py` keeps the normalized view, terrain, route planner and navigation.
- `pynimal.py` is the Python starter built on these helpers.

`BaseBot` is ordered by job: lifecycle and protocol, output and debug, terrain,
planning, movement, base state, then enemies. Each public method and state field
has a docstring and a type; hover in your editor or run `ty`/`pyright` on your
bot. The shared types are `Pos`, `Dir`, `Move`, `Waypoints`, `Route`, `Cost` and
`Bullet`.

## Units

- Positions are pixels relative to your base centre; `x` grows east and `y`
  grows south.
- `energy` and `shield` are `0..1000`.
- Cooldowns and burn/respawn timers are turns.
- `route` and `window` return `(path, turns, energy)`; `path_cost` returns
  `(turns, energy)`.

## State

`self.me` is your tank. `self.allies` maps teammate number to a tank.
`self.known_enemies` holds every discovered enemy, including dead and
respawning ones. `self.living_enemies` holds the living ones of every
discovered team, whether or not they are inside one of your panes;
`enemies_by_distance()` lists them nearest first. `self.enemy_bases` maps team
number to a base centre. `self.name` is your stable index in your team, the same
for every teammate, for handing out roles.

The server sends every player on every discovered team every turn, so enemy
state is exact: position, direction, shield and energy do not need estimates.

## Planning

`route(goal)` returns a global path and its cost, or `None`. `window(path)`
replans a short local segment. `path_cost(path)` prices an existing path.
`step_along(path)` turns a path into this turn's move.

`window(path, costs=...)` accepts a sparse danger overlay. An entry
`(x, y, extra)` makes entering that cell more expensive; `(x, y, None)` blocks
it. `pynimal.py` marks a 7 px radius around visible enemies as danger.

`can_step` and `can_turn` check tank geometry against known terrain.
`clamp_to_bounds` and `clear_goal` keep goals inside the map and out of walls.

## Timing

`self.timing` has `last`, `mean`, `max` and `max8` for `read`, `parse`, `sync`,
`decide`, `reply` and `turn`. `max8` is the largest of the last eight turns.
Each phase has `start()` and `end()`; `run` brackets the phases.
`self.timing.report()` returns a table. The library adds a `TIMING` line to
every reply with the turn's think and decide times, and the debug overlay shows
them. A bot does not need to do anything for that.

## Messages and debug

`say(text)` sends a message to every teammate; the text of all messages in
one reply is capped at 512 bytes and extra messages are dropped. `self.messages` holds the
previous turn's messages as `(sender_number, text)`.

`dbg_path_long`, `dbg_path_short`, `dbg_target`, `dbg_point` and `dbg_text`
fill the host debug overlay. The overlay is replaced every turn.

## Submission

The route planner wheel is provided by the judge after submission. Do not
include `route/` in a bot archive. You may modify `lib/` and include it.

