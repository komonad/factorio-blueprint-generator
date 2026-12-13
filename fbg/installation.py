"""Resolve the game installation independently from the player's data directory."""

from __future__ import annotations

import os
import shutil
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Mapping


@dataclass(frozen=True)
class Installation:
    executable: Path
    data: Path
    mods: Path


def _candidates(platform, home, env):
    if platform == "win32":
        programs = Path(env.get("ProgramFiles", r"C:\Program Files"))
        steam = Path(env.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / "Steam"
        roots = [steam / "steamapps/common/Factorio", programs / "Factorio"]
        appdata = Path(env.get("APPDATA", home / "AppData/Roaming"))
        return [root / "bin/x64/factorio.exe" for root in roots], [appdata / "Factorio/mods"]
    if platform == "darwin":
        support = home / "Library/Application Support"
        roots = [support / "Steam/steamapps/common/Factorio", Path("/Applications"), home / "Applications"]
        return [root / "factorio.app/Contents/MacOS/factorio" for root in roots], [
            support / "factorio/mods"
        ]
    flatpak = home / ".var/app/com.valvesoftware.Steam"
    roots = [
        root / "steamapps/common/Factorio"
        for root in (home / ".steam/steam", home / ".local/share/Steam", flatpak / ".local/share/Steam")
    ]
    roots += [home / ".factorio", home / "factorio", Path("/opt/factorio")]
    return [root / "bin/x64/factorio" for root in roots], [
        home / ".factorio/mods",
        flatpak / ".factorio/mods",
    ]


def locate(*, platform=None, home=None, env: Mapping[str, str] | None = None) -> Installation:
    env = os.environ if env is None else env
    platform = platform or sys.platform
    candidates, mods = _candidates(platform, home or Path.home(), env)
    if env.get("FACTORIO_EXE"):
        exe = Path(env["FACTORIO_EXE"]).expanduser()
    else:
        on_path = shutil.which("factorio", path=env.get("PATH", ""))
        if on_path:
            candidates.insert(0, Path(on_path))
        exe = next((path for path in candidates if path.is_file()), candidates[0])
    exe = exe.resolve()
    if env.get("FACTORIO_DATA"):
        data = Path(env["FACTORIO_DATA"]).expanduser()
    else:
        nearby = [p / "data" for p in exe.parents[:3]]
        default = exe.parent.parent if platform == "darwin" else exe.parent.parent.parent
        data = next((d for d in nearby if (d / "base/info.json").is_file()), default / "data")
    if env.get("FACTORIO_MODS"):
        mod_dir = Path(env["FACTORIO_MODS"]).expanduser()
    else:
        mods.append(data.parent / "mods")
        mod_dir = next((d for d in mods if d.is_dir()), mods[0])
    return Installation(exe, data.resolve(), mod_dir.resolve())
