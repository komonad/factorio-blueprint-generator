# Factorio Blueprint Generator

[在线生成蓝图](https://komonad.github.io/factorio-blueprint-generator/) · [示例库](examples/README.md) · [配置参考](docs/configuration.md) · [中文论文](https://komonad.github.io/factorio-blueprint-generator/paper/factorio-blueprint-generator.pdf) · [Paper in English](https://komonad.github.io/factorio-blueprint-generator/paper/factorio-blueprint-generator-en.pdf)

Factorio Blueprint Generator 根据原料供应和目标产量生成《异星工厂》太空时代的工厂蓝图。求解器选择配方与设备，排布生产线，连接传送带、管道和电网。布局约束包括地块面积、进深和接口边长。优化目标包括面积、原料消耗和造价。

[![每分钟各 14,400 个六色科技包的工厂。进深 275 格，接口边长 59 格。](docs/figures/science-compact.png)](https://komonad.github.io/factorio-blueprint-generator/?example=science-compact)

**六色科技包，每种 14,400 个/分**　[查看布局](https://komonad.github.io/factorio-blueprint-generator/?example=science-compact) · [复制蓝图串](docs/figures/science-compact.txt) · [生成配置](examples/science-compact.json)

## 求解过程

1. **物料平衡**。求解器从目标产量推算每秒需要的配方次数，计入机器、插件和科技带来的增产，扣除循环返还的催化剂。[电路联产](https://komonad.github.io/factorio-blueprint-generator/?example=circuits-normal)每分钟向厂外交付 1,440 个集成电路和 720 个处理器。核算集成电路的产量时，还要加上处理器生产线的用量。
2. **设备选择**。每道工序可以限定生产设备和产能插件数量。求解器计算各组合的速度、原料消耗与机器数量，再按目标选择组合。[普通品质的六色工厂](https://komonad.github.io/factorio-blueprint-generator/?example=science-normal)按 87% 的计划负载分配设备，为每道工序预留产能。
3. **布局与布线**。求解器把工序分成生产排，尝试共用插件塔、相邻设备直接交接和双侧带输送，再为剩余物料连接传送带与管道。上图要求接口边不超过 59 格，煤和石头分别只用 3 条和 9 条输入带。求解器在这些约束下按面积筛选布局。
4. **交付验证**。网页能检查连接和理论产能，实际交付还取决于机械臂周期与带上空位。上图在 Factorio 2.1.25 中分别测试了不限速出口和按需取货的出口。两次都预热 960 秒，随后 120 秒内每个出口各交付 28,800 个科技包。[测量方法与布局对比](docs/measurement.md)

网页在浏览器内完成求解，可以查看机器负载、追踪物料和导出蓝图。示例采用 [Editor Extensions](https://mods.factorio.com/mod/EditorExtensions) 的永续接口和测试电源。接入基地时需替换成实际物流和供电设施。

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

## 支持范围

- **生产规划**支持纯本体和太空时代的配方数据。可以指定某道工序允许使用的[建筑和插件组合](docs/configuration.md#建筑与插件的候选范围)，也可以让多种配方[共同满足一项需求](docs/production.md#两条工艺路线的合流)。
- **实体布局**面向太空时代的五颗行星和太空平台。地表条件会影响设备选择、避雷和供热。随机产出、多种固体联产和需要初始库存的回路存在[布局限制](docs/production.md)。
- **跨地表规划**分配各地的产量和运输批次，输出当地工厂蓝图。运输计划和[到货仿真](docs/network.md)独立于飞船设计。

[网页操作](docs/web.md) · [求解算法](docs/architecture.md) · [开发与测试](docs/development.md) · [论文源文件](docs/paper/)
