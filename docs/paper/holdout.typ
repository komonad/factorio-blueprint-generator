#import "results.typ": number
#let records = csv("../figures/paper-holdout.csv", row-type: dictionary)

#let rows(zh: false) = {
  let names = (
    ("h01", "内燃机车 360、货运车厢 720、液罐车厢 360", "Locomotives 360, cargo wagons 720, fluid wagons 360"),
    ("h02", "太阳能板 1,440、蓄电池 2,880、变电站 480", "Solar panels 1,440, accumulators 2,880, substations 480"),
    ("h03", "建造机器人和物流机器人各 900、机器人指令平台 120", "Construction and logistic robots 900 each, roboports 120"),
    ("h04", "超速传送带 1,800、超速地下传送带 480", "Turbo belts 1,800, turbo underground belts 480"),
  )
  let passes(batch) = {
    let ok = batch.filter(r => int(r.late_ticks) == 0)
    str(ok.len()) + "/" + str(batch.len())
  }
  let cells = ()
  for (id, cn, en) in names {
    let batch = records.filter(r => r.case == id)
    let short = batch.filter(r => r.warmup_s == "120")
    let long = batch.filter(r => r.warmup_s == "960")
    let info = batch.first()
    assert(batch.all(r => r.exchange_sha256 == info.exchange_sha256 and r.seconds == "120"))
    assert(short.map(r => r.port).sorted() == long.map(r => r.port).sorted())
    assert(short.len() == json(bytes(info.config)).per_min.len())
    cells += (upper(id), if zh { cn } else { en }, info.solved, number(info.area), passes(short), passes(long))
  }
  cells
}
