import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from fbg.installation import Installation, locate


class InstallationTests(unittest.TestCase):
    def test_steam_and_standalone_profiles(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            for system, folder, exe, mods in (
                ("win32", "Steam/steamapps/common/Factorio", "bin/x64/factorio.exe", "app/Factorio/mods"),
                (
                    "linux",
                    ".local/share/Steam/steamapps/common/Factorio",
                    "bin/x64/factorio",
                    ".factorio/mods",
                ),
                (
                    "darwin",
                    "Applications/factorio.app/Contents",
                    "MacOS/factorio",
                    "Library/Application Support/factorio/mods",
                ),
            ):
                with self.subTest(system=system):
                    home = root / system
                    install = home / folder
                    (install / exe).parent.mkdir(parents=True)
                    (install / exe).touch()
                    (install / "data/base").mkdir(parents=True)
                    (install / "data/base/info.json").touch()
                    env = {"ProgramFiles(x86)": str(home), "APPDATA": str(home / "app")}
                    result = locate(platform=system, home=home, env=env)
                    self.assertEqual(result, Installation(install / exe, install / "data", home / mods))

    def test_explicit_paths_take_precedence_even_when_missing(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            env = {"FACTORIO_" + k: str(root / k) for k in ("EXE", "MODS", "DATA")}
            self.assertEqual(locate(env=env), Installation(root / "EXE", root / "DATA", root / "MODS"))
