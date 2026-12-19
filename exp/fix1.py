p = r'D:\factorio-dev\science-eda\.work\wt\lane-manifold\engine\pack\tracks.rs'
s = open(p, encoding='utf-8').read()
s = s.replace('''fn manifold_tunnel(b: &mut Board, a: P, b: P, d: u8, item: &str) -> Answer<()> {
    b.underground(a, b, d, 1)?;
    b.tag(a, item);
    b.tag(b, item);
    Ok(())
}''', '''fn manifold_tunnel(board: &mut Board, a: P, z: P, d: u8, item: &str) -> Answer<()> {
    board.underground(a, z, d, 1)?;
    board.tag(a, item);
    board.tag(z, item);
    Ok(())
}''')
s = s.replace('''    let (limit, stride) = lower_bound(panel, cells.len())?;
    for (i, cell) in cells.iter_mut().enumerate() {''', '''    let (limit, stride) = lower_bound(panel, cells.len())?;
    let single_cell = cells.len() == 1;
    for (i, cell) in cells.iter_mut().enumerate() {''')
s = s.replace('if targets.is_none() && n == 8 && cells.len() == 1 && eligible(job, plan) {', 'if targets.is_none() && n == 8 && single_cell && eligible(job, plan) {')
open(p, 'w', encoding='utf-8', newline='\n').write(s)
print('fixed')