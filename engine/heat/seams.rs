//! Adjacent rows may occupy the same beacon footprint when they agree on
//! the entity, all installed modules and the absence of circuit endpoints.

use super::*;

fn equivalent(a: &Entity, z: &Entity) -> bool {
    a.name == BEACON && z.name == BEACON && a.d == z.d && a.size == z.size && a.attrs == z.attrs
}

fn duplicates(base: &Board, row: &Board, offset: P) -> BTreeSet<P> {
    row.entities
        .iter()
        .filter(|e| e.name == BEACON)
        .filter_map(|e| {
            let pos = e.pos + offset;
            let other = base.get(pos)?;
            if other.pos != pos || !equivalent(e, other) {
                return None;
            }
            for (b, p) in [(base, pos), (row, e.pos)] {
                let id = b.occ[&p] + 1;
                if b.wires.iter().any(|w| w[0] == id || w[2] == id) {
                    return None;
                }
            }
            Some(e.pos)
        })
        .collect()
}

pub(crate) fn can_overlap(base: &Board, row: &Board, offset: P) -> bool {
    let shared = duplicates(base, row, offset);
    !shared.is_empty()
        && row.occ.iter().all(|(&p, &i)| {
            let q = p + offset;
            !base.reserved.contains(&q)
                && (!base.occ.contains_key(&q) || shared.contains(&row.entities[i].pos))
        })
        && row
            .reserved
            .iter()
            .all(|&p| !base.occ.contains_key(&(p + offset)))
}

pub(crate) fn append_shared(base: &mut Board, row: &Board, offset: P) -> Answer<()> {
    let shared = duplicates(base, row, offset);
    if shared.is_empty() {
        return base.append(row, offset);
    }
    let mut trimmed = row.clone();
    crossings::remove(&mut trimmed, &shared);
    base.append(&trimmed, offset)
}
