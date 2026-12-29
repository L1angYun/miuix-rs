<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 控件交互复测

[controls.py](../tools/compose-reference/controls.py) 在 Compose Desktop 和 Rust 示例页上回放同一组输入，比较浅色、深色关键帧。两端各自命中控件、更新状态和绘制，Rust 只读取场景与事件，不用参照图绘制。固定 720 × 1563 像素、1.75 倍密度和 60 Hz 虚拟时钟。三种底栏的逐帧位移另见[底栏手势回放](GESTURES.md)。

## 在 Windows 上运行

按[桌面复测环境](DESKTOP.md#windows-上复现)准备依赖和 MiSans。在仓库根目录用 PowerShell 运行。已有对应版本的上游副本可跳过前两行。

```powershell
git clone https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout --detach 45e8c6bcea4263327036d525492ff8d17d427ece
cargo build --release --locked -p miuix-desktop
$exe = 'target/release/miuix-desktop.exe'
python -B tools/compose-reference/controls.py --source ../miuix-upstream --rust $exe --html target/controls/index.html
```

首次用 `--source` 准备独立的 Kotlin 副本。已有匹配副本时改用 `--reuse`，仍会重录 Compose。可用 `--gradle` 指定 Gradle 程序，缓存齐全时可加 `--offline`。单独复测底栏或输入偏好时，各用一个输出目录。

```powershell
python -B tools/compose-reference/controls.py --reuse --cases badge floating visibility glass-nav glass-action --output target/control-bars --rust $exe --html target/control-bars/index.html
python -B tools/compose-reference/controls.py --reuse --cases preference-field preference-disabled --output target/control-fields --rust $exe --html target/control-fields/index.html
```

重跑同一组场景时，沿用相同的 `--cases` 和 `--output`。省去 `--source` 和 `--reuse` 可用原参照重跑 Rust，再省去 `--rust` 则只校验已有记录并重算报告。仅录参照时保留 `--source` 或 `--reuse`，省去 `--rust` 和 `--html`。

## 选择场景

`--cases` 后用空格分隔，默认运行全部 32 项。每项都录两种主题。

| 场景 | 核对内容 |
| --- | --- |
| `switch` `checkbox` `search` `tabs` `menu` | 首页开关、勾选、搜索展开、标签切换和菜单开合 |
| `badge` `floating` `visibility` | 设置页切换角标、悬浮或贴底、底栏显隐 |
| `glass-nav` `glass-action` | 玻璃导航项选中，滚动后切到操作栏、按住 Move 再松开、恢复导航栏 |
| `slider` `range` `picker` `picker-drag` | 单值和范围滑块拖动，数字选择器点按对照与拖动 |
| `dialog` `glass-dialog` `sheet` `glass-sheet` `half-sheet` | 弹窗和面板开合，全高玻璃面板还会重选 Featured 再点关闭 |
| `sheet-dismiss` `half-sheet-rebound` | 下拉后停顿，检查关闭和短拉回弹 |
| `half-sheet-fling` `glass-sheet-reverse` | 短距离加速下甩、长距离下拉后反向松手 |
| `segment` `popup` `dropdown` `glass-search` | 玻璃分段选择、弹出菜单、下拉菜单和搜索 |
| `search-clear` `sheet-field` `half-sheet-field` | 点击聚焦、提交“米”，搜索框点清除，面板输入框按退格 |
| `preference-field` | 在 Preferences 页点击 Router，提交“米”再退格，检查焦点、光标和占位文字 |
| `preference-disabled` | 点击 Disabled，检查是否保持原值 Text 且未获焦，同时对照 DNS 长标题的折行和输入区宽度 |

两条偏好轨迹先将同一列表定位到 `textFieldPreference`，再通过鼠标点击控件。前一条的选区覆盖 Router 行，后一条覆盖 DNS 和 Disabled 两行。定位过程只用于准备起始画面，不评估从页首滚动到此处的动效。

## 读报告

默认目录 `target/controls` 下，`compose/scenes.tsv` 记录起始页和路由，各场景 TSV 记录事件与采样时刻。`compose/`、`rust/` 保存同名 PNG 和各自的 `manifest.json`。比较前校验文件和 SHA-256，Rust 清单还记录程序指纹和参照清单摘要。

打开 `--html` 指定的离线文件。选主题、场景和阶段，滑杆按采样顺序切换，间隔不等。用 Tab 聚焦预览后，← 和 → 切换阶段，Home 和 End 跳到首尾，1 至 4 依次选并排、叠图、Compose、Rust。叠图可调 Rust 不透明度。取消“只看控件区域”看全图。

`metrics.json` 的 `frames` 给出采样帧号。`items` 中 `mae` 和 `regionMae` 分别是全图和区域的 RGB 通道平均绝对误差，范围 0 至 255。区域含左上边界，排除右下边界。任一通道不同即计一个差异像素。`regionFromIdle` 先分别减去各端自己的 `idle`，再比较区域内的变化量。统计取自原图，忽略透明度。

## 关键帧实测

上游 `45e8c6bcea42`，Rust 程序 SHA-256 前 12 位 `016f3a782964`。共 32 项、64 条轨迹、466 组关键帧。每组等权，全图 MAE 为 0.174，区域 MAE 为 0.208。全图存在差异的有 466 组，控件区域存在差异的有 463 组。

区域误差最高的是 `light-half-sheet-field-middle`（1.038）。全图误差最高的是 `light-glass-search-early`（0.879），该帧区域误差为 0.844。

下表取各帧的 `regionMae`。峰值后标出首次达到该值的阶段。停稳取主操作松手后第 48 帧的 `settled`。面板拖动和文字输入发生在此之后。

| 场景 | 每色帧数 | 浅色峰值（阶段） | 浅色停稳 | 深色峰值（阶段） | 深色停稳 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `switch` | 5 | 0.315 `settled` | 0.315 | 0.340 `pressed` | 0.234 |
| `checkbox` | 5 | 0.636 `settled` | 0.636 | 0.593 `settled` | 0.593 |
| `search` | 5 | 0.191 `early` | 0.008 | 0.205 `early` | 0.014 |
| `search-clear` | 11 | 0.424 `early` | 0.007 | 0.459 `early` | 0.026 |
| `sheet-field` | 10 | 0.386 `typing` | 0.084 | 0.438 `middle` | 0.094 |
| `half-sheet-field` | 10 | 1.038 `middle` | 0.866 | 0.291 `typing` | 0.119 |
| `tabs` | 5 | 0.164 `middle` | 0.164 | 0.146 `middle` | 0.146 |
| `menu` | 7 | 0.342 `middle` | 0.074 | 0.203 `middle` | 0.066 |
| `badge` | 5 | 0.157 `early` | 0.157 | 0.162 `early` | 0.162 |
| `floating` | 5 | 0.333 `middle` | 0.133 | 0.159 `idle` | 0.105 |
| `visibility` | 5 | 0.288 `early` | 0.000 | 0.252 `early` | 0.000 |
| `slider` | 6 | 0.129 `middle` | 0.041 | 0.258 `middle` | 0.163 |
| `range` | 6 | 0.151 `middle` | 0.060 | 0.417 `middle` | 0.318 |
| `picker` | 5 | 0.236 `idle` | 0.236 | 0.224 `idle` | 0.224 |
| `picker-drag` | 6 | 0.797 `middle` | 0.213 | 0.671 `middle` | 0.204 |
| `dialog` | 7 | 0.548 `early` | 0.028 | 0.792 `early` | 0.028 |
| `glass-dialog` | 7 | 0.509 `early` | 0.268 | 0.796 `early` | 0.572 |
| `sheet` | 7 | 0.260 `settled` | 0.260 | 0.553 `leaving` | 0.411 |
| `glass-sheet` | 8 | 0.379 `leaving` | 0.213 | 0.497 `early` | 0.255 |
| `half-sheet` | 7 | 0.656 `leaving` | 0.273 | 0.592 `early` | 0.376 |
| `sheet-dismiss` | 11 | 0.848 `spring` | 0.260 | 0.699 `spring` | 0.411 |
| `half-sheet-rebound` | 11 | 0.409 `motion` | 0.273 | 0.592 `early` | 0.376 |
| `half-sheet-fling` | 11 | 0.750 `spring` | 0.273 | 0.592 `early` | 0.376 |
| `glass-sheet-reverse` | 12 | 0.222 `grip` | 0.213 | 0.497 `early` | 0.255 |
| `segment` | 5 | 0.140 `early` | 0.030 | 0.192 `early` | 0.077 |
| `popup` | 7 | 0.399 `middle` | 0.203 | 0.617 `middle` | 0.226 |
| `dropdown` | 7 | 0.667 `early` | 0.084 | 0.731 `early` | 0.156 |
| `glass-nav` | 5 | 0.374 `early` | 0.267 | 0.459 `early` | 0.216 |
| `glass-action` | 12 | 0.417 `entering` | 0.162 | 0.450 `entering` | 0.130 |
| `glass-search` | 5 | 0.844 `early` | 0.003 | 0.739 `early` | 0.006 |
| `preference-field` | 10 | 0.330 `typing` | 0.004 | 0.278 `typing` | 0.023 |
| `preference-disabled` | 5 | 0.039 `idle` | 0.039 | 0.068 `idle` | 0.068 |

### 后续操作

下表仍用区域 MAE。面板检查松手后第 48 帧，输入框分别检查提交文字和清空后的画面。

| 阶段 | 浅色 | 深色 |
| --- | ---: | ---: |
| `glass-action-restored` | 0.202 | 0.187 |
| `sheet-dismiss-result` | 0.006 | 0.024 |
| `half-sheet-rebound-result` | 0.273 | 0.376 |
| `half-sheet-fling-result` | 0.007 | 0.024 |
| `glass-sheet-reverse-result` | 0.154 | 0.306 |
| `search-clear-filled` | 0.115 | 0.155 |
| `search-clear-cleared` | 0.007 | 0.026 |
| `sheet-field-filled` | 0.229 | 0.222 |
| `sheet-field-cleared` | 0.084 | 0.094 |
| `half-sheet-field-filled` | 0.938 | 0.203 |
| `half-sheet-field-cleared` | 0.866 | 0.119 |
| `preference-field-filled` | 0.287 | 0.239 |
| `preference-field-cleared` | 0.004 | 0.023 |

下表按 Compose / Rust 列出控件区域相对各自 `idle` 的变化像素数。禁用项的选区还包含 DNS 行。像素计数无法单独证明焦点或实际编辑值。

| 阶段 | 浅色 | 深色 |
| --- | ---: | ---: |
| `glass-action-pressed` | 12212 / 12221 | 12213 / 12221 |
| `glass-action-settled` | 0 / 0 | 0 / 0 |
| `preference-field-pressed` | 0 / 78 | 0 / 78 |
| `preference-field-filled` | 1502 / 1514 | 1511 / 1515 |
| `preference-field-cleared` | 0 / 0 | 0 / 0 |
| `preference-disabled-settled` | 0 / 0 | 0 / 0 |

只有一端的区域发生变化的帧有 `light-preference-field-pressed`、`dark-preference-field-pressed`。

## 容易漏看的差异

- 五个底栏场景的控件区域都取底部 163 像素。切回全图检查设置行是否同时收起。Move 的示例回调为空，检查 `pressed` 到 `settled` 的按压高亮是否退回 `idle`，再看 `restored` 的导航栏。
- 拖面板时，`settled` 仅代表面板刚打开后的采样。沿 `release`、`spring`、`motion` 看到 `result`，核对半高面板短甩后是否关闭、全高面板反向松手后是否保持打开。
- 输入探针通过 Compose 编辑器语义动作和 Rust 提交事件插入单字。可比较 `filled` 和 `cleared` 的文字、标签与焦点，不覆盖系统输入法候选和预编辑。

完成比较没有像素误差门槛。若目标控件、焦点或输入值校验失败，请先看报错的场景和阶段。目录里原有的报告可能来自前一次运行。区域相对初始帧零变化可能是恢复原状，也可能漏掉了点击，应回看按下和过渡帧。虚拟采样时间不能用于推算实际帧率或输入延迟。
