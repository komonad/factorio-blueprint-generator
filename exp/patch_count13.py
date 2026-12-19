p = r'D:\factorio-dev\science-eda\.work\wt\lane-manifold\engine\pack\tracks.rs'
s = open(p, encoding='utf-8').read()
old = '''        if targets.is_none() && n == 8 && single_cell && eligible(job, plan) {
            let exact = (panel.processes[0].runs_s / panel.processes[0].capacity(0)).ceil() as usize;
            if exact >= 2 && exact < count && exact % stride == 0 {
                count = exact;
            }
        }'''
new = '''        if targets.is_none() && n == 8 && single_cell && eligible(job, plan) {
            let exact = (panel.processes[0].runs_s / panel.processes[0].capacity(0)).ceil() as usize;
            let want = exact + usize::from(std::env::var_os(\"LANE_COUNT13\").is_some());
            if want >= 2 && want <= 64 {
                count = want;
            }
        }'''
assert old in s
s = s.replace(old, new, 1)
open(p, 'w', encoding='utf-8', newline='\n').write(s)
print('patched count13')