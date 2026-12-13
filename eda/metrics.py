"""Comparable physical bills, normalized input flows and inventory deltas."""

from __future__ import annotations
from collections import Counter
from .board import LOAD,FLUID,MACH,POWER,move,tiles
from .model import REC, RAW
from .optimizer import RAW_WEIGHTS
from .poles import POLES


# A configurable purchasing index. It is independent of the ore required for operating the line.
UNIT_PRICE={
    "turbo-transport-belt":1.0, "turbo-underground-belt":5, "turbo-splitter":12,
    "express-transport-belt":.65, "express-underground-belt":3.4, "express-splitter":8,
    "roboport":25, "pipe":.08, "pipe-to-ground":.65, "overflow-valve":1.2, "substation":15,
    "small-electric-pole":.5, "medium-electric-pole":2, "big-electric-pole":5,
    "assembling-machine-3":22, "electric-furnace":7, "foundry":52,
    "electromagnetic-plant":52, "cryogenic-plant":68, "chemical-plant":10,
    "oil-refinery":28, "beacon":28, "speed-module-3":33, "productivity-module-3":38,
    "stack-inserter":9, "bulk-inserter":4, "fast-inserter":2, "inserter":1,
    "long-handed-inserter":1.5,"steel-chest":1.8,"decider-combinator":1.5,
    LOAD:0, FLUID:0, POWER:0
}
QUALITY_PRICE={"normal":1,"uncommon":2,"rare":4,"epic":8,"legendary":15}


def price(item,overrides=None):
    name,quality=item.split("@")
    table=overrides or {}
    return table.get(item,table.get(name,UNIT_PRICE.get(name,1))*QUALITY_PRICE[quality])


def input_index(inputs,weights=None):
    prices=RAW_WEIGHTS | (weights or {})
    return float(sum(prices.get(k,1)*v for k,v in inputs.items()))


def adjacent_runs(points):
    """Two touching horizontal pairs on parallel lines within five rows."""
    return [((x,y),(x+3,y),(x+dx,y+dy),(x+dx+3,y+dy))
            for x,y in sorted(points) if (x+3,y) in points
            for dy in (3,4,5) for dx in (-1,0,1)
            if (x+dx,y+dy) in points and (x+dx+3,y+dy) in points]


def transport_length(b):
    """Center-line length in tiles, counting both tunnel mouths and splitter halves."""
    belt=pipe=0
    for e in b.entities:
        name=e["name"]
        if name.endswith("belt"):
            belt+=1
        elif name.endswith("splitter"):
            belt+=2
        elif name in ("pipe","pipe-to-ground","overflow-valve"):
            pipe+=1
    for (x,y,_,tier),(a,z) in b.jumps.items():
        if (x,y) in (a,z):
            continue
        if tier=="pipe":
            pipe+=1
        else:
            belt+=1
    return belt,pipe


def direct_count(b):
    def endpoints(e):
        p=next(tiles(e))
        step=2 if e["name"]=="long-handed-inserter" else 1
        return [b.occ.get(move(p,e.get("direction",0),dist),{}).get("name") for dist in (step,-step)]
    return sum(all(k in MACH for k in endpoints(e)) for e in b.entities if e["name"].endswith("inserter"))


def vacant_rectangle(b):
    """Largest empty surface rectangle, including spaces over underground runs."""
    left,top,right,bottom=b.bounds()
    heights=[0]*(right-left)+[0]
    best=(0,0,0,0,0)
    for y in range(top,bottom):
        for i,x in enumerate(range(left,right)):
            heights[i]=0 if (x,y) in b.occ else heights[i]+1
        stack=[]
        for i,h in enumerate(heights):
            start=i
            while stack and stack[-1][1]>h:
                start,old=stack.pop()
                best=max(best,((i-start)*old,i-start,old,left+start,y+1-old))
            if h and (not stack or stack[-1][1]<h):
                stack.append((start,h))
    area,w,h,x,y=best
    return dict(area=area,x=x,y=y,width=w,height=h)


def hardware(counts):
    def total(suffix):
        return sum(n for k,n in counts.items() if k.endswith(suffix))
    surface=total("-transport-belt")
    ends=total("-underground-belt")
    splitters=total("-splitter")
    pipes=counts.get("pipe",0)
    fittings=counts.get("pipe-to-ground",0)
    return dict(surface_belts=surface,underground_ends=ends,splitters=splitters,
                belt_entities=surface+ends+splitters,pipe_entities=pipes+fittings,
                surface_pipes=pipes,pipe_ends=fittings)


def physical(b,p,prices=None,weights=None):
    m=b.metrics()
    from .analytics import analysis
    geom=analysis(b)
    m.update(interface_width=m["height"],depth=m["width"],parallel_beacons=len(geom["parallel"]),
             parallel_columns=geom["parallel_columns"],hand_tunnels=len(geom["hand_tunnels"]),
             across_rows=geom["across_rows"],across_columns=geom["across_columns"])
    from .construction import inspect
    m.update(inspect(b))
    m.update(hardware(m["counts"]))
    m["vacant"]=vacant_rectangle(b)
    m["largest_void"]=m["vacant"]["area"]
    m["used_fraction"]=m["used"]/m["area"]
    m["belt_tiles"],m["pipe_tiles"]=transport_length(b)
    m["routing_tiles"]=m["belt_tiles"]+m["pipe_tiles"]
    m["direct"]=direct_count(b)
    m["coverage_per_beacon"]=geom["coverage"]
    m["towers_per_machine"]=geom["coverage"]*m["counts"].get("beacon",0)/max(1,m["machines"])
    m["cost_index"]=round(sum(n*price(k,prices) for k,n in m["bill"].items()),4)
    m["input_index"]=input_index(p.inputs,weights)
    m["underground_pairs"]=sum(n for k,n in m["counts"].items() if k.endswith("underground-belt"))//2
    m["beacons"]=m["counts"].get("beacon",0)
    m["poles"]=sum(m["counts"].get(k,0)for k in POLES)
    m["inlets"]=dict(Counter(e["filters"][0]["name"] for e in b.entities
                           if e["name"]==LOAD and e.get("type")=="output"))
    m["input_belts"]=sum(m["inlets"].values())
    m["ports"]=m["input_belts"]+m["counts"].get(FLUID,0)
    return m


def observed(case,seconds,p,weights=None):
    towers=case["counts"].get("beacon",0)
    incidence=sum(m["beacons"] for m in case["machines"])
    flows=case["flows"]
    inputs={k:flows[k]["used"]/seconds for k in p.inputs}
    drift={k:t["produced"]-t["used"] for k,t in flows.items() if k not in p.inputs and k not in p.targets}
    topology={}
    if all("towers" in m for m in case["machines"]):
        from .analytics import measured_towers
        topology=measured_towers(case["machines"],towers)
    if case.get("hands"):
        from .handload import summary
        topology["hand_activity"]=summary(case["hands"])
    if "surface_usage" in case:
        from .lanes import surface_usage
        topology["surface_usage"]=surface_usage(case)
    if "lane_usage" in case:
        topology["lane_usage"]=case["lane_usage"]
    return dict(**topology,direct=case["direct"],coverage_per_beacon=incidence/towers if towers else 0,
                towers_per_machine=incidence/max(1,len(case["machines"])),
                observed_inputs_s=inputs,observed_input_index=input_index(inputs,weights),
                intermediate_net_production=drift,passed=case["passed"],
                outputs=[{k:v for k,v in t.items() if k!="series"} for t in case["outputs"]])


def key(m,objective):
    if objective=="balanced":
        primary=m["area"]+30*m["arms"]+.009*m["cost_index"]+4*m["underground_pairs"]
    else:
        primary=m[{"cost":"cost_index","inputs":"input_index","arms":"arms",
                   "area":"area","underground":"underground_pairs","wiring":"routing_tiles",
                   "machines":"machines","entities":"entities"}[objective]]
    return primary,m["area"],m["arms"],m["cost_index"],m["underground_pairs"]


def axes(m):
    return tuple(m[k] for k in ("area","arms","cost_index","input_index","underground_pairs","interface_width",
                "parallel_columns","beacons","routing_tiles","entities","machines","depth","input_belts",
                "poles","pipe_tiles","belt_tiles","surface_belts","underground_ends","splitters",
                "belt_entities","pipe_entities","largest_void","roboports","construction_missing"))+(-m["across_rows"],-m["direct"])


def select(frontier,objective,slack):
    """Compare widths against one area baseline, never a chain of near-equalities."""
    best=min(frontier,key=lambda t:key(t["metrics"],objective))
    optimum=key(best["metrics"],objective)[0]
    limit=optimum*(1+slack if objective=="balanced" else 1)
    pool=[t for t in frontier if objective=="area" or key(t["metrics"],objective)[0]<=limit]
    minimum=min(t["metrics"]["area"] for t in pool)
    near=[t for t in pool if t["metrics"]["area"]<=minimum*(1+slack)]
    return min(near,key=lambda t:(t["metrics"]["interface_width"],t["metrics"]["parallel_columns"],
                                  t["metrics"]["beacons"],-t["metrics"]["across_rows"],
                                  key(t["metrics"],objective)))


def transport_weights(plan,weights=None):
    """Relative material value carried on one filled belt tile, discounted on long chains."""
    from math import log1p
    from .synthesis import FLUIDS
    cost=RAW_WEIGHTS | (weights or {})
    def unit(k):
        if k in plan.raw or k in FLUIDS:
            return cost.get(k,.1 if k in FLUIDS else 1.)
        if k not in cost:
            r=plan.recipe(k)
            cost[k]=float(sum(unit(name)*n for name,n in REC[r]["inputs"].items())/plan.output(r,k))
        return cost[k]
    return {k:1+.38*log1p(unit(k)) for r in plan.runs for k in REC[r]["outputs"] if k not in FLUIDS}
