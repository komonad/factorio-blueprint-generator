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

#let median(seq) = {
  let ordered = seq.sorted()
  let n = ordered.len()
  (ordered.at(calc.quo(n - 1, 2)) + ordered.at(calc.quo(n, 2))) / 2
}

#let sites = (
  ("nauvis", "新地星"), ("vulcanus", "祝融星"), ("gleba", "句芒星"),
  ("fulgora", "雷神星"), ("aquilo", "玄冥星"), ("space-platform", "太空平台"),
)

// Match each outlet before grouping outcomes by recipe and surface.
#let output-key(r) = r.surface + "/" + r.recipe + "/" + r.product
#let read-coverage(path) = {
  let rows = csv(path, row-type: dictionary)
  let keyed = (:)
  for r in rows {
    let k = output-key(r)
    assert(k not in keyed)
    keyed.insert(k, r)
  }
  keyed
}
#let first = read-coverage("../figures/paper-coverage.csv")
#let retest = read-coverage("../figures/paper-coverage-rust.csv")
#let coverage = {
  assert.eq(first.keys().sorted(), retest.keys().sorted())
  let rows = sites.map(((site, name)) => {
    let outputs = first.values().filter(r => r.surface == site)
    let tasks = outputs.map(r => r.recipe).dedup().len()
    let missed(test) = outputs.filter(r => int(test.at(output-key(r)).misses) > 0)
      .map(r => r.recipe).dedup()
    let a = missed(first)
    let b = missed(retest)
    let recovery = a.filter(k => k not in b).len()
    let regression = b.filter(k => k not in a).len()
    (name, tasks, outputs.len(), tasks - a.len(), tasks - b.len(), recovery, regression)
  })
  let total = range(1, 7).map(i => rows.map(r => r.at(i)).sum())
  assert.eq(total, (1687, 1774, 858, 1500, 646, 4))
  rows.push(("合计", ..total))
  rows.map(r => (r.first(), ..r.slice(1).map(i => number(i)))).flatten()
}

#let audit = csv("../figures/paper-coverage-audit.csv", row-type: dictionary)
#let diagnostics = {
  let counts = (("python-rust", first), ("rust", retest)).map(((stage, report)) => {
    let records = audit.filter(r => r.implementation == stage)
    assert.eq(records.map(output-key).sorted(), report.keys().sorted())
    let failed = (:)
    let states = (:)
    for r in records {
      let key = output-key(r)
      let v = report.at(key)
      assert.eq(r.misses, v.misses)
      assert.eq(r.target_s, v.target_s)
      let q = float(v.target_s)
      assert(calc.abs(q - float(first.at(key).target_s)) < 1e-6)
      assert(float(v.mean_s) + 1e-6 >= q)
      assert(r.frozen_ticks == "" or int(r.frozen_ticks) == 0)
      if int(r.misses) == 0 { continue }
      let task = r.surface + "/" + r.recipe
      let group = if r.kind == "fluid" { "fluid" } else {
        let g = int(r.arrival_gcd)
        let n = int(r.total)
        if n < 60 * calc.ceil(q) { "integer" }
        else if n < 60 * g * calc.ceil(q/g) { "quantum" }
        else { "timing" }
      }
      assert.eq(group, r.class)
      if task not in failed or group != "fluid" { failed.insert(task, group) }
      assert.eq(int(r.other_ticks), 0)
      let input = int(r.ingredient_shortage_ticks) > 0
      let output = int(r.full_output_ticks) > 0
      let state = if input and output { "both" } else if input { "input" }
        else if output { "output" } else { "working" }
      states.insert(task, state)
    }
    let tally(groups, labels) = labels.map(label => groups.values().filter(v => v == label).len())
    tally(failed, ("integer", "quantum", "timing", "fluid")) + tally(states, ("working", "input", "output", "both"))
  })
  assert.eq(counts, ((30, 558, 234, 7, 505, 312, 12, 0), (35, 6, 142, 4, 129, 45, 11, 2)))
  counts
}

#let joint = six.map(r => {
  let area = int(r.depth) * int(r.interface_width)
  assert.eq(area, int(r.area))
  assert.eq(int(r.occupied) + int(r.vacant), area)
  (
    design-name(r.name), r.depth + "×" + r.interface_width,
    number(100 * int(r.occupied) / area, places: 2) + "%", number(area),
    number(r.cost_index), number(r.vacant), number(r.largest_void),
  )
}).flatten()

#let array-times = {
  let rows = csv("../figures/interface-timing.csv", row-type: dictionary)
    .filter(r => r.experiment == "A")
  assert.eq(rows.len(), 16)
  (("undertow", "人工参考"), ("python-balance", "Balance"),
   ("rust-105", "Rust 152 × 105"), ("rust-70", "Rust 235 × 70")).map(((id, name)) => {
    let batch = rows.filter(r => r.layout == id)
    assert.eq(batch.map(r => r.block).sorted(), ("1", "2", "3", "4"))
    assert(batch.all(r => int(r.copies) == 32 and int(r.outlet_seconds) == 32 * 6 * 166))
    let net = batch.map(r => {
      let value = (float(r.mean_tick_us) - float(r.empty_tick_us)) / int(r.copies)
      assert(calc.abs(value - float(r.net_per_copy_us)) < 1e-5)
      value
    })
    let format(x) = number(x, places: 3)
    (name, number(batch.map(r => int(r.outlet_seconds)).sum()),
      number(batch.map(r => int(r.deficits)).sum()), number(calc.min(..batch.map(r => float(r.minimum_per_s)))),
      format(median(net)), format(calc.min(..net)) + "–" + format(calc.max(..net)))
  }).flatten()
}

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

#let discharge-check = {
  let rows = csv("../figures/paper-generator-discharge.csv", row-type: dictionary)
  let trials = rows.filter(r => r.product == "processing-unit" and r.warmup_s == "120" and r.advanced_circuit_hand == "2")
  assert.eq(trials.len(), 3)
  assert.eq(trials.map(r => int(r.processing_unit_hand)), (1, 2, 4))
  assert.eq(trials.map(r => int(r.misses)), (120, 103, 89))
  for r in rows {
    let counts = r.series.split(" ").map(int)
    assert.eq(counts.len(), int(r.window_s))
    assert.eq(counts.filter(n => n < int(r.target_s)).len(), int(r.misses))
    assert(calc.abs(counts.sum() / counts.len() - float(r.mean_s)) < 1e-6)
  }
}

#let raw-check = {
  let flows = csv("../figures/paper-six-inputs.csv", row-type: dictionary)
  for f in flows {
    let design = six.find(row => row.name == f.design)
    assert.eq(design.sha256, f.blueprint_sha256)
    assert(calc.abs(float(f.required_items_s) * float(f.material_per_craft) / float(f.items_per_craft)
      - float(f.planned_material_s)) < 1e-6)
    let total = int(f.material_to_factory)
    let rate = float(design.at("consumed_" + f.material + "_s"))
    assert.eq(calc.round(rate * int(f.window_s)), total)
    if f.design == "compact" {
      let branches = flows.filter(row => row.design == f.design and row.material == f.material)
      assert.eq(branches.map(row => int(row.material_to_recipe)).sum(), total)
      assert.eq(f.material_inlet, design.at("inlet_" + f.material + "_120s"))
    }
  }
}

#let route-check = {
  let routes = csv("../figures/paper-narrow-routes.csv", row-type: dictionary)
  assert.eq(routes.map(row => row.interface_width), ("70", "61", "59"))
  assert.eq(routes.at(0).design_sha256, routes.at(1).design_sha256)
  assert.ne(routes.at(1).design_sha256, routes.at(2).design_sha256)
  for r in routes {
    assert.eq(int(r.coal_tiles), int(r.coal_belts) + int(r.coal_underground_ends) + 2 * int(r.coal_splitters))
  }
}
