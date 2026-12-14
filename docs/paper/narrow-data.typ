#import "results.typ": number

#let layouts = csv("../figures/paper-narrow.csv", row-type: dictionary)
#let processes = csv("../figures/paper-narrow-plan.csv", row-type: dictionary)
#assert(processes.len() == 38 and layouts.map(r => r.interface_width) == ("70", "61", "59"))
#assert(layouts.all(r => int(r.used) + int(r.empty_tiles) == int(r.area)))
#assert(layouts.all(r => int(r.open_min) == 240 and int(r.withdrawn_min) == 240 and int(r.late_ticks) == 0))
#let footprint(zh: false) = {
  let fields = if zh {
    ([$D times W$], [条带], [面积], [占地率], [空地], [带格], [管道], [机器], [塔], [机械臂], [造价指数])
  } else {
    ([$D times W$], [Bands], [Area], [Used], [Vacant], [Belt tiles], [Pipes], [Machines], [Beacons], [Arms], [Cost index])
  }
  table(
    columns: (11%, 6%, 8%, 9%, 8%, 10%, 7%, 10%, 10%, 7%, 14%),
    inset: (x: 1.5pt, y: 3pt),
    align: (x, y) => if x == 0 { left } else { right },
    table.header(..fields),
    ..layouts.map(r => (
      [#(r.depth) × #(r.interface_width)], r.bands, number(r.area),
      [#(number(float(r.occupancy)*100, places: 2))%], number(r.empty_tiles),
      number(int(r.belt_entities) + int(r.splitters)), r.pipe_entities, r.machines,
      r.beacons, r.arms, number(r.cost_index),
    )).flatten(),
  )
}

#let area-bars(zh: false) = {
  let colors = (rgb("#a5c6df"), rgb("#f2c284"), rgb("#b9dccc"), rgb("#e6e9ee"))
  let labels = if zh { ("传送带", "管道", "其余设备", "空地") } else { ("Belts", "Pipes", "Other equipment", "Vacant") }
  let max-area = calc.max(..layouts.map(r => int(r.area)))
  let bar(r) = {
    let belts = int(r.belt_entities) + int(r.splitters)
    let pipes = int(r.pipe_entities)
    let other = int(r.used) - belts - pipes
    let values = (belts, pipes, other, int(r.empty_tiles))
    assert(values.sum() == int(r.area) and other >= 0)
    grid(
      columns: values.map(n => 100% * n / max-area),
      rows: 14pt,
      align: center + horizon,
      fill: (x, y) => colors.at(x),
      ..values.map(n => number(n)),
    )
  }
  let key = grid(
    columns: (1fr,) * 4,
    align: center + horizon,
    ..colors.zip(labels).map(((shade, name)) => [
      #box(width: 10pt, height: 6pt, fill: shade)#h(3pt)#name
    ]),
  )
  set text(size: if zh { 7.65pt } else { 7.9pt }, fill: rgb("#173147"))
  grid(
    columns: (9%, 83%, 8%),
    row-gutter: 3pt,
    align: (left + horizon, left + horizon, right + horizon),
    if zh { [接口边] } else { [Interface] }, key, if zh { [总面积] } else { [Area] },
    ..layouts.map(r => (r.interface_width, bar(r), number(r.area))).flatten(),
  )
}

#let timings = csv("../figures/interface-timing.csv", row-type: dictionary)
#let paired-median(x) = {
  let sorted = x.sorted()
  let middle = calc.quo(x.len(), 2)
  if calc.even(x.len()) { (sorted.at(middle - 1) + sorted.at(middle)) / 2 } else { sorted.at(middle) }
}

#let array-results(zh: false) = {
  let names = (
    "python-balance": "Balance",
    "rust-105": "Rust 152 × 105",
    "rust-70": "Rust 235 × 70",
    "rust-61": "Rust 282 × 61",
    "rust-59": "Rust 275 × 59",
    "undertow": if zh { "人工参考" } else { "Human reference" },
  )
  let fields = if zh {
    ([组], [布局], [区组数], [出口秒], [低于目标], [最低件数], [净耗时中位数], [最小值至最大值])
  } else {
    ([Set], [Layout], [Blocks], [Outlet-seconds], [Below], [Min. items], [Median net time], [Range])
  }
  let keys = (
    ("A", "python-balance"), ("A", "rust-105"), ("A", "rust-70"), ("A", "undertow"),
    ("B", "rust-70"), ("B", "rust-61"), ("B", "rust-59"), ("B", "undertow"),
  )
  assert(timings.len() == 24 and timings.all(r => int(r.outlet_seconds) == 32 * 6 * 166))
  assert(timings.all(r => int(r.copies) == 32))
  assert(timings.all(r => calc.abs((float(r.mean_tick_us) - float(r.empty_tick_us)) / 32 - float(r.net_per_copy_us)) < 1e-5))
  let rows = keys.map(((expt, id)) => {
    let batch = timings.filter(r => r.experiment == expt and r.layout == id)
    assert(batch.len() == if expt == "A" { 4 } else { 2 })
    let net = batch.map(r => float(r.net_per_copy_us))
    let span = number(calc.min(..net), places: 3) + "–" + number(calc.max(..net), places: 3)
    (if expt == "A" { "1" } else { "2" }, names.at(id), str(batch.len()), number(batch.map(r => int(r.outlet_seconds)).sum()),
      number(batch.map(r => int(r.deficits)).sum()), number(calc.min(..batch.map(r => float(r.minimum_per_s)))),
      number(paired-median(net), places: 3), span)
  })
  table(
    columns: (6%, 19%, 8%, 14%, 8%, 11%, 16%, 18%),
    align: (x, y) => if x < 2 { left } else { right },
    inset: (x: 1.5pt, y: 3pt),
    table.header(..fields), ..rows.flatten(),
  )
}
