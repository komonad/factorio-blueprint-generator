# 从红绿瓶开始

[项目首页](../README.md)介绍的是一座六色工厂。第一次使用时，先给它一个小得多的任务，做两条生产线，每分钟各产 7,200 个红瓶和绿瓶。每条线只需要半条满载绿带，能用更短的时间检查安装、计算和游戏内建造。

## 准备本机环境

物料计算只需要 Python 和项目依赖。排布机器时，FBG 会调用 Rust 编写的布局器和布线器。要确认工厂真的能运转，还需要一份能运行的 Factorio 太空时代和 Editor Extensions 模组。

| 运行到哪一步 | 本地所需工具 |
| --- | --- |
| 计算原料和设备数量 | Python 3.12 或更新版本 |
| 生成离线蓝图 | 额外安装 Rust，确保终端能运行 `rustc --version` |
| 启动仿真、检查出口和机器负载 | 额外准备 Factorio、`EditorExtensions_2.6.1.zip` 和 `flib_0.17.2.zip` |

下面两种安装方式选一种即可。命令在仓库根目录运行。若已装好项目，直接从计算物料开始。

### 使用 uv

```shell
uv venv --python 3.12
uv pip install -r requirements.txt -e .
```

### 使用 Python 自带的虚拟环境

在 Linux 或 macOS 中执行。

```sh
python3.12 -m venv .venv
.venv/bin/python -m pip install -r requirements.txt -e .
```

在 Windows PowerShell 中执行。

```powershell
py -3.12 -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt -e .
```

### 让终端找到 fbg

Linux 和 macOS 使用 `source .venv/bin/activate`，PowerShell 使用 `.\.venv\Scripts\Activate.ps1`。激活后执行 `fbg --help`，再用 `fbg doctor` 查看本机找到的 Rust 编译器、游戏、数据和模组目录。没有游戏时也可以查配方、计算单厂用量和规划跨地表运输。如果终端限制激活脚本，可以直接调用 `.venv/bin/python -m fbg` 或 `.\.venv\Scripts\python.exe -m fbg`，后面的参数完全一样。

## 第一步，先决定要供什么料

[duo.json](../examples/duo.json) 中的 `per_min` 只列出两种成品。运行下方命令，让 FBG 根据配方推导齿轮、绿板等中间品的用量。

```shell
fbg plan examples/duo.json -o output/plan.json
```

打开 `output/plan.json`。先看 `summary.inputs`，这里列的是基地每秒需要送进工厂的原料。若某项用量看起来异常，在 `summary.materials` 中找到同名物料，再看 `consumers_s`，就能知道哪些配方在消耗它。默认允许外部供应熔融铁和熔融铜，因此这份计划不含从矿石制取铁水和铜水的工序。

## 第二步，把计算结果变成蓝图

若只想先看能否排下，运行下面的命令。它会在 `output/draft` 里给出蓝图串和设计记录。离线结果标为 `unverified`，此时还没有游戏实测产量。

```shell
fbg generate examples/duo.json --layout-only -o output/draft
```

有游戏环境时可以直接做完整生成。先确认终端能访问游戏可执行文件和模组目录。自定义安装可用下面两个变量指定。路径应改成本机实际位置，模组目录应直接包含两个 zip 文件。

```sh
export FACTORIO_EXE="/opt/factorio/bin/x64/factorio"
export FACTORIO_MODS="$HOME/.factorio/mods"
```

若游戏数据与程序文件安装在不同位置，可以用 `FACTORIO_DATA` 指向含有 `base/info.json` 的目录。

在 macOS 上，`FACTORIO_EXE` 指向应用包里的 `Contents/MacOS/factorio`。模组通常位于 `~/Library/Application Support/factorio/mods`。Windows 的设置示例如下。各平台的安装目录和用户数据目录可以对照 [Factorio Wiki](https://wiki.factorio.com/Application_directory) 查找。

```powershell
$env:FACTORIO_EXE = 'D:\Games\Factorio\bin\x64\factorio.exe'
$env:FACTORIO_MODS = Join-Path $env:APPDATA 'Factorio\mods'
```

```shell
fbg generate examples/duo.json -o output/duo
```

FBG 在当前运行目录下的 `.work/fbg/` 中创建隔离配置和测试存档。设置 `FBG_HOME` 可以改变默认运行目录。每次生成使用新的或空的输出目录，避免把本次蓝图和上次报告配到一起。

## 第三步，判断哪里需要改

先在浏览器打开 `output/duo/view.html`，从原料入口沿着供料带查看机器分布。再用 `validation.json` 对照两条出口，目标各为 120/s。确认结果合适后，将 `blueprint.txt` 的全部内容粘贴进游戏的蓝图导入窗口。

| 想查什么 | 打开哪个文件 |
| --- | --- |
| 哪台机器负载高，哪只机械臂搬得多 | `machines.csv`、`inserters.csv` |
| 为什么选中了这个排布 | `frontier.json` 中的筛选记录 |
| 为什么其他方案被放弃 | `trials.json` 中的状态、原因和测试记录 |
| 想换产量或限制接口边长 | 复制 `goals.json`，参照[配置速查](configuration.md)修改 |
| 想按同一组详细参数重新生成 | 复制 `replay.json`，作为一次新生成的输入 |

要单独复测已交付的图，运行 `fbg verify output/duo --out output/recheck.json`。要单独检查离线草图，把第一个目录换成 `output/draft`。它保留了测点，但还没有根据实测修复过。这个例子里，直接出货的草图会少送几叠，完整生成会在两处出货口增加短带。[前后对照](architecture.md#同一张草图加两个落料缓存会怎样)解释了如何定位缺口。关于预热、逐秒采样和多份计时的区别，见[验收与计时](measurement.md)。

## 下一步

- 想换产品时，先用 `fbg recipes --produces steel-plate` 查钢材的来源。再用[物料规划](production.md)中的三个命令比较不同设备、配方和插件。
- 想换星球时，用 `fbg plan examples/aquilo.json` 查看回收的冷却液能抵掉多少外供。若一座厂要接收其他星球的货物，参见[跨地表规划](network.md)。
- 想扩大产量时，运行 `fbg plan examples/science.json` 查看六色工厂的原料带数。大图需要的试排次数更多，可以先用 `--layout-only` 检查候选。仿真中的秒数都是游戏时间。
