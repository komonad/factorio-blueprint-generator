#let records = csv("../figures/paper-recycler-pairs.csv", row-type: dictionary)
#let inputs = (
  ("solid-fuel", "固体燃料", "Solid fuel"),
  ("iron-gear-wheel", "铁齿轮", "Iron gear wheel"),
  ("electronic-circuit", "电路板", "Electronic circuit"),
  ("low-density-structure", "轻质框架", "Low density structure"),
)
#let stopped(r) = r.withdrawn_120 == r.withdrawn_60 and r.a_120 == r.a_60 and r.b_120 == r.b_60
#assert(records.len() == 144)
#assert(records.all(r => int(r.withdrawn_30) > 0))
#assert(records.filter(stopped).len() == 24)
#assert(records.filter(stopped).all(r => int(r.a_out_120) > 0 and int(r.b_out_120) > 0))

#let recycler-table(zh: false) = {
  let fields = if zh {
    ([进料], [直送 1], [直送 4], [直送 12], [缓存 1], [缓存 4], [缓存 12])
  } else {
    ([Input], [Direct 1], [Direct 4], [Direct 12], [Buffer 1], [Buffer 4], [Buffer 12])
  }
  let rows = inputs.map(((id, cn, en)) => {
    let values = ("direct", "buffered").map(mode => (1, 4, 12).map(hand => {
      let run = records.filter(r => r.item == id and r.layout == mode and int(r.hand) == hand)
      assert(run.map(r => int(r.copy)).sorted() == (1, 2, 3, 4, 5, 6))
      str(run.filter(stopped).len())
    }))
    (if zh { cn } else { en }, ..values.flatten())
  })
  table(
    columns: (28%, 12%, 12%, 12%, 12%, 12%, 12%),
    inset: (x: 1.5pt, y: 3pt),
    align: (x, y) => if x == 0 { left } else { right },
    table.header(..fields), ..rows.flatten(),
  )
}
