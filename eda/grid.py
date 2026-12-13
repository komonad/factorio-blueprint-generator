"""Find a Cartesian grid of common pole coordinates with full floor coverage."""

from collections import defaultdict
from math import ceil
from .board import POWER,tiles
from .power import free,electrical
from .poles import DEFAULT


def bits(mask):
    while mask:
        bit=mask&-mask
        yield bit.bit_length()-1
        mask-=bit


def span(xs,prices,width,power=DEFAULT):
    """Cheapest left-to-right path whose wire and supply intervals both overlap."""
    step=min(int(power.reach),power.lo+power.hi)
    best={}
    for j,x in enumerate(xs):
        prior=(0,()) if x<=power.lo else None
        for i in range(j-1,-1,-1):
            y=xs[i]
            if x-y>step:
                break
            if x-y<power.size or y not in best:
                continue
            v,path=best[y]
            candidate=(v+.001*(x-y-step)**2,path)
            if prior is None or candidate<prior:
                prior=candidate
        if prior:
            best[x]=(prior[0]+prices[x],prior[1]+(x,))
    return min((v for x,v in best.items() if x>=width-power.hi),default=None)


def rectangular(masks,values,w,h,power=DEFAULT):
    """Intersect legal columns as each row is selected, pruning disconnected intervals."""
    step=min(int(power.reach),power.lo+power.hi)
    def reachable(mask):
        x=power.lo-step
        while x<w-power.hi:
            end=(mask&((1<<(x+step+1))-1)).bit_length()-1
            if end<=x or end<0:
                return False
            x=end
        return True
    def walk(ys,available,count):
        if not reachable(available):
            return
        if not count:
            yield ys,available
            return
        lo=max(ys[-1]+power.size if ys else power.size-1,h-power.hi-(count-1)*step)
        hi=min(h-1,ys[-1]+step if ys else power.lo)
        for y in range(lo,hi+1):
            yield from walk(ys+(y,),available&masks[y],count-1)
    best=None
    rows=max(1,1+ceil((h-power.hi-power.lo)/step))
    for ys,mask in walk((),(1<<w)-1,rows):
        xs=list(bits(mask))
        prices={x:sum(1+values.get((x,y),0) for y in ys) for x in xs}
        solution=span(xs,prices,w,power)
        if solution:
            option=(*solution,ys)
            if best is None or option<best:
                best=option
    if best is None:
        raise ValueError("no aligned power grid within the reserved ports")
    return sorted((x,y) for x in best[1] for y in best[2])


def grid(b,w,h,exclude,towers,*,scale=5,regular=True,power=DEFAULT):
    from .beacons import zone
    occupied=set(b.occ)|b.reserved|set(exclude)
    planned={pt for p in towers for pt in zone(*p)}
    values={}
    masks={}
    for y in range(power.size-1,h):
        mask=0
        for x in range(power.size,w):
            footprint=power.pads((x,y))
            if not occupied.intersection(footprint):
                mask|=1<<x
                if planned.intersection(footprint):
                    values[x,y]=scale
        masks[y]=mask
    return rectangular(masks,values,w,h,power)


def install(b,positions,power=DEFAULT):
    stations={p:power.add(b,p) for p in positions}
    for axis in (0,1):
        groups=defaultdict(list)
        for p in positions:
            groups[p[axis]].append(p)
        for row in groups.values():
            row.sort()
            for u,v in zip(row,row[1:]):
                if abs(u[1-axis]-v[1-axis])<=power.reach:
                    b.wire(stations[u],stations[v],5)


def finish(b,w,h,positions,power=DEFAULT):
    if not any(e["name"]==POWER for e in b.entities):
        site=next(((x,y) for x in range(2,w) for y in range(1,h) if free(b,x,y)),None)
        if not site:
            raise ValueError("no accumulator site")
        b.add(POWER,*site)
    for e in b.entities:
        if electrical(e) and not any(power.covers(p,t) for t in tiles(e) for p in positions):
            raise ValueError("unpowered load on aligned grid")

