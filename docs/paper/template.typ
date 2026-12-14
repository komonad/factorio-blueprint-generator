#let song = sys.inputs.at("serif", default: "Noto Serif SC")
#let serif = ("Libertinus Serif", song)
#let mono = ("DejaVu Sans Mono", song)
#let ink = luma(24)
#let accent = rgb("#1c435c")

#let paper(title: "", english: "", abstract: [], keywords: (), body) = {
  set document(title: title, keywords: keywords)
  set text(font: serif, size: 8.65pt, fill: ink, lang: "zh", region: "CN")
  set page(
    paper: "a4", margin: (left: 18mm, right: 18mm, top: 21.5mm, bottom: 20mm),
    header-ascent: 5.2mm, footer-descent: 8mm,
    header: context {
      if counter(page).get().first() > 1 {
        let heads = query(heading.where(level: 1)).filter(h => h.location().page() <= here().page())
        let current = if heads.len() > 0 { heads.last().body } else { [] }
        set text(size: 8.6pt, fill: luma(77))
        block(width: 100%, stroke: (bottom: 0.42pt + luma(158)), inset: (bottom: 5pt))[
          #title #h(1fr)#current
        ]
      }
    },
    footer: context align(center, text(size: 10pt, fill: luma(62), counter(page).display())),
  )
  set par(justify: true, leading: 0.74em, spacing: 0.77em, first-line-indent: (amount: 2em, all: true))
  set heading(numbering: "1.1")
  show heading: set text(font: serif, weight: 700, fill: luma(12))
  show heading: set block(above: 1.35em, below: 0.65em, sticky: true)
  show heading.where(level: 1): set text(size: 13.5pt)
  show heading.where(level: 2): set text(size: 10.8pt)
  show heading.where(level: 3): set text(size: 10pt)
  set math.equation(supplement: [式], numbering: "(1)")
  show math.equation.where(block: true): set block(above: 0.82em, below: 0.82em)
  show ref: set text(fill: accent)
  show link: set text(fill: accent)
  set figure(gap: 0.6em, scope: "parent", placement: auto)
  show figure: set par(first-line-indent: 0pt, leading: 0.57em)
  show figure: set text(size: 9.1pt)
  show figure: set block(above: 1.1em, below: 1.2em)
  show figure.where(kind: table): set figure.caption(position: top)
  show figure.where(kind: "algorithm"): set figure.caption(position: top)
  show figure.where(kind: "algorithm"): set figure(placement: auto)
  show figure.where(kind: image): set figure(placement: auto)
  show figure.where(kind: image): set align(left)
  show figure.caption: set text(font: serif, size: 9.5pt)
  show figure.where(kind: image): it => {
    show figure.caption: set align(left)
    it
  }
  show figure.caption: set par(justify: true, leading: 0.65em)
  set table(
    stroke: (x,y) => (top: if y == 0 { 0.84pt + ink } else if y == 1 { 0.48pt + luma(84) } else { none }),
  )
  show table: it => block(stroke: (bottom: 0.72pt + ink), it)
  show table: set text(size: 8.75pt)
  show table: set par(first-line-indent: 0pt, leading: 0.52em, justify: false)
  show table.header: set text(weight: 400)
  set raw(theme: none)
  show raw: set text(font: mono, size: 7.5pt)
  show raw.where(block:true): set text(size: 7.25pt)
  show raw.where(block:true): set par(first-line-indent:0pt, justify: false, leading: 0.48em)
  show raw.where(block:true): set block(above: 6pt, below: 6pt)
  show math.equation.where(block: true): set text(size: 8.85pt)
  set bibliography(style: "gb-7714-2015-numeric")
  show bibliography: set text(size: 8.65pt)
  show bibliography: set par(first-line-indent:0pt, leading: 0.5em, spacing: 0.58em)
  {
    set par(first-line-indent: 0pt, justify: false)
    v(1.8mm)
    align(center, text(size: 21.6pt, weight: 700, fill: luma(8), tracking: 0.04em, title))
    v(1.6mm)
    align(center, text(size: 13pt, weight: 400, lang: "en", hyphenate: false, english))
    v(2.8mm)
    block(width:100%, inset: (x: 7mm, y: 3.4mm), stroke: (top: 0.72pt + luma(50), bottom: 0.48pt + luma(100)), {
      set par(justify:true, leading: 0.76em, spacing: 0.91em)
      set text(size: 9.45pt)
      [*摘#h(0.35em)要*#h(1em)#abstract]
      parbreak()
      [*关键词*#h(0.65em)#keywords.join("，")]
    })
  }
  v(3mm)
  columns(2, gutter: 6.3mm, body)
}

#let section(key) = [第~#ref(key, supplement: none)~节]
#let formula(key) = [式（#ref(key, supplement: none)）]

#let resource(path, description) = {
  let base = sys.inputs.at("sources", default: "")
  if base == "" { description } else { link(base + "/" + path, description) }
}

#let procedure(inputs, outputs, ..steps) = {
  set align(left)
  set text(font: serif, size: 9.5pt)
  set par(first-line-indent: 0pt, leading: 0.45em, justify: false)
  let hairline = 0.45pt + ink
  let rule = 0.75pt + ink
  grid(
    columns: (2.2em, 1fr), column-gutter: 0.95em,
    align: (right, left), inset: (y: 3.05pt),
    grid.hline(stroke: rule),
    [输入], inputs,
    [输出], outputs,
    grid.hline(stroke: hairline),
    ..steps.pos().enumerate(start: 1).map(((n, step)) => {
      (text(size: 8.7pt, fill: accent, str(n)), pad(left: 1.8em * step.first(), step.last()))
    }).flatten(),
    grid.hline(stroke: rule),
  )
}

#let appendix(body) = {
  counter(heading).update(0)
  set heading(numbering: (..nums) => {
    if nums.pos().len() == 1 { [附录 A] } else { numbering("A.1", ..nums.pos()) }
  })
  body
}
