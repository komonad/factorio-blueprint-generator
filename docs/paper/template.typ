#import "vendor/preview/charged-ieee/0.1.4/lib.typ": ieee

#let song = sys.inputs.at("serif", default: "Noto Serif SC")
#let serif = (sys.inputs.at("latin", default: "Times New Roman"), song)
#let mono = ("DejaVu Sans Mono", song)
#let ink = luma(24)
#let accent = rgb("#1c435c")

#let paper(title: "", english: "", abstract: [], keywords: (), body) = {
  set document(title: title, keywords: keywords, date: none)
  set text(lang: "zh", region: "CN", fill: ink)
  set page(numbering: "1", number-align: center, footer-descent: 9mm)
  let summary = block(width: 100%, {
    set align(left)
    set text(size: 9pt, tracking: 0.015em, spacing: 0.25em, weight: 400)
    set par(leading: 0.855em, justify: true, first-line-indent: 0pt)
    [*摘#h(0.5em)要*#h(1.1em)#abstract]
    v(9pt)
    [*关键词*#h(0.87em)#keywords.join[，]]
  })
  ieee(
    title: {
      set block(spacing: 0pt)
      set par(spacing: 0pt)
      set align(left)
      block(text(size: 21.5pt, weight: 700, title))
      v(12pt)
      block(text(size: 12.5pt, lang: "en", weight: 400, fill: luma(65), english))
      v(22pt)
      image("../figures/paper-narrow-59.svg", width: 100%, alt: "275 × 59 格的六色科技包工厂，左右两侧各一列测试接口")
      v(7pt)
      block(text(size: 7.8pt, weight: 400, fill: luma(55))[六色科技包工厂　原料从左侧输入，右侧六个出口每分钟各交付 14,400 件。主体占地 275 × 59 格。])
      v(20pt)
      summary
    },
    paper-size: "a4",
    serif: serif,
    mono: mono,
    figure-supplement: [图],
    zh: true,
    {
      set text(size: 9.65pt, spacing: 0.25em, tracking: 0.013em)
      set par(leading: 0.89em, spacing: 1.02em, first-line-indent: (amount: 2em, all: true))
      set heading(numbering: "1.1")
      show heading: it => context {
        let level = it.level
        let prefix = if it.numbering != none {
          numbering(it.numbering, ..counter(heading).get()) + h(0.65em)
        }
        set text(weight: 700, size: (12.1pt, 10.6pt, 9.85pt).at(calc.min(level, 3)-1))
        set align(left)
        block(above: if level == 1 { 17pt } else { 14pt }, below: if level == 1 { 13.5pt } else { 11.8pt }, sticky: true)[#prefix#it.body]
      }
      set bibliography(style: "gb-7714-2015-numeric")
      set math.equation(supplement: [式])
      show math.equation: set text(font: ("Libertinus Math", serif.first(), song))
      show link: set text(fill: accent)
      show ref: set text(fill: ink)
      show cite: set text(fill: accent)
      set figure(gap: 0.62em, scope: "parent", placement: auto)
      show figure: set par(first-line-indent: 0pt, leading: 0.74em, justify: false)
      show figure: set text(size: 7.8pt)
      show figure.where(kind: "algorithm"): set figure.caption(position: top)
      show figure.caption: set text(size: 7.8pt)
      show figure.caption: set par(justify: false, leading: 0.74em)
      set table(
        stroke: (x,y) => (top: if y == 0 { 0.75pt + ink } else if y == 1 { 0.4pt + luma(84) } else { none }),
      )
      show table: it => block(below: 3pt, stroke: (bottom: 0.7pt + ink), it)
      show table: set text(size: 7.55pt)
      show table: set par(first-line-indent: 0pt, leading: 0.7em, justify: false)
      show table.header: set text(weight: 400, hyphenate: false)
      set raw(theme: none)
      show raw: set text(font: mono, size: 7.35pt)
      show raw.where(block: true): set par(first-line-indent: 0pt, justify: false, leading: 0.45em)
      body
    },
  )
}

#let section(key) = [第~#ref(key, supplement: none)~节]
#let formula(key) = [式#ref(key, supplement: none)]

#let resource(path, description) = {
  let base = sys.inputs.at("sources", default: "")
  if base == "" { description } else { link(base + "/" + path, description) }
}

#let legend(body) = block(width: 100%, above: 5pt, below: 0pt, {
  set align(left)
  set text(font: serif, size: 7.15pt, fill: luma(65))
  set par(first-line-indent: 0pt, leading: 0.72em, justify: false)
  show raw: set text(size: 6.25pt)
  [*注*#h(0.65em)#body]
})

#let tabular(body, caption: none, note: none) = figure(
  kind: table,
  caption: caption,
  block(width: 100%, breakable: false, {
    body
    if note != none { legend(note) }
  }),
)

#let procedure(inputs, outputs, ..steps) = {
  set align(left)
  set text(font: serif, size: 7.65pt)
  set par(first-line-indent: 0pt, leading: 0.74em, justify: false)
  let hairline = 0.45pt + ink
  let rule = 0.75pt + ink
  grid(
    columns: (2.2em, 1fr), column-gutter: 0.95em,
    align: (right, left), inset: (y: 2.55pt),
    grid.hline(stroke: rule),
    [输入], inputs,
    [输出], outputs,
    grid.hline(stroke: hairline),
    ..steps.pos().enumerate(start: 1).map(((n, step)) => {
      (text(size: 6.95pt, fill: accent, str(n)), pad(left: 1.8em * step.first(), step.last()))
    }).flatten(),
    grid.hline(stroke: rule),
  )
}

#let appendix(body) = {
  counter(heading).update(0)
  set heading(numbering: "A.1")
  show heading: it => context {
    let head = it.level == 1
    let prefix = if head { [附录 A] } else { numbering("A.1", ..counter(heading).get()) }
    set align(left)
    set text(weight: 700, size: if head { 11pt } else { 9.8pt })
    block(above: 10pt, below: 7pt, sticky: true)[#prefix#h(0.65em)#it.body]
  }
  body
}
