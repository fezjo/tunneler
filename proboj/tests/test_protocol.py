import io
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bots"))

from lib.py.protocol import Protocol


def make_protocol(text):
    return Protocol(io.StringIO(text), io.StringIO())


class ReadInitTest(unittest.TestCase):
    def test_reads_match_settings(self):
        protocol = make_protocol(
            "INIT 1\nSIZE 1729 865\nVIEW 76 71\nMAX_TURNS 5000\nBASE 0 0 0\n.\n"
        )

        init = protocol.read_init()

        self.assertEqual((init.world_w, init.world_h), (1729, 865))
        self.assertEqual((init.view_w, init.view_h), (76, 71))
        self.assertEqual(init.max_turns, 5000)
        self.assertEqual(init.base, (0, 0))

    def test_eof_returns_none(self):
        self.assertIsNone(make_protocol("").read_init())


class ReadTurnTest(unittest.TestCase):
    def test_reads_a_full_turn(self):
        protocol = make_protocol(
            "WARN bad action\n"
            "TURN 12\n"
            "ROUND 1\n"
            "WINS 2 0\n"
            "MSG 1 regroup east\n"
            "RESPAWNS 3 1\n"
            "DISCOVERED_BY 2\n"
            "BASE 2 300 -40\n"
            "PLAYER 0 0 A 4 5 e 900 800 5 1 0 70 20 0\n"
            "PLAYER 2 1 R -30 8 n 500 600 0 0 1 0 0 14\n"
            "BULLET 2 -10 5 w\n"
            "MINE -20 7 3\n"
            "MINE_EXPLODE -20 7\n"
            "TERRAIN E 1_2 -3_4\n"
            ".\n"
        )

        update = protocol.read_turn()

        self.assertEqual(update.turn, 12)
        self.assertEqual(update.round, 1)
        self.assertEqual(update.wins, [2, 0])
        self.assertEqual(update.respawns, [3, 1])
        self.assertEqual(update.messages, [(1, "regroup east")])
        self.assertEqual(update.warnings, ["WARN bad action"])
        self.assertEqual(update.discovered_by, [2])
        self.assertEqual(update.bases, [(2, 300, -40)])
        self.assertEqual(update.line_count, 14)

        me, enemy = update.players
        self.assertTrue(me.alive)
        self.assertEqual((me.x, me.y, me.dir), (4, 5, "e"))
        self.assertEqual((me.energy, me.shield, me.bullets), (900, 800, 5))
        self.assertEqual((me.cooldown, me.mine), (1, False))
        self.assertEqual((me.burn_start, me.burn_reset), (70, 20))
        self.assertFalse(enemy.alive)
        self.assertEqual((enemy.team, enemy.number, enemy.respawn), (2, 1, 14))

        self.assertEqual(len(update.bullets), 1)
        self.assertEqual(
            (update.bullets[0].team, update.bullets[0].x, update.bullets[0].dir),
            (2, -10, "w"),
        )
        self.assertEqual((update.mines[0].x, update.mines[0].arm), (-20, 3))
        self.assertEqual(update.mine_explosions, [(-20, 7)])
        self.assertEqual(update.terrain[0].kind, "E")
        self.assertEqual(update.terrain[0].cells, [(1, 2), (-3, 4)])

    def test_eof_returns_none(self):
        self.assertIsNone(make_protocol("TURN 1\n").read_turn())


class ReplyTest(unittest.TestCase):
    def test_writes_action_says_and_debug(self):
        sink = io.StringIO()
        protocol = Protocol(io.StringIO(), sink)

        data = protocol.reply("ne", True, ["hold", "push"], ["DBG_TARGET 1 2"])

        self.assertEqual(
            data,
            "ACTION ne 1\nSAY all hold\nSAY all push\nDBG_TARGET 1 2\n.\n",
        )
        self.assertEqual(sink.getvalue(), data)

    def test_says_keep_to_one_line_and_the_server_byte_cap(self):
        sink = io.StringIO()
        protocol = Protocol(io.StringIO(), sink)

        data = protocol.reply("n", False, ["a\nDBG_TARGET 1 2", "  ", "é" * 200, "é" * 100])

        self.assertEqual(data, "ACTION n 0\nSAY all a DBG_TARGET 1 2\nSAY all " + "é" * 200 + "\n.\n")

    def test_a_carriage_return_does_not_reach_the_block(self):
        update = make_protocol("TURN 3\r\nWARN x\r\n.\r\n").read_turn()

        self.assertEqual((update.turn, update.warnings), (3, ["WARN x"]))


if __name__ == "__main__":
    unittest.main()
