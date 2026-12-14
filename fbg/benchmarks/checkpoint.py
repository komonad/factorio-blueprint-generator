"""Repeatable, loopback-only Factorio snapshots for interleaved timing trials."""

from __future__ import annotations

import json
import secrets
import socket
import subprocess
from hashlib import sha256
from pathlib import Path
from time import monotonic, sleep
from zipfile import ZipFile

from fbg.benchmarks.array import load
from fbg.benchmarks.continuous import read_chunks, window
from fbg.runtime import EXE, GAME_DATA, Lab, digest, write_json
from fbg.validation.simulation import CONTROL


def configure(lab, document):
    payload = json.dumps(document, ensure_ascii=True, separators=(",", ":"))
    (lab.mod / "cases.lua").write_text("return " + json.dumps(payload), encoding="ascii")


def produce(lab, source, *, timeout=2700):
    """Use a private headless instance. Its map and server settings stay in the lab."""
    template = GAME_DATA / "server-settings.example.json"
    settings = json.loads(template.read_text(encoding="utf8"))
    settings.update(
        name="Offline benchmark",
        visibility={"public": False, "lan": False},
        username="",
        token="",
        password="",
        game_password=secrets.token_urlsafe(24),
        require_user_verification=False,
        auto_pause=False,
        autosave_interval=0,
        auto_pause_when_players_connect=False,
    )
    conf = lab.root / "local.json"
    write_json(conf, settings)
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    path = lab.root / "stage.log"
    signal = lab.output / "checkpoint.txt"
    signal.unlink(missing_ok=True)
    save = lab.root / "saves" / "ready.zip"
    if save.exists():
        save.replace(save.with_suffix(".previous.zip"))
    cmd = lab.base + [
        "--start-server",
        str(source),
        "--server-settings",
        str(conf),
        "--bind",
        f"127.0.0.1:{port}",
    ]
    with path.open("wb") as log:
        p = subprocess.Popen(
            cmd,
            cwd=lab.root,
            stdin=subprocess.DEVNULL,
            stdout=log,
            stderr=subprocess.STDOUT,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        try:
            deadline = monotonic() + timeout
            while not (signal.is_file() and save.is_file()):
                if p.poll() is not None:
                    raise RuntimeError(path.read_text(encoding="utf8", errors="replace")[-1500:])
                if monotonic() > deadline:
                    raise TimeoutError("warmup did not reach the checkpoint")
                sleep(0.25)
        finally:
            # The pause signal can precede the final rename of ready.tmp.zip.
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait(timeout=10)
    with ZipFile(save) as archive:
        if not archive.namelist() or archive.testzip() is not None:
            raise ValueError("incomplete snapshot")
    return int(signal.read_text(encoding="ascii"))


def stage(folder, settings, *, warmup=665, prefix="stage", control=CONTROL):
    specimen, _, levels, _ = load(folder)
    return stage_case(specimen, levels, settings, warmup=warmup, prefix=prefix, control=control)


def stage_case(specimen, levels, settings, *, warmup, prefix, control=CONTROL):
    """Create a checkpoint for measurement. A checkpoint carries no throughput verdict."""
    signature = sha256(specimen["text"].encode()).hexdigest()
    name = specimen["id"]
    if specimen["width"] + 112 > settings["dx"] or specimen["height"] + 112 > settings["dy"]:
        raise ValueError("insufficient plot spacing")
    lab = Lab(prefix + "-" + name)
    cfg = dict(
        cases=[specimen],
        array=settings,
        levels=levels,
        warmup=warmup,
        materials=sorted({out["name"] for out in specimen["sinks"]}),
        traces=[],
    )
    lua = "\n".join(
        p.read_text(encoding="utf8")
        for p in (
            Path(control),
            Path(__file__).with_name("continuous.lua"),
            Path(__file__).with_name("checkpoint.lua"),
        )
    )
    identity = dict(
        blueprint_sha256=signature,
        array=settings,
        surface=specimen["surface"],
        levels=levels,
        warmup=warmup,
        dependencies=lab.mods,
        control_sha256=sha256(lua.encode()).hexdigest(),
        engine_sha256=digest(EXE),
    )
    save = lab.root / "saves" / "ready.zip"
    archive = lab.root / "snapshot.json"
    if archive.exists() and save.is_file():
        previous = json.loads(archive.read_text(encoding="utf8"))
        if previous["identity"] == identity and previous["save"] == digest(save):
            return lab, cfg, save
    save.parent.mkdir(exist_ok=True)
    (lab.mod / "control.lua").write_text(lua, encoding="utf8")
    configure(lab, cfg)
    seed = lab.root / "cold.zip"
    if not seed.is_file():
        lab.command("create", "--create", seed, "--map-gen-seed", 1907)
    print("warm", name, warmup, flush=True)
    tick = produce(lab, seed)
    if tick != (warmup - 1) * 60 or not save.is_file():
        raise ValueError("snapshot time mismatch")
    write_json(archive, dict(identity=identity, save=digest(save)))
    return lab, cfg, save


def replay(stage_info, *, seconds, profile=None):
    """Replay from the recorded tick and return the log or the raw output observations."""
    lab, cfg, save = stage_info
    warmup = cfg["warmup"]
    timing = profile is not None
    options = dict(cfg, start=warmup, stop=warmup + seconds, timing_only=timing)
    configure(lab, options)
    evidence = lab.output / "continuous.jsonl"
    resume = lab.output / "resume.json"
    resume.unlink(missing_ok=True)
    if not timing:
        evidence.unlink(missing_ok=True)
    args = ["--benchmark", save, "--benchmark-runs", 1, "--benchmark-ticks", (seconds + 1) * 60 + 2]
    if timing:
        args += ["--benchmark-verbose", profile]
    log = lab.command("timing" if timing else "continuous", *args, timeout=2700)
    info = json.loads(resume.read_text(encoding="utf8"))
    if info["stage"] != (warmup - 1) * 60 or not info["stage"] < info["first"] <= warmup * 60:
        raise ValueError(f"unexpected first resumed tick {info}")
    return log if timing else evidence


def run(stage_info, *, seconds=120, profile=None):
    evidence = replay(stage_info, seconds=seconds, profile=profile)
    if profile is not None:
        return evidence
    lab, cfg, _ = stage_info
    warmup = cfg["warmup"]
    (md,) = cfg["cases"]
    streams, stop, version = read_chunks(evidence, md, cfg["array"], warmup, warmup + seconds)
    quality = window(streams, warmup, warmup, stop, strict=cfg["array"].get("strict", False))
    proof = json.loads((lab.root / "snapshot.json").read_text(encoding="utf8"))
    proof.update(version=version, validation=quality)
    write_json(lab.root / "production.json", proof)
    return proof
