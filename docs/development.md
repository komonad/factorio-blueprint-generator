# 开发与测试

修改一个求解阶段，先找到它要交给下一阶段的结果，再挑能直接检查这个结果的测试。比如改了增产公式，先看一次生产的净收支。若改了地下带配对，先看蓝图里的实际连接。两者最后都能表现为出口缺货，但分别从物料模型和实体连接入手更容易定位原因。

## 从哪里跟代码

| 想改动的部分 | 入口和输出 | 回归测试所关心的条件 |
| --- | --- | --- |
| 地表、机器、插件和物料 | [原型筛选](../fbg/planning/catalog.py) → [配方流量](../fbg/planning/balance.py) → [用量汇总](../fbg/planning/model.py) | 每种物品收支平衡，催化剂返还、概率产物和燃料均按对应规则计算 |
| 设备组合与跨地表分工 | [设备枚举](../fbg/planning/equipment.py)、[联合规划](../fbg/planning/network.py) | 每处的生产、进口和外购能覆盖消耗、出口与交付，运力符合限制 |
| 把物料流变成实体 | [单元构造](../fbg/synthesis/cells.py) → [连接图](../fbg/synthesis/graph.py) → [空间分配](../fbg/solver/allocation.py) | 对接端的物料、速率一致，塔位、供电、施工和走线共用同一张占地表 |
| 搜索与取舍 | [搜索循环](../fbg/search.py)、[多指标筛选](../fbg/reports/metrics.py) | 硬约束先排除不合格布局，再按目标顺序筛选 |
| 游戏验证 | [测点与报告](../fbg/validation/simulation.py)、[逐刻采样](../fbg/validation/simulation.lua)、[多份验证](../fbg/validation/replicas.py) | 蓝图摘要、地表和观测窗口一致，每个位置都保留完整的出口和缓存计数 |
| 运输验证 | [分批收发](../fbg/validation/transfers.lua)、[收支核对](../fbg/validation/transfers.py) | 发货、在途、到货和库存变化能逐条路线对账 |

[求解流程](architecture.md)用一份可运行的例子说明这些阶段的关系。[配置速查](configuration.md)列出了用户需要指定的输入。

## 不启动游戏的测试

按[安装说明](getting-started.md)创建并激活虚拟环境。在仓库根目录安装开发依赖并执行以下命令。选择 pip 时，把第一行换成 `python -m pip install -r requirements.txt -e ".[dev]"`。

```shell
uv pip install -r requirements.txt -e ".[dev]"
ruff check
ruff format --check
python -m unittest discover -q
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Python 测试从包内载入配方和机械臂数据。Rust 测试覆盖[布局](../fbg/native/anneal.rs)和[布线](../fbg/native/router.rs)程序。只改一项约束时，可以先跑 `python -m unittest tests.test_geometry -v` 或其他对应测试模块。要检查实际生成的文件，再做一次离线生成。

```shell
fbg plan examples/duo.json -o output/check-plan.json
fbg generate examples/duo.json --layout-only -o output/check-layout
fbg network examples/network.json -o output/check-network
```

`plan.json` 保存物料平衡，`manifest.json` 把机器组、接口、塔数和布线结果联系起来。`--layout-only` 导出的 `probes.json` 保存测点与蓝图串的 SHA-256，可以在另一台有游戏的机器上使用 `fbg verify` 复测。修改了实体或接口后应重新生成测点。

## 在本机游戏里定位回归

先运行 `fbg doctor` 检查本机依赖。游戏的读写路径在[安装检测](../fbg/installation.py)和[实验环境](../fbg/runtime.py)中分开处理。默认工作根目录为当前目录，可用 `FBG_HOME` 改变。配置、独立存档、运行日志和脚本输出放进 `.work/fbg/<任务名>/`。同时生成多份蓝图时用不同的 `--job` 和输出目录，避免两个进程争用同一个存档。

| 需要验证的改动 | 建议先跑的实验 |
| --- | --- |
| 验证从生成到复测的基本流程 | `fbg generate examples/duo.json -o output/check-duo` |
| 验证冷却液回流和供热 | `fbg generate examples/aquilo.json -o output/check-ice` |
| 核对每个位置的出口、缓存和冻结状态 | `fbg verify output/check-ice --native --copies 32 --warmup 210 --seconds 240 --out output/ice-array.json` |
| 验证联产出口和液体库存 | `fbg generate examples/lava.json -o output/check-lava` 后运行 `fbg verify output/check-lava --native --stall 30 50 --copies 1` |
| 验证跨地表连续生产和整批到货 | `fbg network examples/network.json --generate --warmup 180 --seconds 600 -o output/check-chain` |

要系统检查单配方构造器，使用一个空目录执行以下命令。运行脚本会为每道可测试的工序生成草图，再分批导入游戏。`coverage.json` 按配方列出地表和蓝图摘要。`targets_s` 给出每种产物的每秒目标，`outlets` 保存各自的均值与最低秒。`passed` 表示首张图通过，`recovered` 表示经过重新搜索后通过，可在 `draft` 中查到首次测量。`environment` 记录游戏实际创建的环境。默认每道配方取第一个可用地表。用 `--surface aquilo` 可以单独测试所有能在玄冥星建造的配方，包括其他地方也能制造的物品。只做离线构造时加 `--offline`。筛选条件和统计口径见[单步覆盖](measurement.md#单步覆盖能说明什么)。

```shell
python -m fbg.benchmarks.coverage -o output/check-recipes
python -m fbg.benchmarks.coverage --surface fulgora --native -o output/check-fulgora
```

`--native` 让测试直接使用行星或平台，和 `--offline` 互斥。每颗行星共用一套生产统计。为了把消耗量和产量归到对应蓝图，原生地表模式每次单独测试一个配方。普通属性测试场可以在同一进程里分批建多个互相独立的地表。检查低于目标的记录时，先看 `measurements/` 的逐秒序列，再对照 `drafts/<配方>/search.log` 和 `retries/<配方>/` 中的重新搜索记录。

要复现[所有原生地表的结果](figures/recipes.csv)，以下命令为每个地表建立子目录，再按配方分批。不同地表有独立的生产统计，所以同一道配方在各地的蓝图可以在同一次仿真里测量。每个地表最多放一份，按地表和配方核对回传计数。一次遍历 1,687 个组合需要启动 306 轮仿真，重新搜索的轮次另计。只检查一处生成改动时，可以先运行上面的单地表命令。

```shell
python -m fbg.benchmarks.matrix output/matrix --run -o output/recipes.csv
```

已有六个地表的测量目录时，去掉 `--run` 即可重新生成 CSV。汇总程序用当前配方表重建应测集合，检查测试时长、科技、地表、蓝图摘要和生产计数，再从逐秒值核对均值与最低值。一种配方有多个产物时，每个产物在 CSV 中独占一行。缺少组合、缺少产物或重复同一出口都会报告错误。

## 更新游戏数据

`python -m fbg.planning.recipes --dump --out output/prototypes` 启动游戏，分别为纯本体和太空时代执行 `--dump-data`。导出器用游戏原型提取配方、产物豁免、表面条件、实体尺寸和物流限制，再用[管口探针](../fbg/planning/sockets.lua)核对流体接口。省略 `--dump` 会复用工作目录中已有的原型文件。

生成的 `base.json` 和 `rules.json` 对应 [fbg/resources](../fbg/resources) 中的同名文件。换版本时先比较原型数、可用机器和配方限制，再更新资源并重跑测试。`fbg probe` 在独立的传送带、箱子和机械臂上实测吞吐，写入 `results/inserters.json` 与 `results/inserters.csv`。确认夹具与科技设置后，用 CSV 更新[机械臂速率表](../fbg/resources/inserters.csv)。饱和夹具给出的是参考速度，真实机器可能因为等待装满、缺料或落料位置被占而更慢。

## 检查安装包

`uv build --wheel` 构建的 wheel 包含 Python 模块、配方表、CSV、Lua、报告模板和两个 Rust 源文件。把 wheel 安装到新虚拟环境，在仓库外运行 `fbg doctor`、`fbg plan --target steel-plate=1200` 和 `fbg generate --target electronic-circuit=14400 --layout-only`。最后一项还会检查本机能否从已安装的包中编译并启动布局与布线程序。
