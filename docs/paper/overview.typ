#let project = "github.com/komonad/factorio-blueprint-generator"

#let byline(zh: false) = block(width: 100%, {
  set text(size: 8.6pt, fill: luma(65), weight: 400)
  let separator = [#h(0.65em)#text(fill: luma(140))[·]#h(0.65em)]
  link("https://github.com/komonad")[komonad]
  separator
  if zh { [2026 年 12 月 16 日] } else { [16 December 2026] }
  if zh { h(1fr) } else { separator }
  link("https://" + project, text(fill: rgb("#22536c"), project))
})

#let overview(zh: false) = {
  let key = (
    ("#bee8d7", "#007667", "组装机与电磁工厂", "Assemblers and EM plants"),
    ("#f8c795", "#965329", "铸造厂", "Foundries"),
    ("#d1c3eb", "#705a97", "炼油与化工", "Oil and chemicals"),
    ("#d6e0ed", "#7188a4", "插件塔", "Beacons"),
    ("#f4ae82", "#913809", "机械臂", "Inserters"),
    ("#bbcde0", "#809ab6", "传送带", "Belts"),
    ("#238bb8", "#238bb8", "管道", "Pipes"),
  )
  set text(size: 7.8pt, weight: 400, fill: luma(45))
  set par(leading: 0.65em, justify: false)
  set align(center)
  show figure.caption: set align(center)
  let alt = if zh { "六种科技包从右侧输出，左侧按原料分组供料。" } else {
    "Inputs grouped by material along the left edge feed six science pack outlets on the right."
  }
  [#figure(
    kind: image, placement: none, gap: 6.5pt,
    block(width: 100%, {
      image("../figures/paper-release-59.svg", width: 100%, alt: alt)
      v(6pt)
      for (i, entry) in key.enumerate() {
        let (fill, edge, cn, en) = entry
        if i > 0 { h(1.6em) }
        let swatch = if i == 6 { 2.4pt } else { 5.8pt }
        box(width: 8pt, height: swatch, baseline: (swatch - 5.5pt) / 2,
          fill: rgb(fill), stroke: 0.45pt + rgb(edge))
        h(0.45em)
        if zh { cn } else { en }
      }
    }),
    caption: if zh {
      [增产科技 10 级、使用传说变电站的六色科技包工厂。主体占地 255 × 59 格，六个出口每分钟各交付 14,400 件。]
    } else {
      [A 255 × 59 factory with level 10 productivity research and legendary substations. Each of its six outlets delivers 14,400 science packs per minute.]
    },
  ) <fig:overview>]
}
