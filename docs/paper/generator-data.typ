#import "results.typ": number

#let tasks = csv("../figures/paper-generator-tasks.csv", row-type: dictionary)
#let layouts = csv("../figures/paper-generator-demand.csv", row-type: dictionary)
#let blocks = csv("../figures/paper-generator-blocks.csv", row-type: dictionary)
#let trials = csv("../figures/paper-generator-metrics.csv", row-type: dictionary)
#let periods = csv("../figures/paper-generator-periods.csv", row-type: dictionary)
#let main = periods.filter(r => r.variant == "A" and r.warmup_s == "120")
#let paired = periods.filter(r => r.variant == "B-block" and r.warmup_s == "120")

#assert(tasks.len() == 7 and trials.len() == 14)
#assert(tasks.map(t => t.case) == layouts.map(t => t.case))
#assert(tasks.map(t => t.case) == blocks.map(t => t.case))
#assert(main.len() == 2280 and main.all(r => float(r.due_gap) == 0))
#assert(main.map(r => int(r.withdrawn)).sum() == 181920)
#assert(layouts.map(r => int(r.feasible)).sum() == 455)
#assert(layouts.all(r => r.passed == "true" and r.audit_passed == "true" and int(r.late_ticks) == 0))
#assert(trials.map(r => if r.port_misses == "" { 0 } else { int(r.port_misses) }).sum() == 1141)
#assert(paired.len() == 2880 and paired.map(r => int(r.withdrawn)).sum() == 157233)
#assert(blocks.map(r => int(r.flows_checked)).sum() == 119)
#assert(blocks.all(r => float(r.max_abs_error) < 7e-13))
#assert(blocks.map(r => int(r.due)).sum() == 181916)
#assert(blocks.map(r => int(r.end_debt)).sum() == 24683)
#assert(blocks.filter(r => r.internal_valid == "True").len() == 5)
#let warm-main = periods.filter(r => r.variant == "A" and r.warmup_s == "960")
#let warm-paired = periods.filter(r => r.variant == "B-block" and r.warmup_s == "960")
#assert(warm-main.len() == 2280 and warm-main.all(r => float(r.due_gap) == 0))
#assert(warm-paired.len() == 2880 and warm-paired.map(r => int(r.withdrawn)).sum() == 178816)
#assert(blocks.all(r => int(r.end_debt) > 0 and int(r.A_late_ticks_960) == 0))
#assert(blocks.map(r => int(r.B_end_debt_960)).sum() == 3100)
#assert(blocks.filter(r => r.B_late_ticks_960 == "0").map(r => r.case) == ("q01",))
#assert(blocks.all(r => int(r.A_withdrawn_960) == int(r.item_target)))
#assert(blocks.map(r => int(r.A_withdrawn_960)).sum() == 181920)
#assert(layouts.zip(blocks).all(((a, b)) => int(a.area) < int(b.area)))
#assert(layouts.zip(blocks).filter(((a, b)) => float(a.cost_index) < float(b.cost_index)).len() == 5)

#let materials = (
  automation-science-pack: ("机自科技包", "automation packs"),
  chemical-science-pack: ("化工科技包", "chemical packs"),
  logistic-science-pack: ("物流科技包", "logistic packs"),
  production-science-pack: ("生产科技包", "production packs"),
  utility-science-pack: ("效能科技包", "utility packs"),
  advanced-circuit: ("集成电路", "advanced circuits"),
  processing-unit: ("处理器", "processing units"),
  low-density-structure: ("轻质框架", "low density structures"),
  engine-unit: ("内燃机", "engine units"),
  electric-engine-unit: ("电动机", "electric engine units"),
  flying-robot-frame: ("机器人构架", "flying robot frames"),
  electric-furnace: ("电炉", "electric furnaces"),
  efficiency-module: ("节能插件", "efficiency modules"),
  productivity-module: ("产能插件", "productivity modules"),
  speed-module: ("速度插件", "speed modules"),
  sulfur: ("硫磺", "sulfur"),
  sulfuric-acid: ("硫酸", "sulfuric acid"),
  steel-plate: ("钢材", "steel plates"),
  stone: ("石矿", "stone"),
  stone-brick: ("石砖", "stone bricks"),
  battery: ("电池", "batteries"),
  lubricant: ("润滑油", "lubricant"),
)

#let task-overview(zh: false) = {
  let common = ("iron-plate", "copper-plate", "plastic-bar")
  let name(id) = materials.at(id).at(if zh { 0 } else { 1 })
  let sep = if zh { "，" } else { ", " }
  let fields = if zh {
    ([任务], [各成品的需求量（件/秒）], [其余外供原料], [工序数])
  } else {
    ([Task], [Product demands (items/s)], [Additional inputs], [Recipes])
  }
  table(
    columns: (7%, 54%, 30%, 9%),
    align: (left, left, left, right),
    inset: (x: 2pt, y: 3pt),
    table.header(..fields),
    ..tasks.map(t => {
      let rates = json(bytes(t.per_min)).pairs()
      let items = rates.map(((item, q)) => name(item) + " " + str(q / 60)).join(sep)
      let raw = t.raw.split(",")
      assert(common.all(m => m in raw))
      let other = raw.filter(m => m not in common).map(name)
      (upper(t.case), items, if other.len() > 0 { other.join(sep) } else { "—" }, t.process_count)
    }).flatten(),
  )
}

#let comparisons(zh: false, delivery: false) = {
  let groups = if delivery {
    if zh { ("预热 120 秒", "预热 960 秒") } else { ("120 s warm-up", "960 s warm-up") }
  } else if zh {
    ("主体面积（格）", "造价指数")
  } else {
    ("Factory area (tiles)", "Construction cost index")
  }
  let method = if zh { "本文" } else { "Ours" }
  let task = if zh { "任务与产品" } else { "Task and products" }
  let labels = tasks.map(t => {
    let products = json(bytes(t.per_min)).keys().map(key => materials.at(key).at(if zh { 0 } else { 1 }))
    [#upper(t.case)#h(0.6em)#products.join(if zh { "、" } else { ", " })]
  })
  let quota(n, q) = [#number(n) / #number(q)]
  table(
    columns: if zh { (34%, 16.5%, 16.5%, 16.5%, 16.5%) } else { (48%, 13%, 13%, 13%, 13%) },
    align: (x, y) => if x == 0 { left + horizon } else { center + horizon },
    inset: (x: 2.5pt, y: 3pt),
    stroke: none,
    table.hline(stroke: 0.7pt),
    table.header(
      table.cell(rowspan: 2, task),
      table.cell(colspan: 2, groups.first()), table.cell(colspan: 2, groups.last()),
      table.hline(start: 1, stroke: 0.3pt + luma(120)),
      method, "SeezoCode", method, "SeezoCode",
    ),
    table.hline(stroke: 0.45pt),
    ..layouts.zip(blocks, labels).map(((a, b, name)) => {
      if delivery {
        let short = main.filter(r => r.case == b.case).map(r => int(r.withdrawn)).sum()
        assert(short == int(b.item_target))
        let first = quota(short, b.item_target)
        let second = quota(b.A_withdrawn_960, b.A_due_960)
        assert(int(b.due) - int(b.withdrawn) == int(b.end_debt))
        (name, first, quota(b.withdrawn, b.due), second, quota(b.B_withdrawn_960, b.B_due_960))
      } else {
        (name, number(a.area), number(b.area), number(a.cost_index), number(b.cost_index))
      }
    }).flatten(),
  )
}
