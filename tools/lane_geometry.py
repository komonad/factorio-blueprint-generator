# /// script
# requires-python = ">=3.10"
# dependencies = ["ortools==9.15.6755"]
# ///
"""CP-SAT lane geometry for a demand-driven shared splitter tree.

Generalises tools/inlet_search.py (a two-input -> two-tap lane geometry) to
the early-depth / max_depth band feeder: one splitter tree shared by several
materials and by every band.  The model is *not* an n == 8 constant: the
leaf count, the per-leaf lane ledger and the coal side-load sites are all
derived from the demand numbers (machines, machine rate, input rates, belt
capacity, depth cap).

What is modelled
----------------
* a complete binary tree of plain splitters, depth d, leaves L = 2**d;
* lane capacity Lambda = belt / 2; a belt has two independent lanes;
* plain splitter rule (wiki): each lane is halved independently and keeps its
  lane index (splitter_plain in engine/placement/lane_contract.rs);
* a side-load (coal) can be added to one lane of a belt, at any tree edge;
  the lane must still fit in Lambda (side-loads fill one lane);
* every leaf must receive ore/L and coal/L (the exact per-band demand).

The solver minimises the number of side-load sites (then their depth): using
the demand-driven leaf count it finds the minimal "inject once per branch"
plan that the shared tree needs -- the same plan a lane-aware manifold has
to realise geometrically.  The per-node lane states form the lane ledger.

Usage
-----
  python tools/lane_geometry.py solve --machines 96 --machine-rate 0.625 \
      --ore 60 --coal 2.16 --belt 60 --max-depth 44 --out plan.json
  python tools/lane_geometry.py check plan.json

The JSON plan is consumed by the search integration in
engine/placement/lane_geometry.rs (same derivation, no hard-coded n == 8).
"""

import argparse
import json
from ortools.sat.python import cp_model

SCALE = 10000  # rates are stored as 1e-4 items/second integers
EPS = 1e-9


def est_width(leaves, machines):
    """Same width estimate the lane search uses: 2 * per_leaf + 5 + 13."""
    per_leaf = machines // leaves
    return 2 * per_leaf + 5 + 13


def candidate_leaves(machines, machine_rate, ore, coal, belt, max_depth):
    """Power-of-two leaf counts derived from demand (never a constant 8)."""
    lane = belt / 2.0
    out = []
    leaves = 2
    while leaves <= machines:
        if machines % leaves == 0:
            per_leaf = machines // leaves
            leaf_rate = per_leaf * machine_rate
            leaf_ore = ore / leaves
            leaf_coal = coal / leaves
            if abs(leaf_rate - leaf_ore) <= 1e-6:
                if leaf_ore <= lane + EPS and leaf_coal <= lane + EPS:
                    w = est_width(leaves, machines)
                    fits = max_depth is None or w <= max_depth
                    out.append(
                        dict(
                            leaves=leaves,
                            per_leaf=per_leaf,
                            leaf_ore=leaf_ore,
                            leaf_coal=leaf_coal,
                            est_width=w,
                            fits=fits,
                        )
                    )
        leaves *= 2
    # fit-first, then smallest fan-out: d44 gives leaves=8 (est_width=42<=44).
    out.sort(key=lambda p: (not p["fits"], p["leaves"]))
    return out


def _int(x):
    return int(round(x * SCALE))


def solve_plan(leaves, ore, coal, belt, seconds=30.0, pure_lane=False):
    """CP-SAT model for one leaf count.  Returns (status, plan|None)."""
    depth = leaves.bit_length() - 1
    lane = belt / 2.0
    lane_s = _int(lane)
    ore_s = _int(ore)
    coal_s = _int(coal)
    ore_lane = []
    for l in range(depth + 1):
        v = ore_s / (2 ** (l + 1))
        if abs(v - round(v)) > 1e-6:
            return "NOT_DIVISIBLE", None
        ore_lane.append(int(round(v)))
    leaf_coal = coal_s / leaves
    if abs(leaf_coal - round(leaf_coal)) > 1e-6:
        return "NOT_DIVISIBLE", None
    leaf_coal = int(round(leaf_coal))

    m = cp_model.CpModel()
    coal_v = {}
    inj_v = {}
    for l in range(depth + 1):
        for i in range(1 << l):
            for k in (0, 1):
                coal_v[l, i, k] = m.new_int_var(0, lane_s, f"c_{l}_{i}_{k}")
                inj_v[l, i, k] = m.new_int_var(0, lane_s, f"j_{l}_{i}_{k}")
    for k in (0, 1):
        m.add(coal_v[0, 0, k] == inj_v[0, 0, k])
    for l in range(1, depth + 1):
        for i in range(1 << l):
            p = i // 2
            for k in (0, 1):
                m.add(2 * (coal_v[l, i, k] - inj_v[l, i, k]) == coal_v[l - 1, p, k])

    # capacity on every lane of every belt
    for l in range(depth + 1):
        for i in range(1 << l):
            for k in (0, 1):
                m.add(coal_v[l, i, k] + ore_lane[l] <= lane_s)
    # leaf ledger: ore + coal exactly the band demand
    for i in range(1 << depth):
        m.add(coal_v[depth, i, 0] + coal_v[depth, i, 1] == leaf_coal)

    # at most one side-load lane per node; used indicator
    used = {}
    for l in range(depth + 1):
        for i in range(1 << l):
            u = m.new_bool_var(f"u_{l}_{i}")
            used[l, i] = u
            sel = m.new_bool_var(f"s_{l}_{i}")  # true -> lane 0 is the target
            m.add(inj_v[l, i, 1] == 0).only_enforce_if(sel)
            m.add(inj_v[l, i, 0] == 0).only_enforce_if(sel.Not())
            m.add(inj_v[l, i, 0] + inj_v[l, i, 1] >= 1).only_enforce_if(u)
            m.add(inj_v[l, i, 0] + inj_v[l, i, 1] == 0).only_enforce_if(u.Not())

    if pure_lane:
        for l in range(depth + 1):
            for i in range(1 << l):
                for k in (0, 1):
                    b = m.new_bool_var(f"p_{l}_{i}_{k}")
                    m.add(coal_v[l, i, k] == 0).only_enforce_if(b)
                    m.add(coal_v[l, i, k] > 0).only_enforce_if(b.Not())

    m.minimize(sum(used.values()) * 1000 + sum(l * used[l, i] for (l, i) in used))
    solver = cp_model.CpSolver()
    solver.parameters.max_time_in_seconds = seconds
    solver.parameters.num_workers = 8
    st = solver.solve(m)
    name = solver.status_name(st)
    if st not in (cp_model.OPTIMAL, cp_model.FEASIBLE):
        return name, None
    plan = {
        "status": name,
        "objective": solver.objective_value,
        "bound": solver.best_objective_bound,
        "leaves": leaves,
        "depth": depth,
        "splitters": leaves - 1,
        "injections": [],
        "leaves_lane": [],
        "nodes": [],
    }
    for l in range(depth + 1):
        for i in range(1 << l):
            for k in (0, 1):
                c = solver.value(coal_v[l, i, k])
                j = solver.value(inj_v[l, i, k])
                if j:
                    plan["injections"].append(
                        dict(level=l, node=i, lane=k, amount=j / SCALE)
                    )
    for i in range(1 << depth):
        plan["leaves_lane"].append(
            [[ore_lane[depth] / SCALE, solver.value(coal_v[depth, i, 0]) / SCALE],
             [ore_lane[depth] / SCALE, solver.value(coal_v[depth, i, 1]) / SCALE]]
        )
    for l in range(depth + 1):
        for i in range(1 << l):
            plan["nodes"].append(
                dict(level=l, node=i,
                     lane0=[ore_lane[l] / SCALE, solver.value(coal_v[l, i, 0]) / SCALE],
                     lane1=[ore_lane[l] / SCALE, solver.value(coal_v[l, i, 1]) / SCALE])
            )
    return name, plan


def verify_plan(plan):
    """Independent arithmetic check of a plan (no CP-SAT involved)."""
    errs = []
    L = plan["leaves"]
    d = plan["depth"]
    if L != 1 << d:
        errs.append("leaves is not a power of two")
    lane = plan["belt"] / 2.0
    ore, coal = plan["ore"], plan["coal"]
    inj = {}
    for x in plan["injections"]:
        k = (x["level"], x["node"])
        inj.setdefault(k, [0.0, 0.0])[x["lane"]] += x["amount"]
    flow = {}
    for l in range(d + 1):
        for i in range(1 << l):
            for k in (0, 1):
                if l == 0:
                    v = inj.get((0, 0), [0.0, 0.0])[k]
                else:
                    v = flow[l - 1, i // 2, k] / 2.0 + inj.get((l, i), [0.0, 0.0])[k]
                flow[l, i, k] = v
                ol = ore / (2 ** (l + 1))
                if v + ol > lane + 1e-6:
                    errs.append(f"capacity {l},{i},lane{k}: {v + ol} > {lane}")
    for i in range(L):
        tot_ore = sum(ore / (2 ** (d + 1)) for k in (0, 1))
        tot_coal = flow[d, i, 0] + flow[d, i, 1]
        if abs(tot_ore - ore / L) > 1e-6:
            errs.append(f"leaf {i} ore {tot_ore} != {ore / L}")
        if abs(tot_coal - coal / L) > 1e-6:
            errs.append(f"leaf {i} coal {tot_coal} != {coal / L}")
    if plan["splitters"] != L - 1:
        errs.append("splitters != leaves - 1")
    return errs


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("solve")
    s.add_argument("--machines", type=int, required=True)
    s.add_argument("--machine-rate", type=float, required=True)
    s.add_argument("--ore", type=float, required=True)
    s.add_argument("--coal", type=float, required=True)
    s.add_argument("--belt", type=float, default=60.0)
    s.add_argument("--max-depth", type=float, default=None)
    s.add_argument("--seconds", type=float, default=30.0)
    s.add_argument("--pure-lane", action="store_true")
    s.add_argument("--out", type=str)
    c = sub.add_parser("check")
    c.add_argument("plan")
    a = ap.parse_args()

    if a.cmd == "check":
        plan = json.load(open(a.plan, encoding="utf-8"))
        errs = verify_plan(plan)
        print(json.dumps({"ok": not errs, "errors": errs}, ensure_ascii=False))
        raise SystemExit(1 if errs else 0)

    cands = candidate_leaves(a.machines, a.machine_rate, a.ore, a.coal, a.belt, a.max_depth)
    print("candidate leaves:", json.dumps(cands))
    chosen = None
    for cand in cands:
        st, plan = solve_plan(cand["leaves"], a.ore, a.coal, a.belt, a.seconds,
                              pure_lane=a.pure_lane)
        print(f"leaves={cand['leaves']} -> {st}")
        if plan:
            chosen = plan
            chosen.update(
                machines=a.machines,
                machine_rate=a.machine_rate,
                ore=a.ore,
                coal=a.coal,
                belt=a.belt,
                max_depth=a.max_depth,
                per_leaf=cand["per_leaf"],
                leaf_ore=cand["leaf_ore"],
                leaf_coal=cand["leaf_coal"],
                est_width=cand["est_width"],
                candidate_plans=cands,
            )
            break
    if chosen is None:
        print("INFEASIBLE: no leaf count works")
        raise SystemExit(2)
    chosen["verify_errors"] = verify_plan(chosen)
    text = json.dumps(chosen, indent=2, ensure_ascii=False)
    if a.out:
        open(a.out, "w", encoding="utf-8").write(text + "\n")
    print(text)


if __name__ == "__main__":
    main()
