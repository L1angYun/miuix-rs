<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 控件交互复测

[controls.py](../tools/compose-reference/controls.py) 在 Compose Desktop 和 Rust 示例页上回放同一组输入，比较浅色、深色关键帧。两端各自命中控件、更新状态和绘制，Rust 只读取场景与事件，不用参照图绘制。固定 720 × 1563 像素、1.75 倍密度和 60 Hz 虚拟时钟。三种底栏的逐帧位移另见[底栏手势回放](GESTURES.md)。

## 在 Windows 上运行

按[桌面复测环境](DESKTOP.md#windows-上复现)准备依赖和 MiSans。在仓库根目录用 PowerShell 运行。已有对应版本的上游副本可跳过前两行。

```powershell
git clone https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout --detach 132b6d3571920e4207403f388d6c2a823ba7cc8f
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

`--picker-dense` 后可指定 `tap`、`drag`、`boundary`、`regrab`、`both`，省略名称时全部录制。该选项与 `--cases` 互斥，默认输出到 `target/picker-dense`。沿用同一组选项并省去 `--reuse` 可复用已校验的参照。`compose/picker-values.tsv` 保存选中值和语义区域，`rust/picker-values.tsv` 保存同帧的 Rust 选中值。`pickerValue` 中的 `match` 直接比较两端报告的时间，`mae` 只比较读数区域的像素。`pickerSelection` 汇总匹配数、总数和所有不一致的帧。旧版 Rust 仅输出 PNG 时，报告省略 Rust 读数与匹配统计。

含数字选择器的 `--rust` 新回放须生成完整的 Rust 读数表。旧版仅有 PNG 的记录可省去 `--rust` 复算图像误差，不能作为读数匹配的证据。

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

## B34 密码显隐和颜色设置

B34 使用 B33 的同一上游提交。新增的[密码框回放](../tools/compose-reference/secure_replay.py)用列表项名称定位首页及偏好页，对两种主题的真实显隐按钮依次按下和释放。每个场景取 9 帧，包括释放当帧。4 个场景均出现了正确的按钮动作，图标也按预期变化。36 对图片的密码行 MAE 为 0.18227。独立测试从空字段开始，不覆盖密码管理器和实体键盘输入。

先运行下方 B33 的位置检查和独立回放，再执行以下命令。Windows 版探针单独读取 Java 输出的 54 个位置和 10 条校验记录。第一次单独准备密码框录制工程，以后可把 `--source ../miuix-upstream` 改为 `--reuse` 并选择新目录。无需重复构建位置探针。

```powershell
python -B tools/compose-reference/secure_replay.py --source ../miuix-upstream --anchors target/anchor-report/anchors.log --rust target/release/miuix-desktop.exe --output target/secure-report --html
```

[调色演示](../desktop/src/examples/colors.rs)的预览和透明度开关排在编辑器下方。点击后在释放帧重做一次布局，下一帧开始计时。透明度滑块用轨道的物理像素宽度处理指针，保留指针的亚像素位置。浅色页面上，点击中心后透明度读数区域的跨端 MAE 由 6.10482 降至 0.02243。

浅色的两个调色页面各复测四次切换。隐藏预览时，Compose 和 Rust 在早期、中段、稳定时都向上移动 10、51、67 个像素。B33 前两个采样点只有 3、47 个像素。四次切换的 24 个内容纵向位置现已匹配。开关手柄自身仍有横向动画差异。两种主题下的 78 对截图还包括玻璃对话框，区域 MAE 从 2.40124 降到 0.21020。

| 回放 | 图片对数 | 整页 MAE | 控件区域 MAE |
| --- | ---: | ---: | ---: |
| 交互关键帧 | 478 | 0.12062 | 0.14736 |
| 边界场景 | 76 | 0.06752 | 0.14699 |
| 数字选择器 | 770 | 0.04017 | 0.01670 |
| 调色开关与玻璃对话框 | 78 | 0.16062 | 0.21020 |

## B33 关键帧与边界

使用 [Miuix 132b6d3](https://github.com/compose-miuix-ui/miuix/tree/132b6d3571920e4207403f388d6c2a823ba7cc8f) 的 Compose Desktop 示例和[同版发布程序](DESKTOP.md#b33-静态结果)，逐帧等权计算 RGB 三通道的绝对误差。表内三组单独录制。

| 回放 | 图片对数 | 整页 MAE | 控件区域 MAE |
| --- | ---: | ---: | ---: |
| 交互关键帧 | 478 | 0.12445 | 0.14952 |
| 边界场景 | 76 | 0.06947 | 0.14783 |
| 数字选择器 | 770 | 0.04176 | 0.01798 |

常规交互中的 22 个选择器读数与密集采样的 770 个读数分别全部吻合。普通偏好输入与新增密码输入都有名为 `Disabled` 的行，录制器按语义子树区分两者。

### 显隐与颜色读数

[位置检查](../tools/compose-reference/control_anchors.py)在上游两种主题的五个页面检查 54 个位置。[独立回放](../tools/compose-reference/anchor_replay.py)比较 78 对截图，覆盖两种调色页面和玻璃对话框。首页和偏好页的密码控件在本轮只记录了上游位置。上游探针和回放须使用同一套工具生成的构建。

```powershell
python -B tools/compose-reference/control_anchors.py --source ../miuix-upstream
python -B tools/compose-reference/anchor_replay.py --rust target/release/miuix-desktop.exe --output target/anchor-report --html
```

分别切换预览和透明度滑块后，标题每次移动 67 像素，开关状态与上游吻合。两端各自的 HEX 和透明度文字在开关切换中保持不变。两端之间的读数仍有差异，例如一次居中点击的透明度在上游为 0.502，在 Rust 中为 0.498。截图保留完整页面。文字稳定性单独在每行中心取样，以免混入卡片的顶边。

## B28 关键帧与边界

本轮对照 [3834c4f](https://github.com/compose-miuix-ui/miuix/tree/3834c4f779a2009968786870632f47cd2d7748b3)，Rust 程序为 `433826430b98`。相对 B27，重新录制的 1,324 张参照图中有 30 张设置页的构建号文字变化。下表最后一列是每一版相对各自锁定参照的整页误差变化。

| 采样 | 帧数 | 整页平均 MAE | 控件区域平均 MAE | 整页误差下降 / 持平 / 上升 |
| --- | ---: | ---: | ---: | --- |
| 交互关键帧 | 478 | 0.12717 | 0.14974 | 466 / 1 / 11 |
| 边界场景 | 76 | 0.06890 | 0.14783 | 76 / 0 / 0 |
| 数字选择器 | 770 | 0.04176 | 0.01798 | 770 / 0 / 0 |

- 关键帧的控件区域有 438 帧误差下降、24 帧持平、16 帧升高。最大增量为浅色导航显隐初段的 0.00392。浅色浮栏相关的六个静止或按压帧，区域内最大通道差从 27 增至 32，仍需查边缘采样。
- 主题色条的 12 帧圆心横坐标吻合。数字选择器 770 帧的选值均相同，区域误差逐帧降低，区域最大通道差由 122 降到 71。[纹理记录](../tools/PICKER_BUDGET.md)区分整张分配和局部更新。
- [滑块边界](../tools/compose-reference/SLIDER_BOUNDARY.md)的 13 条回调记录逐位相同。另测 844 对滑块关键帧，区域 MAE 为 0.14899，滑块中心的平均绝对偏差为 0.01154 像素，最大为 0.07447 像素。这些读数是从像素覆盖率反推的位置。

## B27 关键帧与边界

用 [40b062d](https://github.com/compose-miuix-ui/miuix/tree/40b062d86f0d8708cf16680ce57e3360e1f5f420) 重新录制，参照图与 B26 的 1,324 张 PNG 均逐字节相同。Rust 程序为 `24b1a0274780`。

| 采样 | 帧数 | 整页平均 MAE | 控件区域平均 MAE | 整页误差下降 / 持平 / 上升 |
| --- | ---: | ---: | ---: | --- |
| 交互关键帧 | 478 | 0.13036 | 0.15710 | 474 / 4 / 0 |
| 边界场景 | 76 | 0.08091 | 0.17530 | 76 / 0 / 0 |
| 数字选择器 | 770 | 0.06848 | 0.13732 | 770 / 0 / 0 |

单看控件区域，478 帧中 309 帧误差下降，153 帧持平，16 帧升高。后者分布于菜单 3 帧、分段控件 3 帧和玻璃组件 10 帧，最大增量约 0.00026。浅色范围滑块中途一帧的最大单通道差由 45 增至 51。数字选择器的选值 770 帧一致，局部平均误差持平。整页变化也包含控件以外的文本。

另测 844 对滑块关键帧。控件区域平均 MAE 为 0.14921，滑块中心的平均绝对偏差 0.01154 像素，最大偏差 0.07447 像素。平均值和极值分开看，中心位置的最坏偏差较 B26 略有增大。另用 4 个竖向滑块场景检查临界点，两端各推进 408 帧，14 处读数全部一致。

## B26 关键帧与边界

重新录制 [cc064ac](https://github.com/compose-miuix-ui/miuix/tree/cc064acc8e113b3d131ca4c9cef78c5b6bc223c2)，Rust 程序摘要前 12 位为 `340a8b3c939b`。每对图等权，各组有重叠。

| 采样 | 对数 | 参照清单前 12 位 | 整页 MAE | 区域 MAE |
| --- | ---: | --- | ---: | ---: |
| 默认 | 478 | `eb6febc345c6` | 0.13114 | 0.15826 |
| 数字选择器 | 770 | `bd45f2ada2be` | 0.06853 | 0.13732 |
| 边界 | 76 | `40ba014ab9a3` | 0.08098 | 0.17535 |

对比 B25 各自配对的成绩，默认组 201 帧区域误差降低、265 帧不变、12 帧上升。最大增量 0.00057，出现在浅色玻璃搜索框的入场初期。边界组 48 帧改善、28 帧不变。开关回拖的 48 个滑块圆心都重合，41 帧轨道取色相同，其余 7 帧最大通道差为 1。

数字选择器逐行按实际像素高度定位，770 帧选值全部一致，每一帧的区域 MAE 都下降。区域内最坏的单通道偏差从 174 降至 122，但仍有 79 帧的单通道峰值比各自的 B25 帧高。另比较 4,338 行数字，行重心绝对误差均值由 0.254 降至 0.047 像素。对 843 组三连帧比较重心位移的变化量，两端差值的绝对值均值由 0.543 降至 0.035 像素。这个指标只衡量与参照动作的差距。

[角标独立采样](../tools/compose-reference/BADGES.md)采用同一套 MiSans。通用角标 45 组尺寸与位置一致，39 组墨迹范围与计数一致，31 组覆盖掩码逐像素相同。玻璃底栏 36 组的栏体尺寸、首尾角标矩形全部相同。普通角标仍有字形覆盖差异。

## B25 关键帧与边界

使用 [41c8573](https://github.com/compose-miuix-ui/miuix/tree/41c857342915a4e418bf5b10509eb60c661af080) 重新录制，Rust 程序摘要前 12 位为 `26d2fc324d01`。每对同权，三组场景有交集。

| 采样 | 对数 | 参照清单前 12 位 | 整页 MAE | 区域 MAE |
| --- | ---: | --- | ---: | ---: |
| 默认 | 478 | `c0ad6ef73fe3` | 0.13198 | 0.16189 |
| 数字选择器 | 770 | `825ad7aa823a` | 0.08015 | 0.18710 |
| 边界 | 76 | `33008fb5aee2` | 0.08172 | 0.23482 |

与 B24 各自的配对结果相比，默认组 70 帧区域 MAE 下降，408 帧不变。开关回拖的 48 个圆心均重合。轨道取色有 19 帧完全一致、45 帧最大通道差不超过 1，峰值从 21 降至 2。数字选择器 770 帧的选值全部一致，仍能看到移动时相邻数字的字形偏差。半屏面板在上层弹窗打开期间保留下层选项，遮罩阻止继续点击。

## B24 关键帧与边界

Rust 程序、Kotlin 探针和计分脚本 `controls.py`、`control_compare.py` 的 SHA-256 前 12 位依次是 `4f219c363742`、`eba472730e60`、`d0f2448ef67e`、`ff7d37e12c2a`。下表按图片对等权计算整页和指定区域的 RGB 平均绝对误差。各组有交叉，不相加。

| 采样 | 对数 | 参照清单前 12 位 | B23 整页 | B24 整页 | B23 区域 | B24 区域 |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| 默认 | 478 | `867bd1a094a7` | 0.13784 | 0.13745 | 0.17110 | 0.17052 |
| 数字选择器 | 770 | `f9fdf487e497` | 0.11289 | 0.11289 | 0.34179 | 0.34179 |
| 边界 | 76 | `a4d448b94a2e` | 0.14080 | 0.09542 | 1.53661 | 0.52460 |
| 搜索编辑与退出 | 34 | `97c3dbe43274` | 0.08323 | 0.05849 | 0.09666 | 0.09666 |
| 搜索密集采样 | 132 | `282324ac5ff8` | 0.17396 | 0.09196 | 0.13236 | 0.13236 |

数字选择器的选中结果在默认组 22 帧、密集组 770 帧都匹配，独立读数也识别出全部 770 个选中值。滚轮位置仍有偏差。滑块的 844 对采样都能定位圆心，最大偏差 0.064 像素以内。另有 178 对滑块检查和 14 个竖向步进临界点读数通过。

### 复测开关、色相和半屏面板

已有参照副本和 `$exe` 后运行以下命令。同一录制测试其他程序时，将 `compose` 子目录复制到新输出目录。

```powershell
python -B tools/compose-reference/controls.py --boundary --reuse --output target/boundary --rust $exe --html target/boundary/index.html
python -B tools/compose-reference/switch_readback.py target/boundary --exe $exe --tsv target/boundary/thumb.tsv
```

- 鼠标把开关拉过一半再回拖，松手时保留 18 或 19 个物理像素的位移。前者回到关，后者留在开。两种主题 48 帧的圆心横坐标全匹配，轨道取样色完全相同的有 14 帧。脚本会核验清单和程序摘要，无法识别圆心时单独报错。
- 色相条把鼠标操作与键盘焦点提示分开。色相区平均误差从 0.9672 降至 0.3979，浅色、深色结束帧分别为 0.2159 和 0.2345。
- 半屏面板的 32 对关键帧包括拦截遮罩点击、取消关闭、再次展开和恢复允许关闭。结束时遮罩与面板均消失，过程中的阴影和遮罩色仍有差异。

### 退出搜索时的开关

搜索期间暂时禁止首页响应点击，开关保留启用色。132 对截图中另取 108 对测量开关，轨道取色相同的样本从 23 增至 108，开关区域的平均误差从 19.24177 降至 0.42859。第 164 帧的浅色从 `#C2D9FF` 恢复为 `#3482FF`，深色从 `#253E64` 恢复为 `#277AF7`，与 Compose 的取色相同。此处看的是正文，表格中的搜索区域只覆盖上部。清除输入后，两端插入光标的闪烁时序仍有差异。

## 关键帧实测

B23 采用上游 `2cbbe8106ba3`。SHA-256 前 12 位分别为 Rust 程序 `53f5d05e0874`、Kotlin 探针 `eba472730e60` 和参照清单 `867bd1a094a7`。

三个数据组的 Rust 程序指纹一致，已与指定的可执行文件逐字节计算的 SHA-256 核对。本次复核使用 `controls.py` `b4ecc3b2fd60` 和 `control_compare.py` `ff7d37e12c2a`。下表列出 SHA-256 前 12 位。计分脚本按上述顺序列出，未记录时无法从复核工具推断原版本。

| 数据组 | Compose 清单 | Rust 清单 | 生成指标时的计分脚本 |
| --- | --- | --- | --- |
| 默认关键帧 | `867bd1a094a7` | `9b94fb9c8d8e` | `b4ecc3b2fd60` / `ff7d37e12c2a` |
| 数字选择器逐帧 | `f9fdf487e497` | `88497d48cebe` | `b4ecc3b2fd60` / `ff7d37e12c2a` |
| 玻璃搜索编辑 | `97c3dbe43274` | `eb70678b83fe` | `b4ecc3b2fd60` / `ff7d37e12c2a` |

默认 32 项、64 条轨迹、478 对关键帧，不含 `--picker-dense`。每对等权，全图 MAE 为 0.138，区域 MAE 为 0.171。全图存在差异的有 478 对，控件区域存在差异的有 475 对。控件区域逐像素相同的帧为 `light-visibility-settled`、`dark-visibility-middle`、`dark-visibility-settled`。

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
| `slider` | 6 | 0.041 `settled` | 0.041 | 0.246 `pressed` | 0.162 |
| `range` | 6 | 0.083 `pressed` | 0.059 | 0.317 `settled` | 0.317 |
| `picker` | 5 | 0.236 `idle` | 0.236 | 0.224 `idle` | 0.224 |
| `picker-drag` | 6 | 0.408 `early` | 0.213 | 0.336 `early` | 0.204 |
| `dialog` | 7 | 0.545 `early` | 0.024 | 0.791 `early` | 0.027 |
| `glass-dialog` | 7 | 0.505 `early` | 0.266 | 0.794 `early` | 0.566 |
| `sheet` | 7 | 0.179 `early` | 0.169 | 0.521 `early` | 0.334 |
| `glass-sheet` | 8 | 0.363 `leaving` | 0.199 | 0.484 `early` | 0.243 |
| `half-sheet` | 7 | 0.544 `leaving` | 0.172 | 0.525 `early` | 0.278 |
| `sheet-dismiss` | 11 | 0.448 `spring` | 0.169 | 0.521 `early` | 0.334 |
| `half-sheet-rebound` | 11 | 0.288 `motion` | 0.172 | 0.525 `early` | 0.278 |
| `half-sheet-fling` | 11 | 0.631 `spring` | 0.172 | 0.525 `early` | 0.278 |
| `glass-sheet-reverse` | 12 | 0.199 `settled` | 0.199 | 0.484 `early` | 0.243 |
| `segment` | 5 | 0.137 `early` | 0.027 | 0.190 `early` | 0.074 |
| `popup` | 10 | 0.318 `middle` | 0.127 | 0.213 `middle` | 0.163 |
| `dropdown` | 7 | 0.663 `early` | 0.075 | 0.728 `early` | 0.149 |
| `glass-nav` | 5 | 0.426 `early` | 0.264 | 0.403 `early` | 0.213 |
| `glass-action` | 12 | 0.416 `entering` | 0.157 | 0.449 `entering` | 0.125 |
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
| `glass-action-restored` | 0.198 | 0.185 |
| `sheet-dismiss-result` | 0.004 | 0.022 |
| `half-sheet-rebound-result` | 0.172 | 0.278 |
| `half-sheet-fling-result` | 0.005 | 0.022 |
| `glass-sheet-reverse-result` | 0.137 | 0.298 |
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

### 数字选择器的关键帧读数

两端时间读数相同的有 22 / 22 对，不同的有 0 对。读数区域逐像素相同的有 0 对。下表按主题和轨迹统计，末帧时间按 Compose / Rust 排列。区域峰值取滚轮区域，读数 MAE 取时间文字区域的均值。

| 轨迹 | 主题 | 首末帧 | 读数相同 | 末帧时间 | 区域峰值（帧号） | 读数 MAE |
| --- | --- | ---: | ---: | --- | ---: | ---: |
| `picker` | 浅色 | 5–57 | 5 / 5 | 16∶30 / 16∶30 | 0.23573（5）| 0.00448 |
| `picker` | 深色 | 5–57 | 5 / 5 | 16∶30 / 16∶30 | 0.22438（5）| 0.03306 |
| `picker-drag` | 浅色 | 5–62 | 6 / 6 | 18∶30 / 18∶30 | 0.40755（17）| 0.00448 |
| `picker-drag` | 深色 | 5–62 | 6 / 6 | 18∶30 / 18∶30 | 0.33564（17）| 0.03329 |

## 容易漏看的差异

- 五个底栏场景的控件区域都取底部 163 像素。切回全图检查设置行是否同时收起。Move 的示例回调为空，检查 `pressed` 到 `settled` 的按压高亮是否退回 `idle`，再看 `restored` 的导航栏。
- 拖面板时，`settled` 仅代表面板刚打开后的采样。沿 `release`、`spring`、`motion` 看到 `result`，核对半高面板短甩后是否关闭、全高面板反向松手后是否保持打开。
- 输入探针通过 Compose 编辑器语义动作和 Rust 提交事件插入单字。可比较 `filled` 和 `cleared` 的文字、标签与焦点，不覆盖系统输入法候选和预编辑。

完成比较没有像素误差门槛。若目标控件、焦点或输入值校验失败，请先看报错的场景和阶段。目录里原有的报告可能来自前一次运行。区域相对初始帧零变化可能是恢复原状，也可能漏掉了点击，应回看按下和过渡帧。虚拟采样时间不能用于推算实际帧率或输入延迟。

## 数字选择器的密集采样结果

单独统计 5 项、10 条轨迹、770 对逐帧截图，使用上文相同的上游、探针和 Rust 程序，不计入默认的 478 对关键帧。参照清单 SHA-256 前 12 位为 `f9fdf487e497`。每帧等权，全图 MAE 为 0.11289，控件区域 MAE 为 0.34179。全图有差异的有 770 对，区域有差异的有 770 对。最大区域 MAE 为 0.59327，出现在 `light-picker-drag-t51`。

两端时间读数相同的有 770 / 770 对，不同的有 0 对。读数区域逐像素相同的有 0 对。下表按主题和轨迹统计，末帧时间按 Compose / Rust 排列。区域峰值取滚轮区域，读数 MAE 取时间文字区域的均值。

| 轨迹 | 主题 | 首末帧 | 读数相同 | 末帧时间 | 区域峰值（帧号） | 读数 MAE |
| --- | --- | ---: | ---: | --- | ---: | ---: |
| `picker-tap` | 浅色 | 5–57 | 53 / 53 | 16∶30 / 16∶30 | 0.23573（5）| 0.00448 |
| `picker-tap` | 深色 | 5–57 | 53 / 53 | 16∶30 / 16∶30 | 0.22438（5）| 0.03306 |
| `picker-drag` | 浅色 | 5–62 | 58 / 58 | 18∶30 / 18∶30 | 0.59327（51）| 0.00452 |
| `picker-drag` | 深色 | 5–62 | 58 / 58 | 18∶30 / 18∶30 | 0.48787（51）| 0.03356 |
| `picker-boundary` | 浅色 | 5–84 | 80 / 80 | 15∶30 / 15∶30 | 0.54327（45）| 0.00478 |
| `picker-boundary` | 深色 | 5–84 | 80 / 80 | 15∶30 / 15∶30 | 0.45633（45）| 0.03321 |
| `picker-regrab` | 浅色 | 5–93 | 89 / 89 | 21∶30 / 21∶30 | 0.57585（42）| 0.00477 |
| `picker-regrab` | 深色 | 5–93 | 89 / 89 | 21∶30 / 21∶30 | 0.47533（42）| 0.03339 |
| `picker-both` | 浅色 | 5–109 | 105 / 105 | 04∶18 / 04∶18 | 0.57452（45）| 0.00446 |
| `picker-both` | 深色 | 5–109 | 105 / 105 | 04∶18 / 04∶18 | 0.47663（26）| 0.03393 |

### B22 独立图像核验（历史）

以下为 B22 的历史记录（Rust `810a3d302c78`）。当时 Rust 录制仅保存 PNG，时间通过校准图识别，位置按数字像素分布估读。这些样本不参与本次双端选中值统计。

两种主题共 770 对，逐帧统计，不计入上面的 478 对。每帧等权的整页 MAE 为 0.11289，控件区域为 0.34179。最大区域误差 0.5933 出现在 `light-picker-drag-t51`。画面中的时间读数一致也可能有字形边缘和滚轮位置差异。

另用独立录制检查读数。每个主题用 80 张校准图覆盖十个数字，随后在五条轨迹的 385 个画面中，从 Selected 行识别完整时间，与同帧 Compose 语义值核对。没有跳过未知读数或失败帧。

| 主题 | 读数相同 | 无法识别 | 滚轮位置样本 | 平均位置差 | 最大位置差 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 浅色 | 385 / 385 | 0 | 490 | 0.182 px | 1.5 px |
| 深色 | 385 / 385 | 0 | 490 | 0.202 px | 1.5 px |

位置依据数字的像素分布估读，两列同时变化时可在同一帧取得两个样本。读数检查与 `controls.py` 的图像指标分开进行。库的绑定方式、惯性滚动与重抓行为见[数字选择器](NUMBER_PICKER.md)。

## 玻璃搜索编辑与退出（独立轨迹）

独立回放两种主题，每种 17 帧，共 34 对，不计入默认关键帧或选择器逐帧统计。展开玻璃搜索后提交“米”，依次点击清除和取消。第 139 帧松开取消按钮，第 187 帧检查恢复。区域覆盖原图顶部 720 × 700 像素。退出后的焦点没有单独验证。

参照清单 SHA-256 前 12 位为 `97c3dbe43274`。每帧等权，全图 MAE 为 0.08323，控件区域 MAE 为 0.09666。全图有差异的有 34 对，区域有差异的有 34 对。最大区域 MAE 为 0.44619，出现在 `dark-glass-search-edit-tail`。

| 阶段 | 帧号 | 浅色区域 MAE | 深色区域 MAE |
| --- | ---: | ---: | ---: |
| `idle` | 5 | 0.05393 | 0.12281 |
| `pressed` | 8 | 0.05422 | 0.13160 |
| `early` | 12 | 0.19823 | 0.15499 |
| `middle` | 18 | 0.04082 | 0.13703 |
| `settled` | 57 | 0.00315 | 0.00601 |
| `typing` | 62 | 0.05811 | 0.05634 |
| `filled` | 95 | 0.02702 | 0.02781 |
| `cleardown` | 98 | 0.03130 | 0.03285 |
| `deleting` | 102 | 0.01080 | 0.01308 |
| `cleared` | 135 | 0.03412 | 0.03460 |
| `canceldown` | 138 | 0.11633 | 0.10175 |
| `release` | 139 | 0.00315 | 0.00601 |
| `closing` | 142 | 0.01907 | 0.11285 |
| `leaving` | 145 | 0.11923 | 0.05400 |
| `retreat` | 148 | 0.33783 | 0.27256 |
| `tail` | 154 | 0.29188 | 0.44619 |
| `restored` | 187 | 0.05393 | 0.12281 |


### 取消按钮拖离和焦点

另取相同页面和时钟，浅色、深色各 19 对。第 59 帧提交“米”，65 帧采样，67 帧按下取消按钮，68 帧垂直下移 210 像素，69 帧松手。Compose Desktop 的独立语义探针在第 67 帧已经读到失焦，95 帧查询仍为“米”。此时顶部 720 × 700 像素的 MAE 分别为 0.02702 和 0.02781。随后点按清空，第 135 帧两端为空且恢复输入。第 139 帧正常取消，187 帧两端的正文区域均恢复到各自的初始画面。

[搜索层](../src/glass_search.rs)在按下取消时释放查询焦点，完整点击才关闭。Rust 的[回放检查](../desktop/src/demo/bar_snapshots/replay/controls.rs)逐帧更新输入法位置，避免把上一次捕获后的旧位置误判为当前焦点。键盘候选窗和系统级返回事件没有在这组轨迹里测量。

### 色相与读数

从 ColorPicker 初始状态按下色相轨道，将指针从 (419, 258) 拖到 (240, 258)。在第 5、8、11、15、21 和 60 帧分别比较明暗两套主题。第 60 帧深色样本两端读数均为 `#5BF727`、`91, 247, 39, 1.0` 和 `105°, 93%, 56%`。Rust 在松手后保留了额外的蓝色焦点框。该帧色相区域 MAE 为 8.627，三行读数区域均低于 0.04。这 12 对独立样本未计入默认控件集。
