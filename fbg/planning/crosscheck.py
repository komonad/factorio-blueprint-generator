"""Independently reconstruct the material matrix in Factorio using Factory Planner's matrix engine."""

from pathlib import Path
from zipfile import ZipFile

from fbg.planning.model import LEVELS, MAXIMUM, Plan
from fbg.planning.recipes import RESEARCH
from fbg.runtime import MODS, ROOT, Lab, digest, write_json

CONTROL = """
local fp=require("backend.calculation.matrix_engine")
local cfg=helpers.json_to_table(require("cases"))
script.on_event(defines.events.on_tick,function(ev)
  if ev.tick~=1 then return end
  local f=game.forces.player
  f.research_all_technologies()
  local checks={}
  for _,s in ipairs(cfg) do
    for key,level in pairs(s.levels) do f.technologies[key.."-productivity"].level=level+1 end
    local unknowns,rows,cols={}, {}, {}
    for _,name in ipairs(s.raw) do unknowns[name]=true end
    for _,r in ipairs(s.recipes) do
      for _,item in pairs(f.recipes[r.name].products) do unknowns[item.name]=true end
    end
    local n=#s.recipes+#s.raw
    for k in pairs(unknowns) do
      local row={}
      for i=1,n do row[i]=0 end
      row[n+1]=s.goals[k] or 0
      rows[#rows+1]=row
      cols[k]=row
    end
    assert(#rows==n,"non-square reference balance")
    for i,r in ipairs(s.recipes) do
      local recipe=f.recipes[r.name]
      local mult=1+math.min(3,r.intrinsic+r.modules+recipe.productivity_bonus)
      for _,v in pairs(recipe.ingredients) do cols[v.name][i]=cols[v.name][i]-v.amount end
      for _,v in pairs(recipe.products) do
        local exempt=v.ignored_by_productivity or 0
        cols[v.name][i]=cols[v.name][i]+exempt+(v.amount-exempt)*mult
      end
    end
    for i,name in ipairs(s.raw) do cols[name][#s.recipes+i]=1 end
    fp.to_reduced_row_echelon_form(rows)
    local rates={}
    for i,row in ipairs(rows) do
      assert(math.abs(row[i]-1)<1e-7)
      rates[i]=row[n+1]
    end
    checks[#checks+1]=rates
  end
  helpers.write_file("results.json",helpers.table_to_json{rates=checks,version=script.active_mods.base},false)
end)
"""


def reference(plan):
    from fbg.planning.model import MACH

    recipes = []
    for r in sorted(plan.runs):
        m = MACH[plan.building(r)]
        recipes.append(dict(name=r, intrinsic=float(m["prod"]), modules=plan.modules(r) * 0.25))
    return dict(
        raw=sorted(plan.inputs),
        goals={k: float(v) for k, v in plan.targets.items()},
        levels=plan.levels,
        recipes=recipes,
    )


def check(plans, archive=None):
    archive = Path(archive or MODS / "factoryplanner_2.1.10.zip")
    lab = Lab("fp-check")
    # Load the two pure matrix modules in an isolated lab. No player or factory GUI is needed.
    with ZipFile(archive) as z:
        for module in ("structures", "matrix_engine"):
            prefix = f"backend/calculation/{module}.lua"
            dest = lab.mod / prefix
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(z.read(archive.stem + "/" + prefix))
    cases = [reference(p) for p in plans]
    result = lab.benchmark(CONTROL, cases, 3)
    rows = []
    for p, case, rates in zip(plans, cases, result["rates"], strict=True):
        expected = {r: float(p.runs[r]) for r in sorted(p.runs)}
        expected.update({k: float(p.inputs[k]) for k in sorted(p.inputs)})
        err = max(abs(a - b) for a, b in zip(expected.values(), rates, strict=True))
        assert err < 1e-6, err
        rows.append(dict(levels=case["levels"], max_absolute_error=err, rates=dict(zip(expected, rates))))
    return dict(engine=result["version"], planner=archive.stem, sha256=digest(archive), cases=rows)


if __name__ == "__main__":
    r = check(
        [
            Plan(level).solve(oil=mode)
            for level in (dict.fromkeys(RESEARCH, 0), LEVELS, MAXIMUM)
            for mode in ("crude", "water")
        ]
    )
    write_json(ROOT / "results/factory-planner.json", r)
    print("Maximum absolute error", max(c["max_absolute_error"] for c in r["cases"]))
