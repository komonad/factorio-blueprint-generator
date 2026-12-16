#import "results.typ": number

#let layouts = csv("../figures/paper-search.csv", row-type: dictionary)
#let ports = csv("../figures/paper-search-ports.csv", row-type: dictionary)
#let paired = csv("../figures/paper-feedback.csv", row-type: dictionary)
#let tests = csv("../figures/paper-feedback-delivery.csv", row-type: dictionary)
#assert(layouts.len() == 19 and ports.len() == 63)
#assert(paired.len() == 192 and tests.len() == 43)
#assert((ports + tests).all(r => (
  r.passed == "1" and r.late_ticks == "0" and r.period_s == "1" and
  float(r.end_debt) == 0 and float(r.withdrawn) == float(r.target) * 600
)))

#let results = (
  ("science-compact", 59), ("science-61", 61), ("science-narrow", 70),
  ("science-75", 75), ("science-legendary", 59), ("science-75-legendary", 75),
)

#let factory-table(zh: false) = {
  let fields = if zh {
    ([科技], [限宽], [种子], [$D times W$], [面积], [占地率], [空地], [直插], [传送带长], [管线长], [管类实体])
  } else {
    ([Tech], [Limit], [Seed], [$D times W$], [Area], [Used], [Vacant], [Direct], [Belt length], [Pipe length], [Pipe entities])
  }
  table(
    columns: (6%, 6%, 6%, 12%, 9%, 9%, 9%, 7%, 12%, 12%, 12%),
    inset: (x: 1.5pt, y: 3pt),
    align: (x, y) => if x == 0 { left } else { right },
    table.header(..fields),
    ..results.map(((id, limit)) => {
      let r = layouts.find(r => r.id == id)
      let outlets = ports.filter(p => p.sha256 == r.sha256)
      assert(outlets.len() == 6 and outlets.all(p => p.withdrawn == "144000"))
      let level = if id.ends-with("legendary") { "10" } else if zh { "基准" } else { "Base" }
      (level, str(limit), r.seed, [#(r.depth) × #(r.interface_width)], number(r.area),
        [#(number(100 * int(r.used) / int(r.area), places: 2))%], number(r.empty_tiles),
        r.direct, number(r.belt_tiles), number(r.pipe_tiles), number(r.pipe_entities))
    }).flatten(),
  )
}

#let circuits(zh: false) = {
  let left-label = if zh { [独立搜索 · 42 × 21] } else { [Independent search · 42 × 21] }
  let right-label = if zh { [布线反馈 · 38 × 12] } else { [Routing feedback · 38 × 12] }
  grid(
    columns: (45.44fr, 41.44fr), column-gutter: 1.6em, row-gutter: 0.45em,
    align: center + horizon,
    image("../figures/paper-independent.svg", width: 100%),
    image("../figures/paper-feedback.svg", width: 100%),
    left-label, right-label,
  )
}
