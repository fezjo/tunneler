"""Per-phase timing for one bot turn."""
from __future__ import annotations

import time
from dataclasses import dataclass, field


@dataclass
class Phase:
    """Timing for one phase, in milliseconds.

    Attributes:
        last: Last sample.
        total: Sum of all samples.
        max: Largest sample.
        max8: Largest of the last eight samples.
        count: Number of samples.
        samples: Every sample when ``keep_samples`` is set.
        keep_samples: Whether to keep samples for percentiles.
    """

    last: float = 0.0
    total: float = 0.0
    max: float = 0.0
    max8: float = 0.0
    count: int = 0
    samples: list[float] = field(default_factory=list)
    keep_samples: bool = False
    _start: float | None = field(default=None, repr=False)
    _recent: list[float] = field(default_factory=list, repr=False)

    def start(self) -> None:
        """Start this phase."""
        self._start = time.perf_counter()

    def end(self) -> float:
        """End this phase and record the elapsed milliseconds."""
        if self._start is None:
            return 0.0
        ms = (time.perf_counter() - self._start) * 1000.0
        self._start = None
        self.last = ms
        self.total += ms
        self.max = max(self.max, ms)
        self.count += 1
        self._recent.append(ms)
        if len(self._recent) > 8:
            self._recent.pop(0)
        self.max8 = max(self._recent)
        if self.keep_samples:
            self.samples.append(ms)
        return ms

    @property
    def mean(self) -> float:
        """Mean sample value, or zero before the first sample."""
        return self.total / self.count if self.count else 0.0

    def percentile(self, percent: int) -> float:
        """Nearest-rank percentile of the kept samples, in milliseconds.

        Args:
            percent: ``0..100``, for example ``95``.

        Returns:
            ``0.0`` when no samples were kept: only ``decide`` and ``turn``
            keep them.
        """
        if not self.samples:
            return 0.0
        values = sorted(self.samples)
        return values[min(len(values) - 1, len(values) * percent // 100)]


class BotTiming:
    """Timing for the current bot, in milliseconds.

    Attributes:
        read: Waiting for and reading the next block.
        parse: Applying the block and terrain deltas.
        sync: Building or syncing the planner.
        decide: Time spent in ``decide``.
        reply: Writing the reply.
        turn: Time after the block arrives until the reply is written.
    """

    read: Phase
    parse: Phase
    sync: Phase
    decide: Phase
    reply: Phase
    turn: Phase

    def __init__(self) -> None:
        """Create empty phases; only ``decide`` and ``turn`` keep samples."""
        self.read = Phase()
        self.parse = Phase()
        self.sync = Phase()
        self.decide = Phase(keep_samples=True)
        self.reply = Phase()
        self.turn = Phase(keep_samples=True)

    def report(self) -> str:
        """Return a per-phase table of last, mean, max and max8, in milliseconds.

        Pass it to ``BaseBot.log`` now and then to see where a slow turn goes. ``read`` is mostly the server's own time, not yours.
        """
        rows = ["phase      last     mean      max     max8"]
        for name in ("read", "parse", "sync", "decide", "reply", "turn"):
            phase = getattr(self, name)
            rows.append(
                f"{name:7} {phase.last:8.2f} {phase.mean:8.2f} "
                f"{phase.max:8.2f} {phase.max8:8.2f}"
            )
        return "\n".join(rows)
