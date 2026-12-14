#import "../template.typ": section, formula

= 蓝图与实验数据 <sec:replication>

== 六产品工厂的导入与运行 <sec:import>

#ref(<fig:compact>)中的 Compact 工厂每分钟交付机自、物流、军备、化工、生产和效能科技包各 14,400 件。从#link("https://gist.github.com/komonad/3984f7f1a3d9a670b922611f96785047")[公开存档]或 PDF 附件面板保存 `compact.txt`，复制从字符 `0` 开始的完整一行。在《异星工厂》快捷栏选择“导入字符串”，粘贴后确认。

按#section(<sec:protocol>)启用扩展，设置#section(<sec:scope>)所列的研究等级。在编辑器中预留至少 $216 times 78$ 格空地。确认机器和插件已安装，供电充足，左侧三条煤带、九条石矿带和四个流体入口持续供料，右侧六个出口均可自由卸货。

== 逐秒交付量 <sec:replay>

按#section(<sec:six>)将蓝图复制为四列八行，预热 665 秒。每个游戏刻读取各出口两条车道上的堆叠标识和件数。新通过的堆按件数计入当前秒，每 60 刻结算一次。Compact 连续记录 785 秒，每种产品应有 $32 times 785=25","120$ 个观测，每次 240 件。

`paper-output.csv` 按设计和产品列出样本数、极值、总量及缺额。`missing` 为累计缺少的件数，`failures` 为低于目标的出口秒数。若某出口在一秒内少交一堆四件物品，两列分别增加 4 和 1。`paper-six.csv` 给出几何量和设备清单。`paper-loads.csv` 记录 Compact 各台机器的完工次数、产出倍率及理论速率，可按#formula(<eq:utilization>)复算负载。

双产品对照实验的四份交换串和测点见 `paper-duo-designs.csv`，交付记录见 `paper-duo.csv`。固定生产设备，独立改变两排末端的接法。预热 120 秒后，单厂观测 70 秒，阵列观测 166 秒。按#section(<sec:pairing>)定义的测点追踪同一堆物品，比较相邻两堆的到达间隔。`paper-discharge.csv` 汇总各排记录，`paper-discharge-gaps.csv` 列出长间隔，`paper-discharge-example.csv` 给出#ref(<fig:discharge>)的逐刻序列。

== 计时与其他测量 <sec:reanalysis>

两次重复计时见 `paper-timing.csv` 和 `paper-reference-timing.csv`。每行对应一次重载，单位为微秒/刻。每次重载先对三个窗口取均值，再按#formula(<eq:contrast>)求同一区组内两份设计的对数差，最后取各区组差值的中位数。两次试验各有 48 对使用相同存档的对照。含人工参考的四份设计另有独立交付复测，见 `paper-reference-output.csv`。

#ref(<fig:cable>)的计量工厂见 `mixed-supply.txt`。`paper-cable.csv` 记录预热后的出口和计量支路，`paper-cable-balance.csv` 记录工艺流量和生产消耗计数。

#ref(<tab:thermal-compare>)的逐点和分组方案分别见 `cryogenic-baseline.txt` 与 `cryogenic-14400.txt`。冷态启动时，按启动塔的物品请求装入 22 件固体燃料。两个热网的记录与蓝图同名，另加 `-validation.json` 后缀。交付序列含 3,690 秒预热期，统计时只取最后 180 秒。`heating.ready_tick` 除以 60 得到首次完全解冻的秒数。`heating.fuel_used` 表示供热塔消耗的燃料，`heating.stored_delta_j` 为同期储热增量，单位为焦耳。

单步试验的逐出口记录见 `paper-coverage.csv`，`ready_tick` 从创建热网时起算，`series` 只含预热结束后的 60 秒。
