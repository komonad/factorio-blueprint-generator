"""Run independent Space Age tests without touching the player's saves, library or settings."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
from pathlib import Path

from fbg.installation import locate

ROOT = Path(os.getenv("FBG_HOME", Path.cwd())).expanduser().resolve()
WORK = ROOT / ".work" / "fbg"
PACKAGE = Path(__file__).resolve().parent
RESOURCES = PACKAGE / "resources"
NATIVE = PACKAGE / "native"
GAME = locate()
EXE, GAME_DATA, MODS = GAME.executable, GAME.data, GAME.mods
DEPENDENCIES = ("flib_0.17.2.zip", "EditorExtensions_2.6.1.zip")
EXPANSION = ("elevated-rails", "quality", "recycler", "space-age")
MODULES = ("base", *EXPANSION, "flib", "EditorExtensions")
MOD = "science-eda-lab"


def write_json(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


class Lab:
    def __init__(self, job="lab", *, game=None):
        if not job or not job.replace("-", "").replace("_", "").isalnum():
            raise ValueError(job)
        if game not in (None, "base", "space-age"):
            raise ValueError(f"unknown game profile {game!r}")
        if not EXE.is_file():
            raise FileNotFoundError(f"Set FACTORIO_EXE to the Factorio executable (checked {EXE})")
        if not (GAME_DATA / "base/info.json").is_file():
            raise FileNotFoundError(f"Set FACTORIO_DATA to the game data directory (checked {GAME_DATA})")
        self.root = (WORK / job).resolve()
        self.output = self.root / "script-output"
        mods = self.root / "mods"
        self.mod = mods / (MOD + "_0.1.0")
        self.output.mkdir(parents=True, exist_ok=True)
        mods.mkdir(exist_ok=True)
        self.mods = {}
        for dep in DEPENDENCIES if game is None else ():
            target = mods / dep
            source = MODS / dep
            if not source.is_file():
                raise FileNotFoundError(
                    f"Missing {dep} in {MODS}. Set FACTORIO_MODS to the mods directory."
                )
            if not target.exists() or digest(target) != digest(source):
                shutil.copyfile(source, target)
            self.mods[dep] = digest(target)
        names = {"base"}
        if game != "base":
            names.update(EXPANSION)
        if game is None:
            names.update((*MODULES, MOD))
            write_json(
                self.mod / "info.json",
                dict(
                    name=MOD,
                    title="Factorio Blueprint Generator lab",
                    author="Factorio Blueprint Generator",
                    version="0.1.0",
                    factorio_version="2.1",
                    dependencies=["base", "space-age", "EditorExtensions"],
                ),
            )
        write_json(
            mods / "mod-list.json", {"mods": [dict(name=n, enabled=n in names) for n in (*MODULES, MOD)]}
        )
        config = self.root / "config.ini"
        config.write_text(
            f"[path]\nread-data={GAME_DATA.as_posix()}\nwrite-data="
            + self.root.as_posix()
            + "\n[general]\nlocale=en\n",
            encoding="utf-8",
        )
        self.base = [str(EXE), "--config", str(config), "--mod-directory", str(mods), "--disable-audio"]

    def command(self, phase, *args, timeout=600):
        log = self.root / (phase + ".log")
        with log.open("wb") as out:
            run = subprocess.run(
                self.base + [str(a) for a in args],
                cwd=self.root,
                stdout=out,
                stderr=subprocess.STDOUT,
                timeout=timeout,
            )
        text = log.read_text(encoding="utf-8", errors="replace")
        if run.returncode:
            if "FBG_INTERRUPTED: " in text:
                reason = text.split("FBG_INTERRUPTED: ", 1)[1].splitlines()[0]
                raise RuntimeError(f"environment interrupted the measurement: {reason} (log {log})")
            raise RuntimeError(f"{phase} failed ({run.returncode})\n{text[-2600:]}")
        return text

    def benchmark(self, control, config, ticks, *, fresh=False):
        (self.mod / "control.lua").write_text(control, encoding="utf-8")
        encoded = json.dumps(config, ensure_ascii=True, separators=(",", ":"))
        (self.mod / "cases.lua").write_text("return " + json.dumps(encoded), encoding="ascii")
        save = self.root / "empty.zip"
        if fresh or not save.is_file():
            self.command("create", "--map-gen-seed", "1907", "--create", save)
        result = self.output / "results.json"
        if result.exists():
            result.unlink()
        self.command("benchmark", "--benchmark", save, "--benchmark-ticks", ticks, "--benchmark-runs", 1)
        if not result.exists():
            raise RuntimeError(f"missing {result}, see {self.root / 'benchmark.log'}")
        return json.loads(result.read_text(encoding="utf-8"))


if __name__ == "__main__":
    lab = Lab("raw", game="space-age")
    lab.command("dump", "--dump-data")
    print(lab.output / "data-raw-dump.json")
