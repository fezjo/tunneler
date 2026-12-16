import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

LIB = Path(__file__).resolve().parents[1] / "bots" / "lib" / "cpp"
GXX = shutil.which("g++")

PROBE = """\
#include "botlib.hpp"

using namespace proboj;

struct Probe : Bot {
    string along(Pos at, vector<Pos> path) {
        me_.x = at.x;
        me_.y = at.y;
        return step_along(path);
    }
    void wall(int x, int y) { terrain_[{x, y}] = 3; }
};

int main() {
    Probe bot;
    cout << bot.along({5, 5}, {{0, 0}, {5, 5}}) << '\\n';
    for (int y = -5; y <= 5; ++y) bot.wall(4, y);
    cout << bot.along({0, 0}, {{0, 0}, {1, 0}, {2, 0}}) << '\\n';
}
"""


@unittest.skipUnless(GXX, "g++ is not available")
class StepAlongTest(unittest.TestCase):
    def probe(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "probe.cpp"
            source.write_text(PROBE)
            binary = Path(tmp) / "probe"
            subprocess.run(
                [str(GXX), "-std=c++17", f"-I{LIB}", "-o", str(binary), str(source)],
                check=True,
            )
            out = subprocess.run(
                [str(binary)], check=True, capture_output=True, text=True
            ).stdout
            return out.split()

    def test_standing_on_the_goal_stays_put(self):
        self.assertEqual(self.probe()[0], "none")

    def test_a_blocked_next_cell_is_not_entered(self):
        self.assertNotEqual(self.probe()[1], "e")


SAYS = """\
#include "protocol.hpp"

int main() {
    std::istringstream in;
    proboj::Protocol protocol(in, std::cout);
    std::string wide;
    for (int i = 0; i < 300; ++i) wide += 'x';
    protocol.reply("n", false, {"a\\nDBG_TARGET 1 2", "  ", wide, wide}, {});
}
"""


@unittest.skipUnless(GXX, "g++ is not available")
class SayTest(unittest.TestCase):
    def test_says_keep_to_one_line_and_the_server_byte_cap(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "says.cpp"
            source.write_text(SAYS)
            binary = Path(tmp) / "says"
            subprocess.run(
                [str(GXX), "-std=c++17", f"-I{LIB}", "-o", str(binary), str(source)],
                check=True,
            )
            out = subprocess.run(
                [str(binary)], check=True, capture_output=True, text=True
            ).stdout
        self.assertEqual(
            out, "ACTION n 0\nSAY all a DBG_TARGET 1 2\nSAY all " + "x" * 300 + "\n.\n"
        )


TIMED = """\
#include "botlib.hpp"

struct Timed : proboj::Bot {
    void decide() override { act("n", true); }
};

int main() { Timed().run(); }
"""

TIMED_INPUT = (
    "INIT 1\nSIZE 768 384\nVIEW 76 71\nMAX_TURNS 5000\nBASE 0 0 0\n.\n"
    "TURN 1\n.\n"
)


@unittest.skipUnless(GXX, "g++ is not available")
class TimingTest(unittest.TestCase):
    def test_every_reply_carries_the_think_and_decide_times(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "timed.cpp"
            source.write_text(TIMED)
            binary = Path(tmp) / "timed"
            subprocess.run(
                [str(GXX), "-std=c++17", f"-I{LIB}", "-o", str(binary), str(source)],
                check=True,
            )
            out = subprocess.run(
                [str(binary)],
                input=TIMED_INPUT,
                check=True,
                capture_output=True,
                text=True,
            ).stdout
        lines = out.splitlines()
        self.assertEqual(lines[0], "ACTION n 1")
        timing = [line for line in lines if line.startswith("TIMING ")]
        self.assertEqual(len(timing), 1)
        think, decide = map(int, timing[0].split()[1:])
        self.assertGreaterEqual(think, decide)


if __name__ == "__main__":
    unittest.main()
