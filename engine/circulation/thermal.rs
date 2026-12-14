//! Grow a forest from all real heat sources. A new consumer attaches to
//! the nearest reachable branch without requiring two sources to be joined.

use super::*;

pub(super) fn grow(b:&mut Board,size:P)->Answer<()> {
    let mut parents=BTreeMap::new();
    let mut queue=VecDeque::new();
    for e in b.entities.iter().filter(|e|e.name==TOWER){
        for (x,y,_) in crate::geometry::heating_sockets() {
            queue.push_back((e.pos+P(x,y),e.pos,1usize));
        }
    }
    while let Some((p,via,d))=queue.pop_front(){
        if !p.inside(size)||p.0<1||p.0>=size.0-1||b.occ.contains_key(&p)||parents.contains_key(&p){continue}
        parents.insert(p,(via,d));
        for q in p.neighbors(){
            queue.push_back((q,p,d+1));
        }
    }
    let mut sinks=vec![];
    for e in &b.entities{
        if data().heat_watts.get(&e.name).copied().unwrap_or_default()<=0. {continue}
        if e.contact().any(|p|b.get(p).is_some_and(|o|o.name==TOWER)){ continue }
        let contacts=e.contact().filter_map(|q|parents.get(&q).map(|&(_,d)|(d,q))).collect::<Vec<_>>();
        let &(dist,_)=contacts.iter().min().ok_or_else(||format!("热管无法接近 {} {:?}",e.name,e.pos))?;
        sinks.push((dist,contacts));
    }
    sinks.sort_by_key(|&(dist,_)|std::cmp::Reverse(dist));
    let mut tree=BTreeSet::new();
    for (_,contacts) in sinks{
        if contacts.iter().any(|(_,p)|tree.contains(p)){continue}
        let mut p=contacts.into_iter().min_by_key(|&(distance,p)|{
            let mut n=0;
            let mut q=p;
            while let Some(&(prev,_))=parents.get(&q){
                if tree.contains(&q){break}
                q=prev;n+=1;
            }
            (distance+n*2,p)
        }).unwrap().1;
        while let Some(&(q,_))=parents.get(&p){
            if !tree.insert(p){break}
            p=q;
        }
    }
    for p in tree{b.add(HEAT,p,N,json!({}))?;}
    Ok(())
}
