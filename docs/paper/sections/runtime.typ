#import "../template.typ": tabular

=== 负荷分配与出料校准的交叉试验 <sec:controlled>

我们在#link("https://github.com/komonad/factorio-blueprint-generator/tree/b766b4e13e96b155dd25e14097d09f0bd1817f4c")[同一版 Rust 生成器]上重做 Q03。每道工序的总负荷按排均分，或从下游各用料点反推。布线后保留出料臂的初始抓取量，或按实际塔覆盖上调。四组沿用相同的产能余量规则、种子 12345、128 次尝试和最小面积选择准则，均按需取货。#ref(<tab:controlled>)列出新生成的四份布局，前节历史样本另计。

#let controls = csv("../../figures/paper-controlled.csv", row-type: dictionary)
#let fmt(n) = {
  let s = str(n)
  if s.len() > 3 {s.slice(0,-3) + "," + s.slice(-3)} else {s}
}
#let table-row(i, loads, grip) = {
  let short = controls.at(i)
  let long = controls.at(i + 1)
  assert(short.warmup_s == "120" and long.warmup_s == "960" and short.exchange_sha256 == long.exchange_sha256)
  (loads, grip, short.solved, fmt(short.area), short.machines,
   fmt(short.total_withdrawn), fmt(long.total_withdrawn))
}
#tabular(
  table(
    columns: (18%, 19%, 13%, 10%, 10%, 15%, 15%),
    align: (left, left, right, right, right, right, right),
    inset: (x: 2pt, y: 3pt),
    table.header([排负荷分配], [出料校准], [可行次数], [面积（格）], [机器数], [预热 120 秒], [预热 960 秒]),
    ..table-row(0, [均分], [关]),
    ..table-row(2, [均分], [开]),
    ..table-row(4, [按下游需求], [关]),
    ..table-row(6, [按下游需求], [开]),
  ),
  caption: [Q03 的布局规模与按需交付量],
  note: [可行次数指 128 次尝试中通过静态检查的次数。末两列为预热后 120 秒内的实际取货量，三种产品合计应取 20,160 件，其中处理器 8,640 件，集成电路和轻质框架各 5,760 件。],
) <tab:controlled>

均分负荷时，两份蓝图仅有 24 只铜缆出料臂的抓取上限不同。校准将上限从 12 件提高到 16 件。两种预热下，整厂分别多交付 1,342 和 933 件。以最上排左端的铜缆组装机为例，它的两只出料臂向同一车道放料，两次试验中合计放料量均从 12,960 增至 14,400 件，速率从每秒 108 件升至单道上限 120 件。预热 120 秒时，12 台电路板组装机缺铜缆的累计时间从 29,510 降至 24,846 机器刻，14 台处理器组装机仍有 24,375 机器刻缺电路板。

从下游反推负荷后，入选布局多用 17 台机器，占地增加 902 格（12.3%）。此时校准改变了 57 只臂的抓取上限，校准前后均按时交足。可见校准的收益取决于负荷分配方式。两种分配方式对应的最小面积解在分排、设备数量和布线上都有差异，无法单独估计增加设备的贡献。

=== 生成整厂蓝图的用时 <sec:generation-time>

在同一版本的发布构建上，每题用一个求解线程独立运行三次，计时从进程启动至写完布局并退出，含输入解析与蓝图编码，排除编译和游戏验收。Q01 至 Q07 各尝试 128 次，按题排列的耗时中位数依次为 4.686、11.903、14.428、10.027、12.330、13.809 和 19.659 秒。六种科技包各每分钟 14,400 件、接口边上限 59 格、面积上限 16,384 格时，以已知种子 49 尝试一次，得到 $275 times 59$ 格的布局，中位耗时 5.100 秒。该值只计复现已选参数的耗时。八题各自三次生成的交换串均逐字一致。
