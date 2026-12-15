#let pipeline(zh: false) = {
  let names = if zh {
    (
      ("工艺规划", "配方与速率"),
      ("生产单元", "直插与端口流量"),
      ("布局搜索", "装箱与次序退火"),
      ("塔位与布线", "交替分配空间"),
      ("静态检查", "几何与车道流量"),
      ("游戏验证", "逐刻按需取货"),
    )
  } else {
    (
      ("Planning", "Recipes, rates"),
      ("Cells", "Transfers, ports"),
      ("Placement", "Pack and anneal"),
      ("Routing", "Routes, beacons"),
      ("Static checks", "Sites, lane flows"),
      ("Game test", "Withdrawals"),
    )
  }
  let retreat = if zh { "空间冲突或运力不足，重新安排单元" } else {
    "Conflict or capacity deficit. Repack cells."
  }
  let repair = if zh { "出口欠货，沿供料路径定位并改线" } else {
    "Late delivery. Trace the affected route and revise it."
  }
  let pen = "#324f65"
  let support = "#486679"
  let static = "#066b65"
  let game = "#985022"
  let label(x, y, value, color, size) = (
    "<text x='" + str(x) + "' y='" + str(y) + "' fill='" + color
    + "' font-size='" + str(size) + "' text-anchor='middle'>" + value + "</text>"
  )
  let route(path, tip, color) = (
    "<path d='" + path + "' fill='none' stroke='" + color
    + "' stroke-linejoin='round' stroke-width='1.8'/>"
    + "<path d='" + tip + "Z' fill='" + color + "'/>"
  )
  let font = if zh { "Microsoft YaHei, Noto Sans CJK SC, Source Han Sans SC, PingFang SC, SimHei, Noto Sans SC, Arial" } else { "Arial, Liberation Sans, sans-serif" }
  let svg = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1000 168' font-family='" + font + "'>"
  for (i, pair) in names.enumerate() {
    let x = 2 + 171 * i
    let (stroke, fill) = if i == 4 { (static, "#ecf6f4") } else if i == 5 {
      (game, "#fcf2ea")
    } else { (pen, "#f4f7fa") }
    svg += "<rect x='" + str(x) + "' y='53' width='141' height='62' rx='5' fill='" + fill + "' stroke='" + stroke + "' stroke-width='1.5'/>"
    svg += label(x + 70.5, 78, pair.at(0), stroke, 16)
    svg += label(x + 70.5, 101, pair.at(1), support, 14.8)
    if i != 5 {
      svg += route("M" + str(x + 142) + " 84h18", "M" + str(x + 159) + " 79l10 5-10 5", pen)
    }
  }
  svg += route("M756.5 52V30H414.5V41", "M409.5 40h10l-5 10", static)
  svg += label(585.5, 19, retreat, static, 15)
  svg += route("M927.5 116V138H585.5V127", "M580.5 128h10l-5-10", game)
  svg += label(756.5, 158, repair, game, 15)
  let alt = if zh {
    "从工艺规划到交付验证。静态检查失败时调整布局，运行中出现欠货时重查局部输送路径。"
  } else {
    "A static conflict sends the design back to placement. A missed withdrawal triggers a local routing review."
  }
  image(bytes(svg + "</svg>"), width: 100%, format: "svg", alt: alt)
}
