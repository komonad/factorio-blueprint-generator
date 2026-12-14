// The two-column A4 text block is 512.28 pt wide. Preserve symbol geometry
// while sizing SVG labels for their final printed dimensions.
#let drawing(markup, alt: "", zh: false) = {
  let page-width = 512.28
  let width = float(markup.match(regex("viewBox=\"0 0 ([0-9.]+) ")).captures.first())
  let size-pattern = regex("font-size=\"([0-9.]+)\"")
  let sizes = markup.matches(size-pattern).map(m => float(m.captures.first()))
  let cap = if zh { 8.05 } else { 8.8 }
  let factor = calc.min(1, cap * width / (page-width * calc.max(..sizes)))
  let final = markup.replace(size-pattern, m => {
    let size = float(m.captures.first()) * factor
    "font-size=\"" + str(calc.round(size, digits: 3)) + "\""
  })
  image(bytes(final), format: "svg", width: 100%, alt: alt)
}
