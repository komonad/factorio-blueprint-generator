// Use the unrounded measurements for all aggregates. Rounding happens at display time.
#let number(value, places: 0) = {
  let factor = calc.pow(10, places)
  let n = int(calc.round(float(value) * factor))
  let digits = str(calc.quo(n, factor))
  let integral = digits.clusters().enumerate().map(((i, s)) => {
    if i > 0 and calc.rem(digits.len() - i, 3) == 0 { "," + s } else { s }
  }).join()
  if places > 0 {
    integral + "." + str(factor + calc.rem(n, factor)).slice(1)
  } else { integral }
}

#let design-name(name) = if name == "undertow" { "人工参考" } else { upper(name.first()) + name.slice(1) }
#let designs = csv("../figures/paper-duo-designs.csv", row-type: dictionary)
#let observations = csv("../figures/paper-duo.csv", row-type: dictionary)
#let products = ("automation-science-pack", "logistic-science-pack")

#let discharge = designs.map(design => {
  let cases = observations.filter(r => r.layout == design.layout)
  let by-product(group, product) = cases.filter(r => r.group == group and r.product == product)
  let failures(group) = products.map(product => {
    let rows = by-product(group, product)
    assert(rows.len() > 0)
    number(rows.map(r => int(r.deficits)).sum())
  }).join("、")
  let average(product) = {
    let rows = by-product("array", product)
    let total = rows.map(r => int(r.total)).sum()
    let seconds = rows.map(r => int(r.window_s)).sum()
    number(total / seconds, places: 3)
  }
  (design.layout, design.underground_pairs, failures("single"), failures("array"),
    ..products.map(average))
}).flatten()

#let six = csv("../figures/paper-six.csv", row-type: dictionary).sorted(
  key: r => (int(r.area), float(r.cost_index), r.name),
)

#let hardware = six.map(r => (
  design-name(r.name), number(r.machines), number(r.beacons), number(r.arms),
  number(r.direct), number(r.surface_belts), number(r.underground_ends),
  number(r.splitters), number(r.pipe_entities),
)).flatten()

#let process-runs = csv("../figures/paper-timing.csv", row-type: dictionary)
#let window-mean(row, count) = {
  range(1, count + 1).map(i => float(row.at("w" + str(i) + "_us"))).sum() / count
}

#let median(seq) = {
  let ordered = seq.sorted()
  let n = ordered.len()
  (ordered.at(calc.quo(n - 1, 2)) + ordered.at(calc.quo(n, 2))) / 2
}

// Control seats repeat a save under a different name. Only the original seats enter the table.
#let timing = {
  let keys = six.map(r => r.name)
  let tested = process-runs.map(r => r.source).dedup()
  let names = keys + tested.filter(name => name not in keys)
  names.map(name => {
    let single = six.find(r => r.name == name)
    let blocks = process-runs.filter(r => r.name == name)
    let once = if single == none { "未测" } else {
      number(window-mean(single, 8) / 1000, places: 3)
    }
    let repeated = if blocks.len() == 0 { "未测" } else {
      assert.eq(blocks.map(r => r.block).dedup().len(), blocks.len())
      if single != none {
        assert(blocks.all(r => r.blueprint_sha256 == single.sha256))
      }
      number(median(blocks.map(r => window-mean(r, 3))) / 1000, places: 3)
    }
    (design-name(name), once, repeated)
  }).flatten()
}

#let coverage = {
  let data = csv("../figures/paper-coverage.csv", row-type: dictionary)
  let sites = (
    ("nauvis", "新地星"), ("vulcanus", "祝融星"), ("gleba", "句芒星"),
    ("fulgora", "雷神星"), ("aquilo", "玄冥星"), ("space-platform", "太空平台"),
  )
  let rows = sites.map(((site, name)) => {
    let outputs = data.filter(r => r.surface == site)
    let tasks = outputs.map(r => r.recipe).dedup().len()
    let failed(test) = outputs.filter(test).map(r => r.recipe).dedup().len()
    (name, tasks, outputs.len(),
      tasks - failed(r => float(r.mean_s) < float(r.target_s)),
      tasks - failed(r => int(r.misses) > 0))
  })
  let total = range(1, 5).map(i => rows.map(r => r.at(i)).sum())
  assert.eq(total.at(1), data.len())
  rows.push(("合计", ..total))
  rows.map(r => (r.first(), ..r.slice(1).map(i => number(i)))).flatten()
}

#let paired = csv("../figures/paper-reference-timing.csv", row-type: dictionary)
#let joint = six.map(r => {
  let rows = paired.filter(p => p.name == r.name)
  let time = if rows.len() == 0 { "–" } else {
    assert.eq(rows.map(p => p.block).dedup().len(), 24)
    assert(rows.all(p => p.blueprint_sha256 == r.sha256))
    number(median(rows.map(p => window-mean(p, 3))) / 1000, places: 3)
  }
  let area = int(r.depth) * int(r.interface_width)
  assert.eq(area, int(r.area))
  assert.eq(int(r.occupied) + int(r.vacant), area)
  (
    design-name(r.name), r.depth + "×" + r.interface_width,
    number(100 * int(r.occupied) / area, places: 2) + "%", number(area),
    time, number(r.cost_index), number(r.vacant), number(r.largest_void),
  )
}).flatten()

#let regularity = {
  let rows = csv("../figures/paper-regularity.csv", row-type: dictionary)
  let ratio(a, b) = {
    assert(int(a) <= int(b))
    a + "/" + b
  }
  six.map(r => {
    let g = rows.find(v => v.name == r.name)
    assert.eq(g.beacons, r.beacons)
    assert.eq(g.substations, r.poles)
    (
      design-name(r.name), g.grid_columns + "×" + g.grid_rows,
      ratio(g.two_axes, g.substations), ratio(g.axial_links, g.power_links),
      ratio(g.in_run, g.beacons), number(100 * int(g.in_run) / int(g.beacons), places: 1) + "%",
    )
  }).flatten()
}
