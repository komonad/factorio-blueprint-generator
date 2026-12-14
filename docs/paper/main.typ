#import "template.typ": paper, section, appendix

#show: paper.with(
  title: "《异星工厂》中多产品工厂的自动布局与布线",
  english: "Placement and Routing for Multi-Product Factories in Factorio",
  abstract: [
    多种产品共用一座工厂时，缩短运输距离、共享加速设施和保证各条支路的运力往往彼此制约。本文研究从产品需求和外部供料条件自动生成《异星工厂》蓝图的方法。我们从用料点反推生产排、支路和车道所需的流量，联合搜索机器位置、共享塔位和输送路径，按布线后各台机器的实际产能配置出料机械臂，并在游戏中逐刻核对下游取货量。在七项整厂任务中，生成的工厂在两种预热条件下都按时交付，且占地均小于对照生成器的相应分块布局。六种科技包各需每分钟交付 14,400 件时，搜索所得最小布局仍比人工设计大 6.93%。面积分解表明，自动布局节省的设备占地未能抵消生产单元之间额外的空地。
  ],
  keywords: ("设施布局", "物料平衡", "布线", "离散时间仿真", "异星工厂"),
)

#include "sections/introduction.typ"

#include "sections/model.typ"

#include "sections/physical.typ"

#include "sections/verification.typ"

#include "sections/experiments.typ"

#include "sections/discussion.typ"

#bibliography("references.bib", title: [参考文献])

#text(size: 7.2pt, fill: luma(65))[在线资料查阅日期为 2026 年 12 月 14 日。原型文档与百科页面说明字段和物理规则，文中数值以#section(<sec:scope>)列出的本地版本快照为准。]

#show: appendix
#include "sections/appendix.typ"

#for (file, description) in (
  ("compact.txt", "六产品工厂 Compact，六种科技包各 14,400 件/分"),
  ("science-narrow.txt", "Rust 六产品工厂，主体 235 × 70 格"),
  ("science-61.txt", "Rust 六产品工厂，主体 282 × 61 格"),
  ("science-compact.txt", "Rust 六产品工厂，主体 275 × 59 格"),
  ("paper-narrow.csv", "三份限宽工厂的搜索条件、主体清单、面积和验收结果"),
  ("interface-timing.csv", "同区组空场校正的 32 份工厂阵列记录"),
  ("paper-narrow-plan.csv", "三份限宽布局共用的 38 道工序和流量"),
  ("paper-narrow-series.csv", "限宽方案从启动到验收的逐秒到货、取货量和库存"),
  ("mixed-supply.txt", "多源铜缆工厂"),
  ("cryogenic-baseline.txt", "低温科技包工厂逐点供热方案"),
  ("cryogenic-baseline-validation.json", "逐点供热方案的冷启动和交付记录"),
  ("cryogenic-14400.txt", "每分钟 14,400 件低温科技包的分组供热方案"),
  ("cryogenic-14400-validation.json", "每分钟 14,400 件分组供热方案的冷启动和到货记录"),
  ("cryogenic-28800.txt", "每分钟 28,800 件低温科技包的双出口工厂"),
  ("cryogenic-28800-validation.json", "双出口工厂的冷启动、燃料收支和按需取货记录"),
  ("paper-heating.csv", "三座低温科技包工厂的布局、热量和交付统计"),
  ("paper-heating-plan.csv", "双出口工厂七道工序的稳态物料流量"),
  ("paper-duo-designs.csv", "双产品实验的四份交换串和监测配置"),
  ("paper-duo.csv", "双产品单厂和阵列的交付统计"),
  ("paper-discharge.csv", "末端机械臂和传送带测点汇总"),
  ("paper-discharge-gaps.csv", "长间隔前的机械臂动作和库存"),
  ("paper-discharge-example.csv", "末端落料时序图的数据"),
  ("paper-regularity.csv", "六产品工厂的变电站、供电线和连续塔排"),
  ("paper-six.csv", "六产品工厂几何、成本和单轮耗时"),
  ("paper-loads.csv", "Compact 各机器负载"),
  ("paper-timing.csv", "十份生成方案的配对计时"),
  ("paper-output.csv", "六产品工厂的逐出口交付统计"),
  ("paper-reference-timing.csv", "含人工设计的四方案配对计时"),
  ("paper-reference-output.csv", "含人工设计的四方案逐出口复测"),
  ("paper-cable.csv", "铜缆出口和计量支路记录"),
  ("paper-cable-balance.csv", "铜缆工厂物料平衡"),
  ("paper-switch.csv", "十六个切配方实验的任务和结果"),
  ("paper-switch-designs.csv", "切配方蓝图、科技和测点配置"),
  ("paper-switch-machines.csv", "切配方实验各设备的配方完工量"),
  ("paper-switch-outputs.csv", "切配方实验各副本逐出口的逐秒交付量"),
  ("paper-switch-guards.csv", "切配方实验缓存库存和缺料统计"),
  ("paper-coverage-rust.csv", "分配方、分地表的单步生产复测"),
  ("paper-generator-demand.csv", "生成方案、取货检验和整厂搜索"),
  ("paper-generator-variants.csv", "供料方式的配对实验"),
  ("paper-generator-periods.csv", "各出口逐秒到货、取货和库存"),
  ("paper-generator-blocks.csv", "对照生成器的分块布局"),
  ("paper-generator-patterson.csv", "Patterson 等的七项模型参数、三方复算及可布线解"),
  ("paper-generator-tasks.csv", "封存任务的目标、原料、配方数和规划塔数"),
  ("paper-generator-inputs.csv", "封存任务的配对配置和逐配方流量核对"),
  ("paper-generator-trials.csv", "封存任务的执行顺序、预算、退出状态和诊断"),
  ("paper-generator-metrics.csv", "全部十四次生成的状态、几何、成本与验收结果"),
  ("paper-generator-flows.csv", "封存任务逐产品交付统计"),
  ("paper-generator-ports.csv", "封存任务的逐出口验收结果"),
  ("paper-generator-series.csv", "封存任务的逐出口逐秒交付序列"),
  ("paper-generator-development-plans.csv", "开发组配对输入及物料流量核对"),
  ("paper-generator-development.csv", "开发组布局几何、成本、失败与补充设置"),
  ("paper-generator-development-flows.csv", "开发组逐产品供货与出口缺额"),
  ("paper-coverage.csv", "六地表单步生产逐出口测量"),
) {
  let extension = file.split(".").last()
  let types = (txt: "text/plain", csv: "text/csv", json: "application/json")
  pdf.attach(
    "/" + file, read("../figures/" + file, encoding: none),
    mime-type: types.at(extension), description: description,
    relationship: if extension == "txt" { "supplement" } else { "data" },
  )
}
