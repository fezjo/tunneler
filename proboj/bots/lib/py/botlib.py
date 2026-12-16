"""Bot helper library for Proboj.

Subclass :class:`BaseBot`, override :meth:`BaseBot.decide`, and call
:meth:`BaseBot.run`::

    from lib.py.botlib import PRICE_BALANCED, BaseBot

    class Bot(BaseBot):
        def decide(self) -> None:
            found = self.route((200, 0), price=PRICE_BALANCED)
            if found:
                self.act(self.step_along(found[0]))

    if __name__ == "__main__":
        Bot().run()

Every turn the library reads the server's view, updates the state fields on
the bot (``me``, ``allies``, ``living_enemies``, ``terrain``, ...), calls
``decide`` once, and sends whatever ``act``, ``say`` and the ``dbg_*`` methods
queued. ``decide`` runs on every turn, also while your tank is dead or waiting
to respawn, so check ``self.me.alive`` first.

Coordinates
    Every position is a ``(x, y)`` tuple of pixels relative to the centre of
    your own base, which is ``(0, 0)``. ``x`` grows east and ``y`` grows south.
    The server never tells you where the base is in the world, and enemy
    positions are in the same frame. A tank's position is the pixel its barrel
    pivots on; its body is a 7x7 sprite around it.

Units
    Time is in turns, 18 per second. ``energy`` and ``shield`` are ``0..1000``;
    a tank dies when either reaches ``0``. A tank moves one pixel per turn on
    open ground, a bullet four; digging is slower.

Terrain
    ``BaseBot.terrain`` maps every cell the server has ever shown you to a
    terrain code (see ``TERRAIN_CODE``). Cells that were never shown are
    missing, and ``terrain_at`` reports them as ``UNKNOWN``. The map changes when
    dirt is dug or shot away; the server reports only the changed cells.

Routing
    ``route`` and ``window`` use the optional ``tunneler_route`` planner, which
    prices every pixel step in time (turns) and energy: walking an open tunnel
    costs 1 turn and 0.35 energy per pixel, digging normally 3 turns and 0.88
    energy, and digging fast 1 turn and 2.98 energy. Both return ``None``
    without the planner, so a bot must cope with that.

The wire format lives in ``lib/py/protocol.py``; this module owns the bot's
state, terrain, planning and navigation. ``docs/PROBOJ.md`` is the full rules.
"""
from __future__ import annotations

import pathlib
import struct
import sys
from collections.abc import Collection, Sequence
from dataclasses import dataclass
from types import ModuleType
from typing import TYPE_CHECKING, NamedTuple

from .protocol import Dir, Move, PlayerUpdate, Pos, Protocol, TurnUpdate
from .timing import BotTiming

if TYPE_CHECKING:
    from tunneler_route import RoutePlanner

for parent in pathlib.Path(__file__).resolve().parents:
    route = parent / "route" / "python"
    if route.is_dir():
        sys.path.insert(0, str(route))
        break
tunneler_route: ModuleType | None
try:
    import tunneler_route
except ImportError:
    tunneler_route = None

__all__ = [
    "BASE_CAMP_RADIUS",
    "BASE_CODE",
    "BASE_HALF",
    "BASE_RECHARGE_RADIUS",
    "DELTA",
    "DIRS",
    "DIRT",
    "DIR_INDEX",
    "EMPTY",
    "FULL",
    "GRID_INSET",
    "HOMEBASE_GRACE_TURNS",
    "HOMEBASE_RESET_TURNS",
    "HOMEBASE_WARN_TURNS",
    "MUZZLE",
    "PRICE_BALANCED",
    "PRICE_FREE",
    "SHAPES",
    "SHOT_DAMAGE",
    "SHOT_ENERGY",
    "SOLID",
    "TERRAIN_CODE",
    "UNKNOWN",
    "VIEW_H",
    "VIEW_W",
    "BaseBot",
    "Bullet",
    "Cost",
    "Dir",
    "Message",
    "Move",
    "Pos",
    "Route",
    "TankState",
    "View",
    "Waypoints",
    "cheb",
]

Waypoints = list[Pos]
"""A route as consecutive pixels, one per step, start and goal included."""

Route = tuple[Waypoints, int, int]
"""``(path, turns, energy)``: a path, the turns it takes (rounded up) and the
energy it burns (``0..1000`` scale, rounded down)."""

Cost = tuple[int, int, "int | None"]
"""A routing overlay entry ``(x, y, extra)``. ``extra`` is added to the price
of entering the cell; ``None`` makes the cell impassable."""

Message = tuple[int, str]
"""``(sender, text)``. ``sender`` is the teammate's number in *your* view."""

View = tuple[int, int, int, int]
"""A pane ``(x, y, w, h)``: top-left corner and size, in pixels."""


class Bullet(NamedTuple):
    """A bullet in flight, as seen inside a pane you share."""

    x: int
    """Base-relative pixel x."""
    y: int
    """Base-relative pixel y."""
    dir: Dir
    """Travel direction. A bullet moves four pixels per turn."""
    team: int
    """Firing team; ``0`` is your own."""


DIRS: list[Dir] = ["n", "ne", "e", "se", "s", "sw", "w", "nw"]
"""The eight directions clockwise from north. ``(i + 1) % 8`` turns 45° right."""

DIR_INDEX: dict[Dir, int] = {d: i for i, d in enumerate(DIRS)}
"""Position of each direction in ``DIRS``; subtract to get a turn amount."""

DELTA: dict[Dir, Pos] = {
    "n": (0, -1), "ne": (1, -1), "e": (1, 0), "se": (1, 1),
    "s": (0, 1), "sw": (-1, 1), "w": (-1, 0), "nw": (-1, -1),
}
"""The one-pixel step ``(dx, dy)`` of each direction."""

MUZZLE: dict[Dir, Pos] = {
    "n": (0, -3), "ne": (2, -2), "e": (3, 0), "se": (2, 2),
    "s": (0, 3), "sw": (-2, 2), "w": (-3, 0), "nw": (-2, -2),
}
"""Offset from the tank position to the barrel tip, where a shot leaves."""

SHAPES: dict[Dir, list[Pos]] = {
    "n": [(-1, 2), (-1, 1), (-1, 0), (-1, -1), (0, 2), (0, 1), (1, 2), (1, 1), (1, 0), (1, -1), (-2, 3), (-2, 2), (-2, 1), (-2, 0), (-2, -1), (-2, -2), (2, 3), (2, 2), (2, 1), (2, 0), (2, -1), (2, -2), (0, 0), (0, -1), (0, -2), (0, -3)],
    "ne": [(0, -2), (-1, -1), (0, -1), (-2, 0), (-1, 0), (1, 0), (2, 0), (-1, 1), (0, 1), (1, 1), (0, 2), (0, -3), (-1, -2), (-2, -1), (-3, 0), (3, 0), (2, 1), (1, 2), (0, 3), (0, 0), (1, -1), (2, -2)],
    "e": [(-2, -1), (-1, -1), (0, -1), (1, -1), (-2, 0), (-1, 0), (-2, 1), (-1, 1), (0, 1), (1, 1), (-3, -2), (-2, -2), (-1, -2), (0, -2), (1, -2), (2, -2), (-3, 2), (-2, 2), (-1, 2), (0, 2), (1, 2), (2, 2), (0, 0), (1, 0), (2, 0), (3, 0)],
    "se": [(2, 0), (1, -1), (1, 0), (0, -2), (0, -1), (0, 1), (0, 2), (-1, -1), (-1, 0), (-1, 1), (-2, 0), (3, 0), (2, -1), (1, -2), (0, -3), (0, 3), (-1, 2), (-2, 1), (-3, 0), (0, 0), (1, 1), (2, 2)],
    "s": [(1, -2), (1, -1), (1, 0), (1, 1), (0, -2), (0, -1), (-1, -2), (-1, -1), (-1, 0), (-1, 1), (2, -3), (2, -2), (2, -1), (2, 0), (2, 1), (2, 2), (-2, -3), (-2, -2), (-2, -1), (-2, 0), (-2, 1), (-2, 2), (0, 0), (0, 1), (0, 2), (0, 3)],
    "sw": [(0, 2), (1, 1), (0, 1), (2, 0), (1, 0), (-1, 0), (-2, 0), (1, -1), (0, -1), (-1, -1), (0, -2), (0, 3), (1, 2), (2, 1), (3, 0), (-3, 0), (-2, -1), (-1, -2), (0, -3), (0, 0), (-1, 1), (-2, 2)],
    "w": [(2, 1), (1, 1), (0, 1), (-1, 1), (2, 0), (1, 0), (2, -1), (1, -1), (0, -1), (-1, -1), (3, 2), (2, 2), (1, 2), (0, 2), (-1, 2), (-2, 2), (3, -2), (2, -2), (1, -2), (0, -2), (-1, -2), (-2, -2), (0, 0), (-1, 0), (-2, 0), (-3, 0)],
    "nw": [(-2, 0), (-1, 1), (-1, 0), (0, 2), (0, 1), (0, -1), (0, -2), (1, 1), (1, 0), (1, -1), (2, 0), (-3, 0), (-2, 1), (-1, 2), (0, 3), (0, -3), (1, -2), (2, -1), (3, 0), (0, 0), (-1, -1), (-2, -2)],
}
"""The pixels a tank covers, as offsets from its position, for each facing.

The body is a 7x7 sprite that changes with the facing, so a tank that fits in a
tunnel facing east may not fit facing north. Includes the barrel; the last
pixel in each list is ``MUZZLE``.
"""

SOLID = {3, 4, 6, 7, 8}
"""Codes a tank cannot enter: rock, border and the three water shapes."""

DIRT = {1, 2}
"""Codes a tank digs through when it moves in: both dirt shades."""

EMPTY = {0}
"""Codes of open floor."""

BASE_CODE = 12
"""First base-wall code. Every code from here up is a solid base wall."""

TERRAIN_CODE = {"E": 0, "D": 1, "S": 3, "W": 6, "L": 9, "H": BASE_CODE}
"""Terrain letters of the wire protocol mapped to the codes ``terrain`` stores:
empty, dirt, stone, water, lava and home (base wall). Stone includes the solid
map border. Proboj maps contain no water or lava."""

VIEW_W = 76
"""Default pane width in pixels; the server's ``VIEW`` line overrides it."""

VIEW_H = 71
"""Default pane height in pixels; the server's ``VIEW`` line overrides it."""

FULL = 1000
"""A full energy or shield bar."""

SHOT_DAMAGE = 157
"""Shield one hit removes (about 15.7% of a bar); six hits kill a full tank."""

SHOT_ENERGY = 5
"""Energy one shot costs, to the nearest unit."""

BASE_HALF = 17
"""Half the side of the square box that bounds a base's walls: the walls lie
within ``BASE_HALF`` pixels of the centre, Chebyshev distance."""

BASE_RECHARGE_RADIUS = 14
"""Chebyshev radius around your base centre in which energy and shield refill, until the
camp drain starts."""

BASE_CAMP_RADIUS = 19
"""Chebyshev radius around your base centre in which time counts as camping."""

PRICE_BALANCED = 2
"""Route price: still fast, but breaks time ties toward less energy, so it
prefers an existing tunnel over digging a new one."""

PRICE_FREE = 1000
"""Route price: least energy, however long it takes. Use it to retreat."""

HOMEBASE_GRACE_TURNS = 15 * 18
"""Turns of camping in your own base before the homebase drain starts."""

HOMEBASE_WARN_TURNS = 5 * 18
"""Length of the warning before the drain starts."""

HOMEBASE_RESET_TURNS = 10 * 18
"""Turns outside the base that clear the camp meter."""

GRID_INSET = 160
"""Distance bases keep from the world edge. It bounds how far from your base
anything can be, and so how large the planner grid has to be."""

UNKNOWN = 255
"""What ``terrain_at`` returns for a cell the server never showed you."""


def cheb(a: Pos, b: Pos) -> int:
    """Return the Chebyshev (king-move) distance between two points.

    It is the number of turns a tank needs to cross between them on open
    ground, because diagonal steps cost the same as straight ones.
    """
    return max(abs(a[0] - b[0]), abs(a[1] - b[1]))


@dataclass
class TankState:
    """One tank, as of the latest turn.

    The server sends every tank of your team and of every discovered enemy team
    on every turn, so these values are exact and current, not estimates.
    """

    name: str
    """``"self"`` for your tank, otherwise ``"team:number"``: ``"0:2"`` is
    your teammate 2, ``"1:0"`` is player 0 of enemy team 1. Used as the key of
    ``living_enemies`` and ``known_enemies``."""
    alive: bool
    """``True`` only while the tank plays. A tank waiting to respawn and one that
    is out for good are both ``False``; tell them apart with ``respawn``."""
    x: int
    """Base-relative pixel x of the tank centre."""
    y: int
    """Base-relative pixel y of the tank centre."""
    dir: Dir
    """The way the tank faces; its gun points there."""
    energy: int = 0
    """``0..1000``. Digging, moving and shooting spend it; bases refill it."""
    shield: int = 0
    """``0..1000``. A hit removes ``SHOT_DAMAGE``."""
    cooldown: int = 0
    """Turns until the gun can fire again; ``0`` when it is ready."""
    mine: bool = False
    """Whether the tank carries a pickup mine, which stops it from firing.
    Mines are off in Proboj."""
    respawn: int = 0
    """Turns until a dead tank returns at its base; ``0`` when alive or when no
    respawn is left."""
    bullets_available: int = 6
    """How many more bullets it may fire before reaching the cap of six in
    flight."""
    burn_start: int = 0
    """Turns of camping still allowed in the camp zone (``BASE_CAMP_RADIUS``)
    before homebase damage starts. It only goes down inside the zone and holds
    its value outside until the meter clears. ``0`` while the drain is on,
    ``1000`` if homebase damage is off."""
    burn_reset: int = 0
    """Turns outside the base still needed to clear the camp meter; ``0`` while
    inside or when nothing is banked."""
    identity: int = 0
    """Stable index among your team, ``0..n-1``, the same in every teammate's
    view. Set for you and your allies; ``0`` for enemies."""

    @property
    def pos(self) -> Pos:
        """The tank centre as an ``(x, y)`` tuple."""
        return (self.x, self.y)


def _player(p: PlayerUpdate) -> TankState:
    """Convert a protocol player line into a ``TankState``."""
    return TankState(
        name=f"{p.team}:{p.number}",
        alive=p.alive,
        x=p.x,
        y=p.y,
        dir=p.dir,
        energy=p.energy,
        shield=p.shield,
        cooldown=p.cooldown,
        mine=p.mine,
        respawn=p.respawn,
        bullets_available=p.bullets,
        burn_start=p.burn_start,
        burn_reset=p.burn_reset,
    )


def _planner_map(tiles: bytes | bytearray, w: int, h: int) -> bytes:
    """Serialize the terrain grid and tank shapes into the planner's dump format."""
    data = bytearray(b"TUNMAP01")
    data += struct.pack("<IIiiii", w, h, 0, 0, 1, 1)
    data += bytes(tiles)
    for d in DIRS:
        pixels = SHAPES[d]
        data += struct.pack("<I", len(pixels))
        for px, py in pixels:
            data += struct.pack("<bbB", px, py, 0)
    return bytes(data)


class BaseBot:
    """Base class for a bot: state tracking, routing helpers and I/O.

    Override :meth:`decide`. Everything else is ready to use: the state fields
    below are refreshed before each ``decide`` call, and the methods read them.
    Fields and methods starting with an underscore are internal.
    """

    name: int
    """Your index among your team, ``0..n-1``, the same for every teammate and
    fixed for the match (equal to ``me.identity``). Teammates are sorted by
    spawn position on turn 1. Use it to hand out roles without messaging. Not to
    be confused with ``me.name``, which is the text ``"self"``."""
    team: int
    """Always ``0``: every bot sees its own team as team 0."""

    turn: int
    """Current turn, counted from ``1``; ``0`` before the first block."""
    round: int
    """Current round, counted from ``0``. Proboj plays a single round."""
    wins: list[int]
    """Round wins per team, yours first. Empty until the first turn."""
    respawns: int
    """Respawns your whole team still has, shared by all its tanks."""
    max_turns: int
    """The match ends in a draw at this turn at the latest (5000 in Proboj)."""

    world_w: int
    """World width in pixels."""
    world_h: int
    """World height in pixels."""
    view_w: int
    """Width of the pane each tank sees, in pixels."""
    view_h: int
    """Height of the pane each tank sees, in pixels."""
    bounds: list[int]
    """``[x0, x1, y0, y1]``: the base-relative box that holds the whole world
    wherever your base is, accurate once the first turn has run. It is the world
    size less ``GRID_INSET``, because a base is never nearer than that to an
    edge."""
    origin_x: int
    """Planner x of your base; add it to a base-relative x to get a planner x."""
    origin_y: int
    """Planner y of your base; add it to a base-relative y to get a planner y."""
    grid_w: int
    """Planner grid width, in cells; ``0`` until the first turn."""
    grid_h: int
    """Planner grid height, in cells; ``0`` until the first turn."""

    me: TankState
    """Your own tank. Always present; while dead it holds the server's current
    report (``alive`` false, ``respawn`` counting down), so check ``me.alive``."""
    allies: dict[int, TankState]
    """Your teammates by their number in *your* view (``1..``), dead and
    respawning ones included. Use ``ally.identity`` for the number that every
    teammate agrees on."""
    living_enemies: dict[str, TankState]
    """Living enemies of every discovered team, keyed by ``name``, wherever they
    are: a discovered team is reported in full every turn, not only the tanks
    inside your panes. Empty until you discover a team."""
    known_enemies: dict[str, TankState]
    """Every enemy ever discovered, dead and respawning ones included, keyed by
    ``name``. Kept between turns, so it grows."""

    bullets: list[Bullet]
    """Bullets of every team, yours included, that are inside a pane you share.
    Rebuilt every turn."""
    messages: list[Message]
    """What teammates said last turn, as ``(sender, text)``; ``sender`` is the
    teammate's number in your view (a key of ``allies``). Rebuilt every turn."""
    views: list[View]
    """The pane ``(x, y, w, h)`` of every living tank on your team, yours
    included, and of every discovered enemy. Rebuilt every turn; handy for tracking which
    ground was recently in sight."""
    enemy_bases: dict[int, Pos]
    """Base centre of each discovered enemy team, by team number."""
    base_boxes: dict[int, list[int]]
    """``[x0, x1, y0, y1]`` bounding box of each discovered enemy base's walls."""
    terrain: dict[Pos, int]
    """Terrain code of every cell the server has shown you so far. A missing
    key means unknown. Updated in place as tunnels are dug."""
    camp_turns: int
    """Turns of camping your tank has banked inside the camp zone
    (``BASE_CAMP_RADIUS``), ``0..270``. The drain starts at
    ``HOMEBASE_GRACE_TURNS``. Not updated while your tank is dead."""
    outside_base_turns: int
    """Turns your tank has been outside the camp zone since it left, while the
    camp meter is still running down. ``0`` inside the zone and once the meter
    has cleared at ``HOMEBASE_RESET_TURNS``. Not updated while your tank is
    dead."""

    planner: RoutePlanner | None
    """The route planner, built on the first turn; ``None`` before that and for
    good when ``tunneler_route`` is not installed. It keeps its own copy of
    the terrain, updated every turn."""
    max_prices: int
    """How many distinct route prices keep cached data in the planner. Raise it
    when a bot alternates between more than three prices."""
    tiles: bytearray | None
    """The terrain grid the planner was built from, row-major in planner
    coordinates, taken on the first turn. It is not updated afterwards; use
    ``terrain``."""

    timing: BotTiming
    """Per-phase turn timings; see ``BotTiming``."""
    last_decision_ms: float
    """Milliseconds the previous ``decide`` took."""

    _identified: bool
    _identities: dict[int, int]
    _dig_cells: list[Pos]
    _stone_cells: list[Pos]
    _move: Move
    _fire: bool
    _says: list[str]
    _dbg: list[str]

    def __init__(self) -> None:
        """Create an empty bot. Subclasses call ``super().__init__()`` first."""
        self.name = 0
        self.team = 0
        self._identified = False
        self._identities = {}

        self.turn = 0
        self.round = 0
        self.wins = []
        self.respawns = 0
        self.max_turns = 5000

        self.world_w = 768
        self.world_h = 384
        self.view_w = VIEW_W
        self.view_h = VIEW_H
        self.bounds = [-607, 607, -223, 223]
        self.origin_x = 0
        self.origin_y = 0
        self.grid_w = 0
        self.grid_h = 0

        self.me = TankState("", True, 0, 0, "e")
        self.allies = {}
        self.living_enemies = {}
        self.known_enemies = {}

        self.bullets = []
        self.messages = []
        self.views = []
        self.enemy_bases = {}
        self.base_boxes = {}
        self.terrain = {}
        self.camp_turns = 0
        self.outside_base_turns = 0

        self.planner = None
        self.max_prices = 3
        self.tiles = None
        self._dig_cells = []
        self._stone_cells = []

        self.timing = BotTiming()
        self.last_decision_ms = 0.0

        self._move = "none"
        self._fire = False
        self._says = []
        self._dbg = []

    def run(self) -> None:
        """Play the match: serve the protocol on stdin and stdout.

        Call it once, last. It reads the initial block, then for every turn
        applies the server's update, calls :meth:`decide` and sends the reply.
        It returns when the server closes stdin, which is the end of the match.
        Nothing else may print to stdout; use :meth:`log`.
        """
        protocol = Protocol()
        init = protocol.read_init()
        if init is None:
            return
        self.world_w, self.world_h = init.world_w, init.world_h
        self.view_w, self.view_h = init.view_w, init.view_h
        self.max_turns = init.max_turns
        while True:
            self.timing.read.start()
            update = protocol.read_turn()
            self.timing.read.end()
            if update is None:
                break
            self.timing.turn.start()
            self._begin_turn()
            self.timing.parse.start()
            self._apply_turn(update)
            self.timing.parse.end()
            self.timing.sync.start()
            self._sync_planner()
            self.timing.sync.end()
            self.timing.decide.start()
            self.decide()
            self.timing.decide.end()
            self.last_decision_ms = self.timing.decide.last
            self.timing.reply.start()
            self._reply(protocol)
            self.timing.reply.end()
            self.timing.turn.end()

    def _begin_turn(self) -> None:
        """Clear everything that only lasts one turn."""
        self.living_enemies = {}
        self.bullets = []
        self.messages = []
        self.views = []
        self._move = "none"
        self._fire = False
        self._says = []
        self._dbg = []

    def _apply_turn(self, update: TurnUpdate) -> None:
        """Fold one parsed server block into the bot's state and terrain."""
        self.turn = update.turn
        if update.round is not None:
            self.round = update.round
        if update.wins is not None:
            self.wins = update.wins
        if update.respawns is not None:
            self.respawns = update.respawns[0]
        self.messages = update.messages
        for line in update.warnings:
            self.log(line)

        players = []
        for p in update.players:
            player = _player(p)
            if p.team == 0:
                if p.number == 0:
                    self.me = player
                    self.me.name = "self"
                else:
                    self.allies[p.number] = player
            else:
                name = f"{p.team}:{p.number}"
                self.known_enemies[name] = player
                if player.alive:
                    self.living_enemies[name] = player
            players.append(player)

        for b in update.bullets:
            self.bullets.append(Bullet(b.x, b.y, b.dir, b.team))

        updates = []
        for team, x, y in update.bases:
            if team == 0:
                continue
            self.enemy_bases[team] = (x, y)
            self.base_boxes[team] = [
                x - BASE_HALF,
                x + BASE_HALF,
                y - BASE_HALF,
                y + BASE_HALF,
            ]

        for terrain in update.terrain:
            code = TERRAIN_CODE.get(terrain.kind)
            if code is None:
                continue
            for x, y in terrain.cells:
                old = self.terrain.get((x, y))
                if old != code:
                    self.terrain[(x, y)] = code
                    updates.append((x, y, old, code))

        if not self._identified:
            team = [self.me] + list(self.allies.values())
            team.sort(key=lambda tank: (tank.x, tank.y))
            for index, tank in enumerate(team):
                tank.identity = index
            self.name = self.me.identity
            self._identities = {
                number: ally.identity for number, ally in self.allies.items()
            }
            self._identified = True
        else:
            self.me.identity = self.name
            for number, ally in self.allies.items():
                ally.identity = self._identities.get(number, 0)
        self.views = [
            (
                p.x - self.view_w // 2,
                p.y - self.view_h // 2,
                self.view_w,
                self.view_h,
            )
            for p in players
            if p.alive
        ]
        for x, y, old, code in updates:
            self._apply_terrain(x, y, old, code)
        self._flush_terrain()
        if self.me.alive:
            self.camp_turns = max(0, HOMEBASE_GRACE_TURNS - self.me.burn_start)
            self.outside_base_turns = (
                max(0, HOMEBASE_RESET_TURNS - self.me.burn_reset)
                if self.me.burn_reset
                else 0
            )

    def _sync_planner(self) -> None:
        """On the first turn, build the terrain grid and the planner on it.

        The grid spans every cell a tank can reach, centred on your base. Cells
        not yet seen start as dirt, which is what unexplored ground is treated
        as, and a three-cell rock border closes the edge.
        """
        if self.tiles is not None:
            return
        inset = min(GRID_INSET, max(0, min(self.world_w, self.world_h) // 2 - 1))
        self.origin_x = self.world_w - 1 - inset
        self.origin_y = self.world_h - 1 - inset
        self.grid_w = 2 * self.origin_x + 1
        self.grid_h = 2 * self.origin_y + 1
        self.bounds = [
            -self.origin_x,
            self.origin_x,
            -self.origin_y,
            self.origin_y,
        ]
        tiles = bytearray([1]) * (self.grid_w * self.grid_h)
        for y in range(3):
            tiles[y * self.grid_w:(y + 1) * self.grid_w] = b"\x04" * self.grid_w
            tiles[(self.grid_h - 1 - y) * self.grid_w:(self.grid_h - y) * self.grid_w] = b"\x04" * self.grid_w
        for y in range(3, self.grid_h - 3):
            row = y * self.grid_w
            tiles[row:row + 3] = b"\x04\x04\x04"
            tiles[row + self.grid_w - 3:row + self.grid_w] = b"\x04\x04\x04"
        for (x, y), code in self.terrain.items():
            gx, gy = self.to_planner_xy((x, y))
            if 0 <= gx < self.grid_w and 0 <= gy < self.grid_h:
                tiles[gy * self.grid_w + gx] = code
        self.tiles = tiles
        if tunneler_route is not None:
            self.planner = tunneler_route.RoutePlanner(
                _planner_map(tiles, self.grid_w, self.grid_h),
                max_prices=self.max_prices,
            )
        else:
            self.log("tunneler_route is not installed; route() returns None")

    def _apply_terrain(self, x: int, y: int, old: int | None, code: int) -> None:
        """Queue one changed cell for the planner: newly open or newly solid."""
        if self.planner is None:
            return
        gx, gy = self.to_planner_xy((x, y))
        if not (0 <= gx < self.grid_w and 0 <= gy < self.grid_h):
            return
        cell = (gx, gy)
        if code in EMPTY and (old is None or old in DIRT):
            self._dig_cells.append(cell)
        elif (code in SOLID or code >= BASE_CODE) and (old is None or old in EMPTY or old in DIRT):
            self._stone_cells.append(cell)

    def _flush_terrain(self) -> None:
        """Hand the queued cell changes to the planner in two batches."""
        if self.planner is None:
            return
        if self._dig_cells:
            self.planner.update_terrain_dig_keep_blocks(self._dig_cells)
            self._dig_cells.clear()
        if self._stone_cells:
            self.planner.update_terrain_stone(self._stone_cells)
            self._stone_cells.clear()

    def _reply(self, protocol: Protocol) -> None:
        """Send this turn's action, messages, debug lines and timing."""
        timing = self.timing
        think_us = round((timing.parse.last + timing.sync.last + timing.decide.last) * 1000)
        decide_us = round(timing.decide.last * 1000)
        protocol.reply(
            self._move,
            self._fire,
            self._says,
            [*self._dbg, f"TIMING {think_us} {decide_us}"],
        )

    def decide(self) -> None:
        """Choose this turn's action. Override this.

        Called once per turn after the state is updated, also when your tank is
        dead. Finish well inside the turn budget (100 ms for Python under the
        official runner); a bot that is late too often is stopped. Call
        :meth:`act` to move or fire; a turn without an ``act`` call stands
        still. The default does that.
        """
        self.act()

    def act(self, move: Move = "none", fire: bool = False) -> None:
        """Set this turn's move and trigger. The last call in a turn wins.

        Args:
            move: A direction to move in, or ``"none"`` to stand still. Moving
                into dirt digs it, which is slower than walking and costs more
                energy. A tank that cannot rotate in place where it stands
                moves or digs in the requested direction instead; check
                :meth:`can_turn`.
            fire: Whether to hold the trigger. The gun fires only when
                ``me.cooldown`` is ``0``, ``me.bullets_available`` is above
                ``0`` and the tank carries no mine; each shot costs
                ``SHOT_ENERGY``.
        """
        self._move = move
        self._fire = bool(fire)

    def say(self, text: str) -> None:
        """Send a message to every teammate; they read it next turn in ``messages``.

        Line breaks become spaces. All texts of one turn together may hold 512
        UTF-8 bytes; a text that would exceed that is dropped silently, as are
        empty ones. Messages go to teammates only, never to yourself or to
        enemies.
        """
        self._says.append(text)

    def log(self, text: str) -> None:
        """Print one line to stderr, which the host keeps as the bot's log.

        Never ``print`` to stdout: it carries the protocol, and stray output
        breaks the reply.
        """
        print(text, file=sys.stderr, flush=True)

    def dbg_path_long(self, path: Waypoints) -> None:
        """Draw a long route on the debug overlay, such as a global plan.

        A path of more than 64 points is thinned to about 64, so a coarse
        outline is enough. Call again to extend the same line.
        """
        if len(path) > 64:
            step = len(path) // 64 + 1
            path = list(path[::step]) + [path[-1]]
        self._dbg.append("DBG_PATH_LONG " + " ".join(f"{x} {y}" for x, y in path))

    def dbg_path_short(self, path: Waypoints) -> None:
        """Draw a short route on the debug overlay, such as a local window.

        Meant for the detail next to you, where ``dbg_path_long`` holds the
        outline. A path of more than 128 points is thinned to about 128.
        """
        if len(path) > 128:
            step = len(path) // 128 + 1
            path = list(path[::step]) + [path[-1]]
        self._dbg.append("DBG_PATH_SHORT " + " ".join(f"{x} {y}" for x, y in path))

    def dbg_target(self, pos: Pos) -> None:
        """Mark your current goal with a cross on the debug overlay."""
        self._dbg.append(f"DBG_TARGET {pos[0]} {pos[1]}")

    def dbg_point(self, x: int, y: int, rgba: int = 0xFF0000FF) -> None:
        """Draw one pixel on the debug overlay.

        Args:
            x: Base-relative pixel x.
            y: Base-relative pixel y.
            rgba: Colour as ``0xRRGGBBAA``; the default is opaque red.
        """
        self._dbg.append(f"DBG_POINT {x} {y} {rgba}")

    def dbg_text(self, text: str) -> None:
        """Add one line of text to the debug overlay, cut to 120 characters.

        Line breaks become spaces. The overlay shows at most eight lines.
        """
        text = text.replace("\r", " ").replace("\n", " ")
        self._dbg.append(f"DBG_TEXT {text[:120]}")

    def terrain_at(self, x: int, y: int) -> int:
        """Return the terrain code at a cell, or ``UNKNOWN`` if never shown."""
        return self.terrain.get((x, y), UNKNOWN)

    def is_solid_at(self, x: int, y: int) -> bool:
        """Whether a cell blocks tanks: rock, water, border or a base wall.

        Unknown cells count as passable, so a plan can cross unexplored ground
        and be corrected when the real terrain arrives.
        """
        code = self.terrain_at(x, y)
        if code == UNKNOWN:
            return False
        return code in SOLID or code >= BASE_CODE

    def is_dirt(self, x: int, y: int) -> bool:
        """Whether moving into a cell digs, which it does for unknown cells too."""
        code = self.terrain_at(x, y)
        return code == UNKNOWN or code in DIRT

    def is_empty(self, x: int, y: int) -> bool:
        """Whether a cell is known open floor. Unknown cells are not."""
        return self.terrain_at(x, y) in EMPTY

    def clamp_to_bounds(self, x: int, y: int, margin: int = 8) -> Pos:
        """Pull a point inside ``bounds``, keeping ``margin`` pixels from its edge."""
        return (
            max(self.bounds[0] + margin, min(self.bounds[1] - margin, x)),
            max(self.bounds[2] + margin, min(self.bounds[3] - margin, y)),
        )

    def _standable(self, x: int, y: int, clearance: int = 3) -> bool:
        """Whether no known solid cell lies within ``clearance`` of a point."""
        for dy in range(-clearance, clearance + 1):
            for dx in range(-clearance, clearance + 1):
                if self.is_solid_at(x + dx, y + dy):
                    return False
        return True

    def clear_goal(self, x: int, y: int, search_radius: int = 8) -> Pos | None:
        """Return the point nearest ``(x, y)`` where a tank fits, or ``None``.

        The point is first clamped into ``bounds``. If a tank cannot stand there
        (known rock, water or wall within three pixels), square rings of growing
        radius up to ``search_radius`` are searched and the first free point is
        returned, so the result is within about ``search_radius`` of the request.
        ``route`` calls this on its goal.
        """
        x, y = self.clamp_to_bounds(x, y)
        if self._standable(x, y):
            return (x, y)
        for r in range(1, search_radius + 1):
            for dy in range(-r, r + 1):
                for dx in range(-r, r + 1):
                    if max(abs(dx), abs(dy)) != r:
                        continue
                    p = (x + dx, y + dy)
                    if self._standable(*p):
                        return p
        return None

    def to_planner_xy(self, p: Pos) -> Pos:
        """Convert a base-relative point to planner grid coordinates.

        Only needed when you call ``self.planner`` directly; every method of
        this class takes and returns base-relative points.
        """
        return (p[0] + self.origin_x, p[1] + self.origin_y)

    def from_planner_xy(self, p: Pos) -> Pos:
        """Convert planner grid coordinates back to a base-relative point."""
        return (p[0] - self.origin_x, p[1] - self.origin_y)

    def _pocket(self, goal: Pos, reach: int = 60, cap: int = 800) -> bool:
        """Whether ``goal`` lies in a small enclosed pocket of known rock.

        Floods the non-solid cells around it; reaching ``reach`` pixels away or
        more than ``cap`` cells means it is open ground.
        """
        seen = {goal}
        stack = [goal]
        while stack:
            x, y = stack.pop()
            for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                p = (x + dx, y + dy)
                if p in seen or self.is_solid_at(*p):
                    continue
                if cheb(p, goal) > reach or len(seen) > cap:
                    return False
                seen.add(p)
                stack.append(p)
        return True

    def route(
        self,
        goal: Pos,
        price: int = PRICE_BALANCED,
        start: Pos | None = None,
        weight: int = 4,
    ) -> Route | None:
        """Plan a path across the whole map to a goal.

        The goal is moved to the nearest standable point first (see
        :meth:`clear_goal`), so the path may end a few pixels away from it.
        Unknown ground counts as dirt and is dug through. A long route costs
        more than a window, and the first one at each price the most: plan now
        and then, follow the path every turn, and refine locally with
        :meth:`window`.

        Args:
            goal: Target, base-relative.
            price: How much energy is worth against time. ``0``
                minimises turns, ``PRICE_FREE`` minimises energy, and any value
                in between trades them off. Digging fast is only considered at
                33 or lower. Using more than ``max_prices`` different prices
                makes routing slow.
            start: Where to start; your position by default.
            weight: Search greediness. ``1`` returns the best route; larger
                values plan faster and may return a somewhat costlier one.

        Returns:
            ``(path, turns, energy)``, or ``None`` when there is no planner, no
            standable point near the goal, the goal sits in a sealed pocket, or
            no route exists. ``path`` runs from ``start`` to the goal one pixel
            per step.
        """
        if self.planner is None:
            return None
        cleared = self.clear_goal(*goal)
        if cleared is None or self._pocket(cleared):
            return None
        start = start or self.me.pos
        found = self.planner.route(
            self.to_planner_xy(start), self.to_planner_xy(cleared), price, weight
        )
        if found is None:
            return None
        path, turns, energy = found
        return ([self.from_planner_xy(p) for p in path], turns, energy)

    def window(
        self,
        global_path: Waypoints,
        price: int = PRICE_BALANCED,
        radius: int = 96,
        start: Pos | None = None,
        weight: int = 1,
        costs: Sequence[Cost] = (),
    ) -> Route | None:
        """Replan the next stretch of a route exactly, optionally around dangers.

        Searches a ``radius`` box around you and picks the cell of
        ``global_path`` inside it that gives the cheapest way to follow the rest
        of the path. The result is a detour that rejoins the path, not a path to
        the final goal. With ``costs`` it stops before an expensive area even if
        the goal lies inside it; with no costs it ends on the goal when the goal
        is inside the box. Use it every turn to steer around enemies, where
        ``route`` is too slow.

        Args:
            global_path: A path from :meth:`route`.
            price: As in :meth:`route`.
            radius: Half the side of the search box, in pixels.
            start: Where to start; your position by default.
            weight: As in :meth:`route`; the default is exact.
            costs: Sparse overlay of ``(x, y, extra)``. ``extra`` is added to the
                price of entering that cell, or ``None`` to forbid it. Keep it to
                the cells that matter: every entry is a lookup.

        Returns:
            ``(path, turns, energy)`` of the local stretch only, or ``None``
            when there is no planner, ``global_path`` is empty or no way is found.
        """
        if self.planner is None or not global_path:
            return None
        start = start or self.me.pos
        route = [self.to_planner_xy(p) for p in global_path]
        if costs:
            mapped = []
            for x, y, cost in costs:
                gx, gy = self.to_planner_xy((x, y))
                mapped.append((gx, gy, cost))
            found = self.planner.window_costs(
                self.to_planner_xy(start),
                price,
                route,
                radius,
                mapped,
                weight,
            )
        else:
            found = self.planner.window(
                self.to_planner_xy(start),
                price,
                route,
                radius,
                weight,
            )
        if found is None:
            return None
        path, turns, energy = found
        return ([self.from_planner_xy(p) for p in path], turns, energy)

    def route_valid(self, path: Waypoints) -> bool:
        """Whether every step of a path is still passable.

        Check it before following an old path: a newly discovered rock or wall
        can invalidate it. ``False`` also when there is no planner or no path.
        """
        if self.planner is None or not path:
            return False
        return self.planner.route_valid([self.to_planner_xy(p) for p in path])

    def path_cost(self, path: Waypoints, price: int = PRICE_BALANCED) -> tuple[int, int]:
        """Price an existing path as ``(turns, energy)``.

        Returns ``(0, 0)`` when there is no planner or the path is empty.
        """
        if self.planner is None or not path:
            return (0, 0)
        return self.planner.path_cost([self.to_planner_xy(p) for p in path], price)

    def set_max_prices(self, n: int) -> None:
        """Set how many distinct route prices keep cached data.

        Routing with more prices than this rebuilds the cache on every switch
        and becomes slow. The default of 3 covers the three ``PRICE_*`` values.
        """
        self.max_prices = n
        if self.planner is not None:
            self.planner.set_max_prices(n)

    def can_step(self, pos: Pos, d: Move, ignore_tanks: bool = False) -> bool:
        """Whether a tank at ``pos`` can move one pixel in direction ``d``.

        Checks the tank's body, facing ``d`` at the new position, against known
        solid terrain and, unless ``ignore_tanks``, against living teammates and
        enemies. Dirt does not block, because a tank digs through it, and
        unknown cells count as free. ``"none"`` is never a step.
        """
        if d == "none":
            return False
        dx, dy = DELTA[d]
        return self._sprite_clear((pos[0] + dx, pos[1] + dy), d, ignore_tanks)

    def _overlaps_tank(self, pos: Pos, d: Dir, ignore_tanks: bool) -> bool:
        """Whether a body at ``pos`` facing ``d`` overlaps a living tank."""
        if ignore_tanks:
            return False
        for t in list(self.allies.values()) + list(self.living_enemies.values()):
            if not t.alive:
                continue
            if cheb(pos, t.pos) > 6:
                continue
            pixels = {(t.x + qx, t.y + qy) for qx, qy in SHAPES[t.dir]}
            if any((pos[0] + px, pos[1] + py) in pixels for px, py in SHAPES[d]):
                return True
        return False

    def _sprite_clear(self, pos: Pos, d: Dir, ignore_tanks: bool = False) -> bool:
        """Whether a body at ``pos`` facing ``d`` touches no solid cell or tank."""
        for px, py in SHAPES[d]:
            if self.is_solid_at(pos[0] + px, pos[1] + py):
                return False
        return not self._overlaps_tank(pos, d, ignore_tanks)

    def can_turn(self, pos: Pos, d: Move) -> bool:
        """Whether a tank at ``pos`` can face ``d`` without moving.

        The rotated body may clip a wall that the current facing misses, which
        is why a tank in a tight tunnel cannot always turn. Other tanks count as
        obstacles. ``"none"`` is never a turn.
        """
        if d == "none":
            return False
        return self._sprite_clear(pos, d)

    def is_digging(self, pos: Pos, d: Move) -> bool:
        """Whether a step from ``pos`` in direction ``d`` would dig.

        True if any pixel of the body at the new position lands on dirt or on
        unknown ground. Digging is slower than walking, so this tells you a
        route is about to slow down.
        """
        if d == "none":
            return False
        dx, dy = DELTA[d]
        for px, py in SHAPES[d]:
            if self.is_dirt(pos[0] + dx + px, pos[1] + dy + py):
                return True
        return False

    def step_along(self, path: Waypoints) -> Move:
        """Return the move that follows ``path`` from where you are.

        Finds your position on the path, or the nearest point of it if you were
        pushed off, and steps to the next point. If that step is blocked, for
        example by a tank, or the path does not continue by single pixels, it
        falls back to :meth:`best_step_toward` the path's end, which is greedy
        and can wedge in a dead end, so replan when the path stops matching
        reality. Returns ``"none"`` for an empty path or at its end.

        Pass the result to :meth:`act`; this method does not move anything.
        """
        if not path:
            return "none"
        if path[-1] == self.me.pos:
            return "none"
        at = None
        for i, p in enumerate(path):
            if p == self.me.pos:
                at = i
                break
        if at is None:
            at = min(range(len(path)), key=lambda i: cheb(path[i], self.me.pos))
        if at + 1 >= len(path):
            return self.best_step_toward(path[-1])
        nxt = path[at + 1]
        want = None
        for d in DIRS:
            if (self.me.x + DELTA[d][0], self.me.y + DELTA[d][1]) == nxt:
                want = d
                break
        if want is not None and self.can_step(self.me.pos, want):
            return want
        return self.best_step_toward(path[-1])

    def best_step_toward(self, goal: Pos, avoid_dirs: Collection[Dir] = ()) -> Move:
        """Return the open move that ends nearest ``goal``, with no lookahead.

        Ties go to the move that keeps your facing, which saves a turn. It never
        plans around walls, so it can oscillate in front of one; use it for the
        last few pixels or as a fallback, not as a navigator.

        Args:
            goal: Target point.
            avoid_dirs: Directions never to return.

        Returns:
            A direction, or ``"none"`` when every move is blocked.
        """
        best: tuple[tuple[int, bool], Dir] | None = None
        for d in DIRS:
            if d in avoid_dirs or not self.can_step(self.me.pos, d):
                continue
            dx, dy = DELTA[d]
            dest = (self.me.x + dx, self.me.y + dy)
            key = (cheb(dest, goal), d != self.me.dir)
            if best is None or key < best[0]:
                best = (key, d)
        return "none" if best is None else best[1]

    def in_own_base(self, pos: Pos | None = None) -> bool:
        """Whether a point (default: you) is where your base recharges you."""
        return cheb(pos or self.me.pos, (0, 0)) <= BASE_RECHARGE_RADIUS

    def in_camp_zone(self, pos: Pos | None = None) -> bool:
        """Whether a point (default: you) counts toward the camp meter.

        The zone is a little larger than the recharge area, so you can be
        camping without being recharged.
        """
        return cheb(pos or self.me.pos, (0, 0)) <= BASE_CAMP_RADIUS

    def inside_base_walls(self, pos: Pos | None = None, center: Pos = (0, 0)) -> bool:
        """Whether a point (default: you) is within a base's wall box.

        Args:
            pos: The point; your position by default.
            center: The base centre; your own base by default. Pass an entry of
                ``enemy_bases`` to test an enemy base.
        """
        return cheb(pos or self.me.pos, center) <= BASE_HALF

    def camp_warning(self) -> bool:
        """Whether homebase damage is near: the warning phase has begun.

        True from ten seconds of camping until the meter clears, which is when
        leaving the base for a while is worth it.
        """
        return self.camp_turns >= HOMEBASE_GRACE_TURNS - HOMEBASE_WARN_TURNS

    def enemies_by_distance(self) -> list[TankState]:
        """Living enemies of discovered teams, nearest to you first (Chebyshev)."""
        return sorted(
            self.living_enemies.values(),
            key=lambda e: cheb(e.pos, self.me.pos),
        )
