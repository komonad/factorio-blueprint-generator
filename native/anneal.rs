//! Minimize directed wire estimates while keeping each strip within a fixed outline.
use std::io::{self,Read};

#[derive(Clone,Copy,Default)]
struct Cell { width:i32, height:i32, left:i32, top:i32 }

struct Band { x:i32, y:i32, height:i32, width:i32 }
struct Net { from:usize, to:usize, dx:i32,dy:i32, weight:f64 }

#[derive(Clone,Copy,Default)]
struct Pin { x:i32, y:i32, start:usize, end:usize }

struct Floor {
    cells:Vec<Cell>,
    bands:Vec<Band>,
    nets:Vec<Net>,
    fluids:Vec<Vec<(usize,i32,i32)>>,
    pos:Vec<(i32,i32)>,
    gap:i32,
    outputs:Vec<(usize,Vec<(usize,i32)>)>,
    locality:f64,
    raw:Vec<bool>,
    exchange:f64,
    pins:Vec<Pin>,
    movable:Vec<Vec<usize>>,
}

impl Floor {
    // Swapping the entire source descriptor is an involution. Only equal-rate,
    // single-destination connections of the same material enter these lists.
    fn exchange_sources(&mut self, i:usize, j:usize){
        let p=self.pins[i];
        let q=self.pins[j];
        let a=self.nets[i].from;
        self.nets[i].from=self.nets[j].from;
        self.nets[j].from=a;
        self.nets[i].dx+=p.x-q.x;
        self.nets[i].dy+=p.y-q.y;
        self.nets[j].dx+=q.x-p.x;
        self.nets[j].dy+=q.y-p.y;
        self.pins[i]=Pin{end:p.end,..q};
        self.pins[j]=Pin{end:q.end,..p};
    }
    fn score(&mut self,groups:&[Vec<usize>])->(f64,i32) {
        let mut wire=0.;
        let mut overflow=0;
        for (row,items) in self.bands.iter().zip(groups) {
            let fill=items.iter().map(|&i|self.cells[i].width+self.gap).sum::<i32>();
            let extra=(row.width-fill).max(0);
            overflow+=(fill-row.width).max(0);
            let mut x=row.x;
            for (j,&i) in items.iter().enumerate(){
                let cell=self.cells[i];
                let slack=if items.len()>1 {extra*j as i32/(items.len()-1) as i32} else {extra/2};
                self.pos[i]=(x+slack-cell.left,row.y+(row.height-cell.height)/2-cell.top);
                x+=cell.width+self.gap;
                overflow+=5*(cell.height-row.height).max(0);
            }
        }
        for (id,feeds) in &self.outputs {
            if !feeds.is_empty(){
                self.pos[*id].1=feeds.iter().map(|&(k,y)|self.pos[k].1+y).sum::<i32>()/feeds.len() as i32;
            }
        }
        for (k,n) in self.nets.iter().enumerate() {
            let (x,y)=self.pos[n.to];
            if n.from>=self.cells.len(){
                wire+=n.weight*(x+n.dx) as f64;
            }else{
                let (a,b)=self.pos[n.from];
                let dx=x-a+n.dx;
                let dy=(y-b+n.dy).abs();
                let mut v=(dx-1).abs() as f64+dy as f64*1.24;
                if dx<1 {v+=10.+(1-dx) as f64*1.24;}
                if dy>0 {v+=if dx<=3 {10.} else {3.};}
                if self.locality>0.0 {
                    let long=((dx.abs()+dy-48).max(0) as f64).powi(2);
                    v+=self.locality*(0.003*long+if dx<0 {8.}else{0.});
                }
                if self.exchange>0.0 {
                    let pin=self.pins[k];
                    let dist=|dir:usize| [b-y-n.dy,dx,y-b+n.dy,-dx][dir];
                    let mut local=(dx.abs()+dy) as f64;
                    if dist(pin.start)<=0 {local+=4.;}
                    if dist(pin.end)<=0 {local+=4.;}
                    if dx!=0 && dy>0 {local+=2.;}
                    v+=self.exchange*(local-v);
                }
                wire+=v*n.weight;
            }
        }
        for (j,f) in self.fluids.iter().enumerate() {
            let (mut l,mut r,mut u,mut v)=(10000,-10000,10000,-10000);
            for &(i,dx,dy) in f{
                let (x,y)=self.pos[i];
                l=l.min(x+dx);r=r.max(x+dx);
                u=u.min(y+dy);v=v.max(y+dy);
            }
            let w=if f.len()<15 {0.6} else {0.25};
            wire+=w*(r-l+v-u) as f64;
            if self.locality>0.0 {
                wire+=self.locality*if self.raw[j] {(r+v-u) as f64*1.5}
                    else {(r-l+v-u) as f64*1.7};
            }
        }
        (wire,overflow)
    }
}

struct Random(u64);
impl Random {
    fn draw(&mut self)->u64 {
        self.0^=self.0<<13;
        self.0^=self.0>>7;
        self.0^=self.0<<17;
        self.0
    }
    fn index(&mut self,length:usize)->usize {
        self.draw() as usize%length
    }
    fn unit(&mut self)->f64 {
        (self.draw()>>11) as f64 / ((1u64<<53) as f64)
    }
}

fn main() {
    let mut input=String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    let mut sequence=input.split_whitespace();
    let mut read=||sequence.next().unwrap().parse::<i32>().unwrap();
    let mut random=Random(read() as u64+10763);
    let iters=read();
    let gap=read();
    let mut cells=Vec::new();
    let mut pos=Vec::new();
    for _ in 0..read() {
        cells.push(Cell{left:read(),top:read(),width:read(),height:read()});
        pos.push((read(),read()));
    }
    let mut bands=Vec::new();
    let mut groups=Vec::new();
    for _ in 0..read() {
        bands.push(Band{x:read(),y:read(),width:read(),height:read()});
        groups.push((0..read()).map(|_|read() as usize).collect::<Vec<_>>());
    }
    let mut nets=Vec::new();
    for _ in 0..read() {
        nets.push(Net{from:read() as usize,to:read() as usize,dx:read(),dy:read(),weight:read() as f64/100.});
    }
    let mut fluids=Vec::new();
    for _ in 0..read() {
        fluids.push((0..read()).map(|_|(read() as usize,read(),read())).collect::<Vec<_>>());
    }
    let mut outputs=Vec::new();
    for _ in 0..read(){
        let id=read() as usize;
        outputs.push((id,(0..read()).map(|_|(read() as usize,read())).collect()));
    }
    let locality=sequence.next().map_or(0.,|s|s.parse::<f64>().unwrap()/100.);
    let count=sequence.next().map_or(0,|s|s.parse::<usize>().unwrap());
    let raw=(0..count).map(|_|sequence.next().unwrap()=="1").collect();
    let exchange=sequence.next().map_or(0.,|v|v.parse::<f64>().unwrap()/100.);
    let mut movable=Vec::new();
    let mut pins=Vec::new();
    if exchange>0.0 {
        let mut read=||sequence.next().unwrap().parse::<i32>().unwrap();
        for _ in 0..read(){
            movable.push((0..read()).map(|_|read() as usize).collect());
        }
        for _ in 0..nets.len(){
            pins.push(Pin{x:read(),y:read(),start:read() as usize,end:read() as usize});
        }
    }
    let mut floor=Floor{cells,bands,nets,fluids,pos,gap,outputs,locality,raw,exchange,pins,movable};
    let (mut cur,mut out)=floor.score(&groups);
    let mut best=cur;
    let mut answer=groups.clone();
    let num=groups.len();
    for step in 0..iters{
        let p=step as f64/iters as f64;
        let repair=locality>0.0 && step>=iters*3/4;
        if repair && step==iters*3/4 && out!=0 {
            groups.clone_from(&answer);
            (cur,out)=floor.score(&groups);
        }
        let temp=if repair {65.*(-5.*(p-0.75)*4.).exp()}else{90.*(-6.4*p).exp()};
        let penalty=if repair {100000.}else if locality>0.0 {3.+65.*p+1250.*p.powi(4)}
                      else{3.+18.*p+270.*p.powi(8)};
        if !floor.movable.is_empty() && random.index(6)==0{
            let bucket=&floor.movable[random.index(floor.movable.len())];
            let i=bucket[random.index(bucket.len())];
            let j=bucket[random.index(bucket.len())];
            if i==j{continue;}
            floor.exchange_sources(i,j);
            let (v,_)=floor.score(&groups);
            if v<=cur || random.unit()<((cur-v)/temp).exp(){
                cur=v;
                if out==0 && v<best{answer.clone_from(&groups);best=v;}
            }else{floor.exchange_sources(i,j);}
            continue;
        }
        let a=random.index(num);
        if groups[a].is_empty(){continue;}
        let b=if random.index(4)==0 { a } else {random.index(num)};
        let i=random.index(groups[a].len());
        let j=random.index(groups[b].len()+1);
        let swap=j<groups[b].len() && random.index(3)!=0;
        let j=if a==b && j>i && !swap{j-1}else{j};
        if a==b && i==j {continue;}
        if swap{
            let t=groups[a][i];
            groups[a][i]=groups[b][j];
            groups[b][j]=t;
        }else{
            let t=groups[a].remove(i);
            groups[b].insert(j,t);
        }
        let (v,bad)=floor.score(&groups);
        let delta=v-cur+penalty*(bad-out) as f64;
        if delta<=0. || random.unit()<(-delta/temp).exp(){
            cur=v;out=bad;
            if bad==0 && v<best {
                answer.clone_from(&groups);
                best=v;
            }
        }else if swap{
            let t=groups[a][i];
            groups[a][i]=groups[b][j];
            groups[b][j]=t;
        }else{
            let t=groups[b].remove(j);
            groups[a].insert(i,t);
        }
    }
    eprintln!("{}",best);
    println!("{:?}",answer);
}
