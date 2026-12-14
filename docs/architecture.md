# 《异星工厂》中多产品工厂的自动布局与布线

[阅读论文 PDF](paper/factorio-blueprint-generator.pdf) · [Typst 主文件](paper/main.typ) · [参考文献](paper/references.bib) · [编译与复现](../tools/paper/README.md)

给定产品、需求速率和外部原料，生成器要决定用哪些配方、每种机器放几台、物料从哪里进入每一排机器，以及如何在有限空间内接通这些路线。论文从红、绿两种科技包的共同需求出发，解释物料平衡、生产单元、布局布线和游戏内测量如何共同决定一张蓝图能否持续供货。

首次使用可从[生成一座双产品工厂](getting-started.md)开始。要在游戏里查看六产品实验，打开 [Compact 蓝图交换串](figures/compact.txt)，复制文件全文，用《异星工厂》的“导入字符串”功能载入。该实例的六种科技包各需每分钟 14,400 件，边界供料使用 Editor Extensions。实验环境、初始科技和测量窗口见论文第 3.1 节、第 8 节及[测量说明](measurement.md)。

## 论文与实验材料

| 研究内容 | 论文源文件 | 可复查的材料 |
| --- | --- | --- |
| 设计问题与相关工作 | [第 1–2 节](paper/sections/introduction.typ) | [文献记录](paper/references.bib) |
| 物料守恒、设备选择和跨地表运输 | [第 3–4 节](paper/sections/model.typ) | [钢材](../examples/steel.json)、[双产品](../examples/duo.json)、[跨地表供应](../examples/iron-imports.json) |
| 机器排、共享塔位、传送带、管道和供热 | [第 5–6 节](paper/sections/physical.typ) | [机械臂测量](../fbg/resources/inserters.csv)、[多源铜缆](figures/mixed-supply.txt)、[低温科技包](figures/aquilo.txt) |
| 交付计数和局部修正 | [第 7 节](paper/sections/verification.typ) | [配对蓝图与测点](figures/paper-duo-designs.csv)、[逐刻记录方法](../fbg/benchmarks/discharge.py) |
| 实验设计和结果 | [第 8–9 节](paper/sections/experiments.typ) | [原始记录目录](figures/)、[表格统计方法](paper/results.typ) |
| 结果的适用范围 | [第 10–11 节](paper/sections/discussion.typ) | [复现实验附录](paper/sections/appendix.typ) |

## 多条路线如何选

同样是每秒生产 20 块钢，直接铸钢与先铸铁板再炼钢的熔融铁用量和装机成本不同。论文第 4.3 节给出目标函数，第 9.1 节表 4 在相同科技等级下比较五种规划设置。[钢材示例](../examples/steel.json)和[生产规划说明](production.md)可用于重新计算。

## 一种物品由多条路线生产

当一种原料的供应量有上限时，多个工艺可能需要共用一个出口。论文第 5.2 节用[铜缆工厂](../examples/mixed-supply.json)说明如何把各来源的流量分给两条车道。第 9.5 节把这个问题扩展到[跨地表供应](network.md)，并给出[各站点逐秒记录](figures/paper-sites.csv)。

## 怎样让两种配方按份额合流

铜缆工厂的一条侧入支路只需供应每秒 10 根。第 5.5 节给出计量电路如何根据已经通过的物品数开闭支路。可结合[实体图](figures/paper-cable.svg)和[交换串](figures/mixed-supply.txt)核对落料方向和计数带的位置。

## 同一张草图加两个落料缓存会怎样

第 8.2 节和第 9.2 节固定两排机器及其供电和控制连接，分别改变两排末端的出货方式。可先看[两种连接与逐刻到达时刻](figures/paper-discharge.svg)，再核对[单厂及阵列逐秒统计](figures/paper-duo.csv)、[末端机械臂统计](figures/paper-discharge.csv)、[长间隔记录](figures/paper-discharge-gaps.csv)和[作图时间窗](figures/paper-discharge-example.csv)。

## 六产品布局、性能和地表覆盖

论文第 9.3–9.4 节分别报告[尺寸与设备清单](figures/paper-six.csv)、[各机器负载](figures/paper-loads.csv)、[逐出口交付统计](figures/paper-output.csv)与[重复计时](figures/paper-timing.csv)。第 9.6–9.7 节给出[玄冥星冷启动记录](figures/aquilo-validation.json)和[六种地表的单步生产测量](figures/paper-coverage.csv)。窗口均值与每秒最低值分别衡量长时间供需平衡和持续交付能力。
