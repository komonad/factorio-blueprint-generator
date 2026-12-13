# 配置速查

[入门](getting-started.md) · [示例目录](../examples/README.md) · [跨地表配置](network.md)

把生产问题写成 JSON，先用 `fbg plan 目标.json` 检查物料，再用 `fbg generate 目标.json -o output/run01` 搜索。日常只需要调整产量、硬约束和排序。没有给出的字段采用 [Job](../fbg/config.py) 的默认值。

## 1. 选产物

六种科技包使用相同目标时，写 `{"spm": 14400}`。这里的数值指**每一种**科技包每分钟的数量。多品种或不等产量用下方的形式。

```json
{
  "per_min": {
    "automation-science-pack": 7200,
    "logistic-science-pack": 7200
  }
}
```

物品使用游戏内部名称。`fbg recipes --produces iron-plate` 查来源，`--uses iron-plate` 查去向。`fbg plan --target iron-plate=1200` 还可重复加 `--target` 指定其他目标，等效于写一组 `per_min`。数量可用数字或 `"100/3"` 这样的分数。命令行指定目标时整组替换文件中的目标。

| 字段 | 含义 | 默认 |
| --- | --- | --- |
| `game` | `space-age` 或 `base`。纯本体可查配方、计算用量 | `space-age` |
| `surface` | `nauvis`、`vulcanus`、`gleba`、`fulgora`、`aquilo`、`space-platform`。用 [`auto`](production.md#不知道该选哪个地点时) 比较各地的单厂方案。纯本体只有 `nauvis` | `nauvis` |
| `raw` | 允许外供的物品及流体，整个列表替换。设定星球不会自动推断当地原料 | 石头、煤、熔融铁、熔融铜、水、原油。纯本体用铁矿和铜矿替换熔融金属 |
| `expected` | 允许对概率配方按期望值做物料规划 | `false` |
| `byproducts` | 允许额外产物，余量列入 `surplus_s`。能布局时为它们[分配出口](production.md#成品通过管道出厂)并一并验收 | `false` |
| `levels` | 增产科技等级，按配方表中的科技键覆盖 | 太空时代蓝板 1、轻质框架 1、塑料 0、钢材 6，其余 0 |
| `planner` | `fixed` 使用配方优先次序，`auto` 联合选配方、机器、插件，`milp` 对固定的设备配置求整数台数 | `fixed` |
| `recipes` | 物品名到配方名的映射 | 优先使用可用的铸造配方 |
| `buildings` | 配方名到机器名的映射 | 由配方类别决定，部分化工配方使用低温工厂 |
| `productivity_modules` | 配方名到产能插件数的映射，余槽用速度插件 | 在允许的工序装满产能插件，`auto` 枚举可用数量 |
| `oil` | 炼油方案优先节约 `crude` 或 `water` | `crude` |
| `input_limits_s` | 各外供原料在稳态计划中的每秒上限，接受非负数或分数字符串，例如 [`"240/11"`](production.md#两条路线怎样合做一条满带) | 无上限 |
| `input_prices`、`build_prices` | 覆盖运行原料权重和建筑单价 | [原料权重](../fbg/planning/optimizer.py)、[建筑单价](../fbg/reports/metrics.py) |

`surface` 决定在哪里生产，`planner` 决定怎样挑选配方和设备。两者可以独立取 `auto`，例如 `fbg plan examples/steel.json --surface auto --planner auto`。需要给不同地点分配不同的原料、产量或运力时，使用[跨地表任务](network.md)。

例如 `"levels": {"steel-plate": 0, "plastic-bar": 3}` 只改两项。`recipes` 控制生产哪种物料时采用什么配方，`buildings` 和 `productivity_modules` 的键则是配方名，见[钢材路线对照](architecture.md#多条路线如何选)。

同一种物料既能外供也能在本地生产时，把它同时列入 `raw` 和 `recipes`。例如允许铁矿和铁板输入，指定 `"recipes": {"iron-plate": "iron-plate"}`，并设置 `"input_limits_s": {"iron-plate": 40}`。用 `"planner": "auto"` 求解时，本地电炉可以补足超过每秒 40 块的需求。把外供改为定期到货的情况见[两地铁箱工厂](network.md#一部分自己炼一部分从外地运)。

`summary.materials` 将每项外部输入拆到消耗它的配方。分数 `exact` 用于核算，`rate_s` 用于显示。默认六色 14,400/min 使用低温工厂，每秒约消耗 707.49 煤和 1,933.33 石头。按每带每秒 240 件向上取整，分别需要 3 带和 9 带。更改科技、机器或配方后重新计算。

## 2. 规定哪些布局可行

```json
{
  "constraints": {
    "max_interface_width": 78,
    "minimum_input_belts": true,
    "construction": "connected"
  },
  "power": {"pole": "substation", "quality": "normal", "alignment": "adaptive"}
}
```

| 条件 | 解释 |
| --- | --- |
| `max_interface_width` | 接口所在边的长度上限，即纵向格数 |
| `max_depth` | 从输入到输出的横向本体长度上限 |
| `max_area`、`max_aspect_ratio` | 本体包围盒面积上限、长边除以短边的上限 |
| `minimum_input_belts` | 各种固体的输入带数量都等于物料平衡算出的下界 |
| `construction` | `connected` 要求完整建造覆盖且只有一个机器人网络。 `perimeter` 检查仅靠外缘平台能否覆盖内部 |
| `switches` | 是否允许尝试共享机器切换配方 |
| `max_splitters`、`max_belt_entities` | 分流器数、带类实体数上限 |
| `max_largest_void`、`max_open_area` | 最大空矩形面积、可容纳 4×4 建筑的空地并集面积上限 |
| `min_direct`、`min_shared_rows` | 直插机械臂数、跨排共享塔数下限 |

`power.pole` 支持 `substation`、`small-electric-pole`、`medium-electric-pole`、`big-electric-pole`。默认使用普通变电站。工厂、插件塔、插件和机械臂采用传说品质，传送带、管道、箱子、运算器和机器人平台采用普通品质。供电半径和线长从[设备数据](../fbg/resources/poles.json)读取。

- `free` 允许电杆独立选址。
- `adaptive` 根据负载和障碍物选取横纵坐标，允许相邻行列的间距不同。
- `strict` 强制矩形网格。密集方案可能因此无解。

## 3. 规定可行解之间怎样取舍

`optimize` 是有顺序的列表。每一步只在上一步留下的候选中比较。单独写指标表示只保留该项最优值。写成 `{"area": 0.02}` 表示允许相对偏差 2%。

假设两个方案的面积分别为 16,000 和 16,200 格，接口边分别为 80 和 74 格。使用 `[{"area": 0.02}, "interface_width"]` 时，第一步的上限是 16,320 格，第二步选 74 格的方案。使用 `["area", "interface_width"]` 时，第一步就只剩 16,000 格的方案。

| 关注点 | 常用指标 | 方向 |
| --- | --- | --- |
| 外框 | `area`、`interface_width`、`depth`、`aspect_ratio` | 越小越好 |
| 空间 | `largest_void`、`open_area`、`inlet_open_area` | 越小越好 |
| 物流 | `belt_entities`、`pipe_entities`、`splitters`、`turns`、`wiring` | 越小越好 |
| 设备 | `machines`、`beacons`、`arms`、`entities` | 越少越好 |
| 费用 | `cost`、`inputs`、`input_belts` | 越小越好 |
| 排列 | `parallel_columns`、`beacon_stagger`、`diagonal_wires` | 越少越好 |
| 共享 | `direct`、`shared_rows`、`beacon_joins` | 越多越好 |
| 仿真 | `tick_us` | 同规模阵列的实测耗时，需 `copies` 至少为 2 |

[指标表](../fbg/objectives.py) 同时定义可以加 `max_` 或 `min_` 前缀的硬约束。计时缺少匹配的重复试验时，不利用单轮耗时淘汰候选。性能测量见[验收与计时](measurement.md)。

## 4. 控制搜索成本

| 字段 | 默认值 | 作用 |
| --- | --- | --- |
| `attempts` | 12 | 进入详细求解的最大尝试次数 |
| `keep` | 1 | 达到指定可行候选数就结束。比较方案时应大于 1 |
| `seed` | 104 | 控制候选采样 |
| `warmup` | 340 | 游戏内预热秒数 |
| `sample` | 48 | 首轮快速检查秒数，上限为 `seconds` |
| `seconds` | 105 | 单份完整验收秒数 |
| `copies` | 1 | 同一地表的副本数。多份测试包含额外的仿真开销 |
| `strict` | `false` | 非满带和流体出口是否逐秒验收，关闭时看窗口均值。满带始终逐秒验收 |
| `discharge` | `adaptive` | `adaptive` 根据仿真结果尝试局部侧入。`straight` 保留直接出货。两者都按出料速率选择抓取量 |

`objective` 选择搜索偏好，`optimize` 明确指定最终取舍。若想优先缩小面积，可同时使用 `"objective": "area"` 和 `"optimize": ["area", "interface_width"]`。

`goals.json` 适合重新搜索。复现单个候选时将 `replay.json` 传给 `generate`，并选用新目录。它包含具体的 `design`、`floor` 和 `allocation`。保留实际蓝图串和软件版本，求解器时间限制及版本变动可能改变复现结果。
