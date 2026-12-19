p = r'D:\factorio-dev\science-eda\.work\wt\lane-manifold\engine\pack\tracks.rs'
s = open(p, encoding='utf-8').read()
marker = '/// Merge the separate right-edge outlets of a tiled early-depth layout into'
assert marker in s
block = "\nfn manifold_branch(b: &mut Board, from: P, d: u8, len: i32, item: &str) -> Answer<()> {\n    for i in 0..len {\n        let p = from.step(d, i);\n        b.belt(p, d)?;\n        b.tag(p, item);\n    }\n    Ok(())\n}\n\nfn manifold_split(b: &mut Board, anchor: P, item: &str) -> Answer<()> {\n    b.add(\"turbo-splitter\", anchor, E, json!({}))?;\n    b.tag(anchor, item);\n    Ok(())\n}\n\nfn manifold_tunnel(b: &mut Board, a: P, b: P, d: u8, item: &str) -> Answer<()> {\n    b.underground(a, b, d, 1)?;\n    b.tag(a, item);\n    b.tag(b, item);\n    Ok(())\n}\n\n/// Two independent 1→2→4→8 splitter trees for the eight-band early-depth\n/// tile: one for iron-ore (60/s = two lanes of 30/s), one for coal (2.16/s).\n///\n/// Lane model: one lane holds one item at 30/s (turbo). A splitter halves\n/// both lanes, so the ore tree gives 60 → 30 → 15 → 7.5 per leaf and the\n/// coal tree gives 2.16 → 1.08 → 0.54 → 0.27 per leaf. The two trees never\n/// share a belt: ore feeds the band's (0,2) tap (row 6*i+2), coal its (0,1)\n/// tap (row 6*i+1). The ore tree runs left of the bands in columns 1..6;\n/// the coal tree is the same shape shifted up one row and six columns right\n/// (columns 7..12, its taps at column 13). To clear the coal tree's columns,\n/// the ore leaf rows 6*i+2 are underground from column 6 to the tap at 13\n/// (the coal belts above them occupy the tunnel interior); row 44 is a\n/// plain belt because the coal tree has no cell there.\nfn manifold(plan: &Plan, _panel: &Plan, mut unit: Draft, n: usize, trial: usize) -> Answer<Draft> {\n    if n != 8 || unit.size.1 != 6 {\n        return Err(\"manifold 只适用于 8 条 6 行带\".into());\n    }\n    let taps = unit\n        .b\n        .ports\n        .iter()\n        .filter(|(_, _, out)| !*out)\n        .map(|(p, k, _)| (*p, k.clone()))\n        .collect::<Vec<_>>();\n    let coal = taps\n        .iter()\n        .find(|(p, _)| *p == P(0, 1))\n        .map(|(_, k)| k.clone())\n        .ok_or(\"manifold 需要 (0,1) 的 coal 进料口\")?;\n    let ore = taps\n        .iter()\n        .find(|(p, _)| *p == P(0, 2))\n        .map(|(_, k)| k.clone())\n        .ok_or(\"manifold 需要 (0,2) 的 iron-ore 进料口\")?;\n    if taps.len() != 2 || coal != \"coal\" || ore != \"iron-ore\" {\n        return Err(\"manifold 只支持 (0,1) coal + (0,2) iron-ore 的 8 带\".into());\n    }\n    unit.b.ports.retain(|(_, _, out)| *out);\n    unit.b.remove_unwired(&taps.iter().map(|(p, _)| *p).collect());\n    let clearance = 13;\n    let size = P(unit.size.0 + clearance, unit.size.1 * n as i32);\n    crate::fabric::check_grid(size)?;\n    let mut b = Board::default();\n    let mut offsets = Vec::new();\n    for index in 0..n {\n        let offset = P(clearance, unit.size.1 * index as i32);\n        b.append(&unit.b, offset)?;\n        offsets.extend(unit.offsets.iter().map(|&p| p + offset));\n    }\n    let (ore, coal) = (ore.as_str(), coal.as_str());\n    let tap = clearance;\n    // ---- iron-ore tree (unshifted shape): taps at column 13, rows 6*i+2 ----\n    b.port(P(0, 22), ore, false)?;\n    manifold_split(&mut b, P(1, 23), ore)?;\n    manifold_branch(&mut b, P(2, 22), N, 11, ore)?;\n    b.belt(P(2, 11), E)?;\n    b.tag(P(2, 11), ore);\n    manifold_split(&mut b, P(3, 11), ore)?;\n    manifold_branch(&mut b, P(4, 10), N, 5, ore)?;\n    b.belt(P(4, 5), E)?;\n    b.tag(P(4, 5), ore);\n    manifold_split(&mut b, P(5, 5), ore)?;\n    manifold_branch(&mut b, P(6, 4), N, 2, ore)?;\n    manifold_tunnel(&mut b, P(6, 2), P(tap, 2), E, ore)?;\n    manifold_branch(&mut b, P(6, 5), S, 3, ore)?;\n    manifold_tunnel(&mut b, P(6, 8), P(tap, 8), E, ore)?;\n    manifold_branch(&mut b, P(4, 11), S, 6, ore)?;\n    b.belt(P(4, 17), E)?;\n    b.tag(P(4, 17), ore);\n    manifold_split(&mut b, P(5, 17), ore)?;\n    manifold_branch(&mut b, P(6, 16), N, 2, ore)?;\n    manifold_tunnel(&mut b, P(6, 14), P(tap, 14), E, ore)?;\n    manifold_branch(&mut b, P(6, 17), S, 3, ore)?;\n    manifold_tunnel(&mut b, P(6, 20), P(tap, 20), E, ore)?;\n    manifold_branch(&mut b, P(2, 23), S, 11, ore)?;\n    b.belt(P(2, 34), E)?;\n    b.tag(P(2, 34), ore);\n    manifold_split(&mut b, P(3, 35), ore)?;\n    manifold_branch(&mut b, P(4, 34), N, 4, ore)?;\n    b.belt(P(4, 30), E)?;\n    b.tag(P(4, 30), ore);\n    manifold_split(&mut b, P(5, 30), ore)?;\n    manifold_branch(&mut b, P(6, 29), N, 3, ore)?;\n    manifold_tunnel(&mut b, P(6, 26), P(tap, 26), E, ore)?;\n    manifold_branch(&mut b, P(6, 30), S, 2, ore)?;\n    manifold_tunnel(&mut b, P(6, 32), P(tap, 32), E, ore)?;\n    manifold_branch(&mut b, P(4, 35), S, 6, ore)?;\n    b.belt(P(4, 41), E)?;\n    b.tag(P(4, 41), ore);\n    manifold_split(&mut b, P(5, 42), ore)?;\n    manifold_branch(&mut b, P(6, 41), N, 3, ore)?;\n    manifold_tunnel(&mut b, P(6, 38), P(tap, 38), E, ore)?;\n    manifold_branch(&mut b, P(6, 42), S, 2, ore)?;\n    manifold_branch(&mut b, P(6, 44), E, tap - 5, ore)?;\n    // ---- coal tree: shifted one row up and six columns right ----\n    b.port(P(0, 21), coal, false)?;\n    manifold_tunnel(&mut b, P(1, 21), P(4, 21), E, coal)?;\n    manifold_branch(&mut b, P(5, 21), E, 2, coal)?;\n    manifold_split(&mut b, P(7, 22), coal)?;\n    manifold_branch(&mut b, P(8, 21), N, 11, coal)?;\n    b.belt(P(8, 10), E)?;\n    b.tag(P(8, 10), coal);\n    manifold_split(&mut b, P(9, 10), coal)?;\n    manifold_branch(&mut b, P(10, 9), N, 5, coal)?;\n    b.belt(P(10, 4), E)?;\n    b.tag(P(10, 4), coal);\n    manifold_split(&mut b, P(11, 4), coal)?;\n    manifold_branch(&mut b, P(12, 3), N, 2, coal)?;\n    manifold_branch(&mut b, P(12, 1), E, 2, coal)?;\n    manifold_branch(&mut b, P(12, 4), S, 3, coal)?;\n    manifold_branch(&mut b, P(12, 7), E, 2, coal)?;\n    manifold_branch(&mut b, P(10, 10), S, 6, coal)?;\n    b.belt(P(10, 16), E)?;\n    b.tag(P(10, 16), coal);\n    manifold_split(&mut b, P(11, 16), coal)?;\n    manifold_branch(&mut b, P(12, 15), N, 2, coal)?;\n    manifold_branch(&mut b, P(12, 13), E, 2, coal)?;\n    manifold_branch(&mut b, P(12, 16), S, 3, coal)?;\n    manifold_branch(&mut b, P(12, 19), E, 2, coal)?;\n    manifold_branch(&mut b, P(8, 22), S, 11, coal)?;\n    b.belt(P(8, 33), E)?;\n    b.tag(P(8, 33), coal);\n    manifold_split(&mut b, P(9, 34), coal)?;\n    manifold_branch(&mut b, P(10, 33), N, 4, coal)?;\n    b.belt(P(10, 29), E)?;\n    b.tag(P(10, 29), coal);\n    manifold_split(&mut b, P(11, 29), coal)?;\n    manifold_branch(&mut b, P(12, 28), N, 3, coal)?;\n    manifold_branch(&mut b, P(12, 25), E, 2, coal)?;\n    manifold_branch(&mut b, P(12, 29), S, 2, coal)?;\n    manifold_branch(&mut b, P(12, 31), E, 2, coal)?;\n    manifold_branch(&mut b, P(10, 34), S, 6, coal)?;\n    b.belt(P(10, 40), E)?;\n    b.tag(P(10, 40), coal);\n    manifold_split(&mut b, P(11, 41), coal)?;\n    manifold_branch(&mut b, P(12, 40), N, 3, coal)?;\n    manifold_branch(&mut b, P(12, 37), E, 2, coal)?;\n    manifold_branch(&mut b, P(12, 41), S, 2, coal)?;\n    manifold_branch(&mut b, P(12, 43), E, 2, coal)?;\n    Ok(Draft {\n        b,\n        size,\n        links: Vec::new(),\n        offsets,\n    })\n}\n\n"
s = s.replace(marker, block + '\n' + marker, 1)
old_call = '''        let candidate = mount(panel, &rows, h, trial)
            .and_then(|d| tile(plan, panel, d, n, trial))
            .and_then(merge_tile_outputs)'''
new_call = '''        let candidate = mount(panel, &rows, h, trial)
            .and_then(|d| {
                if n == 8 {
                    match manifold(plan, panel, d.clone(), n, trial) {
                        Ok(m) => Ok(m),
                        Err(e) => {
                            if std::env::var_os("MANIFOLD_DEBUG").is_some() {
                                eprintln!("MANIFOLD_ERR trial={trial} n={n}: {e}");
                            }
                            tile(plan, panel, d, n, trial)
                        }
                    }
                } else {
                    tile(plan, panel, d, n, trial)
                }
            })
            .and_then(merge_tile_outputs)'''
assert old_call in s
s = s.replace(old_call, new_call, 1)
old_cnt = '''        if count != cell.count {
            *cell = crate::cell::resize(panel, cell, count).ok()?;
        }'''
new_cnt = '''        if targets.is_none() && n == 8 && cells.len() == 1 && eligible(job, plan) {
            let exact = (panel.processes[0].runs_s / panel.processes[0].capacity(0)).ceil() as usize;
            if exact >= 2 && exact < count && exact % stride == 0 {
                count = exact;
            }
        }
        if count != cell.count {
            match crate::cell::resize(panel, cell, count) {
                Ok(c) => *cell = c,
                Err(e) => {
                    if std::env::var_os("MANIFOLD_DEBUG").is_some() {
                        eprintln!("RESIZE_FAIL n={n} count={count} err={e}");
                    }
                    return None;
                }
            }
        }'''
assert old_cnt in s
s = s.replace(old_cnt, new_cnt, 1)
open(p, 'w', encoding='utf-8', newline='\n').write(s)
print('patched', len(s))