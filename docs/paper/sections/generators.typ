== 与公开模型和蓝图生成器的对照 <sec:generators>

生产计划的比较结果持平。以目标配方每分钟执行次数减去机器和机械臂占地格数为得分，本文求解器和原模型在七个公开算例上取得相同的最高分。

两种蓝图生成器的差别出现在布局和交付环节。本文生成器完成七项任务，全部出口按需交付。Factorio layout optimizer v2 按整厂搜索时七题均未出图。改用分块搜索后，Q01 至 Q03 均得到布局，各有一个出口欠货。逐题比较这三对设计，本文方案的面积均较小，其中两题造价较低。

#import "../results.typ": number
#import "../template.typ": formula

#let original = csv("../../figures/paper-generator-patterson.csv", row-type: dictionary)
#let tasks = csv("../../figures/paper-generator-tasks.csv", row-type: dictionary)
#let trials = csv("../../figures/paper-generator-metrics.csv", row-type: dictionary)
#assert(original.len() == 7 and tasks.len() == 7 and trials.len() == 14)
#assert(original.all(r => r.initial_score == r.rust_score and r.dp_score == r.rust_score))
#assert(trials.map(r => if r.port_misses == "" { 0 } else { int(r.port_misses) }).sum() == 1141)

=== 相同约束下的生产计划 <sec:paired-model>

Patterson 等 #cite(<patterson>) 的算例给定矩形、出入口、原料供应和配方，要求选择机器和加工速率。我们用 #link("https://www-users.york.ac.uk/peter.nightingale/savilerow/download-1.11.1-linux.html")[Savile Row 1.11.1] 和 Chuffed 运行#link("https://github.com/stacs-cp/ModRef23-Factorio/tree/aa559c05edaa4a457559b6ee8586f447bf42edac")[原模型]的七个算例 #cite(<patterson-model>)，再用本文的整数求解器独立求解其第一阶段。

在这个模型中，每台机器占 $3 times 3$ 格，至多连接 12 只机械臂。每只臂每分钟搬运 50 件。若某物料每次加工需要取入或送出 $q$ 件，单机每分钟加工 $k$ 次，便需 $ceil(q k/50)$ 只臂。设 $F$ 为机器和机边机械臂占用的格数，$X$ 为目标配方每分钟执行次数。原程序最大化 $Z=X-F$。目标配方一次可产多件，因此 $Z$ 和每分钟产量是两个不同的量。

对同一配方，各物料所需臂数随整数 $k$ 单调不减。把臂数向量相同的连续速率 $[L,U]$ 归为一组。组内 $n$ 台机器的总执行次数 $x$ 只需满足 $L n <= x <= U n$。这个条件也充分，因为先给每台分配 $L$ 次，剩余整数可逐台分配至上限 $U$。按组汇总原模型中的物料收支、台数与占地约束即可求得初始最优值。我们还逐台枚举配方和速率，合并物料缺额、占地和目标执行次数相同的状态。三种计算在七例上得到的 $Z$ 全部相同。

#figure(
  table(
    columns: (12%, 12%, 12%, 15%, 15%, 11%, 12%, 11%),
    inset: (x: 2pt, y: 3pt),
    align: (x, y) => if x == 0 { left } else { right },
    table.header([原文图号], [矩形], [初始 $Z$], [初始件/分], [最终件/分], [机器], [机械臂], [带格]),
    ..original.map(r => (
      r.figure, [#(r.width) × #(r.height)], r.initial_score,
      r.initial_items_min, r.final_items_min, r.final_machines, r.actual_arms, r.belts,
    )).flatten(),
  ),
  caption: [Patterson 等的七个算例。初始得分由原程序、整数规划和枚举共同核对。最终产量及实体数取自原程序返回的第一份可布线计划。],
) <tab:generator-model>

#ref(<tab:generator-model>)中五例在装箱和布线后降低了计划产量。原文图 11a 与 11b 仅改变第二种原料的入口列。前者的布局通过一只臂取入第一种原料，每个中间品需要两件，因而每分钟至多供给 25 个中间品。后者的返回布局有两只取料臂，瓶颈转移到每分钟可加工 30 次的成品配方。两图都用了九格传送带。后两阶段均由原程序执行，所得速率是计划值，未在游戏内计量。

=== 七项多产品任务 <sec:fixed-tasks>

我们将同一组配方、外部原料和交付目标分别交给本文的生产排生成器（A）和 SeezoCode 的 #link("https://github.com/SeezoCode/factorio_optimizer_v2/tree/1d356c67109b1cd0dd6e307c11be28fb7f8c2b63")[Factorio layout optimizer v2] #cite(<seezo>)（B）。七项任务在首轮生成前确定。两方在新地星使用组装机 3，西侧进料，东侧出货。物料、变电站和四层堆叠的涡轮传送带采用普通品质，机器、塔、三级插件和机械臂采用传说品质。对 B 导出的普通机械臂，原位提升品质。两方配方数据分别取自 2.1.25 和 2.1.24，按配方核对执行速率、外供量和成品流量，绝对和相对容差均为 $10^(-7)$。

A 每题生成 128 个候选，保留通过几何和连接检查的最小面积解。B 先对整厂求解，启用两个搜索线程，内部时间预算 240 秒，Java 堆上限 2 GiB。两方随机种子均为 12345。首轮有五个 B 进程触及外部 300 秒时限。我们撤去外部时限，按相同参数重跑这五题。七个自然结束的进程耗时 247 至 611 秒，均未返回整厂布局。下文另考察 B 将工厂分块后逐块布置的结果。

#let outputs = (
  q01: [机自、物流、化工科技包各 96],
  q02: [机自科技包 144，生产科技包 112],
  q03: [集成电路 48，轻质框架 48，处理器 72],
  q04: [化工科技包 96，电动机 108，机器人构架 64],
  q05: [物流科技包 144，效能科技包 112],
  q06: [节能、产能、速度插件各 24],
  q07: [集成电路 64，电炉 72，内燃机 72],
)

#let tested = csv("../../figures/paper-generator-demand.csv", row-type: dictionary)
#let samples = csv("../../figures/paper-generator-periods.csv", row-type: dictionary)
#let main = samples.filter(r => r.variant == "A")
#assert(main.len() == 2280 and main.all(r => float(r.due_gap) == 0))
#assert(main.map(r => int(r.withdrawn)).sum() == 181920)
#assert(tested.map(r => int(r.feasible)).sum() == 455)
#assert(tested.all(r => r.passed == "true" and r.audit_passed == "true" and int(r.late_ticks) == 0))

#figure(
  table(
    columns: (6%, 34%, 9%, 11%, 9%, 10%, 12%, 9%),
    inset: (x: 2pt, y: 3pt),
    align: (x, y) => if x < 2 { left } else { right },
    table.header([任务], [目标产量（件/秒）], [可行数], [尺寸], [面积], [占地率], [造价 / 千], [B 秒]),
    ..tested.map(r => (
      upper(r.case), outputs.at(r.case), r.feasible, [#(r.width) × #(r.height)],
      number(r.area), [#(calc.round(float(r.occupancy) * 100, digits: 1))%],
      str(calc.round(float(r.cost_index) / 1000, digits: 1)), r.B_whole_s,
    )).flatten(),
  ),
  caption: [A 的布局和造价。可行数为 128 次尝试中通过静态检查的次数。占地率为实体覆盖的格数占主体矩形面积的比例。末列为 B 整厂搜索自然结束所用的秒数。],
) <tab:generator-sealed>

=== 从出口缺额追踪到供料支路 <sec:supply-trace>

首轮实验让出口持续排空。A 在七题中生成六份布局。预热 120 秒后观测 120 秒，16 个出口中有 12 个出现过单秒缺额，合计 1,920 次观测中有 1,141 次。Q03 要求每秒交付 72 个处理器。14 台组装机的 14 只出料臂每次各抓一件，物品在带上只铺一层，两条车道各能运送 30 件/秒。将预热延长至 360 秒后仍为每秒 60 件。仅将这 14 只臂的抓取量分别改为二件或四件，两次实测的平均速率均升至每秒 64.63 件。沿进料方向检查，发现上游铜线支路供不应求。

同一配方的总产能足够时，分流器的一个出口仍可能供不满某一排机器。为此，生成器从消费端按生产排和车道反推各支路的流量，按支路需求分配带宽。相邻用料点可串接在同一条供料带上，条件是剩余带宽可覆盖下游需求。布置塔以后，再按各台机器实际受到的加速效果计算其出料量，选择机械臂数量和抓取量。#ref(<tab:generator-sealed>)中入选方案的生产排容量为需求的 1.10 至 1.15 倍。

=== 按需取货的实测结果 <sec:demand-replay>

对修订后的七份布局，在 2.1.25 中预热 120 秒，随后按#formula(<eq:consumer>)连续取货 120 秒。19 个出口的 2,280 个一秒周期共交付 181,920 件。逐刻检查 136,800 个出口时刻，欠货量均为零。首轮记录的是到货，第二轮记录的是取货。带上积存的物料可以跨秒交付。例如 Q07 的电炉出口在倒数第二秒到货 68 件，仍按时取出 72 件。收货箱期初和期末均有 48 件，差额来自末格和装卸机中的在途物料。

在相同的取货条件下，我们还比较了两种供料方式。采用相邻用料点串接并为末端接入预留带格后，七题的分流器总数从 250 降至 215，整厂造价之和升高 1.16%。两组均满足全部出口需求。减少分流器还会改变所选的机器排布，Q05 的造价升幅约为 9%。

=== 分块布局的逐项比较 <sec:block-pair>

对 Q01，B 的分块搜索使用两个线程，内部预算 1,000 秒，每块至多安排 15 台机器。按相同规则扣除接口和装饰地板，B 的主体为 $82 times 100$ 格，实体占地率 34.49%，造价指数 286,859。A 的主体为 $63 times 43$ 格，占地率 70.21%，造价指数 212,654。A 节省 66.96% 的面积和 25.87% 的造价。两者分别使用 53 和 60 台机器、43 和 75 座塔、140 和 267 只机械臂。

三个出口每秒各需 96 件。A 在 120 秒内交付三种科技包各 11,520 件。B 交付机自和物流科技包各 11,520 件，化工科技包 11,424 件，期末尚欠 96 件。布局、覆盖率和造价可直接从实体表复算。由于两份布局完成的工作量有别，更新耗时的配对实验采用#ref(<tab:geometry>)中交付量相同的六产品工厂。

Q02 中，A 与 B 的面积分别为 8,468 和 13,673 格，造价指数为 357,473 和 370,769。B 交付生产科技包 11,420 件，需求为 13,440 件。Q03 中，A 与 B 的面积分别为 8,174 和 13,189 格，造价次序反转，A 为 327,513，B 为 317,369。B 交付处理器 7,902 件，需求为 8,640 件。两题的其余出口均达到配额。
