# Factorio Blueprint Generator

[配置速查](docs/configuration.md) · [求解流程](docs/architecture.md) · [验收与计时](docs/measurement.md) · [示例目录](examples/README.md)

**FBG** 把每分钟产量、允许的原料和布局约束编译成 Factorio 太空时代的蓝图。可以只算物料、离线试排，也可以启动独立的 Factorio 实例实测每个出口。

当前配方集覆盖母星六色科技包及其主要中间品。目标可以是一个物品，也可以是一组物品。输入输出使用 Editor Extensions 永续接口。蓝图左进右出，矩形面积按去除接口列后的本体计算。

## 快速开始

在仓库根目录运行。以下命令使用 Windows PowerShell、uv 和 Python 3.12。已有项目虚拟环境时可以跳过第一行。

```powershell
uv venv --python 3.12
uv pip install -r requirements.txt -e ".[dev]"
.\.venv\Scripts\python.exe -m fbg plan --spm 14400 -o output/plan.json
```

使用标准库虚拟环境时也可以用 `py -3.12 -m venv .venv` 和 `.\.venv\Scripts\python.exe -m pip install -r requirements.txt -e ".[dev]"` 完成安装。

打开 `output/plan.json` 查看原料流量、生产步骤和面积下界。物料计算无需安装游戏或 Rust。激活虚拟环境后可将 `.\.venv\Scripts\python.exe -m fbg` 简写为 `fbg`。

| 要做的事 | 还需要什么 |
| --- | --- |
| 试排布局和布线 | Rust 编译器 `rustc`，首次生成时自动编译本地求解器 |
| 实测产量、机器负载和性能 | Factorio 太空时代、Editor Extensions 和 flib |
| 运行原生求解器测试 | Cargo |

实测环境为 Factorio 2.1.25、Editor Extensions 2.6.1 和 flib 0.17.2。默认查找 Windows Steam 安装和当前用户的 Factorio 模组目录。自定义安装可在当前终端设置环境变量。

```powershell
$env:FACTORIO_EXE = 'D:\Games\Factorio\bin\x64\factorio.exe'
$env:FACTORIO_MODS = Join-Path $env:APPDATA 'Factorio\mods'
```

模组目录需要有 `EditorExtensions_2.6.1.zip` 和 `flib_0.17.2.zip`。FBG 在 `.work/fbg/` 中使用独立配置和测试存档。设置 `FBG_HOME` 可指定运行目录。

## 生成第一张图

先用 [双物品示例](examples/duo.json) 生成每分钟各 7,200 个红瓶和绿瓶的生产线。每次生成请指定一个新的或空的输出目录。

```powershell
.\.venv\Scripts\python.exe -m fbg generate examples/duo.json -o output/duo
```

用浏览器打开 `output/duo/view.html` 检查布局，再将 `output/duo/blueprint.txt` 中的字符串导入游戏。

| 文件 | 用途 |
| --- | --- |
| `blueprint.txt` | 可导入的蓝图串 |
| `view.html`、`layout.png` | 交互布局图和静态预览 |
| `machines.csv`、`inserters.csv` | 机器负载和机械臂活动记录 |
| `validation.json` | 出口逐秒计数、实测条件和蓝图摘要 |
| `goals.json` | 可修改的生产目标与约束 |
| `replay.json` | 复现本次选中布局的详细参数 |
| `trials.json`、`frontier.json` | 尝试记录、筛选过程和候选指标 |

只有 Rust 环境时可加 `--layout-only`。离线结果标为 `unverified`，没有游戏测量报告。若搜索用尽预算仍无可行图，先查 `trials.json` 中的失败原因。

## 描述目标

单品和混合产量用 `per_min`，六色等产量可简写成 `spm`。两种写法二选一。

```json
{
  "spm": 14400,
  "constraints": {
    "max_interface_width": 78,
    "minimum_input_belts": true,
    "construction": "connected"
  },
  "optimize": [{"area": 0.02}, "interface_width", "belt_entities", "cost"]
}
```

- `constraints` 是硬条件。上例把接口边限制为 78 格，要求各固体原料使用理论最少的输入带，并由同一个机器人网络覆盖整个本体。
- `optimize` 从左到右筛选。先留下本体面积不超过当前最小值 102% 的方案，再依次比较接口边长、带类实体数量和造价指数。
- `attempts` 限制尝试次数，`keep` 限制保留的可行候选数。有限次搜索给出本次找到的最好结果，无法证明全局最优。

[六色示例](examples/science.json) 用于普通搜索。[窄版示例](examples/slender.json) 启用 32 份阵列测试，耗时明显更长。

## 复测与开发

```powershell
.\.venv\Scripts\python.exe -m fbg verify output/duo --out output/duo-recheck.json
.\.venv\Scripts\python.exe -m unittest discover -v
.\.venv\Scripts\ruff.exe check fbg tests
cargo test --locked --offline
```

每条满载绿带的目标为每秒 240 个物品。暖机结束后逐秒检查每个出口。低于满带的目标默认按整个采样区间的平均值验收，可用 `--strict` 改成逐秒检查。多份计时需同时看运行轮数和同图复测波动。
