"""Hard layout limits and ordered optimization preferences in physical units."""

from math import isfinite

MINIMIZE={
    "area":"area","depth":"depth","interface_width":"interface_width","arms":"arms",
    "beacons":"beacons","machines":"machines","entities":"entities",
    "cost":"cost_index","inputs":"input_index","input_belts":"input_belts",
    "underground_pairs":"underground_pairs","wiring":"routing_tiles",
    "belts":"belt_tiles","pipes":"pipe_tiles","poles":"poles",
    "surface_belts":"surface_belts","underground_ends":"underground_ends","splitters":"splitters",
    "belt_entities":"belt_entities","pipe_entities":"pipe_entities","largest_void":"largest_void",
    "roboports":"roboports","construction_missing":"construction_missing",
    "parallel_columns":"parallel_columns",
}
MAXIMIZE={"direct":"direct","shared_rows":"across_rows"}
COLUMNS=MINIMIZE|MAXIMIZE
BOUNDS={"max_"+k:v for k,v in MINIMIZE.items()}|{"min_"+k:v for k,v in MAXIMIZE.items()}


def valid_number(x):
    return type(x) in (int,float) and isfinite(x) and x>=0


def priorities(items):
    if not isinstance(items,(tuple,list)):
        raise ValueError("optimize must be a list of metrics")
    seen=set()
    for entry in items:
        if isinstance(entry,str):
            key,tol=entry,0
        elif isinstance(entry,dict) and len(entry)==1:
            (key,tol),=entry.items()
        else:
            raise ValueError("use a metric or a single metric with relative tolerance")
        if key not in COLUMNS or key in seen or not valid_number(tol) or tol>1:
            raise ValueError(f"invalid or repeated preference: {entry}")
        seen.add(key)
        yield key,tol


def validate(limits):
    if not isinstance(limits,dict):
        raise ValueError("constraints must be an object")
    for key,value in limits.items():
        if key in ("minimum_input_belts","switches"):
            if type(value) is not bool:
                raise ValueError(f"{key} must be true or false")
        elif key=="construction":
            if value not in ("connected","perimeter"):
                raise ValueError("construction must be connected or perimeter")
        elif key not in BOUNDS or not valid_number(value):
            raise ValueError(f"invalid constraint {key}={value}")


def enforce(limits,metrics,plan):
    for key,value in limits.items():
        if key=="minimum_input_belts" and value:
            target=plan.belt_needs()
            if metrics["inlets"]!=target:
                raise ValueError(f"input banks {metrics['inlets']} differ from their capacity bounds {target}")
        if key=="construction":
            if value=="connected" and (metrics["construction_missing"] or metrics["robot_networks"]!=1):
                raise ValueError("construction requires complete coverage by one robot network")
            if value=="perimeter" and metrics["perimeter_missing"]:
                raise ValueError("perimeter roboports cannot cover the factory interior")
        if key not in BOUNDS:
            continue
        cost=metrics[BOUNDS[key]]
        if (key.startswith("max_") and cost>value) or (key.startswith("min_") and cost<value):
            raise ValueError(f"{key}={value}, got {cost}")


def choose(rows,order):
    """Each tolerance is relative to the best value among the remaining candidates."""
    pool=list(rows)
    if not pool:
        raise ValueError("no feasible candidates")
    trace=[]
    prefs=list(priorities(order))
    for key,tol in prefs:
        maximize=key in MAXIMIZE
        field=COLUMNS[key]
        best=(max if maximize else min)(row["metrics"][field] for row in pool)
        delta=abs(best)*tol
        cutoff=best-delta if maximize else best+delta
        pool=[row for row in pool if (row["metrics"][field]>=cutoff if maximize else row["metrics"][field]<=cutoff)]
        trace.append(dict(metric=key,tolerance=tol,best=best,cutoff=cutoff,remaining=[v["name"]for v in pool]))
    def tie(row):
        m=row["metrics"]
        return tuple(m[COLUMNS[k]]*(-1 if k in MAXIMIZE else 1)for k,t in prefs)+(row["name"],)
    return min(pool,key=tie),trace
