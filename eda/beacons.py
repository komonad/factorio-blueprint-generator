"""Discrete beacon placement with a separate throughput constraint per production group."""

from __future__ import annotations
from collections import defaultdict
from dataclasses import dataclass
from math import ceil,floor
from .model import MACH, crafts
from .poles import DEFAULT


@dataclass
class Demand:
    recipe: str
    rate: float
    machines: list
    cell: int = -1
    fixed: tuple = ()
    coupled: tuple = ()
    recipes: tuple = ()

    def existing(self,j):
        return self.fixed[j] if self.fixed else 0


def demands(g,b):
    result=[]
    fixed=[(e['position']['x'],e['position']['y']) for e in b.entities if e['name']=='beacon']
    for c in g.cells:
        start=len(result)
        for recipe,q,group in c.needs:
            machines=[b.occ[c.x+floor(e["position"]["x"]),c.y+floor(e["position"]["y"])] for e in group]
            counts=tuple(sum(max(abs(x-e['position']['x']),abs(y-e['position']['y']))<=
                             MACH[e['name']]['size']/2+4 for x,y in fixed) for e in machines)
            result.append(Demand(recipe,float(q),machines,c.index,counts))
            for rate,ids in c.details.get("subsets",()):
                result.append(Demand(recipe,rate,[machines[i] for i in ids],c.index,tuple(counts[i] for i in ids)))
        if c.details.get("bridge"):
            blocks=result[start:]
            del result[start:]
            units=[]
            base=[]
            recipes=[]
            coupled=[]
            target=0.
            for p,a in zip(blocks[::2],blocks[1::2],strict=True):
                offset=len(units)
                for d in (p,a):
                    units.extend(d.machines)
                    base.extend(d.fixed)
                    recipes.extend([d.recipe]*len(d.machines))
                coupled.append((offset,tuple(range(offset+1,len(units))),a.rate/p.rate))
                target+=a.rate
            result.append(Demand(c.details["recipe"],target,units,c.index,tuple(base),tuple(coupled),tuple(recipes)))
    return result


def zone(x,y):
    return [(x+i,y+j) for i in (-1,0,1) for j in (-1,0,1)]


def candidates(groups,b,rect,exclude):
    x0,y0,x1,y1=rect
    occupied=set(b.occ)|b.reserved|set(exclude)
    closed=set()
    for x,y in occupied:
        closed.update(zone(x,y))
    coverage=defaultdict(list)
    for i,d in enumerate(groups):
        for j,e in enumerate(d.machines):
            k=MACH[e["name"]]["size"]/2+4
            x,y=e["position"]["x"],e["position"]["y"]
            for u in range(max(x0+1,ceil(x-k-.5)),min(x1-1,floor(x+k-.5)+1)):
                for v in range(max(y0+1,ceil(y-k-.5)),min(y1-1,floor(y+k-.5)+1)):
                    if (u,v) not in closed:
                        coverage[u,v].append((i,j))
    return coverage


def independent_limit(points):
    """Upper bound from disjoint covers by 3x3 cliques of candidate centers."""
    if not points:
        return 0
    bound=len(points)
    for axis in (0,1):
        for sign in (1,-1):
            bands=[]
            edge=-10**9
            for u,v in sorted((sign*p[axis],p[1-axis]) for p in points):
                if u>edge:
                    edge=u+2
                    bands.append([])
                bands[-1].append(v)
            n=0
            for band in bands:
                end=-10**9
                for value in sorted(band):
                    if value>end:
                        n+=1
                        end=value+2
            bound=min(n,bound)
    return bound


def headroom(groups,coverage):
    """Optimistic rates with every machine allowed its own beacon packing."""
    spots=defaultdict(list)
    for pt,incidents in coverage.items():
        for pair in incidents:
            spots[pair].append(pt)
    capped=defaultdict(list)
    from .model import RULES
    profile=len(RULES["beacon"]["profile"])
    for (i,j),centers in spots.items():
        number=min(profile-groups[i].existing(j),independent_limit(centers))
        for n in range(number):
            capped[n].append((i,j))
    return capacities(groups,capped,capped)


def preferences(groups,coverage,share):
    """Reward sites reaching the working faces of machines on both sides."""
    if not share:
        return {}
    costs={}
    for (u,v),incidents in coverage.items():
        ys=[]
        for i,j in incidents:
            m=groups[i].machines[j]
            ys.append(m["position"]["y"]-v-.5)
        shared=min(ys)<=-3 and max(ys)>=3
        costs[u,v]=-share*(.74*shared+.26*min(len(ys),8)/8)
    return costs


def capacities(groups, coverage, positions, margin=0):
    count=defaultdict(int)
    for p in positions:
        for k in coverage[p]:
            count[k]+=1
    result=[]
    for i,d in enumerate(groups):
        towers=[count[i,j]+d.existing(j) for j in range(len(d.machines))]
        work=[float(crafts(d.recipes[j] if d.recipes else d.recipe,t,e["name"]))
              for j,(t,e) in enumerate(zip(towers,d.machines))]
        rate=sum(min(work[p]*scale,sum(work[k] for k in cs)) for p,cs,scale in d.coupled) if d.coupled else sum(work)
        result.append(dict(cell=d.cell,recipe=d.recipe,target=d.rate,capacity=rate,
                           ratio=rate/d.rate,beacons=towers,slack=rate-d.rate*(1+margin)))
    return result


def vulnerable(groups,coverage,positions,margin):
    """Measure how much capacity disappears if a routed line takes a particular site."""
    planned=capacities(groups,coverage,positions)
    vital=set()
    for p in positions:
        for i in {i for i,j in coverage[p]}:
            d=groups[i]
            towers=planned[i]["beacons"].copy()
            for k,j in coverage[p]:
                if k==i:
                    towers[j]-=1
            work=[float(crafts(d.recipes[j] if d.recipes else d.recipe,t,e["name"]))
                  for j,(t,e) in enumerate(zip(towers,d.machines))]
            rate=sum(min(work[k]*scale,sum(work[j] for j in cs))
                     for k,cs,scale in d.coupled) if d.coupled else sum(work)
            if rate<d.rate*(1+margin):
                vital.add(p)
                break
    return vital


def solve(groups, coverage, margin=0, *, seconds=3, costs=None, gap=.025, single=False,nodes=0,cuts=(),power=(),grid=DEFAULT,service=False):
    """Select disjoint squares. Speed increments are the concave envelope at integer counts."""
    from scipy.optimize import milp,Bounds,LinearConstraint
    from scipy.sparse import coo_matrix
    import numpy as np
    values,binary,bounds=[],[],[]
    rows,cols,coeff,rhs=[],[],[],[]
    def var(cost,integer=0,upper=1.0):
        values.append(cost)
        binary.append(integer)
        bounds.append(upper)
        return len(values)-1
    def le(terms,high):
        for k,v in terms:
            rows.append(len(rhs))
            cols.append(k)
            coeff.append(v)
        rhs.append(high)
    incidents=defaultdict(list)
    tiles=defaultdict(list)
    for center,units in coverage.items():
        cost=1 + (costs.get(center,0) if costs else 0)
        key=var(cost,1)
        for t in zone(*center):
            tiles[t].append(key)
        for pair in units:
            incidents[pair].append(key)
    if power:
        stations={}
        for demand,spots in power:
            for p in spots:
                if p not in stations:
                    site=stations[p]=var(.001,1)
                    for t in grid.pads(p):
                        tiles[t].append(site)
            # Fixed loads need one station. Optional beacons may be dropped.
            terms=[(stations[p],-1)for p in spots]
            if demand is None:
                le(terms,-1)
            else:
                le([*terms,(demand,1)],0)
    for clique in sorted({tuple(v) for v in tiles.values() if len(v)>1}):
        le([(k,1) for k in clique],1)
    for cut in cuts:
        keys=[(k,1) for k in cut]
        if keys:
            le(keys,len(keys)-1)
    if single:
        from .metrics import adjacent_runs
        ids={p:i for i,p in enumerate(coverage)}
        for run in adjacent_runs(ids):
            le([(ids[p],1) for p in run],3)
    for i,d in enumerate(groups):
        target=d.rate*(1+margin)
        short=var((120 if service else 2000)*len(d.machines),0,1.1)
        if service:
            # Losing reserve is preferable to an actual throughput deficit.
            deficit=var(60000*len(d.machines),0,1.1)
        terms=[(short,-target)]
        base=0.0
        limits=[]
        for j,m in enumerate(d.machines):
            name=m["name"]
            incident=incidents[i,j]
            if len(d.machines)==1:
                minimum=max(0,next((t for t in range(20) if float(crafts(d.recipe,t,name))>=target),20)-d.existing(j))
                if minimum:
                    le([(k,-1) for k in incident]+[(short,-minimum)],-minimum)
                    if service:
                        required=max(0,next((t for t in range(21) if float(crafts(d.recipe,t,name))>=d.rate),21)-d.existing(j))
                        if required:
                            le([(k,-1) for k in incident]+[(deficit,-required)],-required)
                break
            first=d.existing(j)
            recipe=d.recipes[j] if d.recipes else d.recipe
            previous=float(crafts(recipe,first,name))
            constant=previous
            pieces=[]
            upgrades=[]
            for t in range(first+1,min(20,first+len(incident))+1):
                speed=float(crafts(recipe,t,name))
                step=var(0)
                pieces.append((step,previous-speed))
                upgrades.append((step,1))
                previous=speed
            le(upgrades+[(k,-1) for k in incident],0)
            limits.append((constant,pieces))
            if not d.coupled:
                base+=constant
                terms.extend(pieces)
        else:
            # Direct insertion couples each shared producer to its own consumers.
            # Excess capacity can move between blocks only as finished product.
            for producer,consumers,scale in d.coupled:
                output=var(0,upper=target)
                terms.append((output,-1))
                for ids,mult in (((producer,),scale),(consumers,1)):
                    effects=[term for j in ids for term in limits[j][1]]
                    le([(output,1/mult)]+effects,sum(limits[j][0] for j in ids))
            le(terms,base-target)
            if service:
                le(terms[1:]+[(deficit,-d.rate)],base-d.rate)
    if not values:
        return [],{}
    a=coo_matrix((coeff,(rows,cols)),shape=(len(rhs),len(values))).tocsc()
    opts={"mip_rel_gap":gap,"time_limit":seconds,"presolve":True}
    if nodes:
        opts["node_limit"]=nodes
    result=milp(np.array(values),integrality=binary,bounds=Bounds(0,bounds),
                constraints=LinearConstraint(a,-np.inf,rhs),
                options=opts)
    if result.x is None:
        raise ValueError(f"beacon allocation: {result.message}")
    positions=[p for k,p in enumerate(coverage) if result.x[k]>.5]
    pads_used=[p for p,k in stations.items()if result.x[k]>.5] if power else []
    return positions,dict(station_sites=pads_used,optimal=result.status==0 and result.mip_gap<1e-8,
                          nodes=int(result.mip_node_count),gap=float(result.mip_gap),value=float(result.fun),
                          lower_bound=float(result.mip_dual_bound or 0))


def avoid_parallel(groups,coverage,board,margin,**settings):
    """Separate overlapping beacon runs, including fixed and staggered centers."""
    from .analytics import overlaps
    fixed={(floor(e["position"]["x"]),floor(e["position"]["y"]))
           for e in board.entities if e["name"]=="beacon"}
    ids={p:i for i,p in enumerate(coverage)}
    cuts=set()
    for _ in range(6):
        centers,proof=solve(groups,coverage,margin,single=True,cuts=sorted(cuts),**settings)
        active=fixed|set(centers)
        regions=list(overlaps(active))
        proof.update(parallel_regions=len(regions),cuts=len(cuts))
        if not regions:
            return centers,proof
        previous=len(cuts)
        for x,y,u,v in regions:
            for start in range(x,u-5):
                row=tuple(sorted(ids[a,z] for a,z in centers
                          if start-1<=a<=start+6 and z in (y+1,v-2)))
                if row:
                    cuts.add(row)
        if len(cuts)==previous:
            break
    return centers,proof


def allocate(b,groups,rect,margin=0,exclude=(),**settings):
    cover=candidates(groups,b,rect,exclude)
    chosen,stats=solve(groups,cover,margin,**settings)
    rates=capacities(groups,cover,chosen,margin)
    for pt in chosen:
        b.beacon(*pt)
    return dict(count=len(chosen),candidates=len(cover),groups=rates,**stats)
