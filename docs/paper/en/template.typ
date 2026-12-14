#let serif = "Libertinus Serif"
#let math-font = "Libertinus Math"
#let mono = "DejaVu Sans Mono"
#let ink = rgb("#182c39")
#let accent = rgb("#165961")

#let running-head = context {
  if counter(page).get().first() > 1 {
    let sections = query(heading.where(level: 1))
    let active = sections.filter(h => {
      let p = h.location().position()
      p.page < here().page() or (p.page == here().page() and p.y < 90pt)
    })
    set text(font: serif, size: 9pt, fill: ink)
    let right-text = if active.len() > 0 { active.last().body } else { [] }
    block(width: 100%, stroke: (bottom: 0.45pt + luma(146)), inset: (bottom: 4pt))[
      #emph[Placement and Routing in Factorio]#h(1fr)#right-text
    ]
  }
}

#let article(title: "", keywords: (), abstract: [], body) = {
  set document(title: title, keywords: keywords, date: none)
  set page(
    paper: "a4", margin: (x: 18mm, top: 22mm, bottom: 21mm), columns: 2,
    header: running-head, header-ascent: 10.5pt,
    numbering: "1", number-align: center, footer-descent: 9mm,
  )
  set columns(gutter: 6mm)
  set text(font: serif, size: 10pt, lang: "en", region: "US", fill: luma(26))
  set par(justify: true, leading: 0.55em, spacing: 0.65em,
    first-line-indent: (amount: 1.5em, all: false))
  set heading(numbering: "1.1")
  show heading: set text(font: serif, fill: ink, weight: "bold", hyphenate: false)
  show heading: set block(above: 1.2em, below: 0.55em, sticky: true)
  show heading.where(level: 1): set text(size: 12.8pt)
  show heading.where(level: 2): set text(size: 11pt)
  show heading.where(level: 3): set text(size: 10pt, style: "italic")
  set math.equation(numbering: "(1)", supplement: [Equation])
  show math.equation: set text(font: (math-font, serif))
  show math.equation.where(block: true): set block(above: 0.8em, below: 0.8em)
  show link: set text(fill: accent)
  show ref: set text(fill: accent)
  show cite: set text(fill: accent)
  set figure(gap: 0.65em, scope: "parent", placement: auto)
  show figure: set text(size: 9.7pt)
  show figure: set par(first-line-indent: 0pt, leading: 0.48em)
  show figure: set block(above: 1em, below: 1em)
  show figure.where(kind: image): set figure(placement: auto)
  show figure.where(kind: table): set figure.caption(position: top)
  show figure.where(kind: "algorithm"): set figure.caption(position: top)
  show figure.where(kind: "algorithm"): set figure(placement: auto)
  show figure.caption: set text(size: 9.7pt)
  set figure.caption(separator: [. ])
  set table(stroke: (x, y) => if y == 0 { (bottom: 0.4pt + ink) } else { none })
  show table: it => box(stroke: (top: 0.75pt + ink, bottom: 0.75pt + ink), it)
  show table: set text(size: 9.3pt)
  show table: set par(first-line-indent: 0em, leading: 0.42em, justify: false)
  show table.header: set text(font: serif, weight: "regular", hyphenate: false)
  set raw(theme: none)
  show raw: set text(font: mono, size: 8pt)
  show raw.where(block: true): set text(size: 8pt)
  show raw.where(block: true): set block(
    width: 100%, inset: 7pt, fill: luma(250), stroke: 0.4pt + luma(184),
  )
  show raw.where(block: true): set par(first-line-indent: 0pt, leading: 0.45em, justify: false)
  set bibliography(style: "ieee")
  show bibliography: set text(size: 8.8pt)
  show bibliography: set par(first-line-indent: 0pt, leading: 0.48em, spacing: 0.55em, justify: false)
  place(top + center, scope: "parent", float: true, clearance: 1.5em, {
    align(center, block(width: 77%, {
      set par(justify: false, leading: 0.58em)
      set text(font: serif, size: 21pt, weight: "bold", hyphenate: false, fill: ink)
      title.split(" ").map(word => box(word)).join(h(0.23em))
    }))
    v(0.9em)
    block(inset: (x: 7mm))[
      #set text(size: 10pt)
      #set align(left)
      #set par(first-line-indent: 0pt, leading: 0.52em)
      *Abstract*#h(0.65em)#abstract

      *Keywords*#h(0.65em)#keywords.join(", ")
    ]
  })
  body
}

#let section(key) = [Section~#ref(key, supplement: none)]
#let formula(key) = [Eq.~(#ref(key, supplement: none))]
#let resource(path, description) = description

#let procedure(inputs, outputs, ..steps) = {
  set align(left)
  set text(font: serif, size: 9.6pt)
  set par(first-line-indent: 0pt, leading: 0.4em, justify: false)
  grid(
    columns: (3.6em, 1fr), column-gutter: 0.9em, align: (right, left), inset: (y: 2.1pt),
    grid.hline(stroke: 0.75pt + ink),
    [Input], inputs, [Output], outputs,
    grid.hline(stroke: 0.4pt + ink),
    ..steps.pos().enumerate(start: 1).map(((n, step)) => {
      (text(size: 8.6pt, fill: accent, str(n)), pad(left: 1.6em * step.first(), step.last()))
    }).flatten(),
    grid.hline(stroke: 0.75pt + ink),
  )
}

#let appendix(body) = {
  counter(heading).update(0)
  set heading(numbering: (..nums) => {
    if nums.pos().len() == 1 { [Appendix A.] } else { numbering("A.1", ..nums.pos()) }
  })
  body
}
