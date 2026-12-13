"""Reconstruct measured candidates from exchange strings before comparing them."""

from collections import Counter
from hashlib import sha256
import json
from math import isclose,log
from pathlib import Path

from .board import Board, E, FLUID, LOAD, N, RULES, decode, move, opposite, segment, tiles
from .config import Job
from .interface import check_banks, check_edge
from .load import reconcile
from .metrics import axes, observed, physical, select
from .model import pareto


def restore(text):
    doc=decode(text)["blueprint"]
    b=Board()
    b.entities=doc["entities"]
    b.wires=doc.get("wires",[])
    terminals=set()
    for e in b.entities:
        for pt in tiles(e):
            if pt in b.occ:
                raise ValueError(f"overlapping entities at {pt}")
            b.occ[pt]=e
        if e["name"]==LOAD and e.get("type")=="input":
            b.sinks[pt]=None
        if e["name"].endswith("underground-belt") or e["name"]=="pipe-to-ground":
            terminals.add(pt)

    # The open end of a pipe-to-ground faces away from its underground connection.
    while terminals:
        p=terminals.pop()
        e=b.occ[p]
        pipe=e["name"]=="pipe-to-ground"
        tier="pipe" if pipe else e["name"].split("-")[0]
        d=e.get("direction",N)
        reach=10 if pipe else RULES["belts"][tier]["reach"]
        back=pipe or e["type"]=="output"
        step=opposite(d) if back else d
        for length in range(1,reach+1):
            q=move(p,step,length)
            z=b.occ.get(q)
            if not z or z["name"]!=e["name"]:
                continue
            if pipe:
                match=z.get("direction",N)==step
            else:
                match=z.get("direction",N)==d and z["type"]!=e["type"]
            if match:
                if q not in terminals:
                    raise ValueError(f"multiple underground partners for {q}")
                terminals.remove(q)
                break
        else:
            raise ValueError(f"no underground partner for {p}")
        a,z=(q,p) if back and not pipe else (p,q)
        direction=step if pipe else d
        for pos,_ in segment(a,move(z,direction)):
            key=(*pos,direction%8,tier)
            if key in b.jumps:
                raise ValueError(f"overlapping underground runs at {pos}")
            b.jumps[key]=(a,z)
    return b


def check_output(out,warmup,seconds,strict):
    series=out["series"][warmup:]
    target=out["target"]
    total=sum(series)
    if len(series)!=seconds or total!=out["total"] or sum(out["lanes"])!=total:
        raise ValueError("inconsistent output counters")
    if not isclose(total/seconds,out["rate"]) or total<target*seconds-1e-8:
        raise ValueError("output below target")
    if not out["passed"] or (strict or target>=240) and min(series)<target:
        raise ValueError("output failed its sampling criterion")
    if target==240 and (out["lanes"]!=[120*seconds]*2 or max(series)!=240):
        raise ValueError("incomplete or overcounted full belt")


def audited(folder):
    p=Path(folder)
    def read(name):
        return json.loads((p/name).read_text(encoding="utf-8"))
    report=read("validation.json")
    case,=report["cases"]
    job=Job.read(p/"replay.json" if (p/"replay.json").exists() else p/"request.json")
    plan,_=job.plan()
    text=(p/"blueprint.txt").read_text(encoding="utf-8").strip()
    checksum=sha256(text.encode()).hexdigest()
    if case["blueprint_sha256"]!=checksum:
        raise ValueError("exchange string differs from validation")
    if not case["passed"] or case["errors"] or case["counter_residual"]:
        raise ValueError("failed simulation")
    seconds=report["seconds"]
    if job.levels!=report["levels"] or job.strict!=report.get("strict",False):
        raise ValueError("research or sampling policy mismatch")
    if seconds<=0 or not report["warmup"] or reconcile(case,job.levels,seconds):
        raise ValueError("production counter mismatch")
    demand=Counter()
    for out in case["outputs"]:
        check_output(out,report["warmup"],seconds,job.strict)
        demand[out["name"]]+=out["target"]
    if demand.keys()!=plan.targets.keys() or any(not isclose(v,float(plan.targets[k])) for k,v in demand.items()):
        raise ValueError("plan and simulated targets differ")
    b=restore(text)
    from .board import check_quality
    from .poles import Grid
    check_quality(b.entities,case,grid=Grid.parse(job.power))
    left=check_edge(b.entities)
    right=b.bounds()[2]-1
    for e in b.entities:
        if e["name"] not in (LOAD,FLUID):
            continue
        output=e["name"]==LOAD and e.get("type")=="input"
        if next(tiles(e))[0]!=(right if output else left):
            raise ValueError(f"interface away from the perimeter at {e['position']}")
        if e["name"]==LOAD and e.get("direction",N)!=E:
            raise ValueError("loader facing away from flow")
    banks=check_banks(case["inputs"])
    if len(case["outputs"])!=len(b.sinks):
        raise ValueError("wrong number of sinks")
    guards=case.get("buffer_checks",[])
    switches=sum(bool(m.get("set_recipe")) for m in case["machines"])
    if len(guards)!=len(case.get("buffer_assignments",[])) or any(g["shortage_ticks"] or g["ticks"]!=60*seconds for g in guards):
        raise ValueError("missing or starved buffer")
    if switches and not guards:
        raise ValueError("unguarded recipe switching")
    metrics=physical(b,plan,job.build_prices,job.input_prices)
    if {k:v["count"]for k,v in banks.items()}!=metrics["inlets"]:
        raise ValueError("loader counts differ from measurement")
    from .goals import enforce
    enforce(job.constraints,metrics,plan)
    if (case["revived"]!=metrics["entities"] or case["arms"]!=metrics["arms"] or
        case["direct"]!=metrics["direct"] or case["underground_pairs"]!=metrics["underground_pairs"] or
        len(case["machines"])!=metrics["machines"] or case["counts"]!=metrics["counts"]):
        raise ValueError("entity inventory differs from simulation")
    if report.get("arm_activity") and (len(case["hands"])!=case["arms"] or
         any(h["moved"]!=sum(h["items"].values()) or not isclose(h["rate"],h["moved"]/seconds) for h in case["hands"])):
        raise ValueError("arm counter mismatch")
    if metrics["roboports"]:
        expected=dict(ports=metrics["roboports"],tiles=metrics["area"],missing=0)
        if case.get("construction")!=expected:
            raise ValueError("unverified construction coverage")
    observed_metrics=observed(case,seconds,plan,job.input_prices)
    for k in ("coverage_per_beacon","towers_per_machine","across_rows","across_columns"):
        if k in observed_metrics and not isclose(metrics[k],observed_metrics[k]):
            raise ValueError(f"beacon coverage mismatch for {k}")
    metrics.update(observed_metrics)
    detail=read("manifest.json")
    metrics["buffered_hands"]=sum(len(c["buffers"]) for c in detail["cells"])
    record=detail["candidate"]
    if record["status"]!="verified" or not record["metrics"]["passed"]:
        raise ValueError("missing verification")
    for k,v in metrics.items():
        if k in record["metrics"] and isinstance(v,(float,int)) and not isclose(v,record["metrics"][k]):
            raise ValueError(f"incorrect reported {k}: {record['metrics'][k]} vs {v}")
    metrics.update(switches=switches,contacts=sum(m["beacons"] for m in case["machines"]),
                   shared=sum(n for k,n in metrics.get("tower_usage",{}).items() if int(k)>=2))
    environment=dict(levels=job.levels,targets_s=dict(demand),external=sorted(job.raw),
                     build_prices=job.build_prices,input_prices=job.input_prices,strict=job.strict,
                     version=report["version"],dependencies=report["dependencies"])
    groups={}
    machines=case["machines"]
    for machine in machines:
        recipe=" / ".join(sorted(machine.get("run_ticks",{}))) if machine.get("set_recipe") else machine.get("recipe")
        key=recipe or machine["name"]
        bucket=groups.setdefault(key,dict(machines=0,contacts=0,profiles=[]))
        bucket["machines"]+=1
        bucket["contacts"]+=machine["beacons"]
        if machine.get("utilization") is not None:
            bucket["profiles"].append(machine["utilization"])
    for group in groups.values():
        loads=group.pop("profiles")
        if loads:
            group.update(minimum_load=min(loads),mean_load=sum(loads)/len(loads),maximum_load=max(loads))
    metrics["machine_usage"]=dict(sorted(Counter(m["beacons"] for m in machines).items()))
    return dict(name=p.name,sha256=checksum,metrics=metrics,seconds=seconds,
                warmup=report["warmup"],environment=environment,groups=groups,
                inputs_s={k:float(v) for k,v in plan.inputs.items()},
                buildings=Counter(m["name"] for m in machines))


def beacon_delta(before,after):
    """Decompose T = machines × contacts per machine / contacts per tower by log mean."""
    a,b=before["beacons"],after["beacons"]
    if not min(a,b,before["contacts"],after["contacts"]):
        return None
    scale=(b-a)/log(b/a) if a!=b else a
    effects={}
    for key,sign in (("machines",1),("towers_per_machine",1),("coverage_per_beacon",-1)):
        effects[key]=sign*scale*log(after[key]/before[key])
    if not isclose(sum(effects.values()),b-a,abs_tol=1e-7):
        raise ValueError("inconsistent coverage statistics")
    return effects


def rank(folders,objective="balanced",slack=.05,timing=None,reference=None):
    if not 0<=slack<=1:
        raise ValueError("area slack must lie in [0,1]")
    if not folders:
        raise ValueError("at least one candidate required")
    environment=None
    candidates=[]
    seen=set()
    for path in folders:
        try:
            row=audited(path)
        except (KeyError,ValueError) as ex:
            raise ValueError(f"{path}: {ex}") from ex
        if row["name"] in seen:
            raise ValueError(f"duplicate candidate name {row['name']}")
        seen.add(row["name"])
        context=row.pop("environment")
        if candidates and context!=environment:
            raise ValueError("different demands, external materials, prices, research, validation policy or mods")
        environment=context
        if timing:
            name=row["name"]
            if timing["blueprints"].get(name)!=row["sha256"] or timing["levels"]!=context["levels"]:
                raise ValueError(f"missing matched timings for {name}")
            row["metrics"]["tick_us"]=timing["summary"][name]["tick_us"]
        if reference:
            row["beacon_delta"]=beacon_delta(reference["metrics"],row["metrics"])
        candidates.append(row)
    def vector(row):
        m=row["metrics"]
        return axes(m)+((m["tick_us"],) if timing else ())
    frontier=pareto(candidates,vector)
    if objective=="time":
        if not timing:
            raise ValueError("time ranking requires --timing")
        winner=min(frontier,key=lambda t:t["metrics"]["tick_us"])
    else:
        winner=select(frontier,objective,slack)
    summary=("depth","interface_width","area","used_fraction","entities","machines","arms","direct",
             "beacons","contacts","coverage_per_beacon","towers_per_machine","shared","across_rows",
             "roboports","construction_missing","perimeter_missing","robot_networks","logistics_missing",
             "surface_belts","underground_ends","splitters","belt_entities","pipe_entities","surface_pipes","pipe_ends","largest_void","vacant",
             "parallel_columns","underground_pairs","hand_tunnels","belt_tiles","pipe_tiles","routing_tiles",
             "cost_index","input_index","ports","inlets","input_belts","poles","buffered_hands","switches","lane_usage","surface_usage","hand_activity","tick_us",
             "observed_inputs_s","machine_usage","tower_usage")
    for row in candidates:
        row["metrics"]={k:row["metrics"][k] for k in summary if k in row["metrics"]}
    return dict(objective=objective,area_slack=slack,selected=winner["name"],environment=environment,reference=reference,
                frontier=[r["name"] for r in frontier],candidates=candidates)
