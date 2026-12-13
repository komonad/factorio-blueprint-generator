"""Spatial fan-out alternatives on single-material pickup belts."""

from collections import Counter,defaultdict
from .board import move
from .junctions import estimate
from .peephole import ahead, contacts, sidefeed
from .synthesis import Pin,Port


def outlet(cell,t,dual=False):
    """Follow a dedicated pickup line to its last exposed tile."""
    b=cell.board
    start=t.pin.at()
    if (t.full and not dual) or "|" in t.item or sum(u.pin.at()==start for u in cell.inputs)!=1:
        return
    if any(u.pin.at()==start for u in cell.outputs):
        return
    p=start
    heading=t.pin.d
    touched=False
    hands=contacts(b)
    seen=set()
    capacity=240 if dual else 120
    while p not in seen:
        seen.add(p)
        e=b.occ.get(p)
        if not e or sidefeed(b,p,heading) or (ahead(e)-heading)%16==8 or (not dual and ahead(e)!=heading):
            return
        name=e["name"]
        if not name.endswith(("transport-belt","underground-belt")):
            return
        if name.startswith("express-"):
            capacity=180 if dual else 90
        for _,_,side in hands.get(p,()):
            if side!=1:
                return
            touched=True
        if e.get("type")=="input":
            p=b.jumps[*p,heading%8,name.split("-")[0]][1]
            continue
        if e.get("type")=="output" and ahead(e)!=heading:
            return
        heading=ahead(e)
        dest=move(p,heading)
        if dest not in b.occ:
            if touched and all(u.pin.at()!=p for u in cell.outputs):
                return Pin(*p,heading),capacity
            return
        p=dest


def cascade(g,b,nodes,width,height,*,sources=False):
    """Replace a fork with a through feed if both demand and geometric costs permit it."""
    from .layout import real
    targets=defaultdict(list)
    parent={}
    for a,z in g.edges:
        targets[a.owner].append(z)
        parent[z.owner]=a
    reserved=Counter((c.x+x,c.y+y) for c in g.cells if c.kind not in ("join","fork")
                     for x,y in c.board.reserved)
    proposals=[]
    for fork in nodes:
        if fork.kind!="fork" or len(targets[fork.index])!=2:
            continue
        left,right=targets[fork.index]
        if left.item!=right.item or fork.inputs[0].item!=left.item or left.rate+right.rate!=fork.inputs[0].rate:
            continue
        if any(g.cells[z.owner].kind in ("fork","join","goal") for z in (left,right)):
            continue
        source=parent.get(fork.index)
        if source and (sources or g.cells[source.owner].kind in ("fork","join")):
            continue
        for first,second in ((left,right),(right,left)):
            cell=g.cells[first.owner]
            option=outlet(cell,first,sources)
            if not option:
                continue
            tail,max_rate=option
            if first.rate+second.rate>max_rate:
                continue
            end=tail.at(cell.x,cell.y)
            escape=move(end,tail.d)
            if not (0<escape[0]<width-1 and 0<=escape[1]<height) or escape in b.occ:
                continue
            if escape in b.reserved and (reserved[escape]!=1 or move(tail.at(),tail.d) not in cell.board.reserved):
                continue
            u,v=real(g,first),real(g,second)
            a=real(g,source) if source else Pin(0,u.y)
            # The rectilinear three-terminal tree is a lower bound before pin turns.
            span=sum(max(vs)-min(vs) for vs in zip(a.at(),u.at(),v.at()))
            serial=estimate((*a.at(),a.d),(*u.at(),u.d))+estimate((*end,tail.d),(*v.at(),v.d))
            benefit=span+(min(20,8+span*.12) if sources else 6)-serial
            if benefit>0:
                proposals.append((benefit,fork,first,second,tail,escape))
    removed=set()
    escapes=set()
    additions=[]
    for gain,fork,first,second,tail,escape in sorted(proposals,key=lambda row:-row[0]):
        if fork.index in removed or escape in escapes:
            continue
        cell=g.cells[first.owner]
        removed.add(fork.index)
        escapes.add(escape)
        b.reserved.discard(escape)
        incoming=fork.inputs[0]
        incoming.pin=first.pin
        cell.inputs[next(i for i,t in enumerate(cell.inputs) if t is first)]=incoming
        forward=Port(second.item,second.rate,tail,owner=cell.index)
        cell.outputs.append(forward)
        additions.append((forward,second))
        taps=list(cell.details.get("through",()))
        taps.append(dict(item=second.item,used=float(first.rate),forwarded=float(second.rate),
                         inlet=first.pin.at(),outlet=tail.at(),estimated_saving=gain))
        cell.details=dict(cell.details,through=taps)
    if removed:
        g.edges=[(a,z) for a,z in g.edges if a.owner not in removed]+additions
        g.cells=[c for c in g.cells if c.index not in removed]
        nodes[:]=[c for c in nodes if c.index not in removed]
        ids={c.index:i for i,c in enumerate(g.cells)}
        for i,c in enumerate(g.cells):
            c.index=i
            if "sink" in c.details:
                c.details=dict(c.details,sink=ids[c.details["sink"]])
            for t in c.inputs+c.outputs:
                t.owner=c.index
        g.audit()
    return len(removed)
