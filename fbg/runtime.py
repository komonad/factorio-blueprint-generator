"""Run independent Space Age tests without touching the player's saves, library or settings."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
from pathlib import Path

ROOT = Path(os.getenv("FBG_HOME", Path.cwd())).expanduser().resolve()
WORK = ROOT / ".work" / "fbg"
PACKAGE = Path(__file__).resolve().parent
RESOURCES = PACKAGE / "resources"
NATIVE = PACKAGE / "native"
EXE = Path(
    os.getenv(
        "FACTORIO_EXE", r"C:\Program Files (x86)\Steam\steamapps\common\Factorio\bin\x64\factorio.exe"
    )
)
MODS = Path(os.getenv("FACTORIO_MODS", str(Path(os.environ.get("APPDATA", "")) / "Factorio/mods")))
DEPENDENCIES = ("flib_0.17.2.zip", "EditorExtensions_2.6.1.zip")
MODULES = ("base", "elevated-rails", "quality", "recycler", "space-age", "flib", "EditorExtensions")
MOD = "science-eda-lab"


def write_json(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


class Lab:
    def __init__(self, job="lab", *, vanilla=False):
        if not job or not job.replace("-", "").replace("_", "").isalnum():
            raise ValueError(job)
        self.root = (WORK / job).resolve()
        self.output = self.root / "script-output"
        mods = self.root / "mods"
        self.mod = mods / (MOD + "_0.1.0")
        self.output.mkdir(parents=True, exist_ok=True)
        mods.mkdir(exist_ok=True)
        self.mods = {}
        for dep in DEPENDENCIES:
            target = mods / dep
            source = MODS / dep
            if not target.exists() or digest(target) != digest(source):
                shutil.copyfile(source, target)
            self.mods[dep] = digest(target)
        names = list(MODULES)
        if not vanilla:
            names.append(MOD)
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
        write_json(mods / "mod-list.json", {"mods": [dict(name=n, enabled=True) for n in names]})
        config = self.root / "config.ini"
        config.write_text(
            "[path]\nread-data=__PATH__executable__/../../data\nwrite-data="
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
    lab = Lab("raw", vanilla=True)
    lab.command("dump", "--dump-data")
    print(lab.output / "data-raw-dump.json")
