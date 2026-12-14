#import "template.typ": paper, section, appendix

#show: paper.with(
  title: "《异星工厂》中多产品工厂的自动布局与布线",
  english: "Placement and Routing for Multi-Product Factories in Factorio",
  abstract: [
    从目标产量生成《异星工厂》蓝图时，工艺计划决定每条支路需要运送多少物料，机器位置和车道分配又决定这些流量能否实现。本文从用料端反推生产排和进料支路的负荷，联合安排生产设备、插件效果分享塔和物流路径，并在游戏内模拟下游按需取货。在七项多产品任务中，生成的工厂均满足全部出口的取货需求。公开生成器 Factorio layout optimizer v2 的整体布局搜索在这七项任务中均未返回蓝图。比较三项任务的分块布局，本文方案均占地更少，其中两项造价更低。对方三份布局各有一个出口未满足需求。另以六种科技包各每分钟 14,400 件的工厂与顶尖玩家的手工设计比较。满足交付要求的最小生成方案造价低 15.23%，面积大 6.93%。面积差来自相邻生产单元之间的空地。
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

#text(size: 9.3pt)[在线资料查阅日期为 2026 年 12 月 14 日。原型文档与百科页面说明字段和物理规则，文中数值以#section(<sec:scope>)列出的本地版本快照为准。]

#show: appendix
#include "sections/appendix.typ"

#for (file, description) in (
  ("compact.txt", "六产品工厂 Compact，六种科技包各 14,400 件/分"),
  ("mixed-supply.txt", "多源铜缆工厂"),
  ("cryogenic-baseline.txt", "低温科技包工厂逐点供热方案"),
  ("cryogenic-baseline-validation.json", "逐点供热方案的冷启动和交付记录"),
  ("cryogenic-14400.txt", "每分钟 14,400 件低温科技包的分组供热方案"),
  ("cryogenic-14400-validation.json", "分组供热方案的冷启动和交付记录"),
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
