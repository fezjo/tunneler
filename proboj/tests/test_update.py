import os
import runpy
import shutil
import tempfile
import unittest
from unittest import mock

PATH = os.path.join(
    os.path.dirname(__file__), "../../release/products/proboj/update.py"
)


def load(root):
    namespace = runpy.run_path(PATH)
    namespace["ROOT"] = root
    namespace["install"].__globals__["ROOT"] = root
    return namespace


def tree(root, content):
    for name in ("docs", "route", "proboj/bots/lib"):
        os.makedirs(os.path.join(root, name))
        with open(os.path.join(root, name, "f"), "w") as file:
            file.write(content)


def read(root, name):
    with open(os.path.join(root, name, "f")) as file:
        return file.read()


class UpdateTest(unittest.TestCase):
    def test_replaced_files_go_to_the_backup_directory(self):
        with (
            tempfile.TemporaryDirectory() as root,
            tempfile.TemporaryDirectory() as new,
        ):
            namespace = load(root)
            tree(root, "old")
            tree(new, "new")
            os.makedirs(os.path.join(root, ".backup", "stale"))
            namespace["install"](new, ["docs", "route", "proboj/bots/lib"])
            self.assertEqual(read(root, "docs"), "new")
            self.assertEqual(read(root, "proboj/bots/lib"), "new")
            backup = os.path.join(root, ".backup")
            self.assertEqual(read(backup, "docs"), "old")
            self.assertEqual(read(backup, "proboj/bots/lib"), "old")
            self.assertFalse(os.path.exists(os.path.join(backup, "stale")))

    def test_a_run_with_nothing_to_install_clears_old_files(self):
        with tempfile.TemporaryDirectory() as root:
            namespace = load(root)
            with open(os.path.join(root, "VERSION"), "w") as file:
                file.write("1.0.1")
            os.makedirs(os.path.join(root, "docs.old"))
            os.makedirs(os.path.join(root, "proboj/bots/lib.old"))
            os.makedirs(os.path.join(root, "recordings"))
            namespace["main"].__globals__["fetch"] = lambda url, path=None: (
                b'{"version": "1.0.1"}'
            )
            namespace["main"]()
            self.assertFalse(os.path.exists(os.path.join(root, "docs.old")))
            self.assertFalse(os.path.exists(os.path.join(root, "proboj/bots/lib.old")))
            self.assertTrue(os.path.isdir(os.path.join(root, "recordings")))

    def test_a_failed_install_leaves_the_old_files_in_place(self):
        with (
            tempfile.TemporaryDirectory() as root,
            tempfile.TemporaryDirectory() as new,
        ):
            namespace = load(root)
            tree(root, "old")
            tree(new, "new")
            move = shutil.move
            calls = []

            def flaky(source, target):
                calls.append(source)
                if len(calls) == 2:
                    os.makedirs(target)
                    with open(os.path.join(target, "f"), "w") as file:
                        file.write("partial")
                    raise OSError("disk full")
                return move(source, target)

            with mock.patch("shutil.move", flaky), self.assertRaises(OSError):
                namespace["install"](new, ["docs", "route"])
            self.assertEqual(read(root, "docs"), "old")
            self.assertEqual(read(root, "route"), "old")
            self.assertFalse(os.path.exists(os.path.join(root, ".backup")))


if __name__ == "__main__":
    unittest.main()
