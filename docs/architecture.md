# 从物料流到可导入蓝图

[入门](../README.md) · [配置](configuration.md) · [验收和计时](measurement.md)

FBG 分阶段求解。配方守恒、建筑不重叠和带容量是可检查的条件。候选组合、几何位置和走线需要搜索。实际输送相位和切换时的断料最终由 Factorio 仿真检查。

| 阶段 | 输入与输出 | 核心代码 |
| --- | --- | --- |
| 物料平衡 | 每分钟目标 → 配方次数、外部流量和资源下界 | [planning](../fbg/planning/model.py)、[optimizer](../fbg/planning/optimizer.py) |
| 生产单元 | 配方图 → 工厂、插入器、端口及带有流量的连接 | [synthesis](../fbg/synthesis/graph.py) |
| 候选搜索 | 单元和约束 → 多个分排、方向、间距及物流组合 | [explore](../fbg/solver/explore.py) |
| 物理布局 | 机器占地 → 可选塔位、电网及施工空间 | [placement](../fbg/placement/floorplan.py)、[allocation](../fbg/solver/allocation.py) |
| 布线 | 固定端口 → 可落地的定向带、地下通道及液体树 | [routing](../fbg/routing/router.py)、[Rust 求解器](../fbg/native/router.rs) |
| 仿真和修复 | 蓝图串 → 逐秒出口、机器状态、缺料路径与可重试的修改 | [validation](../fbg/validation/simulation.py)、[diagnose](../fbg/solver/diagnose.py) |
| 交付 | 实测候选 → 复核后的指标、蓝图书和交互页面 | [audit](../fbg/reports/audit.py)、[render](../fbg/reports/render.py) |

## 物料和容量

固定配方模式用有理数逐层展开需求，分开处理联合炼油和裂解。配方可选时，混合整数规划为候选路线分配机器和流量。单台产量随配方时间、建筑、插件、产能科技和塔数变化。规划给出的设备数量和面积下界忽略部分几何冲突，不能直接作为可建造方案。

## 如何表达经验

局部结构通过生产单元的输入输出和占地来表达。可以比较同一中间品的多种供货方式。

- [直插单元](../fbg/synthesis/clusters.py) 把供料机器和下游机器组成局部模块。产量上限还受接收端吞吐限制。
- [切配方](../fbg/synthesis/switching.py) 根据库存和过滤电路复用机器。下游连续生产依赖缓存，验收时记录缺料 tick。
- [交错带](../fbg/routing/weave.py)、[侧接](../fbg/routing/taps.py) 和[余量供料](../fbg/routing/residual.py) 提供不同的端口和分支选择。
- [机械臂数据](../fbg/resources/inserters.csv) 来自游戏内分场景测量。取料、放带、直插和混合物料的速率分别估计。

新增结构时，让适用条件只依赖配方特征、端口、流量及占用。为局部结构给出容量测试和冲突测试，再把变体交给搜索器。具体产量和绝对坐标属于输入或求解结果。

## 空间为什么仍有损失

分排能快速得到矩形候选，也会把局部最宽处的间距传播到整排。跨排共享塔需要同时满足两个条件，格子里能放下塔，覆盖范围内的机器也都获得足够加速。入口处的高流量分支还会与电杆、可转弯的收料口和机器人平台竞争位置。

[退火布局](../fbg/native/anneal.rs) 使用有向距离和流体树估价探索位置。[塔位求解](../fbg/placement/beacons.py) 用整数变量选择互不重叠的塔，按每组机器实际产能判断余量。路由器提高争用格的代价，尝试替代路径。布线后再次求塔位，必要时释放局部线路重新布线。[窥孔优化](../fbg/routing/peephole.py) 和[空跨检查](../fbg/routing/surface.py) 处理可省的短绕行和没有障碍物的地下带。

看空隙时同时检查 `largest_void`、`open_area`、`inlet_open_area` 和 `belt_entities`。最大空矩形只反映一块空地。整块空地并集还统计其他能容纳 4×4 建筑的位置。两者都不保证把同样数量的格子从边界裁掉后仍可布线。

## 排查候选

1. 在 `plan.json` 检查原料、机器与面积下界。配方错误先修物料问题。
2. 在 `trials.json` 按 `status`、`reason` 和 `conflict_sites` 找出卡住的阶段。不同阶段对应不同处理，避免盲目加大搜索预算。
3. 对有实测记录的候选，结合 `tests` 里的供料路径、缺料时间和出口计数区分产能不足、支路竞争和出料相位。
4. 通过 `frontier.json` 查看各偏好筛选后留下的候选。用 `replay.json` 和实际蓝图串分开检查生成差异与实测差异。

相同随机种子有助于定位问题。不同版本的整数求解器、时间预算和本机负载可能改变候选。应以导出的蓝图摘要标识被测对象。
