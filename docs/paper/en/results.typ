#import "../results.typ" as data

#let discharge = data.discharge.map(v => v.replace("、", ", "))
#let design(v) = if v == "人工参考" { "Expert reference" } else { v }
#let joint = data.joint.map(design)
#let regularity = data.regularity.map(design)
#let hardware = data.hardware.map(design)
#let timing = data.timing.map(design).map(v => if v == "未测" { "Unmeasured" } else { v })
#let surfaces = (
  "新地星": "Nauvis", "祝融星": "Vulcanus", "句芒星": "Gleba",
  "雷神星": "Fulgora", "玄冥星": "Aquilo", "太空平台": "Space platform", "合计": "Total",
)
#let coverage = data.coverage.map(v => surfaces.at(v, default: v))
