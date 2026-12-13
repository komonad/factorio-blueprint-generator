//! Negotiated congestion routing for directed belts and branched fluid trees.
//! Build with rustc --edition=2021 -O. No game or library files are read here.

use std::cmp::Reverse;
use std::collections::{BinaryHeap,HashSet};
use std::io::{self,Read};
use std::fmt::Write;
const INF: i32 = 100_000_000;

#[derive(Clone,Copy,Debug)]
struct Edge { from: usize, to: usize, kind: usize }
#[derive(Default)]
struct Route { edges: Vec<Edge>, resources: Vec<usize> }
enum Net { Belt(usize,usize,usize,usize), Pipe(Vec<usize>) }

#[derive(Default,Clone,Copy)]
struct Slot { history: i32, usage: i32, blocked: bool }

struct Grid {
    w:usize, n:usize, slots:Vec<Slot>, weight:i32, fixed:Vec<usize>, wet:Vec<usize>,
    tree:Vec<bool>, local:Vec<bool>, dist:Vec<i32>, back:Vec<(usize,usize)>,
    queue:BinaryHeap<Reverse<(i32,i32,usize)>>, touched:Vec<usize>,
    compact:bool, polish:i32, hardware:i32,
    guards:Vec<usize>, driver:usize, branch:bool, bounds:Vec<i32>, fringe:Vec<usize>
}

impl Grid {
    fn new(w:usize,h:usize,compact:bool)->Self{
        let n=w*h;
        Self{w,n,slots:vec![Slot::default();n*9],weight:0,fixed:vec![0;n],wet:vec![0;n],
            tree:vec![false;n],local:vec![false;n*5],dist:vec![INF;4*n],
            back:vec![(0,0);4*n],queue:BinaryHeap::new(),touched:vec![],compact,polish:0,hardware:0,
            guards:vec![0;n],driver:0,branch:false,bounds:vec![INF;n],fringe:vec![]}
    }

    #[inline]
    fn step(&self,p:usize,d:usize)->Option<usize>{
        match d {
            0 if p>=self.w => Some(p-self.w),
            1 if p%self.w+1<self.w => Some(p+1),
            2 if p+self.w<self.n => Some(p+self.w),
            3 if p%self.w>0 => Some(p-1),
            _ => None
        }
    }
    #[inline]
    fn distance(&self,a:usize,b:usize)->i32{
        ((a%self.w).abs_diff(b%self.w)+(a/self.w).abs_diff(b/self.w)) as i32
    }
    #[inline]
    fn price(&self,p:usize)->i32{
        let s=self.slots[p];
        if s.blocked || (self.weight==INF && s.usage>0) || (p<5*self.n && self.local[p]) ||
            (p<self.n && self.guards[p]!=0 && self.guards[p]!=self.driver) { INF }
        else { s.history + s.usage*self.weight }
    }
    fn reset(&mut self){
        for i in self.touched.drain(..){ self.dist[i]=INF; }
        self.queue.clear();
    }
    #[inline]
    fn push(&mut self,k:usize,prev:usize,kind:usize,v:i32,h:i32){
        if v<self.dist[k] {
            if self.dist[k]==INF {self.touched.push(k);}
            self.dist[k]=v;
            self.back[k]=(prev,kind);
            self.queue.push(Reverse((v+h,-v,k)));
        }
    }
    fn belt(&mut self,start:usize,d:usize,finish:usize,end_d:usize)->Option<Route>{
        self.driver=start+1;
        let flex=end_d&4!=0;
        let express=end_d&8!=0;
        let end_d=end_d%4;
        let goal=if flex {finish} else {self.step(finish,end_d^2)?};
        let origin=4*start+d;
        let step_cost=if self.hardware>0 {((self.hardware+12)/12).min(10)} else {8};
        self.reset();
        self.push(origin,origin,0,0,0);
        let mut route=Route::default();
        while let Some(Reverse((_,neg,i)))=self.queue.pop(){
            let v=-neg;
            if self.dist[i]!=v {continue;}
            let (p,dir)=(i/4,i%4);
            if (!flex && p==goal && dir==end_d) ||
                (flex && dir!=(end_d^2) && self.step(p,dir)==Some(finish)) {
                let mut cur=i;
                while cur!=origin{
                    let (prev,kind)=self.back[cur];
                    let from=self.step(prev/4, prev%4).unwrap();
                    route.edges.push(Edge{from,to:cur/4,kind});
                    cur=prev;
                }
                route.edges.reverse();
                for e in &route.edges{ self.resources(*e,&mut route.resources); }
                return Some(route);
            }
            let Some(q)=self.step(p,dir) else {continue};
            let price=self.price(q);
            if price>=INF {continue;}
            let h=self.distance(q,goal)*step_cost;
            for turn in [0,1,3] {
                let nd=(dir+turn)%4;
                if q==goal && nd!=end_d {continue;}
                let cost=if self.hardware>0 {11+i32::from(turn!=0)} else if turn==0 {10} else {16};
                self.push(q*4+nd,i,nd,v+price+cost,h);
            }
            if q==goal {continue;}
            for blue in 0..=usize::from(express){
            let layer=(1+dir%2+6*blue)*self.n;
            let mut penalty=self.price(layer+q);
            let mut r=q;
            for len in 1..=if blue==0{11}else{9} {
                let Some(s)=self.step(r,dir) else {break};
                r=s;
                let usage=self.price(layer+r);
                if usage>=INF || penalty>=INF {break;}
                penalty+=usage;
                if len<2 || self.price(r)>=INF || (r==goal && dir!=end_d) {continue;}
                let edge=if self.hardware>0 {self.hardware+len+1} else if self.polish>0 {self.polish+10*(len+1)} else if self.compact {32+5*len} else {69+6*len};
                let extra=if self.hardware>0 {0} else {12*blue as i32};
                self.push(r*4+dir,i,4+dir+9*blue,v+price+edge+penalty+self.price(r)+extra,self.distance(r,goal)*step_cost);
            }
            }
        }
        None
    }
    // Freeze occupied surfaces and protected tower sites, then shorten each net
    // in the remaining free space. No route may acquire a new contested site.
    fn tidy(&mut self,nets:&[Net],routes:&mut [Route],protected:&[usize],tax:i32){
        self.weight=INF;
        self.polish=tax;
        for slot in &mut self.slots {slot.history=0;}
        for &p in protected {self.slots[p].history=INF;}
        let width=self.w;
        let score=|route:&Route| {
            let pairs=route.edges.iter().filter(|e|e.kind>=4).count();
            let len=route.edges.iter().map(|e|1+(e.from%width).abs_diff(e.to%width)
                +(e.from/width).abs_diff(e.to/width)).sum::<usize>();
            (pairs,len)
        };
        let mut order:Vec<_>=routes.iter().enumerate()
            .filter(|(i,r)|matches!(nets[*i],Net::Belt(..))&&r.edges.iter().any(|e|e.kind>=4))
            .map(|(i,r)|(score(r),i)).collect();
        order.sort_unstable_by(|a,b|b.cmp(a));
        for ((pairs,length),i) in order{
            let Net::Belt(a,b,c,d)=nets[i] else {continue};
            for &p in &routes[i].resources {self.slots[p].usage-=1;}
            if let Some(path)=self.belt(a,b,c,d) {
                let (q,n)=score(&path);
                if ((q<pairs && n<=length+length/10+2) || (q==pairs && n<length)) &&
                  path.resources.iter().copied().collect::<HashSet<_>>().len()==path.resources.len() {
                    routes[i]=path;
                }
            }
            for &p in &routes[i].resources {self.slots[p].usage+=1;}
        }
    }
    // Rebuild one fluid tree at a time with every other routed resource locked.
    // Different roots expose different branch points for the next terminal.
    fn polish_pipes(&mut self, nets:&[Net], routes:&mut [Route], protected:&[usize], rounds:usize) {
        self.weight=INF;
        for slot in &mut self.slots {slot.history=0;}
        for &p in protected {self.slots[p].history=INF;}
        let width=self.w;
        let score=|r:&Route| {
            let mut units=0;
            let mut length=0;
            let mut pairs=0;
            for e in &r.edges {
                let underground=usize::from(e.kind>=9);
                units+=1+underground;
                pairs+=underground;
                length+=1+(e.from%width).abs_diff(e.to%width)+(e.from/width).abs_diff(e.to/width);
            }
            (length+4*units+3*pairs,units,length)
        };
        let mut order:Vec<usize>=nets.iter().enumerate().filter_map(|(k,v)|
            if matches!(v,Net::Pipe(_)){Some(k)}else{None}).collect();
        order.sort_by_key(|&i|Reverse(score(&routes[i])));
        for r in 0..rounds {
            for &i in &order {
                let Net::Pipe(terms)=&nets[i] else{continue};
                for &p in &routes[i].resources {self.slots[p].usage-=1;}
                for &branch in &[false,true] {
                    self.branch=branch;
                    let mut points=terms.clone();
                    if r%2==1 {points.reverse();}
                    let shift=(r/2*17)%points.len();
                    points.rotate_left(shift);
                    if let Some(next)=self.pipes(&points,i+1) {
                        let a=score(&routes[i]);
                        let b=score(&next);
                        if b<a && b.2<=a.2+a.2/25+2 && b.1<=a.1 &&
                            next.resources.iter().all(|&p|self.slots[p].usage==0) &&
                            next.resources.iter().copied().collect::<HashSet<_>>().len()==next.resources.len() {
                            routes[i]=next;
                        }
                    }
                }
                for &p in &routes[i].resources {self.slots[p].usage+=1;}
            }
            order.reverse();
        }
    }
    // Keep machine faces, power, pipes and all other live routes fixed during each exchange.
    // Each frontier is sampled with all other nets temporarily fixed. The multiple-choice
    // knapsack shares one tunnel budget between the nets. Exclusion cuts keep replacements
    // from claiming the same new resource, even when the contested tile is below ground.
    fn minimize_hardware(&mut self, nets:&[Net], routes:&mut [Route], tax:i32, rounds:usize, cap:usize) {
        self.weight=INF;
        let w=self.w;
        let score=|r:&Route| {
            let mut pairs=0;
            let mut length=0;
            for e in &r.edges {
                length+=(1+(e.from%w).abs_diff(e.to%w)+(e.from/w).abs_diff(e.to/w)) as i32;
                pairs+=usize::from(e.kind>=4);
            }
            (10*(r.edges.len()-pairs) as i32 + tax*pairs as i32 + length, pairs)
        };
        let limit=routes.iter().map(|r|score(r).1).sum::<usize>()+cap;
        for round in 0..rounds {
            let mut menus=Vec::new();
            for (i,old) in routes.iter().enumerate() {
                let (base,pairs)=score(old);
                let mut menu=vec![(base,pairs,None)];
                if let Net::Belt(a,b,c,d)=nets[i] {
                    if old.edges.len()>=2 || pairs>0 {
                        for &p in &old.resources { self.slots[p].usage-=1; }
                        let mut prices=vec![tax, tax.max(132), (tax-20).max(20)];
                        for step in [28,54,76,101] {
                            if step>tax {prices.push(step+(round%3) as i32*4);}
                        }
                        prices.sort_unstable();
                        prices.dedup();
                        for t in prices {
                            self.hardware=t;
                            if let Some(path)=self.belt(a,b,c,d) {
                                let (cost,k)=score(&path);
                                if menu.iter().any(|&(v,n,_)|v<=cost && n<=k) {continue;}
                                let mut visited=HashSet::with_capacity(path.resources.len());
                                if path.resources.iter().all(|p|visited.insert(*p)) {
                                    menu.push((cost,k,Some(path)));
                                }
                            }
                        }
                        for &p in &old.resources { self.slots[p].usage+=1; }
                    }
                }
                menus.push(menu);
            }
            let max_pairs=menus.iter().map(|m|m.iter().map(|q|q.1).max().unwrap()).sum();
            let n=limit.min(max_pairs)+1;
            let mut choices=vec![vec![0usize;n];routes.len()];
            let mut selected=vec![0;routes.len()];
            loop {
                let mut prev=vec![INF;n];
                prev[0]=0;
                for (i,menu) in menus.iter().enumerate(){
                    let mut next=vec![INF;n];
                    for (j,(v,k,_)) in menu.iter().enumerate() {
                        if *k>=n {continue;}
                        for (a,&cost) in prev[..n-k].iter().enumerate() {
                            if cost+v<next[a+k] {
                                next[a+k]=cost+v;
                                choices[i][a+k]=j;
                            }
                        }
                    }
                    prev=next;
                }
                let mut left=prev.iter().enumerate().min_by_key(|&(_,v)|v).unwrap().0;
                let mut claimed=vec![usize::MAX;self.slots.len()];
                let mut rejected=vec![false;routes.len()];
                for i in (0..routes.len()).rev() {
                    let j=choices[i][left];
                    selected[i]=j;
                    left-=menus[i][j].1;
                    if let Some(path)=&menus[i][j].2 {
                        let gain=|idx:usize|menus[idx][0].0-menus[idx][selected[idx]].0;
                        for &p in &path.resources {
                            let other=claimed[p];
                            if other!=usize::MAX && !rejected[other] {
                                if gain(i)>gain(other) {rejected[other]=true;}
                                else {rejected[i]=true;break;}
                            }
                            claimed[p]=i;
                        }
                    }
                }
                if !rejected.iter().any(|x|*x) {break;}
                for (i,&lost) in rejected.iter().enumerate(){
                    if lost {menus[i].remove(selected[i]);}
                }
            }
            let before=routes.iter().map(|r|score(r).0).sum::<i32>();
            let mut changed=false;
            for (i,&j) in selected.iter().enumerate(){
                if let Some(new)=menus[i][j].2.take() {
                    for &p in &routes[i].resources {self.slots[p].usage-=1;}
                    for &p in &new.resources {self.slots[p].usage+=1;}
                    routes[i]=new;
                    changed=true;
                }
            }
            debug_assert!(routes.iter().map(|r|score(r).0).sum::<i32>()<=before);
            if !changed {break;}
        }
    }
    // A normal pipe owns the four tile seams. A ground fitting connects only axially.
    #[inline]
    fn seam(&self,p:usize,q:usize)->usize{
        p.min(q)+self.n*(if p.abs_diff(q)==1 {5} else {6})
    }
    #[inline]
    fn wet_price(&self,p:usize,net:usize)->i32{
        if self.tree[p]{return 0;}
        if self.wet[p]!=0 && self.wet[p]!=net {return INF;}
        let mut v=if self.fixed[p]==net {0} else {self.price(p)};
        if v>=INF {return INF;}
        for d in 0..4 {
            if let Some(q)=self.step(p,d){
                if self.fixed[q]!=0 && self.fixed[q]!=net {return INF;}
                v+=self.price(self.seam(p,q));
            }
        }
        v
    }
    // Incrementally maintain the distance to the union of all attachment sites.
    fn extend_bounds(&mut self,points:&[usize]){
        self.fringe.clear();
        for &p in points{
            self.fringe.push(p);
            self.bounds[p]=0;
        }
        let mut i=0;
        while i<self.fringe.len(){
            let u=self.fringe[i];
            let v=self.bounds[u]+1;
            for d in 0..4 {
                if let Some(p)=self.step(u,d){
                    if v<self.bounds[p] {
                        self.bounds[p]=v;
                        self.fringe.push(p);
                    }
                }
            }
            i+=1;
        }
    }
    fn heuristic(&self,p:usize,goal:usize)->i32{
        if self.tree[p]{0}else if self.branch {self.bounds[p]*7} else {self.distance(p,goal)*8}
    }
    fn pipe_path(&mut self,start:usize,goal:usize,net:usize)->Option<Vec<Edge>>{
        self.reset();
        self.push(start,start,0,0,0);
        while let Some(Reverse((_,neg,i)))=self.queue.pop(){
            let v=-neg;
            if self.dist[i]!=v {continue;}
            if self.tree[i] {
                let mut cur=i;
                let mut path=Vec::new();
                while cur!=start {
                    let (prev,kind)=self.back[cur];
                    if !self.tree[cur] && self.fixed[cur]==0 {path.push(Edge{from:cur,to:cur,kind:8});}
                    if kind>=9 {
                        let d=kind-9;
                        path.push(Edge{from:self.step(prev,d).unwrap(),to:self.step(cur,d^2).unwrap(),kind});
                    }
                    cur=prev;
                }
                return Some(path);
            }
            for d in 0..4{
                let Some(a)=self.step(i,d) else{continue};
                let h=self.heuristic(a,goal);
                self.push(a,i,8,v+10+self.wet_price(a,net),h);
                if self.price(a)>=INF {continue;}
                let layer=(3+d%2)*self.n;
                let mut cost=self.price(layer+a);
                let mut r=a;
                for len in 1..=10{
                    let Some(q)=self.step(r,d) else{break};
                    r=q;
                    let price=self.price(layer+r);
                    if price>=INF || cost>=INF {break;}
                    cost+=price;
                    if len<2 || self.price(r)>=INF {continue;}
                    let Some(s)=self.step(r,d) else{break};
                    let price=self.wet_price(s,net);
                    if price>=INF {continue;}
                    let h=self.heuristic(s,goal);
                    self.push(s,i,9+d,v+31+5*len+price+cost+self.price(a)+self.price(r),h);
                }
            }
        }
        None
    }

    fn pipes(&mut self,terms:&[usize],net:usize)->Option<Route>{
        let mut route=Route::default();
        self.driver=0;
        let mut pending=terms.to_vec();
        let root=if self.branch {
            self.bounds.fill(INF);
            let id=terms.iter().enumerate().min_by_key(|(_,p)|terms.iter()
                      .map(|&v|self.distance(**p,v)).sum::<i32>()).unwrap().0;
            pending.remove(id)
        }else{pending.remove(0)};
        let mut tree=vec![root];
        self.tree[root]=true;
        let mut known=0;
        let mut ok=true;
        while !pending.is_empty(){
            if self.branch {
                self.extend_bounds(&tree[known..]);
                known=tree.len();
            }
            let mut best=(i32::MAX,0,0);
            for (i,&p) in pending.iter().enumerate(){
                for &q in &tree {
                    best=best.min((self.distance(p,q),i,q));
                }
            }
            let start=pending.swap_remove(best.1);
            if self.tree[start]{continue;}
            let Some(path)=self.pipe_path(start,best.2,net) else {ok=false;break};
            self.tree[start]=true;
            tree.push(start);
            for edge in path {
                if edge.kind==8 {self.tree[edge.from]=true;tree.push(edge.from);}
                let len=route.resources.len();
                self.resources(edge,&mut route.resources);
                for &k in &route.resources[len..]{
                    if k<self.n*5 {self.local[k]=true;}
                }
                route.edges.push(edge);
            }
        }
        for p in tree{self.tree[p]=false;}
        for &k in &route.resources{if k<5*self.n {self.local[k]=false;}}
        route.resources.sort_unstable();
        let cut=route.resources.partition_point(|&v|v<5*self.n);
        let mut seams=route.resources.split_off(cut);
        seams.dedup();
        route.resources.extend(seams);
        if ok {Some(route)} else {None}
    }
    fn resources(&self,edge:Edge,out:&mut Vec<usize>){
        let Edge{from,to,kind}=edge;
        out.push(from);
        if kind==8{
            for d in 0..4{
                if let Some(q)=self.step(from,d){out.push(self.seam(from,q));}
            }
        } else if kind>=4 {
            out.push(to);
            let (layer,d)=if kind>=13{(7,kind-13)}else if kind>=9{(3,kind-9)}else{(1,kind-4)};
            let offset=(layer+d%2)*self.n;
            let mut p=from;
            loop{
                out.push(p+offset);
                if p==to {break;}
                p=self.step(p,d).unwrap();
            }
        }
    }
}

fn main(){
    let mut input=String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut it=input.split_ascii_whitespace();
    let mut read=||it.next().unwrap().parse::<usize>().unwrap();
    let (w,h,rounds,compact,seed)=(read(),read(),read(),read(),read());
    let mut g=Grid::new(w,h,compact!=0);
    for _ in 0..read(){g.slots[read()].blocked=true;}
    let mut protected=vec![];
    for _ in 0..read(){let p=read();g.slots[p].history=read() as i32;protected.push(p);}
    let mut nets=vec![];
    for i in 0..read(){
        if read()==0 {nets.push(Net::Belt(read(),read(),read(),read()));}
        else{
            let mut terminals=vec![];
            for _ in 0..read(){
                let p=read();g.fixed[p]=i+1;terminals.push(p);
            }
            nets.push(Net::Pipe(terminals));
        }
    }
    // Each movable row of hands reserves a fixed cardinality, not fixed positions.
    let groups=it.next().and_then(|v|v.parse::<usize>().ok()).unwrap_or(0);
    let mut hands=Vec::new();
    let mut read=||it.next().unwrap().parse::<usize>().unwrap();
    for _ in 0..groups {
        let count=read();
        let slots:Vec<usize>=(0..read()).map(|_|read()).collect();
        hands.push((count,slots));
    }
    for _ in 0..read(){
        let p=read();
        g.wet[p]=read();
    }
    let tax=it.next().map_or(0,|v|v.parse::<i32>().unwrap());
    let lock=it.next().is_some_and(|s|s=="1");
    g.branch=it.next().is_some_and(|s|s=="1");
    if lock {
        for (i,n) in nets.iter().enumerate(){
            if let Net::Belt(a,b,c,d)=*n {
                if g.step(a,b)==Some(c){continue;}
                for p in [g.step(a,b),if d&4==0{g.step(c,(d%4)^2)}else{None}].into_iter().flatten(){
                    if g.guards[p]!=0 && g.guards[p]!=a+1 {
                        println!("NO {} shared endpoint {}",i,p);
                        return;
                    }
                    g.guards[p]=a+1;
                }
            }
        }
    }
    let legalize=it.next().is_some_and(|s|s=="1");
    let polish_pipes=it.next().map_or(0,|v|v.parse::<usize>().unwrap());
    let mut held=Vec::new();
    let mut routes:Vec<Route>=(0..nets.len()).map(|_|Route::default()).collect();
    if rounds==0 {
        let mut read=||it.next().unwrap().parse::<usize>().unwrap();
        let (price,passes,allowance)=(read(),read(),read());
        for path in &mut routes {
            for _ in 0..read(){
                let e=Edge{kind:read(),from:read(),to:read()};
                g.resources(e,&mut path.resources);
                path.edges.push(e);
            }
            for &k in &path.resources {
                assert!(!g.slots[k].blocked && g.slots[k].usage==0);
                g.slots[k].usage=1;
            }
        }
        g.minimize_hardware(&nets,&mut routes,price as i32,passes,allowance);
        for path in routes {
            for e in path.edges {print!("{} {} {} ",e.kind,e.from,e.to);}
            println!();
        }
        return;
    }
    let mut order:Vec<usize>=(0..nets.len()).collect();
    let mut best=usize::MAX;
    let mut conflicts=Vec::new();
    let mut random=seed as u64+1664525;
    let mut misses=HashSet::new();
    for round in 0..rounds{
        g.weight=if round==0 {0} else {20+round.min(20) as i32*6};
        if round>0 {
            for j in 1..order.len(){
                random=random.wrapping_mul(6364136223846793005).wrapping_add(1);
                order.swap(j,(random>>32) as usize%(j+1));
            }
        }
        for &i in &order{
            if round>0 && !misses.contains(&i) && round%12!=0 {continue;}
            for &p in &routes[i].resources {g.slots[p].usage-=1;}
            let path=match &nets[i] {
                Net::Belt(a,b,c,d)=>g.belt(*a,*b,*c,*d),
                Net::Pipe(ps)=>g.pipes(ps,i+1)
            };
            let Some(path)=path else{
                // A different tree root can make a previously connected fluid tree
                // unreachable for this pass. Keep its last path in the negotiation.
                if round>0 && !routes[i].resources.is_empty(){
                    for &p in &routes[i].resources {g.slots[p].usage+=1;}
                    continue;
                }
                println!("NO {} {}",i,round);return;
            };
            for &p in &path.resources{g.slots[p].usage+=1;}
            routes[i]=path;
        }
        for p in held.drain(..){g.slots[p as usize].usage-=1;}
        for (count,slots) in &mut hands {
            slots.sort_by_key(|&p|(g.slots[p].usage,g.slots[p].history));
            for &p in slots.iter().take(*count){
                g.slots[p].usage+=1;
                held.push(p);
            }
        }
        // A protected tower may cost more than an occupied tile. A hard pass
        // keeps only replacements that remove contention without introducing it.
        if legalize && round>=5 && (round%6==5 || round+1==rounds) {
            g.weight=INF;
            for &i in &order {
                if !routes[i].resources.iter().any(|&p|g.slots[p].usage>1){continue;}
                for &p in &routes[i].resources {g.slots[p].usage-=1;}
                let path=match &nets[i]{
                    Net::Belt(a,b,c,d)=>g.belt(*a,*b,*c,*d),
                    Net::Pipe(ps)=>g.pipes(ps,i+1)
                };
                if let Some(candidate)=path{
                    if candidate.resources.iter().all(|&p|g.slots[p].usage==0) &&
                        candidate.resources.iter().copied().collect::<HashSet<_>>().len()==candidate.resources.len(){
                        routes[i]=candidate;
                    }
                }
                for &p in &routes[i].resources {g.slots[p].usage+=1;}
            }
        }
        misses.clear();
        let mut count=0;
        for s in &mut g.slots {
            if s.usage>1 {
                count+=1;
                s.history+=(s.usage-1)*(12+(round/4).min(20) as i32);
            }
        }
        if count==0 {
            if tax>0 {g.tidy(&nets,&mut routes,&protected,tax);}
            if polish_pipes>0 {g.polish_pipes(&nets,&mut routes,&protected,polish_pipes);}
            let mut buf=String::new();
            writeln!(buf,"OK {} {}",round+1,nets.len()).unwrap();
            for route in routes{
                for e in route.edges{write!(buf,"{} {} {} ",e.kind,e.from,e.to).unwrap();}
                buf.push('\n');
            }
            print!("{}",buf);return;
        }
        if count<best {
            best=count;
            conflicts=g.slots.iter().enumerate().filter_map(|(i,s)|if s.usage>1 {Some(i)} else {None}).collect();
        }
        for (i,r) in routes.iter().enumerate(){
            if r.resources.iter().any(|&p|g.slots[p].usage>1) {misses.insert(i);}
        }
    }
    let mut bad:Vec<_>=misses.into_iter().collect();
    bad.sort();
    println!("CONFLICT {} [{:?},{:?}]",best,bad,conflicts);
}
