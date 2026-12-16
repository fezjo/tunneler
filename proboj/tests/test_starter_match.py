import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
BOT = REPO / "proboj" / "bots" / "pynimal.py"
CPP_BOT = REPO / "proboj" / "bots" / "cinimal.cpp"
CPP_LIB = REPO / "proboj" / "bots" / "lib" / "cpp"
LIB = REPO / "proboj" / "bots" / "lib"
ROUTE = REPO / "route" / "python"


def find_scrim():
    for profile in ("release", "debug"):
        path = REPO / "target" / profile / "tunneler-scrim"
        if path.is_file():
            return path
    return None


SCRIM = find_scrim()
ROUTE_BUILT = any(ROUTE.glob("tunneler_route.*"))
GXX = shutil.which("g++")
CAPI_BUILT = any((REPO / "route" / "target").glob("*/libtunneler_route_capi.*"))

DUMMY = """\
import sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
from lib.py.botlib import BaseBot

class Bot(BaseBot):
    def decide(self):
        self.act()

Bot().run()
"""

CPP_DUMMY = """\
#include "lib/cpp/botlib.hpp"

class Dummy : public proboj::Bot {
protected:
    void decide() override { act("none", false); }
};

int main() {
    Dummy().run();
    return 0;
}
"""


@unittest.skipUnless(SCRIM and ROUTE_BUILT, "scrim or route extension is not built")
class StarterMatchTest(unittest.TestCase):
    def test_pynimal_digs_1000_tiles(self):
        with tempfile.TemporaryDirectory() as tmp:
            bots = Path(tmp)
            shutil.copy(BOT, bots / "pynimal.py")
            shutil.copytree(LIB, bots / "lib")
            (bots / "dummy.py").write_text(DUMMY)

            env = dict(os.environ, PYTHONPATH=str(ROUTE))
            done = subprocess.run(
                [
                    str(SCRIM),
                    "--preset",
                    "proboj",
                    "--matches",
                    "1",
                    "--bots",
                    str(bots),
                    "--setup",
                    "p d",
                    "--seed",
                    "1",
                    "--turns",
                    "600",
                    "--timeout-ms",
                    "100",
                    "--no-record",
                ],
                cwd=REPO,
                check=False,
                env=env,
                text=True,
                capture_output=True,
                timeout=120,
            )

            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            dug = None
            for line in done.stdout.splitlines():
                parts = line.split()
                if parts and parts[0] == "pynimal" and len(parts) >= 10:
                    dug = int(parts[8])
                    break

            assert dug is not None, done.stdout
            self.assertGreaterEqual(dug, 1000, done.stdout)


@unittest.skipUnless(SCRIM and GXX and CAPI_BUILT, "scrim, g++ or C ABI is not available")
class CppStarterMatchTest(unittest.TestCase):
    def test_cinimal_digs_100_tiles(self):
        with tempfile.TemporaryDirectory() as tmp:
            bots = Path(tmp)
            (bots / "lib").mkdir()
            shutil.copy(CPP_BOT, bots / "cinimal.cpp")
            shutil.copytree(CPP_LIB, bots / "lib" / "cpp")
            (bots / "dummy.cpp").write_text(CPP_DUMMY)

            done = subprocess.run(
                [
                    str(SCRIM),
                    "--preset",
                    "proboj",
                    "--matches",
                    "1",
                    "--bots",
                    str(bots),
                    "--setup",
                    "c d",
                    "--seed",
                    "1",
                    "--turns",
                    "400",
                    "--timeout-ms",
                    "100",
                    "--no-record",
                ],
                cwd=REPO,
                check=False,
                text=True,
                capture_output=True,
                timeout=120,
            )

            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            dug = None
            for line in done.stdout.splitlines():
                parts = line.split()
                if parts and parts[0] == "cinimal" and len(parts) >= 10:
                    dug = int(parts[8])
                    break

            assert dug is not None, done.stdout
            self.assertGreaterEqual(dug, 100, done.stdout)


@unittest.skipUnless(
    SCRIM and ROUTE_BUILT and GXX and CAPI_BUILT,
    "scrim, g++, route extension or C ABI is not available",
)
class StarterParityTest(unittest.TestCase):
    def test_same_position_same_stats(self):
        with tempfile.TemporaryDirectory() as tmp:
            bots = Path(tmp)
            shutil.copy(BOT, bots / "pynimal.py")
            shutil.copy(CPP_BOT, bots / "cinimal.cpp")
            shutil.copytree(LIB, bots / "lib")
            (bots / "dummy.py").write_text(DUMMY)
            env = dict(os.environ, PYTHONPATH=str(ROUTE))

            def stats(setup, name):
                done = subprocess.run(
                    [
                        str(SCRIM),
                        "--preset",
                        "proboj",
                        "--matches",
                        "1",
                        "--bots",
                        str(bots),
                        "--setup",
                        setup,
                        "--seed",
                        "1",
                        "--turns",
                        "300",
                        "--timeout-ms",
                        "100",
                        "--no-record",
                    ],
                    cwd=REPO,
                    check=False,
                    env=env,
                    text=True,
                    capture_output=True,
                    timeout=120,
                )
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
                for line in done.stdout.splitlines():
                    parts = line.split()
                    if parts and parts[0] == name and len(parts) >= 10:
                        return parts[2:]
                self.fail(done.stdout)

            python = stats("p d", "pynimal")
            cpp = stats("c d", "cinimal")
            self.assertEqual(python, cpp)


if __name__ == "__main__":
    unittest.main()
