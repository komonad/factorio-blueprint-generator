"""Generate local alternatives from material, geometry and measured load."""

from dataclasses import replace

from fbg.planning.model import REC

# A replay records only decisions that differ from the graph-wide policy.
OPTIONS = {
    "recessed_feeds": (False, True),
    "feed_mode": ("forward", "compact", "counter", "perimeter"),
    "islands": (False, True),
    "star": (False, True),
    "fold": (False, True),
    "independent_feeds": (False, True),
    "pair_bus": (False, True),
    "opposed": (0, 1, 2),
    "individual": (False, True),
    "switches": (False, True),
    "pair": (False, True),
    "direct": (False, True),
    "casters": (0, 1, 2, 3),
    "outlets": (2, 3, 4, 5, 6),
    "bulk_outlets": (2, 3, 4, 5, 6),
    "bridge": (0, 8),
    "towers": tuple(range(2, 13)),
    "hand_use": (0.76, 0.64),
    "max_taps": (1, 2, 3, 4),
}


def policy(cfg, item):
    changes = {name: value for material, name, value in cfg.choices if material == item}
    for name, value in changes.items():
        if name not in OPTIONS or not any(type(v) is type(value) and v == value for v in OPTIONS[name]):
            raise ValueError(f"invalid motif decision {name}={value}")
    return replace(cfg, **changes) if changes else cfg


def alter(cfg, item, **opts):
    changes = {(material, name): v for material, name, v in cfg.choices}
    for name, v in opts.items():
        if getattr(cfg, name) == v:
            changes.pop((item, name), None)
        else:
            changes[item, name] = v
    return replace(cfg, choices=tuple((k, n, v) for (k, n), v in sorted(changes.items())))


def kind(c):
    d = c.details
    if c.kind != "row":
        return c.kind
    if d.get("opposed"):
        return "opposed"
    if d.get("switch"):
        return "switch"
    if d.get("bridge"):
        return "bridge"
    if d.get("flanks"):
        return "flank"
    if d.get("branches"):
        return "multi-output"
    return "direct" if d.get("chain") else "row"


def alternatives(g, c):
    """Branch on a particular structural decision, preserving unrelated producers."""
    item = c.details.get("item") or (c.outputs[0].item if c.outputs else None)
    if not item or item in g.p.raw or "|" in item or c.kind in ("goal", "join", "fork"):
        return
    base = g.cfg
    cfg = policy(base, item)
    op = kind(c)
    if op == "perimeter" or (c.kind == "row" and len(c.details.get("tracks", ())) >= 2):
        for mode in OPTIONS["feed_mode"]:
            if mode != cfg.feed_mode:
                yield alter(base, item, feed_mode=mode)
    if op == "opposed":
        if any(t.full for t in c.inputs):
            yield alter(base, item, independent_feeds=True)
        yield alter(base, item, opposed=0)
    elif op == "switch":
        yield alter(base, item, switches=False)
    elif op == "island":
        yield alter(base, item, islands=False)
    elif op == "fan":
        if cfg.serial_feeds:
            yield alter(base, item, recessed_feeds=not cfg.recessed_feeds)
        yield alter(base, item, fold=False)
    elif op == "star":
        yield alter(base, item, star=False)
    elif op == "flank":
        yield alter(base, item, casters=0)
    elif op == "bridge":
        yield alter(base, item, bridge=0)
    elif op == "multi-output":
        n = len(c.outputs)
        if n > 2:
            if c.details.get("chain"):
                yield alter(base, item, outlets=n - 1)
            else:
                yield alter(base, item, bulk_outlets=n - 1)
        else:
            yield alter(base, item, pair=False)
    elif op == "direct":
        yield alter(base, item, direct=False)
    elif op == "row" and len(g.p.ingredients(c.details["recipe"])) > 1 and cfg.casters != 3:
        yield alter(base, item, casters=3)
    if cfg.towers >= 4 and op not in ("fan", "star", "island"):
        yield alter(base, item, towers=cfg.towers - 2)


def overflow_inputs(plan):
    """Give end uses priority over downstream conversion of refinery coproducts."""
    from fbg.planning.model import FLUIDS

    coproducts = [set(REC[r]["outputs"]) & FLUIDS for r in plan.runs if len(REC[r]["outputs"]) > 1]
    consumers = {
        k: {r for r in plan.runs if k in plan.ingredients(r)} for group in coproducts for k in group
    }
    return {
        (r, k)
        for group in coproducts
        for k in group
        for r in consumers[k]
        if len(consumers[k]) > 1 and set(REC[r]["outputs"]) & (group - {k})
    }
