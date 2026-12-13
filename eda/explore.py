"""Search a portfolio of local graph rewrites and physical placements."""

from __future__ import annotations
from collections import Counter,defaultdict
from dataclasses import asdict,dataclass,replace
from math import ceil,sqrt
from random import Random
from statistics import median

from .beacons import candidates,demands,headroom
from .board import move
from .discharge import prepare
from .engine import write_json
from .goals import priorities
from .graph import Graph
from .layout import place
from .metrics import hardware,direct_count,transport_length
from .model import crafts
from .motifs import alternatives,kind,alter
from .packing import core
from .router import route,RoutingError


@dataclass
class Proposal:
    design: object
    floor: object
    strategy: object
    origin: str
    estimate: dict | None = None
    id: int = 0


def scores(job,metrics):
    """Rank drafts in tile equivalents. Acceptance uses final physical quantities."""
    m=metrics
    order=dict(priorities(job.optimize))
    wire_focus=any(k in order for k in ("wiring","belts","surface_belts","belt_entities","underground_pairs","underground_ends","pipes","pipe_entities")) or job.objective in ("wiring","underground","entities")
    wire=m["minimum_belt_length"]+.33*m["pipe_span"]+8*m["splitters"]
    cost=wire*(1.3 if wire_focus else .75)
    area_focus=job.objective=="area" or "area" in order
    cost+=m["area"]*(.19 if area_focus else .09)
    if "interface_width" in order or area_focus:
        cost+=m["height"]*12
    cost+=m["arms"]*(12 if "arms" in order or job.objective=="arms" else 4)
    cost-=m["direct"]*(3 if "direct" in order else 1)
    if "machines" in order or job.objective in ("cost","machines"):
        cost+=m["machines"]*8
    cost+=m["pressure"]*.65+50*m["tight"]
    return round(cost,3)


def outline(g,ft,job):
    """Aspect-based row count using the physical span of every production core."""
    dims=[core(c) for c in g.cells if c.kind not in ("fork","join","goal")]
    pitch=median(h for _,_,w,h in dims)+3
    area=sum((w+ft.gap)*max(pitch,h+3) for _,_,w,h in dims)
    rows=max(1,round(sqrt(area/(pitch*pitch*ft.aspect))))
    height=job.constraints.get("max_interface_width",job.max_interface)
    depth=job.constraints.get("max_depth",job.max_depth)
    if height:
        rows=min(rows,max(1,int((height-2*ft.border+3)/pitch)))
    if depth:
        rows=max(rows,ceil(area/(pitch*depth)))
    return min(len(dims),rows)


def screen(job,g,draft,probe=True):
    """Reject unusable terminals, crowded tower footprints and impossible directions."""
    ft=draft.floor
    a=draft.strategy
    b,w,h,links,fluids=place(g,ft)
    counts=b.metrics()
    for value,key in ((h,"max_interface_width"),(counts["arms"],"max_arms"),(counts["machines"],"max_machines")):
        limit=job.constraints.get(key)
        if limit is not None and value>limit:
            raise RoutingError(f"{key} {value}>{limit}")
    groups=demands(g,b) if g.cfg.shared else []
    blocked={p for e in links for p in (move(e.a.at(),e.a.d),move(e.b.at(),e.b.d,-1))}
    cover=candidates(groups,b,(0,0,w,h),blocked)
    limits=headroom(groups,cover)
    tight=sum(v["ratio"]<1+a.margin for v in limits)
    worst=min(limits,key=lambda v:v["ratio"],default=None)
    if worst and worst["ratio"]<.99999:
        i=worst["cell"]
        error=RoutingError(f"coverage bound {worst['recipe']} {worst['ratio']:.3f}")
        error.focus=i
        raise error
    lower=0
    by_material=Counter()
    for link in links:
        length=max(0,abs(link.a.x-link.b.x)+abs(link.a.y-link.b.y)-1)
        lower+=length
        by_material[link.item]+=length
    span=0
    for pts in fluids.values():
        span+=sum(max(axis)-min(axis) for axis in zip(*pts))
    pressure=0
    if probe and links:
        try:
            route(b,w,h,links,fluids,rounds=1,compact=g.cfg.compact,seed=ft.seed,
                  turns=a.turns,express=a.express,lock=a.lock)
        except RoutingError as err:
            if err.conflicts is None:
                raise
            pressure=err.conflicts
        else:
            # An uncongested solve materializes the links. The estimate uses only local belts.
            b,*_=place(g,ft)
    m=dict(width=w,height=h,area=w*h,arms=counts["arms"],machines=counts["machines"],
           direct=direct_count(b),pressure=pressure,tight=tight,
           splitters=hardware(counts["counts"])["splitters"],
           minimum_belt_length=lower+transport_length(b)[0],pipe_span=span,
           links=len(links),longest_materials=by_material.most_common(5),
           motifs=dict(Counter(kind(c) for c in g.cells)),through=b.tags.get("cascades",0))
    m["score"]=scores(job,m)
    draft.estimate=m
    return draft


class Explorer:
    def __init__(self,job,plan,memo,path):
        self.job=job
        self.plan=plan
        self.memo=memo
        self.path=path
        self.rng=Random(job.seed)
        self.count=sum(ceil(rate/crafts(k,8,plan.building(k))) for k,rate in plan.runs.items())
        self.large=self.count>=48
        self.frozen=bool(job.design or job.floor or job.allocation)
        self.pending=[]
        self.revisions=[]
        self.history=[]
        self.reasons=Counter()
        self.tried=set()
        self.last=None
        self.repairs=[]
        self.draw=0
        self.seen=set()

    def graph(self,cfg):
        if cfg not in self.memo:
            graph=Graph(self.plan,cfg).lower()
            if self.job.discharge=="adaptive":
                prepare(graph)
            self.memo[cfg]=graph
        return self.memo[cfg]

    def fresh(self):
        from .search import settings
        j=self.job
        i=self.draw
        self.draw+=1
        r=self.rng
        cfg,ft,a=settings(j,i if not self.large else 0,self.plan)
        if not self.large:
            if i:
                ft=replace(ft,exchange=r.choice([.8,1.,0]),through=bool(i%2))
            return Proposal(cfg,ft,replace(a,belt_price=65,negotiate=True),"sample")
        # Vary the fan-out of high-throughput sources separately from the number of
        # direct leaf producers. A smaller graph can force much longer cross-links.
        cfg=replace(cfg,fan_pitch=r.choice([12,12,13]),split_feeds=True,
                    casters=r.randrange(4),outlets=r.choice([3,4,4]),bulk_outlets=r.choice([3,4,4]))
        graph=self.graph(cfg)
        from .matching import reset
        reset(graph)
        focus=dict(priorities(j.optimize))
        narrow="interface_width" in focus or j.objective=="area"
        aspect=r.uniform(2.45,3.45) if narrow else r.uniform(1.9,3.15)
        gap=r.choice([3,4,4,4,5])
        ft=replace(ft,gap=gap,aspect=aspect)
        rows=outline(graph,ft,j)
        # Cover both sides of each strip with a shared three-tile band.
        crop=(0,0,ft.border+r.choice([0,1,2]),r.randrange(ft.border))
        ft=replace(ft,rows=rows,seed=r.getrandbits(29),rounds=170,
                   anneal=max(20000,len(graph.cells)*680),restarts=3,
                   exchange=r.choice([.70,.85,.95,1.]),supply_order=True,
                   intake=r.uniform(.5,1.2),inset=r.uniform(.26,.54),inventory=r.random()<.65,
                   through=r.random()<.45,rebalance=r.choice([0.,0.,.12]),escape=2,
                   source_capacity=r.choice([204,216,224]),source_saving=r.choice([6,10,15]),
                   compact_sinks=True,crop=crop,bundle=r.choice([16,24,30]),trunk=r.choice([14,21,26]))
        a=replace(a,margin=.022,price=640,share=.41,nodes=1,repairs=2,relocate=1,
                  reserve_power=10,negotiate=True,service=True,pre_seconds=12,post_seconds=12,
                  pipe_passes=3,legalize=True,belt_price=64)
        return Proposal(cfg,ft,a,"sample")

    def rewrite(self,draft,g,c,reason):
        edits=list(alternatives(g,c))
        if not edits:
            return
        design=self.rng.choice(edits)
        if len(design.choices)>4:
            return
        self.revisions.append(Proposal(design,draft.floor,draft.strategy,reason))

    def feedback(self,attempt):
        if self.frozen or self.last is None:
            return
        old=self.last
        g=self.graph(old.design)
        status=attempt.get("status")
        if status=="below target":
            missing={tuple(r["consumer"]) for r in attempt["tests"][-1].get("shortages",())}
            revised=old.design
            for c in g.cells:
                switch=c.details.get("switch")
                if switch:
                    x,y=switch["consumer"]
                    if (x+c.x,y+c.y) in missing:
                        revised=alter(revised,c.details["item"],switches=False)
            if revised!=old.design:
                self.repairs.append(Proposal(revised,old.floor,old.strategy,"buffer shortage"))
            # A deficit can originate upstream. Inspect the measured lane first.
            slow={o["item"] for o in attempt["tests"][-1]["lanes"] if any(o["misses"])}
            for c in g.cells:
                if any(t.item in slow for t in c.outputs):
                    self.rewrite(old,g,c,"measured deficit")
        if status=="infeasible":
            sites=attempt.get("conflict_sites",())
            if sites:
                def distance(c):
                    x,y,u,v=c.bounds()
                    return min(max(x+c.x-a,0,a-u-c.x)+max(y+c.y-b,0,b-v-c.y) for a,b in sites)
                nearby=sorted((c for c in g.cells if c.needs),key=distance)
                for c in nearby[:2]:
                    self.rewrite(old,g,c,"resource conflict")
            # Rebuild the geometry around a congested arrangement.
            f=old.floor
            relaxed=replace(f,gap=min(6,f.gap+1),crop=(0,0,max(0,f.crop[2]-1),0),
                            through=not f.through)
            self.revisions.append(Proposal(old.design,relaxed,old.strategy,"extra clearance"))
        else:
            by_item=old.estimate["longest_materials"]
            for item,cost in by_item:
                producers=[c for c in g.cells if any(t.item==item for t in c.outputs)
                           and c.kind not in ("fork","join")]
                if producers:
                    self.rewrite(old,g,max(producers,key=lambda c:len(c.outputs)),"wire cost")
                    break
            # A second placement probes the aspect ratio on the other side of this outline.
            f=old.floor
            if self.large:
                height=old.estimate["height"]
                n=1 if height*height*3<old.estimate["area"] else -1
                ft=replace(f,rows=max(1,f.rows+n),inset=self.rng.uniform(.23,.57))
                self.revisions.append(Proposal(old.design,ft,old.strategy,"aspect ratio"))

    def fill(self,n):
        limit=max(n*12,24) if self.large else max(10,n*4)
        stop=len(self.pending)+n
        for _ in range(limit):
            proposal=None
            try:
                if self.revisions and self.rng.random()<.5:
                    proposal=self.revisions.pop(self.rng.randrange(len(self.revisions)))
                else:
                    proposal=self.fresh()
                key=(proposal.design,repr(proposal.floor))
                if key in self.seen:
                    continue
                self.seen.add(key)
                graph=self.graph(proposal.design)
                screen(self.job,graph,proposal,self.large)
            except (ValueError,ArithmeticError) as ex:
                self.reasons[" ".join(str(ex).split()[:2])]+=1
                if proposal is not None and hasattr(ex,"focus") and proposal.origin=="sample":
                    self.rewrite(proposal,graph,graph.cells[ex.focus],"coverage bound")
                continue
            m=proposal.estimate
            unique=tuple(m[k] for k in ("width","height","minimum_belt_length","links","arms","direct","pressure"))
            if unique in self.tried:
                continue
            self.tried.add(unique)
            self.pending.append(proposal)
            proposal.id=len(self.history)+1
            self.history.append(dict(id=proposal.id,origin=proposal.origin,estimate=m,
                                changes=proposal.design.choices,seed=proposal.floor.seed))
            if len(self.pending)>=stop:
                break
        self.pending.sort(key=lambda v:v.estimate["score"])
        self.save()

    def save(self):
        write_json(self.path,dict(discarded=dict(self.reasons),screened=len(self.seen),
                   proposals=self.history))

    def next(self,i):
        if self.frozen:
            from .search import settings
            return Proposal(*settings(self.job,i,self.plan),"explicit")
        while self.repairs:
            fix=self.repairs.pop(0)
            try:
                screen(self.job,self.graph(fix.design),fix,self.large)
            except (ValueError,ArithmeticError):
                self.revisions.append(replace(fix,floor=replace(fix.floor,seed=self.rng.getrandbits(29))))
                continue
            fix.id=len(self.history)+1
            self.history.append(dict(id=fix.id,origin=fix.origin,estimate=fix.estimate,
                                 changes=fix.design.choices,seed=fix.floor.seed,trial=i+1))
            self.last=fix
            self.save()
            return fix
        if not self.pending:
            self.fill(min(5 if self.large else 3,self.job.attempts-i))
        elif self.revisions and (i%2 or len(self.pending)<2):
            self.fill(1)
        if not self.pending:
            self.last=None
            from .search import settings
            return Proposal(*settings(self.job,i,self.plan),"unscreened")
        self.last=self.pending.pop(0)
        self.history[self.last.id-1]["trial"]=i+1
        self.save()
        return self.last
