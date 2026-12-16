#!/usr/bin/env python3
"""A small Proboj bot.

The protocol lives in ``lib/py/protocol.py``; the terrain grid and route planner
live in ``lib/py/botlib.py``. This file is only the strategy: choose a goal, plan
a route, prefer paths away from enemies, then turn the plan into one action.
Coordinates and directions are base-relative.
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from lib.py.botlib import FULL, PRICE_BALANCED, PRICE_FREE, BaseBot, cheb

# Waypoints around the base, visited in order. Walking them keeps the bot
# exploring instead of waiting for an enemy to appear.
RING = [
    (-250, -150),
    (250, -150),
    (250, 150),
    (-250, 150),
    (0, -200),
    (350, 0),
    (0, 200),
    (-350, 0),
]

LOW_ENERGY = 300
REPLAN_TICKS = 8
GOAL_SLACK = 12
# Every cell this close to an enemy is expensive to cross.
DANGER_RADIUS = 7
DANGER_COST = 10_000_000
PLAN_RADIUS = 96


class Bot(BaseBot):
    def __init__(self):
        super().__init__()
        self.long_path = []
        self.short_path = []
        self.goal = (0, 0)
        self.ring_at = 0
        self.ring_turn = 0
        self.recharging = False

    def decide(self):
        if not self.me.alive:
            return

        self.choose_goal() # exploring or retreat
        self.plan() # choose route towards goal
        direction = self.act_on_plan() # choose next step on the route
        shoot = self.is_digging(self.me.pos, direction) and not self.recharging
        self.act(direction, shoot)

        self.dbg_path_long(self.long_path)
        if self.short_path:
            self.dbg_path_short(self.short_path)
        self.dbg_target(self.goal)
        self.dbg_text(f"{self.last_decision_ms:.1f}ms")

    def choose_goal(self):
        if self.low() or (self.recharging and self.me.energy < FULL):
            self.recharging = True
            self.goal = (0, 0)
        else:
            self.recharging = False
            self.goal = self.next_ring_point()

    def plan(self):
        price_strategy = PRICE_FREE if self.recharging else PRICE_BALANCED

        # we dont need to replan the long route every turn
        stale = (
            not self.long_path
            or self.turn % REPLAN_TICKS == 1
            or not self.route_valid(self.long_path)
            or cheb(self.long_path[-1], self.goal) > GOAL_SLACK
        )
        if stale:
            found = self.route(self.goal, price=price_strategy)
            if found:
                self.long_path = found[0]

        # the `route` is great for planning long distance paths
        # but we can do better by doing a precise search on a small local area
        # we can also augment the cost of surrounding positions,
        # in this case to avoid bumping into other tanks
        self.short_path = []
        costs = self.danger_costs()
        if costs and self.long_path:
            found = self.window(
                self.long_path, price=price_strategy, radius=PLAN_RADIUS, costs=costs
            )
            if found:
                self.short_path = found[0]

    def act_on_plan(self):
        path = self.short_path or self.long_path
        return self.step_along(path)

    def low(self):
        retreat_route = self.route((0, 0), price=PRICE_FREE)
        retreat_energy = 0 if retreat_route is None else 50 + retreat_route[2] * 1.05
        self.dbg_text(f"{self.me.energy=} {retreat_energy=:.0f}")
        return self.me.energy < min(LOW_ENERGY, retreat_energy)

    def next_ring_point(self):
        # Advance after reaching a point or spending too long on it.
        reached = cheb(self.me.pos, RING[self.ring_at]) <= GOAL_SLACK
        if reached or self.turn - self.ring_turn >= 80:
            self.ring_at = (self.ring_at + 1) % len(RING)
            self.ring_turn = self.turn
        return self.clamp_to_bounds(*RING[self.ring_at])

    def danger_costs(self):
        # Route planner cell costs: (x, y, extra) makes a cell expensive.
        costs = []
        for enemy in self.living_enemies.values():
            if cheb(enemy.pos, self.me.pos) > PLAN_RADIUS + DANGER_RADIUS:
                continue
            for dy in range(-DANGER_RADIUS, DANGER_RADIUS + 1):
                for dx in range(-DANGER_RADIUS, DANGER_RADIUS + 1):
                    if cheb((dx, dy), (0, 0)) <= DANGER_RADIUS:
                        x, y = enemy.x + dx, enemy.y + dy
                        costs.append((x, y, DANGER_COST))
                        self.dbg_point(x, y, 0xff000050)
        return costs


if __name__ == "__main__":
    Bot().run()
