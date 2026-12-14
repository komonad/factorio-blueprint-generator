#import "../vendor/preview/charged-ieee/0.1.4/lib.typ": ieee

#let serif = sys.inputs.at("latin", default: "Palatino Linotype")
#let math-font = "Libertinus Math"
#let mono = "DejaVu Sans Mono"
#let ink = luma(24)
#let accent = rgb("#194d62")

#let article(title: "", display-title: none, keywords: (), abstract: [], body) = {
  set document(title: title, keywords: keywords, date: none)
  set text(lang: "en", region: "US", fill: ink)
  set page(numbering: "1", number-align: center, footer-descent: 9mm)
  let summary = block(width: 100%, {
    set align(left)
    set text(font: serif, size: 9.4pt, weight: 400, spacing: 100%)
    set par(leading: 0.645em, justify: true, first-line-indent: 0pt)
    block(text(size: 11.7pt, weight: 700)[Abstract])
    v(8pt)
    abstract
    v(8pt)
    [#text(style: "italic")[Keywords]#h(0.8em)#keywords.join[, ]]
  })
  ieee(
    title: {
      set block(spacing: 0pt)
      set par(spacing: 0pt)
      set align(center)
      set text(font: serif, weight: 700, size: 18.2pt)
      set par(leading: 0.45em)
      block(if display-title == none { title } else { display-title })
      v(18pt)
      image("../../figures/paper-narrow-59.svg", width: 100%, alt: "Six-product factory with a 59-tile interface")
      v(8pt)
      block(text(size: 8pt, weight: 400, fill: luma(48))[Inputs enter from the left. Six outlets on the right each deliver 14,400 packs per minute. The factory spans 275 × 59 tiles.])
    },
    paper-size: "a4",
    serif: serif,
    mono: mono,
    figure-supplement: [Fig.],
    {
      set text(size: 9.5pt, spacing: 100%, hyphenate: true)
      set par(leading: 0.645em, spacing: 0.72em, first-line-indent: 1.15em)
      set heading(numbering: "1.1")
      show heading: it => context {
        let level = it.level
        let prefix = if it.numbering != none {
          numbering(it.numbering, ..counter(heading).get()) + h(0.65em)
        }
        set align(left)
        set text(hyphenate: false, weight: 700, size: (12.2pt, 10.6pt, 10.05pt).at(calc.min(level, 3)-1))
        block(above: if level == 1 { 14pt } else { 11pt }, below: 10pt, sticky: true)[#prefix#it.body]
      }
      show math.equation: set text(font: (math-font, serif))
      show link: set text(fill: accent)
      show ref: set text(fill: ink)
      show cite: set text(fill: accent)
      set figure(gap: 0.62em, scope: "parent", placement: auto)
      show figure: set par(first-line-indent: 0pt, leading: 0.58em, justify: false)
      show figure: set text(size: 8pt)
      show figure.where(kind: "algorithm"): set figure.caption(position: top)
      show figure.caption: set text(size: 8pt)
      show figure.caption: set par(justify: false, leading: 0.57em)
      set table(
        stroke: (x,y) => (top: if y == 0 { 0.75pt + ink } else if y == 1 { 0.4pt + luma(84) } else { none }),
      )
      show table: it => block(below: 3pt, stroke: (bottom: 0.7pt + ink), it)
      show table: set text(size: 8pt)
      show table: set par(first-line-indent: 0pt, leading: 0.58em, justify: false)
      show table.header: set text(weight: 400, hyphenate: false)
      set raw(theme: none)
      show raw: set text(font: mono, size: 7.9pt)
      show raw.where(block: true): set par(first-line-indent: 0pt, justify: false, leading: 0.45em)
      summary
      body
    },
  )
}

#let section(key) = [Section~#ref(key, supplement: none)]
#let formula(key) = [Eq.~#ref(key, supplement: none)]
#let resource(path, description) = description

#let legend(body) = block(width: 100%, above: 5pt, below: 0pt, {
  set align(left)
  set text(font: serif, size: 7.35pt, fill: luma(65))
  set par(first-line-indent: 0pt, leading: 0.55em, justify: false)
  show raw: set text(size: 6.9pt)
  [*Note.*#h(0.35em)#body]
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
  set text(font: serif, size: 8.25pt)
  set par(first-line-indent: 0pt, leading: 0.4em, justify: false)
  grid(
    columns: (3.6em, 1fr), column-gutter: 0.9em, align: (right, left), inset: (y: 2.1pt),
    grid.hline(stroke: 0.75pt + ink),
    [Input], inputs, [Output], outputs,
    grid.hline(stroke: 0.4pt + ink),
    ..steps.pos().enumerate(start: 1).map(((n, step)) => {
      (text(size: 7.6pt, fill: accent, str(n)), pad(left: 1.6em * step.first(), step.last()))
    }).flatten(),
    grid.hline(stroke: 0.75pt + ink),
  )
}

#let appendix(body) = {
  counter(heading).update(0)
  set heading(numbering: "A.1")
  show heading: it => context {
    let head = it.level == 1
    let prefix = if head { [Appendix A.] } else { numbering("A.1", ..counter(heading).get()) }
    set align(left)
    set text(weight: 400, size: if head { 11pt } else { 10pt })
    set text(style: if head { "normal" } else { "italic" })
    block(above: 10pt, below: 7pt, sticky: true)[#prefix#h(0.65em)#it.body]
  }
  body
}
