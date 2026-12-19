p = r'D:\factorio-dev\science-eda\.work\wt\lane-manifold\engine\pack\tracks.rs'
s = open(p, encoding='utf-8').read()
old = '''    manifold_branch(&mut b, P(4, 35), S, 6, ore)?;
    b.belt(P(4, 41), E)?;
    b.tag(P(4, 41), ore);
    manifold_split(&mut b, P(5, 42), ore)?;'''
new = '''    manifold_branch(&mut b, P(4, 35), S, 7, ore)?;
    b.belt(P(4, 42), E)?;
    b.tag(P(4, 42), ore);
    manifold_split(&mut b, P(5, 42), ore)?;'''
assert old in s
s = s.replace(old, new, 1)
open(p, 'w', encoding='utf-8', newline='\n').write(s)
print('patched L3d bottom input')