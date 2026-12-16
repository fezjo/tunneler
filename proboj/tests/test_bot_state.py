import io
import sys
import types
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bots"))
sys.modules.setdefault("tunneler_route", types.ModuleType("tunneler_route"))

from lib.py.botlib import BaseBot, TankState
from lib.py.protocol import Protocol
from pynimal import DANGER_COST, DANGER_RADIUS
from pynimal import Bot as PynimalBot


def apply(bot, text):
    update = Protocol(io.StringIO(text), io.StringIO()).read_turn()
    bot._begin_turn()
    bot._apply_turn(update)


ME = "PLAYER 0 0 A 0 0 e 1000 1000 6 0 0 100 0 0"


class RoundTest(unittest.TestCase):
    def test_round_survives_turns_without_round_tag(self):
        bot = BaseBot()
        apply(bot, f"TURN 1\nROUND 1\nWINS 0 0\n{ME}\n.\n")
        apply(bot, f"TURN 2\n{ME}\n.\n")

        self.assertEqual(bot.round, 1)


class IdentityTest(unittest.TestCase):
    def test_my_identity_survives_later_turns(self):
        ally = "PLAYER 0 1 A -50 0 e 1000 1000 6 0 0 100 0 0"
        bot = BaseBot()
        apply(bot, f"TURN 1\n{ME}\n{ally}\n.\n")
        apply(bot, f"TURN 2\n{ME}\n{ally}\n.\n")

        self.assertEqual(bot.name, 1)
        self.assertEqual(bot.me.identity, bot.name)


class DebugTextTest(unittest.TestCase):
    def test_a_line_break_does_not_split_the_debug_line(self):
        bot = BaseBot()
        bot.dbg_text("one\ntwo\rthree")

        self.assertEqual(bot._dbg, ["DBG_TEXT one two three"])


class TimingLineTest(unittest.TestCase):
    def test_every_reply_carries_the_think_and_decide_times(self):
        source = f"INIT 1\nSIZE 768 384\nVIEW 76 71\nMAX_TURNS 5000\nBASE 0 0 0\n.\nTURN 1\n{ME}\n.\n"
        sink = io.StringIO()
        with (
            mock.patch("sys.stdin", io.StringIO(source)),
            mock.patch("sys.stdout", sink),
            mock.patch("lib.py.botlib.tunneler_route", None),
        ):
            BaseBot().run()
        lines = sink.getvalue().splitlines()
        timing = [line for line in lines if line.startswith("TIMING ")]
        self.assertEqual(len(timing), 1)
        think, decide = map(int, timing[0].split()[1:])
        self.assertGreaterEqual(think, decide)


class WithoutRouteLibraryTest(unittest.TestCase):
    def test_a_bot_runs_without_the_route_library(self):
        bot = BaseBot()
        apply(bot, f"TURN 1\n{ME}\n.\n")
        with mock.patch("lib.py.botlib.tunneler_route", None):
            bot._sync_planner()

        self.assertIsNotNone(bot.tiles)
        self.assertIsNone(bot.planner)
        self.assertIsNone(bot.route((10, 0)))


class EnemyStateTest(unittest.TestCase):
    def test_dead_enemies_stay_known_but_are_not_visible(self):
        bot = BaseBot()
        apply(
            bot,
            "TURN 1\n"
            "PLAYER 2 0 R -20 5 n 500 600 0 0 1 0 0 14\n"
            "PLAYER 2 1 A 30 5 s 700 800 6 0 0 0 0 0\n"
            ".\n",
        )

        self.assertEqual(set(bot.known_enemies), {"2:0", "2:1"})
        self.assertEqual(set(bot.living_enemies), {"2:1"})


class PynimalTest(unittest.TestCase):
    def test_recharge_holds_until_rested(self):
        bot = PynimalBot()
        bot.recharging = True
        bot.me = TankState("self", True, 0, 0, "e", energy=400, shield=0)
        bot.choose_goal()

        self.assertTrue(bot.recharging)
        self.assertEqual(bot.goal, (0, 0))

        bot.me = TankState("self", True, 0, 0, "e", energy=999, shield=0)
        bot.choose_goal()

        self.assertTrue(bot.recharging)
        self.assertEqual(bot.goal, (0, 0))

        bot.me = TankState("self", True, 0, 0, "e", energy=1000, shield=0)
        bot.choose_goal()

        self.assertFalse(bot.recharging)
        self.assertNotEqual(bot.goal, (0, 0))

    def test_enemy_radius_is_routing_danger(self):
        bot = PynimalBot()
        bot.living_enemies = {
            "2:0": TankState("2:0", True, 10, 0, "e", energy=1000, shield=1000)
        }

        costs = bot.danger_costs()

        self.assertIn((10, 0, DANGER_COST), costs)
        self.assertNotIn((10 + DANGER_RADIUS + 1, 0, DANGER_COST), costs)

    def test_minimal_bot_has_no_combat_helpers(self):
        bot = PynimalBot()

        self.assertFalse(hasattr(bot, "best_shot_dir"))
        self.assertFalse(hasattr(bot, "raycast_shot"))
        self.assertFalse(hasattr(bot, "incoming_bullet_evade"))


if __name__ == "__main__":
    unittest.main()
