"""Read-only catalog queries and local installation checks."""

from __future__ import annotations

import json
import shutil
import sys

from fbg.planning.catalog import catalog
from fbg.runtime import DEPENDENCIES, EXE, GAME_DATA, MODS, WORK


def doctor(as_json=False):
    game = GAME_DATA / "base/info.json"
    version = json.loads(game.read_bytes())["version"] if game.is_file() else None
    rust = shutil.which("rustc")
    files = [EXE, game, GAME_DATA / "space-age/info.json", *(MODS / name for name in DEPENDENCIES)]
    missing = [str(p) for p in files if not p.is_file()]
    info = dict(
        python=sys.executable,
        rustc=rust,
        factorio=str(EXE),
        data=str(GAME_DATA),
        mods=str(MODS),
        version=version,
        catalog=catalog().data["version"],
        work=str(WORK),
        missing=missing,
        plan=True,
        layout=bool(rust),
        simulation=not missing,
    )
    if as_json:
        print(json.dumps(info, ensure_ascii=False, indent=2))
    else:
        for key in ("python", "rustc", "factorio", "data", "mods", "work", "version", "catalog"):
            print(f"{key:10} {info[key] or 'missing'}")
        print("Planning available")
        if not rust:
            print("Install Rust and put rustc on PATH for layout generation.")
        if missing:
            print(
                "Game simulation needs the following files. Check FACTORIO_EXE, FACTORIO_DATA and FACTORIO_MODS."
            )
            for path in missing:
                print("  " + path)
        elif version != info["catalog"]:
            print("Game version differs from the packaged recipe catalog.")
        else:
            print("Simulation files present")
    return int(bool(missing) or not rust)


def recipes(args):
    auto = args.surface == "auto"
    rules = catalog(args.game, None if auto else args.surface, args.expected)
    sites = {s: catalog(args.game, s, args.expected) for s in rules.data["surfaces"]} if auto else {}
    eligible = set().union(*(m.recipes for m in sites.values())) if auto else set(rules.recipes)
    matches = {}
    for name, rec in rules.data["recipes"].items():
        if args.query and args.query not in name:
            continue
        if args.produces and args.produces not in rec["outputs"]:
            continue
        if args.uses and args.uses not in rec["inputs"]:
            continue
        if name not in eligible and not (args.all or args.query or args.produces or args.uses):
            continue
        row = matches[name] = dict(rec, machines=rules.options[name], excluded=rules.excluded.get(name, []))
        if auto:
            row["sites"] = {s: m.options[name] for s, m in sites.items() if name in m.recipes}
            row["machines"] = sorted({k for values in row["sites"].values() for k in values})
            if not row["sites"] and not row["excluded"]:
                row["excluded"] = ["no common surface for the recipe and a supported machine"]
        if args.expected and ("shared_probability" in rec or "independent_probability" in rec):
            from fbg.planning.catalog import chance

            row["mean_outputs"] = {item: q * chance(rec, item) for item, q in rec["outputs"].items()}
    if not matches:
        raise ValueError(f"no matching recipe in {args.game}")
    info = dict(
        game=args.game,
        version=rules.data["version"],
        surface=args.surface,
        conditions=rules.properties,
        total=len(rules.data["recipes"]),
        eligible=len(eligible),
        matches=len(matches),
        recipes=matches,
    )
    if args.json:
        print(json.dumps(info, ensure_ascii=False, indent=2, default=float))
        return
    print(
        f"{args.game} {info['version']} / {args.surface} / {info['eligible']} eligible of {info['total']} prototypes"
    )

    def items(values):
        return " + ".join(f"{qty} {k}" for k, qty in values.items()) or "-"

    for name, rec in matches.items():
        state = ", ".join(rec["excluded"]) or ", ".join(rec["machines"])
        print(f"{name}  {items(rec['inputs'])} -> {items(rec['outputs'])}  [{state}]")
        for site, machines in rec.get("sites", {}).items():
            print(f"  {site}: {', '.join(machines)}")
        if rec.get("mean_outputs"):
            print(f"  mean outputs: {items(rec['mean_outputs'])}")
        if rec.get("ignored_by_productivity"):
            print(f"  exempt from productivity: {items(rec['ignored_by_productivity'])}")
        if rec.get("surface_conditions"):
            print(f"  surface conditions: {json.dumps(rec['surface_conditions'], default=float)}")
