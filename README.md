# Factorio Blueprint Generator

[在线生成蓝图](https://komonad.github.io/factorio-blueprint-generator/) · [示例库](examples/README.md) · [配置参考](docs/configuration.md) · [中文论文](https://komonad.github.io/factorio-blueprint-generator/paper/factorio-blueprint-generator.pdf) · [Paper in English](https://komonad.github.io/factorio-blueprint-generator/paper/factorio-blueprint-generator-en.pdf)

Factorio Blueprint Generator 根据原料供应和目标产量生成《异星工厂》太空时代的工厂蓝图。求解器选择配方与设备，排布生产线，连接传送带、管道和电网。布局约束包括地块面积、进深和接口边长。优化目标包括面积、原料消耗和造价。

[![六色科技包联产，进深 255 格，接口宽 59 格](docs/examples/science-legendary.png)](https://komonad.github.io/factorio-blueprint-generator/?example=science-legendary)

**六色科技包，每种 14,400 个/分**　[查看布局](https://komonad.github.io/factorio-blueprint-generator/?example=science-legendary) · [蓝图串](docs/examples/science-legendary.txt) · [生成配置](examples/science-legendary.json)

三份配置都从煤、石矿、原油、水、熔融铁和熔融铜开始，在厂内完成 38 道工序。每份蓝图在 Factorio 2.1.25 中预热 1,800 秒，再按目标速率取货 600 秒，六个出口各取到 144,000 个科技包。尺寸不计永续接口。

| 布局 | 本体面积 | 增产科技与供电 | 求解配置 |
| --- | ---: | --- | --- |
| [255 × 59](https://komonad.github.io/factorio-blueprint-generator/?example=science-legendary) | 15,045 | 四项增产 10 级，传说变电站 | [种子 49，进深上限 255](examples/science-legendary.json) |
| [222 × 71](https://komonad.github.io/factorio-blueprint-generator/?example=science-75-legendary) | 15,762 | 四项增产 10 级，传说变电站 | [种子 38，进深上限 222](examples/science-75-legendary.json) |
| [216 × 75](https://komonad.github.io/factorio-blueprint-generator/?example=science-75) | 16,200 | 钢材 6 级，处理器和轻质结构各 1 级，塑料 0 级，普通变电站 | [种子 49，分排搜索](examples/science-75.json) |

[![普通变电站与对照科技等级下的 216 × 75 六色工厂](docs/examples/science-75.png)](https://komonad.github.io/factorio-blueprint-generator/?example=science-75)

更多联产示例包括[从铜铁板起步的红绿科技包](https://komonad.github.io/factorio-blueprint-generator/?example=science-pair)、[绿板、红板和蓝板](https://komonad.github.io/factorio-blueprint-generator/?example=circuit-bus)、[火箭零件三种原料](https://komonad.github.io/factorio-blueprint-generator/?example=rocket-supplies)和[废料制电磁科技包](https://komonad.github.io/factorio-blueprint-generator/?example=fulgora-scrap)。在网页中打开示例后，可以保留种子与固定轮数重新生成，也可以导出配置交给命令行。

网页在浏览器内完成规划、布局和静态检查，可以查看机器负载、追踪物料、导出配置和蓝图。示例使用 [Editor Extensions](https://mods.factorio.com/mod/EditorExtensions) 的永续接口。接入基地时，左侧按标明的物料和带宽供料，右侧持续取走成品，并接入电网。测试电源可随图放置，也可由验证场景在图外提供。

在“传送带”中选择全图可用的带型，再分别设置输入、输出的档位和堆叠。自动档使用允许的最快带型。见[配置字段和带宽表](docs/configuration.md#传送带与堆叠)。网页的“静态通过”表示蓝图满足已建模的约束，实际交付需要在游戏中验证。

网页标题下的版本号可打开[功能更新记录](CHANGELOG.md)并下载对应的离线版。命令行使用 `fbg --version` 和 `fbg changelog`。反馈问题时请附上生成器版本、配置和布局文件，蓝图串里的游戏版本由游戏数据决定。

## 一张蓝图怎样生成

| 阶段 | 求解器做什么 | 可以检查什么 |
| --- | --- | --- |
| 1. 确定生产边界 | 读取目标、地表、原料、外购上限、科技及允许的设备和插件。跨地表任务先分配产地与运输批次。 | 哪些原料由外部供应，哪些中间产物要在厂内制造 |
| 2. [求物料平衡](docs/production.md) | 指定工艺，或在可用配方与设备间选取组合。按净消耗、返还、增产和副产物计算每秒执行次数。 | `fbg plan` 给出供需、机器负荷及 `layout_limitations`。收支平衡的工艺仍可能缺少实体实现。 |
| 3. [构造生产单元](engine/cell.rs) | 按单机速度、臂速和带宽拆分生产排。按适用条件尝试[相向生产排和共用带道](docs/configuration.md#相向生产排)、[直接传料与共享设备](engine/synthesis/lower.rs)、[回收分拣和余料处理](engine/salvage/layout.rs)。 | 每排机器的数量，每个端口的物料、方向和速率 |
| 4. [放置与布线](docs/architecture.md) | 选择排布、相对朝向和出入口。为传送带、地下带、分流器、管道和插件塔分配空间，安装配电设施。按地表处理供热、防雷或平台配电。 | 按实际塔位和机械臂重新核算产能，检查占地、地下带配对和管线长度 |
| 5. [搜索与筛选](engine/search.rs) | 剔除违反硬约束的方案，按优化目标比较可行候选。多工序候选按实际带长找出连接成本高的中间物料，重试直插、拆排或换供料面，再布线和比较。大型厂区的搜索分支还可收缩和重排。 | 查看最佳轮次、不同布局数、改进次数和失败原因。增加轮数能尝试更多候选，无法保证持续改善或全局最优。 |
| 6. [游戏试产](docs/measurement.md) | 本机导入蓝图，检查实体、供电和配方。预热后按指定周期测各个出口，检查物料、库存与交付缺口。 | `fbg validate` 测指定蓝图，`fbg generate --verify` 可依次试产候选。网页生成成功只表示通过静态检查。 |

例如[电路板联产](examples/circuits-normal.json)每分钟对外交付 1,440 个集成电路和 720 个处理器。规划阶段还要加上制造处理器所消耗的集成电路。布局阶段要把这部分送到下游机器，剩下的才送到出口。试产时两个出口分别计量，不能用其中一个的超产抵扣另一个的缺口。

## 命令行

命令行和网页共用 Rust 求解器。以下命令使用稳定版 Rust 和 Cargo，工作目录为仓库根目录。

```sh
cargo install --locked --path . --bin fbg
fbg plan examples/duo.json -o output/plan
fbg generate examples/science-compact.json -o output/compact
```

`output/compact/blueprint.txt` 可导入游戏。`layout.json` 记录用料、建筑清单、机器负载和布局指标。交付测试依赖[本地安装的 Factorio 和 Editor Extensions](docs/getting-started.md)。

```sh
fbg validate output/compact --native --warmup 960 --seconds 120 --period 1 -o output/delivery
```

## 已在游戏中测试的场景

下表记录具体蓝图和测量窗口。更换原料、设备、插件、取货节奏或布局后需要重新试产。原生地表测试使用整平的独立地块，实际基地还要考虑地形和上下游供需。

| 场景 | 覆盖的机制 | 测量记录 |
| --- | --- | --- |
| [钢炉炼铁](examples/iron-smelting.json) | 普通品质、长短臂跨带取放、地下带让出电杆位、矿煤分车道进料、两侧出料 | [四种带型实测](docs/measurement.md#钢炉带宽实测)。单层绿带进矿为 52 × 16，双层为 97 × 8。两张蓝图各连续 3,600 秒每秒交付 60 块。黄带和蓝带的多出口布局出现逐秒波动。 |
| [新地星六色工厂](examples/science-75.json) | 多产品联产、插件塔覆盖、受限入口和连通的机器人网络 | [216 × 75](https://komonad.github.io/factorio-blueprint-generator/?example=science-75)，预热 1,800 秒，随后 600 秒每个出口各取走 144,000 个科技包。 |
| [四颗行星与太空平台](docs/figures/science-book.txt) | 祝融星冶金、雷神星防雷、句芒星农业、玄冥星供热、轨道平台生产 | [五地复测](docs/measurement.md#原生地表验收)覆盖单份和 32 份布局，每份的科技包出口连续 240 秒达到每秒 20 个的目标。 |
| [雷神星废料整厂](examples/fulgora-scrap.json) | 从废料和重油生产电磁科技包，分拣随机产物、二次回收、处理混合余料 | [两次独立启动](docs/measurement.md#废料回收整厂验收)分别预热 740 秒和 3,600 秒。每次测 480 秒，两个出口合计每分钟 28,800 个。 |
| [玄冥星低温工厂](examples/cryogenic.json) | 热管、点火库存、厂内制燃料、冷却液循环 | [供热与回流](docs/production.md#流体回收和供热)记录启动和稳态，供热塔的燃料单独计量。 |
| [流体出口](examples/propellants.json)和[跨地表交付](examples/bioflux.json) | 平台制造两种推进剂，跨地表按批收发、排队和过期 | [流体交付](docs/measurement.md#流体交付量的测量)与[到货新鲜度](docs/network.md#运输等待与变质)分别测量。跨地表运输由测试脚本模拟。 |

## 支持范围与缺口

| 机制 | 当前支持 | 尚未覆盖 |
| --- | --- | --- |
| 游戏版本与工艺 | 纯本体和太空时代均可算物料。实体布局面向太空时代的五颗行星和太空平台。支持[设备筛选](docs/configuration.md#建筑与插件的候选范围)、燃料炉、电炉、多路线合流、固体与流体成品。 | 纯本体实体布局、任意模组原型、任意副产物的自动消纳。部分随机配方和催化循环只能规划，如[铀浓缩](examples/kovarex.json)。 |
| 品质 | 可指定机器、机械臂、插件塔、插件和电网设备的品质，并据此算速度、增产和覆盖。 | 按物品品质分仓和分流、品质插件的概率升级、跨品质回收和刷品质产线。 |
| 电路网络 | 生成器在[配方切换](engine/switching/control.rs)、[供热启动](engine/heat/ignition.rs)、[回收箱限流](engine/salvage/overflow.rs)等局部场景使用信号。 | 根据任意控制目标自动设计组合器逻辑、跨单元反馈和时序控制。 |
| 变质 | 读取保质期，限制部分进料缓存，跨地表测量保留货物到期时间并记录过期。 | 沿整条产线逐批追踪新鲜度，联合优化库存、取料顺序、变质产物清理和断供恢复。 |
| 仓储与混料 | 混合带、双车道、箱式缓存、过滤机械臂和特定的回收回路。 | 用火车车厢、火箭发射井（silo）等多格库存自动合成混箱、换向和多端口分拣结构。 |
| 物流与跨地表 | 传送带、直接插入、管道、机器人建造覆盖，以及[运输批次和到货仿真](docs/network.md)。 | 铁路和列车时刻表、通用物流机器人配送、实体火箭装卸与自动调度。 |
| 太空平台与飞船 | 在已有平台上布置生产设备，使用地板配电，制造太空科技包和推进剂。[星块粉碎](examples/asteroids.json)可算期望产量。 | 设计完整飞船，包括船体、星块收集器、推进器布置、供能、航行和补给。 |
| 搜索边界 | 物料约束、几何可达性、带宽、机械臂和供电共同限制候选。部分结构由专用生成器构造。 | 从所有游戏实体自由发现任意拓扑、证明布局全局最优，或仅凭静态检查保证持续满产。 |

[网页操作](docs/web.md) · [求解算法](docs/architecture.md) · [开发与测试](docs/development.md) · [论文源文件](docs/paper/)
