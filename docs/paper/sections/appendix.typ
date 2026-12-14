#import "../template.typ": section, formula

= 蓝图与实验数据 <sec:replication>

== 六产品工厂的导入与运行 <sec:import>

#ref(<fig:compact>)中的 Compact 工厂每分钟交付机自、物流、军备、化工、生产和效能科技包各 14,400 件。交换串见#link("https://gist.github.com/komonad/3984f7f1a3d9a670b922611f96785047")[公开存档]和 PDF 附件 `compact.txt`。游戏快捷栏的“导入字符串”功能接收从字符 `0` 开始的完整一行。

运行环境采用#section(<sec:protocol>)的扩展和#section(<sec:scope>)的研究等级。布局含接口共 $216 times 78$ 格，持续外接电源。左侧三条煤带、九条石矿带和四个流体口连续供料，右侧六口自由卸货。

#ref(<tab:narrow>)的三份蓝图依次为 `science-narrow.txt`、`science-61.txt` 和 `science-compact.txt`。含接口尺寸依次为 $237 times 70$、$284 times 61$、$277 times 59$ 格。`paper-narrow-plan.csv` 列出单次用料、产出与运行频率，`paper-narrow.csv` 给出实体清单和面积。`paper-narrow-series.csv` 的秒序号从 1 开始，前 960 秒为预热。`open` 为排空时的到货量，`inbound`、`taken`、`stock` 分别为按需运行时的到货量、取货量和期末收货库存。两种条件分别运行。

== 七项整厂任务 <sec:tasks-data>

附件以 `paper-generator-` 为共同前缀。`tasks.csv` 的每分钟需求除以 60 得#ref(<tab:generator-sealed>)中的速率。`inputs.csv`、`trials.csv` 记录首轮配置和结果。`demand.csv`、`blocks.csv` 记录复测条件与两方流量，后者的交付量无后缀时对应 SeezoCode 预热 120 秒，带 `_960` 时对应两方预热 960 秒。

`periods.csv` 逐口记录每秒实取量 `withdrawn`，120 秒合计见#ref(<tab:block-results>)。`due_gap` 为截至当秒的整数配额减去累计实取量。各口末秒缺额之和即期末欠货量。

== 逐秒交付量 <sec:replay>

按#section(<sec:six>)的条件，阵列为四列八行，预热 665 秒。按刻读取两道堆叠标识和件数，每 60 刻汇总新到货物。Compact 连续记录 785 秒，每种产品应有 $32 times 785=25","120$ 个观测，每次 240 件。

`paper-output.csv` 按设计和产品列出样本数、极值、总量及缺额。`missing` 为累计缺少的件数，`failures` 为低于目标的出口秒数。若某出口在一秒内少交一堆四件物品，两列分别增加 4 和 1。`paper-six.csv` 给出几何量和设备清单。`paper-loads.csv` 记录 Compact 各台机器的完工次数、产出倍率及理论速率，可按#formula(<eq:utilization>)复算负载。

双产品实验的交换串、测点和交付量见 `paper-duo-designs.csv` 与 `paper-duo.csv`。预热 120 秒后，单厂观测 70 秒，阵列观测 166 秒。`paper-discharge.csv` 汇总各排记录，`paper-discharge-gaps.csv` 列出长间隔，`paper-discharge-example.csv` 给出#ref(<fig:discharge>)的逐刻序列。

== 计时与其他测量 <sec:reanalysis>

历史实验的两次重复计时见 `paper-timing.csv` 和 `paper-reference-timing.csv`。每行对应一次重载，单位为微秒/刻。每次重载先对三个窗口取均值，再按#formula(<eq:contrast>)求同一区组内两份设计的对数差，最后取各区组差值的中位数。两次试验各有 48 对使用相同存档的对照。含人工参考的四份设计另有独立交付复测，见 `paper-reference-output.csv`。

#ref(<tab:interface-time>)的区组记录见 `interface-timing.csv`。第一组、第二组在文件中分别记为 `A`、`B`。每行 `mean_tick_us` 与 `empty_tick_us` 之差除以副本数即为 `net_per_copy_us`，按组和布局分别取中位数。

#ref(<fig:cable>)的计量工厂见 `mixed-supply.txt`。`paper-cable.csv` 记录预热后的出口和计量支路，`paper-cable-balance.csv` 记录工艺流量和生产消耗计数。

#ref(<tab:thermal-compare>)的两份单出口蓝图为 `cryogenic-baseline.txt`（逐点接入）与 `cryogenic-14400.txt`（分组接入）。#ref(<fig:heating>)的双出口蓝图为 `cryogenic-28800.txt`。生成时以外部投入为优化目标，允许回收多余的固体燃料，用氨制取固体燃料的工序不装产能插件。`paper-heating-plan.csv` 按工序列出稳态物料流量，供热耗料单列于 `paper-heating.csv`。

三份蓝图各有一份同名的 `-validation.json` 记录。`heating.ready_tick` 除以 60 为首次完全解冻的秒数。`heating.fuel_used` 是供热塔消耗的燃料当量，`heating.stored_delta_j` 是同期储热增量，单位为焦耳。两份单出口记录统计逐秒到货，双出口记录还按出口列出累计取货量和延迟刻数。同一产品的生产计数按全厂读取一次。

单步试验的逐出口记录见 `paper-coverage.csv`，`ready_tick` 从创建热网时起算，`series` 只含预热结束后的 60 秒。
