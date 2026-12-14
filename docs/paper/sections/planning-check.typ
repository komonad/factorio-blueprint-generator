#import "../template.typ": tabular

== 七个公开算例的生产计划最优值 <sec:paired-model>

#let original = csv("../../figures/paper-generator-patterson.csv", row-type: dictionary)
#assert(original.len() == 7)
#assert(original.all(r => r.initial_score == r.rust_score and r.dp_score == r.rust_score))

本节只比较生产计划的目标函数值。这里的七个算例与#ref(<tab:generator-sealed>)中的整厂任务相互独立。 Patterson 等 #cite(<patterson>) 的算例给定矩形、出入口、原料供应和配方，要求选择机器和加工速率。我们用 #link("https://www-users.york.ac.uk/peter.nightingale/savilerow/download-1.11.1-linux.html")[Savile Row 1.11.1] 和 Chuffed 运行#link("https://github.com/stacs-cp/ModRef23-Factorio/tree/aa559c05edaa4a457559b6ee8586f447bf42edac")[原模型]的七个算例 #cite(<patterson-model>)，再用本文的整数求解器独立求解其第一阶段。

在这个模型中，每台机器占 $3 times 3$ 格，至多连接 12 只机械臂。每只臂每分钟搬运 50 件。若某物料每次加工需要取入或送出 $q$ 件，单机每分钟加工 $k$ 次，便需 $ceil(q k/50)$ 只臂。设 $F$ 为机器和机边机械臂占用的格数，$X$ 为目标配方每分钟执行次数。原程序最大化 $Z=X-F$。目标配方一次可产多件，因此 $Z$ 和每分钟产量是两个不同的量。

对同一配方，各物料所需臂数随整数 $k$ 单调不减。把臂数向量相同的连续速率 $[L,U]$ 归为一组。组内 $n$ 台机器的总执行次数 $x$ 只需满足 $L n <= x <= U n$。这个条件也充分，因为先给每台分配 $L$ 次，剩余整数可逐台分配至上限 $U$。按组汇总原模型中的物料收支、台数与占地约束即可求得初始最优值。我们还逐台枚举配方和速率，合并物料缺额、占地和目标执行次数相同的状态。三种计算在七例上得到的 $Z$ 全部相同。

#tabular(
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
  caption: [Patterson 算例的规划得分与产量],
  note: [原程序、整数规划和枚举共同核对初始得分。最终产量和实体数取自原程序返回的首个可布线方案。],
) <tab:generator-model>

#ref(<tab:generator-model>)中五例在装箱和布线后降低了计划产量。原文图 11a 与 11b 仅改变第二种原料的入口列。前者的布局通过一只臂取入第一种原料，每个中间品需要两件，因而每分钟至多供给 25 个中间品。后者的返回布局有两只取料臂，瓶颈转移到每分钟可加工 30 次的成品配方。两图都用了九格传送带。后两阶段均由原程序执行，所得速率是计划值，未在游戏内计量。
