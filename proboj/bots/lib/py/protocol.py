"""Wire protocol for Proboj bots.

Every exchange is one block: newline-terminated lines followed by a line
containing only ``.``. The server sends one init block and one block per turn.
The bot writes one reply block per turn. See ``docs/PROBOJ.md`` for the line
grammar.
"""
from __future__ import annotations

import sys
from collections.abc import Iterable
from dataclasses import dataclass, field
from typing import Literal, TextIO, cast

Pos = tuple[int, int]
"""A point ``(x, y)`` in pixels, relative to your own base centre."""

Dir = Literal["n", "ne", "e", "se", "s", "sw", "w", "nw"]
"""One of the eight compass directions. ``x`` grows east, ``y`` grows south."""

Move = Literal["none", "n", "ne", "e", "se", "s", "sw", "w", "nw"]
"""An ``ACTION`` movement: a direction, or ``"none"`` to stand still."""

MAX_SAY_BYTES = 512
"""Most UTF-8 bytes of ``SAY`` text the server accepts in one reply."""


@dataclass
class Init:
    """Match settings from the initial block.

    Attributes:
        world_w: World width in pixels.
        world_h: World height in pixels.
        view_w: Pane width in pixels.
        view_h: Pane height in pixels.
        max_turns: Turn cap.
        base: Own base centre, always ``(0, 0)`` in the bot's view.
    """

    world_w: int = 768
    world_h: int = 384
    view_w: int = 76
    view_h: int = 71
    max_turns: int = 5000
    base: Pos = (0, 0)


@dataclass
class PlayerUpdate:
    """One player line from a turn block.

    Attributes:
        team: Normalized team number; own team is ``0``.
        number: Player number within the team; own player is ``0``.
        status: ``A`` alive, ``R`` respawning, or ``D`` dead.
        x: Base-relative pixel x.
        y: Base-relative pixel y.
        dir: Facing direction.
        energy: Normalized ``0..1000``.
        shield: Normalized ``0..1000``.
        bullets: Bullets the tank may still fire.
        cooldown: Turns until the gun can fire.
        mine: Whether the tank can drop a mine.
        burn_start: Turns until homebase damage starts.
        burn_reset: Turns outside until the camp meter clears.
        respawn: Turns until respawn, or ``0``.
    """

    team: int
    number: int
    status: str
    x: int
    y: int
    dir: Dir
    energy: int
    shield: int
    bullets: int
    cooldown: int
    mine: bool
    burn_start: int
    burn_reset: int
    respawn: int

    @property
    def alive(self) -> bool:
        """Whether the player is alive."""
        return self.status == "A"


@dataclass
class BulletUpdate:
    """One bullet line.

    Attributes:
        team: Team that fired the bullet.
        x: Base-relative pixel x.
        y: Base-relative pixel y.
        dir: Travel direction.
    """

    team: int
    x: int
    y: int
    dir: Dir


@dataclass
class MineUpdate:
    """One newly seen mine.

    Attributes:
        x: Base-relative pixel x.
        y: Base-relative pixel y.
        arm: Turns until armed, or ``0`` when already armed.
    """

    x: int
    y: int
    arm: int


@dataclass
class TerrainUpdate:
    """One terrain delta line.

    Attributes:
        kind: Terrain letter ``E``, ``D``, ``S``, ``W``, ``L`` or ``H``.
        cells: Changed cells as base-relative ``(x, y)`` pairs.
    """

    kind: str
    cells: list[Pos]


@dataclass
class TurnUpdate:
    """One parsed turn block.

    Attributes:
        turn: Current turn, starting at ``1``.
        round: Current round, or ``None`` when the tag is absent.
        line_count: Number of wire lines in the block.
        wins: Wins per team, own team first, or ``None`` on other turns.
        respawns: Respawns per team, own team first.
        messages: ``(sender, text)`` from the previous turn.
        warnings: ``WARN`` lines for the previous reply.
        discovered_by: Teams that discovered this bot this turn.
        bases: ``(team, x, y)`` for newly discovered enemy bases.
        players: Every player update in the block.
        bullets: Bullets inside shared panes.
        mines: Mines seen for the first time.
        mine_explosions: ``(x, y)`` of known mines that disappeared.
        terrain: Terrain delta lines.
    """

    turn: int = 0
    round: int | None = None
    line_count: int = 0
    wins: list[int] | None = None
    respawns: list[int] | None = None
    messages: list[tuple[int, str]] = field(default_factory=list)
    warnings: list[str] = field(default_factory=list)
    discovered_by: list[int] = field(default_factory=list)
    bases: list[tuple[int, int, int]] = field(default_factory=list)
    players: list[PlayerUpdate] = field(default_factory=list)
    bullets: list[BulletUpdate] = field(default_factory=list)
    mines: list[MineUpdate] = field(default_factory=list)
    mine_explosions: list[Pos] = field(default_factory=list)
    terrain: list[TerrainUpdate] = field(default_factory=list)


def split_cells(parts: list[str], start: int = 2) -> list[Pos]:
    """Parse the ``x_y`` tokens of a ``TERRAIN`` line.

    Args:
        parts: The whitespace-split line, tag first.
        start: Index of the first ``x_y`` token.

    Returns:
        One ``(x, y)`` pair per token, in line order.

    Raises:
        ValueError: A token is not two integers joined by ``_``.
    """
    cells = []
    for cell in parts[start:]:
        x, y = cell.split("_")
        cells.append((int(x), int(y)))
    return cells


class Protocol:
    """Read server blocks and write reply blocks.

    Attributes:
        source: Line-oriented input stream.
        sink: Line-oriented output stream.
    """

    source: TextIO
    sink: TextIO

    def __init__(self, source: TextIO | None = None, sink: TextIO | None = None) -> None:
        """Bind the streams.

        Args:
            source: Where server blocks come from; ``sys.stdin`` by default.
            sink: Where reply blocks go; ``sys.stdout`` by default. Nothing
                else may write to stdout, or the server sees garbage.
        """
        self.source = source or sys.stdin
        self.sink = sink or sys.stdout

    def _read_block(self) -> list[str] | None:
        """Read one block, or return ``None`` at end of stream."""
        lines = []
        while True:
            line = self.source.readline()
            if not line:
                return None
            line = line.rstrip("\r\n")
            if line == ".":
                return lines
            lines.append(line)

    def read_init(self) -> Init | None:
        """Read the initial block, or return ``None`` at end of stream."""
        block = self._read_block()
        if block is None:
            return None
        init = Init()
        for line in block:
            parts = line.split()
            if not parts:
                continue
            tag = parts[0]
            if tag == "SIZE":
                init.world_w, init.world_h = int(parts[1]), int(parts[2])
            elif tag == "VIEW":
                init.view_w, init.view_h = int(parts[1]), int(parts[2])
            elif tag == "MAX_TURNS":
                init.max_turns = int(parts[1])
            elif tag == "BASE":
                init.base = (int(parts[2]), int(parts[3]))
        return init

    def read_turn(self) -> TurnUpdate | None:
        """Read one turn block, or return ``None`` at end of stream."""
        block = self._read_block()
        if block is None:
            return None
        update = TurnUpdate()
        update.line_count = len(block)
        for line in block:
            parts = line.split()
            if not parts:
                continue
            tag = parts[0]
            if tag == "TURN":
                update.turn = int(parts[1])
            elif tag == "ROUND":
                update.round = int(parts[1])
            elif tag == "WINS":
                update.wins = [int(v) for v in parts[1:]]
            elif tag == "RESPAWNS":
                update.respawns = [int(v) for v in parts[1:]]
            elif tag == "WARN":
                update.warnings.append(line)
            elif tag == "MSG":
                update.messages.append((int(parts[1]), " ".join(parts[2:])))
            elif tag == "DISCOVERED_BY":
                update.discovered_by.append(int(parts[1]))
            elif tag == "BASE":
                update.bases.append((int(parts[1]), int(parts[2]), int(parts[3])))
            elif tag == "PLAYER" and len(parts) >= 15:
                update.players.append(
                    PlayerUpdate(
                        team=int(parts[1]),
                        number=int(parts[2]),
                        status=parts[3],
                        x=int(parts[4]),
                        y=int(parts[5]),
                        dir=cast("Dir", parts[6]),
                        energy=int(parts[7]),
                        shield=int(parts[8]),
                        bullets=int(parts[9]),
                        cooldown=int(parts[10]),
                        mine=parts[11] == "1",
                        burn_start=int(parts[12]),
                        burn_reset=int(parts[13]),
                        respawn=int(parts[14]),
                    )
                )
            elif tag == "BULLET" and len(parts) >= 5:
                update.bullets.append(
                    BulletUpdate(int(parts[1]), int(parts[2]), int(parts[3]), cast("Dir", parts[4]))
                )
            elif tag == "MINE" and len(parts) >= 4:
                update.mines.append(MineUpdate(int(parts[1]), int(parts[2]), int(parts[3])))
            elif tag == "MINE_EXPLODE" and len(parts) >= 3:
                update.mine_explosions.append((int(parts[1]), int(parts[2])))
            elif tag == "TERRAIN" and len(parts) >= 3:
                update.terrain.append(TerrainUpdate(parts[1], split_cells(parts)))
        return update

    def reply(
        self,
        move: Move,
        fire: bool,
        says: Iterable[str] = (),
        debug: Iterable[str] = (),
    ) -> str:
        """Write one reply block and flush it.

        Args:
            move: The movement for this turn.
            fire: Whether to hold the trigger.
            says: Broadcast messages. Line breaks become spaces, blank texts
                are skipped, and a text that would push the total past
                ``MAX_SAY_BYTES`` is dropped, in order, without a warning.
            debug: Complete ``DBG_*`` or ``TIMING`` lines, written as given.

        Returns:
            The exact text written, ending in the ``.`` terminator line.
        """
        lines = [f"ACTION {move} {1 if fire else 0}"]
        used = 0
        for text in says:
            text = text.replace("\r", " ").replace("\n", " ").strip()
            size = len(text.encode())
            if text and used + size <= MAX_SAY_BYTES:
                used += size
                lines.append(f"SAY all {text}")
        lines.extend(debug)
        data = "\n".join(lines) + "\n.\n"
        self.sink.write(data)
        self.sink.flush()
        return data
