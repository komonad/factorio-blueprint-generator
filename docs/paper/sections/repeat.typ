#import "../template.typ": tabular
#import "../results.typ"

另一次独立复测中，Compact、Balance 和 Aligned 在 166 秒内均未出现缺额。人工参考的物流和效能科技包分别有 14 和 42 个出口秒少于 240 件，最低均为 232 件。这次记录与长窗试验分开统计。

#tabular(
  table(
    columns: (22%, 14%, 14%, 13%, 16%, 21%),
    inset: (x: 2pt, y: 3pt), align: (left, right, right, right, right, right),
    table.header([布局], [出口秒], [缺额出口秒], [最低件数], [净耗时中位数], [最小值至最大值]),
    ..results.array-times,
  ),
  caption: [同区组阵列的交付量与单份更新时间],
  note: [每个区组含同一布局的 32 份副本。交付量合计四个区组，缺额指一秒内到货不足 240 件。末两列均为扣除空场后的微秒/刻，每个区组贡献一个均值。],
) <tab:interface-time>

#ref(<tab:interface-time>)中的三份生成布局在各自的 127,488 个出口秒中均交付 240 件。人工参考有 24 个出口秒低于目标，净耗时在四个区组中均最低。相同尺寸的 Balance 和 Rust 版 $152 times 105$ 各有 264 台机器与 710 只机械臂，后者多用 9 座塔和 161 个传送带实体。二者在不同区组内的耗时先后次序发生过变化。四个区组只能说明这些布局在本次负载下的开销，不能分离塔数或传送带数量对更新时间的贡献。
