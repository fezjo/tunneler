import base64
import sys
import unittest
from pathlib import Path

PROBOJ = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PROBOJ))

import replay_filter
from replay_filter import message, write_varint


def number(field, value):
    """A varint field; proto3 leaves a zero out of the wire."""
    return write_varint(field << 3) + write_varint(value) if value else b""


def plan(slot, text):
    return number(1, slot) + message(7, text.encode())


def debug(tick, plans):
    body = number(1, 1) + b"".join(message(2, p) for p in plans) + number(3, tick)
    return message(1, body)


def say(tick, sender, text):
    return message(1, number(1, tick) + number(2, sender) + message(4, text.encode()))


def line(tag, data):
    return f"{tag} {base64.b64encode(data).decode()}"


def plan_owners(text):
    owners = []
    for row in text.split("\n"):
        if row.startswith("PLANS "):
            data = base64.b64decode(row[6:])
            for _, turn, _ in replay_filter.fields(data):
                for number_, bot, _ in replay_filter.fields(turn):
                    if number_ == 2:
                        owners.append(replay_filter.tank_of(bot, 1))
    return owners


def say_senders(text):
    senders = []
    for row in text.split("\n"):
        if row.startswith("SAYS "):
            data = base64.b64decode(row[5:])
            senders += [replay_filter.tank_of(s, 2) for _, s, _ in replay_filter.fields(data)]
    return senders


def block(names, plans, says):
    return "\n".join(
        [
            "OBSERVE 1",
            "TANKS 2",
            f"NAMES {len(names)}",
            *[f"NAME {name}" for name in names],
            line("PLANS", plans),
            line("SAYS", says),
            "INPUTS AAAA",
            ".",
            "",
        ]
    )


class ReplayFilterTest(unittest.TestCase):
    def test_only_the_kept_bots_debug_output_survives(self):
        plans = debug(0, [plan(0, "mine"), plan(1, "theirs")]) + debug(4, [plan(1, "theirs")])
        says = say(0, 0, "mine") + say(0, 1, "theirs")
        text = block(["mine", "theirs"], plans, says)
        out = replay_filter.strip(text, {"mine"})
        self.assertEqual(plan_owners(out), [0])
        self.assertEqual(say_senders(out), [0])
        self.assertNotIn("theirs", base64.b64decode(out.split("PLANS ")[1].split("\n")[0]).decode("latin1"))

    def test_the_other_lines_of_the_recording_are_untouched(self):
        text = block(["mine", "theirs"], debug(0, [plan(0, "x")]), say(0, 0, "x"))
        out = replay_filter.strip(text, {"mine"})
        for kept in ("OBSERVE 1", "TANKS 2", "NAME mine", "NAME theirs", "INPUTS AAAA"):
            self.assertIn(kept, out.split("\n"))

    def test_a_line_with_nothing_left_is_removed(self):
        text = block(["mine", "theirs"], debug(0, [plan(1, "x")]), say(0, 1, "x"))
        out = replay_filter.strip(text, {"mine"})
        self.assertNotIn("PLANS", out)
        self.assertNotIn("SAYS", out)

    def test_both_tanks_of_a_bot_playing_itself_keep_their_output(self):
        text = block(["bot", "bot"], debug(0, [plan(0, "a"), plan(1, "b")]), say(0, 1, "b"))
        out = replay_filter.strip(text, {"bot"})
        self.assertEqual(plan_owners(out), [0, 1])
        self.assertEqual(say_senders(out), [1])

    def test_a_debug_line_that_cannot_be_parsed_is_dropped(self):
        text = block(["mine", "theirs"], b"\x0a\xff", b"\x0a\x05ab")
        out = replay_filter.strip(text, {"mine"})
        self.assertNotIn("PLANS", out)
        self.assertNotIn("SAYS", out)
        text = text.replace("PLANS ", "PLANS !!")
        self.assertNotIn("PLANS", replay_filter.strip(text, {"mine"}))

    def test_nothing_is_kept_when_the_recorded_names_are_not_the_games(self):
        text = block(["x", "x-2"], debug(0, [plan(0, "a"), plan(1, "b")]), say(0, 1, "b"))
        out = replay_filter.strip(text, {"x-2"}, expected=["x", "x", "x-2"])
        self.assertNotIn("PLANS", out)
        self.assertNotIn("SAYS", out)
        out = replay_filter.strip(text, {"x-2"}, expected=["x", "x-2"])
        self.assertEqual(plan_owners(out), [1])

    def test_a_line_that_is_not_in_the_format_is_dropped(self):
        text = block(["mine", "theirs"], debug(0, [plan(0, "a")]), say(0, 0, "a"))
        text = text.replace("INPUTS AAAA", "INPUTS AAAA\nBOTDEBUG secret\nstray text")
        out = replay_filter.strip(text, {"mine"}).split("\n")
        self.assertNotIn("BOTDEBUG secret", out)
        self.assertNotIn("stray text", out)
        self.assertIn("INPUTS AAAA", out)

    def test_a_plan_whose_fields_have_the_wrong_shape_is_dropped(self):
        for data in (b"\x08\x05", b"\x0d\x00\x00\x00\x00"):
            text = block(["mine", "theirs"], data, data)
            out = replay_filter.strip(text, {"mine"})
            self.assertNotIn("PLANS", out)
            self.assertNotIn("SAYS", out)

    def test_the_last_value_of_a_repeated_tank_field_counts(self):
        data = number(1, 1) + number(1, 2)
        self.assertEqual(replay_filter.tank_of(data, 1), 2)

    def test_every_block_of_a_file_is_filtered_by_its_own_names(self):
        first = block(["mine", "theirs"], debug(0, [plan(0, "a"), plan(1, "b")]), say(0, 0, "a"))
        second = block(["theirs", "mine"], debug(0, [plan(0, "a"), plan(1, "b")]), say(0, 1, "b"))
        out = replay_filter.strip(first + second, {"mine"})
        self.assertEqual(plan_owners(out), [0, 1])
        self.assertEqual(say_senders(out), [0, 1])
        self.assertTrue(out.endswith(".\n"))


if __name__ == "__main__":
    unittest.main()
