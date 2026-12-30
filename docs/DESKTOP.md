# Kotlin 和 Rust 桌面对照

B23 的静态对照以 [Compose Desktop 示例 2cbbe81](https://github.com/compose-miuix-ui/miuix/tree/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb) 为准。12 组测试覆盖 26 个页面，按浅色和深色分别对照，共 274 对 PNG。每对包含同尺寸、同帧号的 Kotlin 和 Rust 原图。两端均不预留手机状态栏和手势区。[手机 README 截图](PORTING.md#截图比较)、[底栏手势回放](GESTURES.md)和[绘制性能](PERFORMANCE.md)单独统计。

## B23 静态结果

Rust 程序的 SHA-256 为 `53f5d05e0874a1e5cac79f17510ec619726035c3eda5c6d127517a74dcafe9a1`。下表按 8 位 RGB 计算平均绝对误差（MAE），范围为 0 到 255。每对图的整页 MAE 等于三通道绝对差之和除以（宽 × 高 × 3）。按图片对平均时，每对同权。按像素平均时，所有图的绝对差总和除以像素总数的 3 倍。各项均用未舍入的数据汇总。

末两列按像素总数统计。任一通道不同即计为差异像素，任一通道绝对差大于 16 即计入最后一列。每个像素在同一列最多计一次。

| 整页样本 | 图片对数 | 像素总数 | 每对同权 MAE | 每像素同权 MAE | 差异像素占比 | 通道差超过 16 的像素占比 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 全部 | 274 | 233,380,752 | 0.20550 | 0.24170 | 4.8911% | 0.2751% |
| 排除关于和第三方许可 | 260 | 219,589,584 | 0.05885 | 0.05662 | 3.7869% | 0.0484% |
| 再排除设置 | 248 | 208,049,136 | 0.05806 | 0.05548 | 3.9206% | 0.0467% |

两端的[关于页](../desktop/src/settings/about.rs)显示各自的项目名称和版本（12 对），[第三方许可页](../desktop/src/settings/licenses.rs)列出的依赖也不同（2 对）。[设置页标题](../desktop/src/demo/header.rs)显示各自的版本（12 对）。表中后两行按页面整对排除，均保留主题设置和全部二级页面。原图和各组统计保留项目差异。

### 各组整页 MAE

| 组 | 图片对数 | 浅色 / 深色 | 合并均值 |
| --- | ---: | ---: | ---: |
| `latestCompact` | 18 | 0.2457 / 0.2463 | 0.2460 |
| `latestMedium` | 18 | 0.1794 / 0.1935 | 0.1864 |
| `latestWide` | 18 | 0.1105 / 0.1229 | 0.1167 |
| `latestStable` | 18 | 0.1158 / 0.1228 | 0.1193 |
| `railMedium` | 14 | 0.2462 / 0.2578 | 0.2520 |
| `railWide` | 14 | 0.1397 / 0.1594 | 0.1496 |
| `latestRoutes` | 34 | 0.0391 / 0.0746 | 0.0569 |
| `mediumRoutes` | 34 | 0.0584 / 0.0785 | 0.0685 |
| `wideRoutes` | 34 | 0.0298 / 0.0512 | 0.0405 |
| `m600` | 34 | 0.0667 / 0.1026 | 0.0846 |
| `b660` | 34 | 0.0392 / 0.0636 | 0.0514 |
| `details` | 4 | 5.5544 / 8.6397 | 7.0970 |

详情组中，组件展开详情的浅色 / 深色 MAE 为 0.0101 / 0.0539，第三方许可为 11.0988 / 17.2255。

排除关于、第三方许可和设置后，剩余 248 对图片中整页 MAE 最高的是 `m600` 的深色 Glass Component，为 0.26106。这对图片中有 1,439 个像素至少一个通道的绝对差超过 16。

### 底栏和普通侧栏

整页和局部 MAE 均按浅色 / 深色列出。底栏取 `latestCompact` 组第 5 帧，窗口为 720 × 1563，缩放 1.75 倍。局部误差只取表内矩形，计入左边界、上边界和圆角处背景，排除右边界和下边界。普通侧栏取窗口最左侧整列。

| 页面和样式 | 图片对数 | 整页 | 仅栏区 | 物理像素矩形 |
| --- | ---: | ---: | ---: | --- |
| 首页 玻璃悬浮栏 | 2 | 0.0417 / 0.0534 | 0.1981 / 0.1605 | (42, 1431) 到 (678, 1526) |
| 首页 普通悬浮栏 | 2 | 0.0411 / 0.0528 | 0.1568 / 0.1576 | (42, 1435) 到 (678, 1526) |
| 首页 贴底导航栏 | 2 | 0.0335 / 0.0551 | 0.0907 / 0.1390 | (0, 1460) 到 (720, 1563) |
| 图标 玻璃悬浮栏 | 2 | 0.0521 / 0.1061 | 0.1696 / 0.2613 | (42, 1431) 到 (678, 1526) |
| 色彩 玻璃悬浮栏 | 2 | 0.0560 / 0.0601 | 0.4069 / 0.4880 | (42, 1431) 到 (678, 1526) |
| 文字样式 玻璃悬浮栏 | 2 | 0.0235 / 0.0427 | 0.2749 / 0.4633 | (42, 1431) 到 (678, 1526) |
| 设置 玻璃悬浮栏 | 2 | 0.1284 / 0.1597 | 0.1931 / 0.2738 | (42, 1431) 到 (678, 1526) |
| `railMedium` 普通侧栏 | 14 | 0.2462 / 0.2578 | 0.0512 / 0.0548 | (0, 0) 到 (100, 768) |
| `railWide` 普通侧栏 | 14 | 0.1397 / 0.1594 | 0.0256 / 0.0410 | (0, 0) 到 (240, 800) |
| `m600` 普通侧栏 | 34 | 0.0667 / 0.1026 | 0.0857 / 0.1291 | (0, 0) 到 (80, 719) |

合并 14 对底栏样本，每对同权的整页 MAE 为 0.06473，底栏区域为 0.24526。按 868,272 个底栏像素同权计算，局部 MAE 为 0.24165。这三项均不计侧栏。

## B23 首页底栏复测

三种底栏在浅色和深色下的可见高度均与 Compose 一致。六对图中，按图片同权计算的底栏 MAE 为 0.15046，按栏区内 384,912 个像素同权计算为 0.14783。只有 16 个像素至少一个通道的绝对差超过 16，其中 12 个在深色标签区，4 个在普通悬浮栏上缘。

本次取[单指回放](GESTURES.md#单指上拖与抬手惯性)中 `steady` 轨迹按下前的 `idle` 帧（第 3 帧，50 ms）。[Compose Desktop 示例](https://github.com/compose-miuix-ui/miuix/tree/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb) 版本为 `2cbbe81`，Rust B23 可执行文件的 SHA-256 前缀为 `53f5d05e0874`。窗口为 720 × 1563 物理像素，缩放 1.75 倍。逐组核对了参考图清单和整页 MAE。下表只覆盖首页静止画面，与第 5 帧静态测试分开统计。

| 首页样式 | 整页 | 底栏区域 | 图标框 | 标签区 | 底栏测量矩形 |
| --- | ---: | ---: | ---: | ---: | --- |
| 玻璃悬浮栏 | 0.0417 / 0.0534 | 0.1981 / 0.1605 | 0.2462 / 0.4875 | 0.0594 / 0.1322 | (42, 1431) 到 (678, 1526) |
| 普通悬浮栏 | 0.0411 / 0.0528 | 0.1568 / 0.1576 | 0.1504 / 0.2514 | 无标签 | (42, 1435) 到 (678, 1526) |
| 贴底导航栏 | 0.0335 / 0.0551 | 0.0907 / 0.1390 | 0.1161 / 0.1564 | 0.1774 / 0.2162 | (0, 1460) 到 (720, 1563) |

各列按浅色 / 深色列出原图同位置的 8 位 RGB 平均绝对误差。测量矩形包含左上边界和圆角处背景，排除右下边界。普通悬浮栏居中，栏体宽 551 像素，统计框还包括两侧背景。按表中顺序，单个图标的采样框分别为 46 × 44、49 × 49、46 × 46 像素，玻璃栏的 44 像素图标左右各留 1 像素居中余量。玻璃栏的标签区取图标下方高 26 像素的文字带，裁至胶囊内缘。贴底栏的标签区高 28 像素。

在画面中央三分之一宽度内，按列计算相邻行的 RGB 平均绝对差，取各列中位数，在预期边界上下 3 像素内定位最大跳变。玻璃和普通悬浮栏分别高 95、91 像素，底距均为 37 像素。贴底栏从分隔线到画布底边高 103 像素。

五个导航符号的 Kotlin 轮廓解码后与 [Rust 轮廓数据](../src/symbols/outlines.bin) 逐字节一致。以各框亮度第 2 和第 98 百分位为两端，将前景对比度归一化到 0–1，再按对比度加权计算像素中心。30 组图标的重心距离平均 0.0168 像素，最大 0.0515 像素。以 50% 对比度提取前景，20 组标签外接框全部一致，26 组图标外接框一致，另 4 组的单边差最多 1 像素。阈值改为 55% 后，30 组图标外接框均一致。这些边缘差异不足以支持整体移动图标。

## B23 静态测试范围

主页面组包含首页、图标、色彩、文字样式、设置、主题设置和关于。默认组各拍三种首页底栏，其余六页各拍一次。普通侧栏组只拍一次首页。二级页面组包含下方[路由表](#二级页面)的 17 个入口，详情组包含组件展开详情和第三方许可。

| 输出目录 | 测试内容 | 物理像素 | 缩放 | 帧号 | 图片对数 |
| --- | --- | ---: | ---: | ---: | ---: |
| `latestCompact` | 主页面，三种底栏 | 720 × 1563 | 1.75 | 5 | 18 |
| `latestMedium` | 主页面，玻璃侧栏收起 | 1024 × 768 | 1.25 | 5 | 18 |
| `latestWide` | 主页面，玻璃侧栏展开 | 1280 × 800 | 1 | 5 | 18 |
| `latestStable` | 主页面，玻璃侧栏展开 | 1280 × 800 | 1 | 60 | 18 |
| `railMedium` | 主页面，普通侧栏收起 | 1024 × 768 | 1.25 | 5 | 14 |
| `railWide` | 主页面，普通侧栏展开 | 1280 × 800 | 1 | 5 | 14 |
| `latestRoutes` | 二级页面，单栏 | 720 × 1563 | 1.75 | 5 | 34 |
| `mediumRoutes` | 二级页面，玻璃侧栏收起 | 1024 × 768 | 1.25 | 5 | 34 |
| `wideRoutes` | 二级页面，玻璃侧栏展开 | 1280 × 800 | 1 | 5 | 34 |
| `m600` | 二级页面，普通侧栏收起 | 600 × 719 | 1 | 5 | 34 |
| `b660` | 二级页面，单栏 | 660 × 792 | 1 | 5 | 34 |
| `details` | 组件展开详情和第三方许可 | 720 × 1563 | 1.75 | 120 | 4 |

前 7 组沿用 B20 的 134 对配置。其余 4 组二级页面共 136 对，详情另有 4 对。`latestMedium`、`latestWide` 和 `latestStable` 中，三种首页底栏选项都显示玻璃侧栏。报告合并首页按钮，统计保留每一种选项的图片。

[上游窗口规则](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/example/shared/src/commonMain/kotlin/utils/AdaptiveUtils.kt#L15-L59)以物理宽度除以缩放得到 dp。宽度达到 840 dp，或者达到 600 dp 且高宽比小于 1.2 时，窗口显示侧栏。宽度达到 1200 dp 时默认展开。`m600` 恰好达到 600 dp，高宽比略小于 1.2。`b660` 的高宽比正好等于 1.2，因此保持单栏。

详情组用 `--details --frame 120`。组件展开详情从“Navigation test”子栈开始，Rust 可用 `--route="Expansion detail"` 直达。这里检查展开后的布局，点击触发的过渡需另测。许可页从“设置 → 关于”进入，Rust 对应 `--page=7`。[Kotlin 采集器](../tools/compose-reference/DesktopReference.kt)在指定帧核对许可列表的全部键和首行可见文本，[脚本](../tools/compose-reference/capture.py)再对照上游桌面版 `aboutlibraries.json`。若数据未加载完成，采集失败。Rust 展示 [Windows 版 Cargo 依赖和上游声明](../desktop/src/settings/licenses.rs)。两端依赖清单不同，整图误差保留这些文字差异。

## 测量条件

- [采集脚本](../tools/compose-reference/capture.py)在 `target` 下建立独立的上游副本，设置分页器和导航栈的起点。Kotlin 用 `ImageComposeScene` 执行原版 `App` 和 `AppTheme`，每个用例新建场景。Rust 用 Windows x64 发布构建的 `--snapshot` 和 wgpu 离屏绘制。两端都显式指定主题。Rust 加 `--fixed-theme` 关闭跟随系统，日常启动仍默认跟随系统。
- 从第 0 帧开始按 60 Hz 推进。[帧时钟](../tools/compose-reference/ReferenceClock.kt)同步推进 Compose 渲染和协程延时。第 5、60、120 帧分别对应约 83.33 ms、1 秒、2 秒。它们表示取样时刻。实际渲染耗时和窗口刷新率需另测。
- [比较脚本](../tools/compose-reference/compare.py)校验上游版本、页面组、侧栏样式、帧号、尺寸、缩放和各张 PNG 的 SHA-256。报告记录 Rust 程序的 SHA-256。RGB 平均绝对误差取原始 8 位三通道绝对差的平均值，范围 0 到 255，不缩放、不平移。另计任一通道变化的像素比例、任一通道差值超过 16 的像素比例、峰值位置和误差集中的矩形。差异图仅在显示时放大四倍。
- 局部统计采用左闭右开、上闭下开的矩形，包含圆角处背景。底栏只在 `latestCompact` 的首页和第 1 至 4 页计算，范围见[底栏表](#底栏和普通侧栏)。普通侧栏按窗口左侧整列统计，`m600`、`railMedium`、`railWide` 分别宽 80、100、240 个物理像素。玻璃侧栏只计入整页。
- 这些静态图仅覆盖指定帧内可见的内容。屏外条目、弹窗操作、触摸输入和原生窗口行为需分别验证。

## B21 历史结果

B21 使用[上游 45e8c6b](https://github.com/compose-miuix-ui/miuix/tree/45e8c6bcea4263327036d525492ff8d17d427ece)，Rust 程序的 SHA-256 为 `016f3a78296403fe97203d494eaab6e83ae0080efb8c7d7c571433539be39ddf`。以下数据对应[迭代记录](ITERATIONS.md)第 228 项。两次测量所用的上游提交和 Rust 程序均有变化。

| 整页样本 | 图片对数 | 像素总数 | 每对同权 | 每像素同权 |
| --- | ---: | ---: | ---: | ---: |
| 全部 | 274 | 233,380,752 | 0.20777 | 0.24380 |
| 排除关于和第三方许可 | 260 | 219,589,584 | 0.06119 | 0.05877 |
| 再排除设置 | 248 | 208,049,136 | 0.06047 | 0.05771 |

对照两批 Compose 采集清单，274 张参考图中有 32 张 PNG 的 SHA-256 不同，涉及关于 12 张、设置 10 张、NumberPicker 10 张。排除关于、第三方许可和设置后，248 对中仍有 10 对的参考图摘要不同。摘要只比较文件内容，不能据此判断像素误差的大小或成因。

## B20 历史结果

以下数据来自 [上游 abf5e6d](https://github.com/compose-miuix-ui/miuix/tree/abf5e6d526352382cd71c78c518ef249dbc3d51e) 与 B20 的 7 组 134 对静态图。程序 SHA-256 前 16 位分别为 `b8b85eff3cb96d9c`（B20）和 `b83f3c09a652b2af`（B19）。当时本机安装 MiSans 4.003。两端正文基准用 Medium，另注册 Semibold 和 Bold。Rust 部分控件还会自动使用 Regular。

### 三种底栏

窗口为 720 × 1563 物理像素，缩放 1.75 倍，第 5 帧为 83.33 ms。每格按浅色、深色顺序给出 8 位 RGB 平均绝对误差。0 表示比较区域内像素相同，255 是上限。底栏矩形坐标从 0 起算，包含左上，排除右下。统计保留圆角处背景，无图像缩放或整体平移。

| 首页样式 | 整页 | 底栏区域 | 测量矩形 |
| --- | ---: | ---: | --- |
| 玻璃悬浮栏 | 0.052 / 0.062 | 0.306 / 0.246 | (42, 1431) 到 (678, 1526) |
| 普通悬浮栏 | 0.061 / 0.060 | 0.313 / 0.215 | (42, 1435) 到 (678, 1526) |
| 贴底导航栏 | 0.040 / 0.062 | 0.138 / 0.183 | (0, 1460) 到 (720, 1563) |

以同一批 Compose 图为基准，上一构建 B19 的玻璃悬浮栏区域误差为 0.852 / 0.492，普通悬浮栏为 0.842 / 0.873，贴底栏为 0.472 / 0.501。B20 三款首页底栏的区域误差均下降。玻璃款在图标页为 0.289 / 0.340，在色彩页为 0.511 / 0.564，背景内容改变后仍有差异。

玻璃悬浮栏有图标和文字，普通悬浮栏只显示图标，贴底栏横向铺满。以上三份参考均由 [AppContent.kt](https://github.com/compose-miuix-ui/miuix/blob/abf5e6d526352382cd71c78c518ef249dbc3d51e/example/shared/src/commonMain/kotlin/AppContent.kt#L740-L856) 依据对应的 AppState 绘制。

普通悬浮栏和贴底栏使用 25 dp 模糊。先在最后一级滤镜上分别混入 60% 的 `surfaceContainer` 和 80% 的 `surface`，再放大、量化和加噪。玻璃款另用上游玻璃材质和对应半径。各级取样范围从最终可见矩形反推，滤镜读到有效区外的透明像素后按覆盖率归一化。普通顶栏仍可接收未经着色的纹理。

### 同尺寸、同帧的整页误差

| 页面 | 720 × 1563，1.75× | 1024 × 768，1.25× | 1280 × 800，1× | 1280 × 800，1×，1 秒 |
| --- | ---: | ---: | ---: | ---: |
| 首页 | 0.052 / 0.062 | 0.039 / 0.065 | 0.030 / 0.043 | 0.030 / 0.043 |
| 图标 | 0.117 / 0.155 | 0.141 / 0.188 | 0.117 / 0.146 | 0.117 / 0.146 |
| 色彩 | 0.063 / 0.066 | 0.026 / 0.036 | 0.029 / 0.036 | 0.029 / 0.036 |
| 文字样式 | 0.033 / 0.050 | 0.031 / 0.040 | 0.032 / 0.041 | 0.032 / 0.041 |
| 设置 | 0.135 / 0.164 | 0.019 / 0.041 | 0.057 / 0.077 | 0.057 / 0.076 |
| 主题设置 | 0.091 / 0.115 | 0.269 / 0.303 | 0.095 / 0.109 | 0.095 / 0.109 |
| 关于 | 2.025 / 1.761 | 1.567 / 1.366 | 0.938 / 0.788 | 1.013 / 0.775 |

前三列均为第 5 帧，末列为第 60 帧。第 0 帧时间为 0。窄屏首页采用玻璃悬浮栏。中屏和宽屏使用默认玻璃侧栏，三种底栏选项产生同一视图，报告合并为一个首页按钮。中屏侧栏收起，宽屏侧栏展开并为内容留出 262 dp。玻璃侧栏只计入整页误差，下方的侧栏局部数据仅适用于普通侧栏。

关于页保留各自的真实名称、版本和许可。其背景同时依赖渲染帧和协程延时。若离屏渲染耗时超过调色阶段的等待时长，沿用机器墙钟会令参考图提前变色。[帧时钟](../tools/compose-reference/ReferenceClock.kt)让两种时间一起推进。关于页仍是上表整页误差最大的页面。

### 二级页面

从 Home 进入相应路由。两端设置相同初始导航栈，按 720 × 1563 物理像素、1.75 倍缩放取第 5 帧。表中是整张图按 8 位 RGB 计算的平均绝对误差。页面内弹窗、拖动和列表屏外部分需另行验证。部分示例会显示真实的项目名称与版本，原图和统计均保留这些内容。

| 路由 | 浅色 / 深色 |
| --- | ---: |
| PullToRefresh | 0.034 / 0.077 |
| Dialog | 0.009 / 0.031 |
| BottomSheet | 0.008 / 0.022 |
| Snackbar | 0.006 / 0.019 |
| Slider | 0.044 / 0.129 |
| ColorPicker | 0.084 / 0.096 |
| ColorPalette | 0.066 / 0.106 |
| NumberPicker | 0.077 / 0.113 |
| Preferences | 0.013 / 0.035 |
| Texture Blur | 0.078 / 0.161 |
| Foreground Blur | 0.319 / 0.283 |
| Progressive Blur | 0.169 / 0.254 |
| Glass Component | 0.347 / 0.346 |
| Navigation test | 0.017 / 0.059 |
| MultiScaffold Test | 0.005 / 0.011 |
| Nested Navigation Test | 0.007 / 0.023 |
| Overscroll + Load More Test | 0.006 / 0.009 |

B20 的[底栏回放](GESTURES.md)另测 24 条轨迹和 174 对关键帧截图。B20 首次回放的 3,000 帧选中页和横向整数像素位移一致，738 个滚轮纵向位置中有 12 个不同。图形渲染成本另见[性能测量](PERFORMANCE.md)。

### 普通侧栏

两端都选择 `--rail=original`，对照第 5 帧。中屏取 1024 × 768、1.25 倍缩放，侧栏收起，占 100 个物理像素。宽屏取 1280 × 800、1 倍缩放，默认展开，占 240 个物理像素。侧栏误差只统计该区域，不计其右侧的分隔线。每格为浅色 / 深色。

| 页面 | 中屏整页 | 中屏侧栏 | 宽屏整页 | 宽屏侧栏 |
| --- | ---: | ---: | ---: | ---: |
| 首页 | 0.043 / 0.060 | 0.173 / 0.167 | 0.029 / 0.043 | 0.046 / 0.059 |
| 图标 | 0.240 / 0.273 | 0.172 / 0.164 | 0.183 / 0.210 | 0.046 / 0.059 |
| 色彩 | 0.038 / 0.041 | 0.172 / 0.163 | 0.028 / 0.035 | 0.046 / 0.059 |
| 文字样式 | 0.032 / 0.038 | 0.172 / 0.167 | 0.032 / 0.041 | 0.046 / 0.059 |
| 设置 | 0.109 / 0.130 | 0.172 / 0.166 | 0.057 / 0.076 | 0.046 / 0.058 |
| 主题设置 | 0.113 / 0.127 | 0.172 / 0.166 | 0.099 / 0.114 | 0.046 / 0.058 |
| 关于 | 1.577 / 1.396 | 0.172 / 0.166 | 0.913 / 0.801 | 0.046 / 0.058 |

## Windows 上复现

从仓库根目录运行。需要 Rust、Tauri 2 构建依赖、Git、Python 3、Pillow、NumPy、JDK 21 和上游构建所需的 Android SDK。Kotlin、Gradle 和 Python 只用于测试。Kotlin 默认读取 `C:/Windows/Fonts` 下的 `MiSans-Medium.ttf`、`MiSans-Semibold.ttf` 和 `MiSans-Bold.ttf`，也可用 `MIUIX_REFERENCE_FONTS` 指定字体目录。该变量只影响 Kotlin。Rust 的[字体选择](../desktop/src/gallery.rs)另受 `MIUIX_FONT` 和本机已安装字重影响，详见[字重实验](FONTS.md)。

首次运行时准备上游源码和 Rust 程序。

```powershell
git clone -c core.longpaths=true --no-checkout https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout --detach 2cbbe8106ba3213f2bbd5d23015d24f99b8599cb
cargo build --release --locked -p miuix-desktop
```

下列命令每组生成 `compose` 和 `rust` 两个目录、`metrics.json` 及可离线打开的 `comparison.html`。报告内嵌原始 PNG，支持并排、拖动分界和放大局部。`capture.py` 的 `--rust` 指向程序，`compare.py` 的同名选项指向采集目录。

```powershell
$exe = 'target/release/miuix-desktop.exe'
$composeSetup = @('--source', '../miuix-upstream')

function Invoke-MiuixDesktopComparison {
    param(
        [string]$Group, [int]$Width, [int]$Height, [string]$Density,
        [int]$Frame, [string[]]$Options = @()
    )
    $dir = "target/desktop-comparison/$Group"
    python -B tools/compose-reference/capture.py @composeSetup --rust $exe --output $dir --size $Width $Height $Density --frame $Frame @Options
    if ($LASTEXITCODE -ne 0) { throw "采集失败 $Group" }
    python -B tools/compose-reference/compare.py --reference "$dir/compose" --rust "$dir/rust" --json "$dir/metrics.json" --html "$dir/comparison.html" @Options
    if ($LASTEXITCODE -ne 0) { throw "比较失败 $Group" }
}

Invoke-MiuixDesktopComparison latestCompact 720 1563 '1.75' 5
if ($composeSetup -contains '--source') { $composeSetup = @('--reuse') }
Invoke-MiuixDesktopComparison latestMedium 1024 768 '1.25' 5
Invoke-MiuixDesktopComparison latestWide 1280 800 '1' 5
Invoke-MiuixDesktopComparison latestStable 1280 800 '1' 60
Invoke-MiuixDesktopComparison railMedium 1024 768 '1.25' 5 @('--rail=original')
Invoke-MiuixDesktopComparison railWide 1280 800 '1' 5 @('--rail=original')
Invoke-MiuixDesktopComparison latestRoutes 720 1563 '1.75' 5 @('--routes')
Invoke-MiuixDesktopComparison mediumRoutes 1024 768 '1.25' 5 @('--routes')
Invoke-MiuixDesktopComparison wideRoutes 1280 800 '1' 5 @('--routes')
Invoke-MiuixDesktopComparison m600 600 719 '1' 5 @('--routes', '--rail=original')
Invoke-MiuixDesktopComparison b660 660 792 '1' 5 @('--routes')
Invoke-MiuixDesktopComparison details 720 1563 '1.75' 120 @('--details')

python -B tools/compose-reference/test_capture.py
python -B tools/compose-reference/test_compare.py
python -B tools/compose-reference/test_diff_regions.py
```

- 已有匹配的 Kotlin 副本时，将开头的设置改为 `$composeSetup = @('--reuse')`。首次构建可在数组中追加 `'--gradle', '本机 Gradle 9.9.4 的 gradle.bat 路径'`。已缓存依赖时可追加 `'--offline'`。脚本校验提交和采集代码，保留传入的上游仓库不变。
- 仅更新 Rust 时，改用 `$composeSetup = @()`，保留每组原有的 `compose` 目录及参数。`--routes` 与 `--details` 互斥。`--rail=original` 只用于会显示侧栏的尺寸。
- 只看 Rust 首页玻璃悬浮栏时可直接运行下列命令。`--snapshot-time` 的单位是秒，省略时默认取 0.05 秒，早于第 5 帧。

```powershell
& $exe --snapshot target/glass.png --viewport=720x1563@1.75 --snapshot-time=0.08333333333333333 --fixed-theme --bar=glass
```

## 原生窗口

以下两项在 B23 的 Windows 发布版上通过。需有图形桌面及适配器，沿用上文构建的 `$exe`。

```powershell
& $exe --smoke-test --observe-idle --surface-csv=target/native-single.csv
& $exe --smoke-test --two-windows --custom-caption --observe-idle --surface-csv=target/native-pair.csv
```

[测试](../desktop/src/host/smoke.rs)在隐藏的 Tauri 2 原生窗口中调整主窗口尺寸，检查菜单和带退出动画的对话框能否对齐、关闭并恢复原绘制目标。双窗测试还会关闭 Color 子窗口，再验证主窗口能独立绘制下一帧。

[窗口宿主](../desktop/src/host.rs)按窗口分别安排重绘。弹窗跟随主窗口移动时，单纯的位置变化只触发对齐。弹窗覆盖客户区期间，主窗口收到的绘制通知不会替弹窗请求新帧。失焦会取消未结束的触点，窗口与所属弹窗之间的焦点转移保留输入状态。

两次主客户区都从 630 × 1260 调整到 600 × 1260，双窗下 Color 保持 630 × 1260。单窗记录 41 次呈现，双窗记录 80 次，无取帧失败。单窗、双窗、Color 关闭后三段各观察 10 秒，重绘提交、egui 重绘请求、窗口暴露事件与计时结束前的 Tao 唤醒均为零。CSV 文件须使用新路径，帧数会随动画实际耗时而变。

隐藏窗口不接收真实键鼠输入。焦点和触摸事件另有合成输入测试，实际跨屏拖动、系统焦点切换、触摸板和输入法候选框仍需在可见窗口验证。
