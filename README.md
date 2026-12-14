# Factorio Blueprint Generator

[在线生成蓝图](https://komonad.github.io/factorio-blueprint-generator/) · [示例库](examples/README.md) · [配置参考](docs/configuration.md) · [中文论文](https://komonad.github.io/factorio-blueprint-generator/paper/factorio-blueprint-generator.pdf) · [Paper in English](https://komonad.github.io/factorio-blueprint-generator/paper/factorio-blueprint-generator-en.pdf)

Factorio Blueprint Generator 根据原料供应和目标产量生成《异星工厂》太空时代的工厂蓝图。求解器选择配方与设备，排布生产线，连接传送带、管道和电网。布局约束包括地块面积、进深和接口边长。优化目标包括面积、原料消耗和造价。

[![每分钟各 14,400 个六色科技包的工厂。进深 275 格，接口边长 59 格。](docs/figures/science-compact.png)](https://komonad.github.io/factorio-blueprint-generator/?example=science-compact)

**六色科技包，每种 14,400 个/分**　[查看布局](https://komonad.github.io/factorio-blueprint-generator/?example=science-compact) · [复制蓝图串](docs/figures/science-compact.txt) · [生成配置](examples/science-compact.json)

## 网页生成

[红绿科技包示例](https://komonad.github.io/factorio-blueprint-generator/?example=duo)的目标是红瓶、绿瓶各 7,200 个/分。外部输入决定厂内工序。供应铁板和铜板时，生产线从板材加工开始。供应熔融铁和熔融铜时，厂内还需要铸造设备。

网页支持修改产量和供料范围、查看设备负载、追踪物料路径，以及复制和下载蓝图串。

求解在浏览器本地运行。示例用 [Editor Extensions](https://mods.factorio.com/mod/EditorExtensions) 的永续接口和测试电源，便于独立试产。接到自己的基地时，需要用实际物流和供电设施替换这些接口。

## 布局与交付

上图的左侧接入三带煤、九带石头，以及熔融铁、熔融铜、水和原油。六种科技包分别从右侧的一条四层堆叠绿带送出。每条带的目标都是每秒 240 个。

| 相同产量的布局 | 进深 × 接口边长 | 本体面积 | 地面利用率 | 带类实体 | 管类实体 |
| --- | ---: | ---: | ---: | ---: | ---: |
| [紧凑布局](examples/science-compact.json) | 275 × 59 | 16,225 | 78.1% | 4,175 | 745 |
| [较短进深](examples/science-narrow.json) | 235 × 70 | 16,450 | 77.3% | 4,306 | 781 |
| 不限长宽比 | 152 × 105 | 15,960 | 76.6% | 3,687 | 774 |
| Undertow 的人工设计 | 199 × 75 | 14,925 | 86.6% | 2,510 | 885 |

面积按厂内实体的矩形包围盒计算，排除装饰地板和永续接口。紧凑布局连同两列接口需要 277 × 59 格。它比人工设计少占 16 格接口边长，面积多 8.7%，带类实体多 1,665 个。长距离输送和生产线之间的空隙仍有压缩空间。

在 Factorio 2.1.25 中分别用不限速出口和按需取货的出口测试紧凑布局。每次预热 960 秒，随后连续测量 120 秒。两次测试中，六条出口每条都交付了 28,800 个科技包。[测量方法](docs/measurement.md) · [逐图数据](docs/figures/paper-narrow.csv)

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

浏览器和命令行都检查布局、连接和预计产能。实际交付还取决于机器生产周期、机械臂取放时机和带上空位，游戏实测由本地命令行执行。

## 支持范围

- **生产规划**支持纯本体和太空时代的配方数据。可以指定某道工序允许使用的[建筑和插件组合](docs/configuration.md#建筑与插件的候选范围)，也可以让多种配方[共同满足一项需求](docs/production.md#两条工艺路线的合流)。
- **实体布局**面向太空时代的五颗行星和太空平台。地表条件会影响设备选择、避雷和供热。随机产出、多种固体联产和需要初始库存的回路存在[布局限制](docs/production.md)。
- **跨地表规划**分配各地的产量和运输批次，输出当地工厂蓝图。运输计划和[到货仿真](docs/network.md)独立于飞船设计。

[网页操作](docs/web.md) · [求解算法](docs/architecture.md) · [开发与测试](docs/development.md) · [论文源文件](docs/paper/)
