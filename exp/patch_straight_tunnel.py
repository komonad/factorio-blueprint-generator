p = r'D:\factorio-dev\science-eda\.work\wt\lane-manifold\engine\pack\tracks.rs'
s = open(p, encoding='utf-8').read()
old = '''    manifold_branch(&mut b, P(6, 41), N, 3, ore)?;
    manifold_tunnel(&mut b, P(6, 38), P(tap, 38), E, ore)?;'''
new = '''    manifold_branch(&mut b, P(6, 41), N, 2, ore)?;
    b.belt(P(6, 39), W)?;
    b.tag(P(6, 39), ore);
    b.belt(P(5, 39), N)?;
    b.tag(P(5, 39), ore);
    b.belt(P(5, 38), E)?;
    b.tag(P(5, 38), ore);
    manifold_tunnel(&mut b, P(6, 38), P(tap, 38), E, ore)?;'''
assert old in s
s = s.replace(old, new, 1)
open(p, 'w', encoding='utf-8', newline='\n').write(s)
print('patched band6 straight tunnel approach')