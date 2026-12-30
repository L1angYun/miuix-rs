<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 控件交互复测

[controls.py](../tools/compose-reference/controls.py) 在 Compose Desktop 和 Rust 示例页上回放同一组输入，比较浅色、深色关键帧。两端各自命中控件、更新状态和绘制，Rust 只读取场景与事件，不用参照图绘制。固定 720 × 1563 像素、1.75 倍密度和 60 Hz 虚拟时钟。三种底栏的逐帧位移另见[底栏手势回放](GESTURES.md)。

## 在 Windows 上运行

按[桌面复测环境](DESKTOP.md#windows-上复现)准备依赖和 MiSans。在仓库根目录用 PowerShell 运行。已有对应版本的上游副本可跳过前两行。

```powershell
git clone https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout --detach 2cbbe8106ba3213f2bbd5d23015d24f99b8599cb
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

## 逐帧复测数字选择器

默认的 32 项、478 对关键帧保持独立。可选的 `--picker-dense` 在两种主题下各采集 385 帧，从第 5 帧起连续记录，包含点按、短拖、半行往返、惯性中重新抓取和双列滚动。双列场景在第 13 帧松开小时轮，第 18 帧按下分钟轮。桌面探针只有一个主指针，只覆盖两列惯性重叠的情况。

~~~powershell
python -B tools/compose-reference/controls.py --reuse --picker-dense --rust $exe
python -B tools/compose-reference/controls.py --reuse --picker-dense regrab both --output target/picker-handoff --rust $exe
~~~

`--picker-dense` 后可指定 `tap`、`drag`、`boundary`、`regrab`、`both`，省略名称时全部录制。该选项与 `--cases` 互斥，默认输出到 `target/picker-dense`。沿用同一组选项并省去 `--reuse` 可复用已校验的参照。`picker-values.tsv` 保存每帧的 Compose 选中值和语义区域。报告中的 `pickerValue` 对比该区域的像素，不能直接推断 Rust 的逻辑值。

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

上游 `2cbbe8106ba3`。SHA-256 前 12 位分别为 Rust 程序 `810a3d302c78`、Kotlin 探针 `8bbd36243ece` 和参照清单 `68b5bcf64628`。

默认 32 项、64 条轨迹、478 对关键帧，不含 `--picker-dense`。每对等权，全图 MAE 为 0.138，区域 MAE 为 0.172。全图存在差异的有 478 对，控件区域存在差异的有 475 对。控件区域逐像素相同的帧为 `light-visibility-settled`、`dark-visibility-middle`、`dark-visibility-settled`。

区域误差最高的是 `light-half-sheet-field-middle`（1.037）。全图误差最高的是 `dark-glass-dialog-early`（0.695），该帧区域误差为 0.794。

下表取各帧的 `regionMae`。峰值后标出首次达到该值的阶段。停稳取主操作松手后第 48 帧的 `settled`。面板拖动和文字输入发生在此之后。

| 场景 | 每色帧数 | 浅色峰值（阶段） | 浅色停稳 | 深色峰值（阶段） | 深色停稳 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `switch` | 5 | 0.315 `settled` | 0.315 | 0.340 `pressed` | 0.234 |
| `checkbox` | 5 | 0.636 `settled` | 0.636 | 0.593 `settled` | 0.593 |
| `search` | 5 | 0.029 `early` | 0.007 | 0.031 `early` | 0.013 |
| `search-clear` | 11 | 0.291 `typing` | 0.006 | 0.310 `floating` | 0.026 |
| `sheet-field` | 10 | 0.386 `typing` | 0.084 | 0.438 `middle` | 0.094 |
| `half-sheet-field` | 10 | 1.037 `middle` | 0.866 | 0.282 `typing` | 0.110 |
| `tabs` | 5 | 0.159 `middle` | 0.159 | 0.143 `middle` | 0.143 |
| `menu` | 10 | 0.347 `middle` | 0.058 | 0.204 `middle` | 0.054 |
| `badge` | 5 | 0.151 `early` | 0.151 | 0.154 `early` | 0.154 |
| `floating` | 5 | 0.331 `middle` | 0.130 | 0.152 `idle` | 0.102 |
| `visibility` | 5 | 0.281 `early` | 0.000 | 0.247 `early` | 0.000 |
| `slider` | 6 | 0.129 `middle` | 0.041 | 0.258 `middle` | 0.162 |
| `range` | 6 | 0.150 `middle` | 0.059 | 0.416 `middle` | 0.317 |
| `picker` | 5 | 0.236 `idle` | 0.236 | 0.224 `idle` | 0.224 |
| `picker-drag` | 6 | 0.408 `early` | 0.213 | 0.336 `early` | 0.204 |
| `dialog` | 7 | 0.545 `early` | 0.024 | 0.791 `early` | 0.027 |
| `glass-dialog` | 7 | 0.505 `early` | 0.266 | 0.794 `early` | 0.566 |
| `sheet` | 7 | 0.179 `early` | 0.169 | 0.521 `early` | 0.334 |
| `glass-sheet` | 8 | 0.363 `leaving` | 0.199 | 0.485 `early` | 0.247 |
| `half-sheet` | 7 | 0.544 `leaving` | 0.170 | 0.526 `early` | 0.279 |
| `sheet-dismiss` | 11 | 0.448 `spring` | 0.169 | 0.521 `early` | 0.334 |
| `half-sheet-rebound` | 11 | 0.287 `motion` | 0.170 | 0.526 `early` | 0.279 |
| `half-sheet-fling` | 11 | 0.631 `spring` | 0.170 | 0.526 `early` | 0.279 |
| `glass-sheet-reverse` | 12 | 0.213 `grip` | 0.199 | 0.485 `early` | 0.247 |
| `segment` | 5 | 0.137 `early` | 0.027 | 0.190 `early` | 0.074 |
| `popup` | 10 | 0.318 `middle` | 0.127 | 0.213 `middle` | 0.163 |
| `dropdown` | 7 | 0.663 `early` | 0.075 | 0.728 `early` | 0.149 |
| `glass-nav` | 5 | 0.426 `early` | 0.264 | 0.403 `early` | 0.213 |
| `glass-action` | 12 | 0.416 `entering` | 0.157 | 0.448 `entering` | 0.125 |
| `glass-search` | 5 | 0.198 `early` | 0.003 | 0.155 `early` | 0.006 |
| `preference-field` | 10 | 0.002 `idle` | 0.002 | 0.022 `idle` | 0.022 |
| `preference-disabled` | 5 | 0.002 `idle` | 0.002 | 0.035 `idle` | 0.035 |

### 菜单关闭后的回弹

`menu` 和 `popup` 在 `leaving` 与 `restored` 之间各增加三个采样点，分别记录菜单退出时、按钮回弹时和按钮回中时的画面。两种主题共增加 12 对，与旧版 466 对的均值不能直接比较。下表列出虚拟帧号、区域 MAE 和相对各自 `idle` 变化的像素数（Compose / Rust）。

| 场景与阶段 | 帧号 | 浅色 MAE | 浅色变化像素 | 深色 MAE | 深色变化像素 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `menu-handoff` | 78 | 0.01790 | 454 / 465 | 0.03105 | 454 / 465 |
| `menu-rebound` | 83 | 0.01803 | 790 / 803 | 0.03116 | 790 / 803 |
| `menu-recenter` | 91 | 0.01827 | 592 / 604 | 0.03132 | 592 / 605 |
| `popup-handoff` | 77 | 0.03389 | 91 / 91 | 0.09827 | 90 / 91 |
| `popup-rebound` | 82 | 0.03389 | 122 / 124 | 0.09828 | 122 / 124 |
| `popup-recenter` | 90 | 0.03389 | 86 / 84 | 0.09830 | 88 / 84 |

### 后续操作

下表仍用区域 MAE。面板检查松手后第 48 帧，输入框分别检查提交文字和清空后的画面。

| 阶段 | 浅色 | 深色 |
| --- | ---: | ---: |
| `glass-action-restored` | 0.198 | 0.184 |
| `sheet-dismiss-result` | 0.004 | 0.022 |
| `half-sheet-rebound-result` | 0.170 | 0.279 |
| `half-sheet-fling-result` | 0.005 | 0.022 |
| `glass-sheet-reverse-result` | 0.138 | 0.301 |
| `search-clear-filled` | 0.114 | 0.154 |
| `search-clear-cleared` | 0.006 | 0.026 |
| `sheet-field-filled` | 0.229 | 0.222 |
| `sheet-field-cleared` | 0.084 | 0.094 |
| `half-sheet-field-filled` | 0.937 | 0.194 |
| `half-sheet-field-cleared` | 0.866 | 0.110 |
| `preference-field-filled` | 0.001 | 0.021 |
| `preference-field-cleared` | 0.002 | 0.022 |

下表按 Compose / Rust 列出控件区域相对各自 `idle` 的变化像素数。禁用项的选区还包含 DNS 行。像素计数无法单独证明焦点或实际编辑值。

| 阶段 | 浅色 | 深色 |
| --- | ---: | ---: |
| `glass-action-pressed` | 12212 / 12221 | 12213 / 12221 |
| `glass-action-settled` | 0 / 0 | 0 / 0 |
| `preference-field-pressed` | 0 / 0 | 0 / 0 |
| `preference-field-early` | 39 / 39 | 39 / 39 |
| `preference-field-filled` | 1502 / 1499 | 1511 / 1508 |
| `preference-field-cleared` | 0 / 0 | 0 / 0 |
| `preference-disabled-settled` | 0 / 0 | 0 / 0 |

相对各自的 `idle`，本轮未见只有一端的区域发生变化的帧。旧版记录（上游 `45e8c6bcea42`，Rust `016f3a782964`）中，`preference-field-pressed` 的浅色和深色均为 0 / 78。

## 容易漏看的差异

- 五个底栏场景的控件区域都取底部 163 像素。切回全图检查设置行是否同时收起。Move 的示例回调为空，检查 `pressed` 到 `settled` 的按压高亮是否退回 `idle`，再看 `restored` 的导航栏。
- 拖面板时，`settled` 仅代表面板刚打开后的采样。沿 `release`、`spring`、`motion` 看到 `result`，核对半高面板短甩后是否关闭、全高面板反向松手后是否保持打开。
- 输入探针通过 Compose 编辑器语义动作和 Rust 提交事件插入单字。可比较 `filled` 和 `cleared` 的文字、标签与焦点，不覆盖系统输入法候选和预编辑。

完成比较没有像素误差门槛。若目标控件、焦点或输入值校验失败，请先看报错的场景和阶段。目录里原有的报告可能来自前一次运行。区域相对初始帧零变化可能是恢复原状，也可能漏掉了点击，应回看按下和过渡帧。虚拟采样时间不能用于推算实际帧率或输入延迟。

## 数字选择器的密集采样结果

两种主题共 770 对，逐帧统计，不计入上面的 478 对。每帧等权的整页 MAE 为 0.11289，控件区域为 0.34179。最大区域误差 0.5933 出现在 `light-picker-drag-t51`。画面中的时间读数一致也可能有字形边缘和滚轮位置差异。

另用独立录制检查读数。每个主题用 80 张校准图覆盖十个数字，随后在五条轨迹的 385 个画面中，从 Selected 行识别完整时间，与同帧 Compose 语义值核对。没有跳过未知读数或失败帧。

| 主题 | 读数相同 | 无法识别 | 滚轮位置样本 | 平均位置差 | 最大位置差 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 浅色 | 385 / 385 | 0 | 490 | 0.182 px | 1.5 px |
| 深色 | 385 / 385 | 0 | 490 | 0.202 px | 1.5 px |

位置依据数字的像素分布估读，两列同时变化时可在同一帧取得两个样本。读数检查与 `controls.py` 的图像指标分开进行。库的绑定方式、惯性滚动与重抓行为见[数字选择器](NUMBER_PICKER.md)。
