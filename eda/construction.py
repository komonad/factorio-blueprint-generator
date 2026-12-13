"""Tile-accurate construction coverage and connected roboport placement."""

from collections import defaultdict
from itertools import combinations
from .poles import Grid

RANGE=55
LOGISTICS=25
SIZE=4


def pads(p):
    x,y=p
    return [(u,v) for u in range(x-2,x+2) for v in range(y-2,y+2)]


def axes(rect,points,radius=RANGE):
    """A tile's center must be inside the port square. Edges are half-open."""
    for k in (0,1):
        start,end=rect[k],rect[k+2]
        masks=[0]*(end-start)
        for i,p in enumerate(points):
            bit=1<<i
            for v in range(max(start,p[k]-radius),min(end,p[k]+radius)):
                masks[v-start]|=bit
        yield masks


def missing(rect,points,radius=RANGE):
    from collections import Counter
    xs,ys=map(Counter,axes(rect,points,radius))
    return sum(nx*ny for x,nx in xs.items() for y,ny in ys.items() if not x&y)


def components(points):
    remaining=set(range(len(points)))
    while remaining:
        group=set()
        frontier={remaining.pop()}
        while frontier:
            i=frontier.pop()
            group.add(i)
            x,y=points[i]
            adjacent={j for j in remaining if max(abs(x-points[j][0]),abs(y-points[j][1]))<=2*LOGISTICS}
            frontier.update(adjacent)
            remaining-=adjacent
        yield sorted(group)


def report(rect,points):
    l,t,r,b=rect
    area=(r-l)*(b-t)
    return dict(roboports=len(points),construction_missing=missing(rect,points),
                logistics_missing=missing(rect,points,LOGISTICS),robot_networks=sum(1 for _ in components(points)),
                perimeter_missing=max(0,r-l-2*(RANGE-SIZE//2))*max(0,b-t-2*(RANGE-SIZE//2)),
                construction_area=area)


def inspect(b):
    pts=[(int(e["position"]["x"]),int(e["position"]["y"])) for e in b.entities if e["name"]=="roboport"]
    return report(b.bounds(),pts)


def sites(b,grid,powered):
    l,t,r,z=b.bounds()
    occupied=set(b.occ)|b.reserved
    supply=set()
    if powered:
        for e in b.entities:
            if e["name"]==grid.pole:
                x=int(e["position"]["x"])
                y=int(e["position"]["y"])
                supply.update((u,v)for u in range(x-grid.lo,x+grid.hi)for v in range(y-grid.lo,y+grid.hi))
    for x in range(l+3,r-2):
        for y in range(t+2,z-1):
            if (x,y) in occupied:
                continue
            pad=pads((x,y))
            if not occupied.intersection(pad) and (not powered or supply.intersection(pad)):
                yield (x,y)


def bits(mask):
    while mask:
        low=mask&-mask
        yield low.bit_length()-1
        mask-=low


def demands(rect,points,connected):
    xs,ys=axes(rect,points)
    constraints={u&v for u in set(xs) for v in set(ys)}
    if connected:
        # Any cut between the first and last possible covering ports must
        # be spanned by a logistic link along the corresponding axis.
        for axis in (0,1):
            for k in range(rect[axis]+RANGE,rect[axis+2]-RANGE):
                constraints.add(sum(1<<i for i,p in enumerate(points) if k-2*LOGISTICS<p[axis]<=k))
    if 0 in constraints:
        raise ValueError("no connected roboport cover" if connected else "incomplete construction coverage")
    minimal=[]
    for q in sorted(constraints,key=lambda x:(x.bit_count(),x)):
        if not any(q&v==v for v in minimal):
            minimal.append(q)
    return minimal


def select(rect,points,connected=True,cost=None):
    """Set cover with lazily separated components and overlapping-footprint cliques."""
    import numpy as np
    from scipy.optimize import milp,Bounds,LinearConstraint
    from scipy.sparse import csc_matrix
    if not points:
        raise ValueError("no suitable roboport footprints")
    required=demands(rect,points,connected)
    n=len(points)
    targets=defaultdict(int)
    for i,p in enumerate(points):
        for tile in pads(p):
            targets[tile]|=1<<i
    rows,cols,coeff,upper=[],[],[],[]
    def put(terms,rhs):
        for k,v in terms:
            rows.append(len(upper))
            cols.append(k)
            coeff.append(v)
        upper.append(rhs)
    for mask in required:
        put(((i,-1) for i in bits(mask)),-1)
    for mask in sorted(set(targets.values())):
        if mask.bit_count()>1:
            put(((i,1) for i in bits(mask)),1)
    if cost is None:
        cost=[1.]*n
    for _ in range(24):
        a=csc_matrix((coeff,(rows,cols)),shape=(len(upper),n))
        result=milp(cost,integrality=1,bounds=Bounds(0,1),
                    constraints=LinearConstraint(a,-np.inf,upper),options={"time_limit":2.0})
        if result.x is None:
            raise ValueError("infeasible roboport network")
        ids=[i for i,v in enumerate(result.x) if v>.5]
        chosen=[points[i] for i in ids]
        clusters=list(components(chosen))
        if not connected or len(clusters)==1:
            if missing(rect,chosen):
                raise ValueError("uncovered construction tiles")
            return chosen
        for group in clusters:
            selected={ids[i] for i in group}
            mask=sum(1<<i for i in selected)
            fringe=set()
            for i in selected:
                x,y=points[i]
                fringe.update(j for j,(u,v) in enumerate(points) if j not in selected
                              and SIZE<=max(abs(x-u),abs(y-v))<=2*LOGISTICS)
            for i in sorted(selected):
                lhs=[(i,1)]+[(j,-1) for j in sorted(fringe)]
                if not all(mask&v for v in required):
                    put(lhs,0)
                else:
                    for j in sorted(set(ids)-selected):
                        put([*lhs,(j,1)],1)
    raise ValueError("roboport connectivity cuts did not converge")


def fit(b,grid,powered):
    positions=list(sites(b,grid,powered))
    groups=list(components(positions))
    available=[i for group in groups if not missing(b.bounds(),[positions[j] for j in group]) for i in group]
    if not available:
        raise ValueError("no connected roboport component spans the factory")
    return select(b.bounds(),[positions[i] for i in sorted(available)])


def relocate(b,grid):
    from copy import copy
    from .power import electrify
    free=copy(b)
    free.occ={p:e for p,e in b.occ.items() if e["name"]!=grid.pole}
    positions=list(sites(free,grid,False))
    if not any(not missing(b.bounds(),[positions[i] for i in group]) for group in components(positions)):
        raise ValueError("no connected cover after moving poles")
    costs=[1+.1*len({b.occ[q]["entity_number"] for q in pads(p) if q in b.occ}) for p in positions]
    pts=select(b.bounds(),positions,cost=costs)
    moved={b.occ[q]["entity_number"]:b.occ[q] for p in pts for q in pads(p) if q in b.occ}
    b.wires=[w for w in b.wires if w[1]!=5]
    b.remove(list(moved.values()),support=True)
    for p in pts:
        b.add("roboport",*p)
    electrify(b,grid=grid)
    return pts


def install(b,grid=None,*,powered=True):
    grid=grid or Grid.detect(b.entities)
    try:
        pts=fit(b,grid,powered)
    except ValueError:
        if not powered or grid.aligned:
            raise
        return relocate(b,grid)
    for p in pts:
        b.add("roboport",*p)
    return pts
