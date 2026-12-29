# Kotlin 和 Rust 桌面对照

本轮对照[上游 abf5e6d](https://github.com/compose-miuix-ui/miuix/tree/abf5e6d526352382cd71c78c518ef249dbc3d51e) 的 Compose Desktop 示例和 Rust 桌面构建 B20。7 组静态测试共 134 对 PNG，包含宽屏下各底栏选项产生的相同画面。两端都不留手机状态栏和手势区，整张图片计入统计。[手机 README 截图的对照](PORTING.md#截图比较)另列。

## 三种底栏

窗口为 720 × 1563 物理像素，缩放 1.75 倍，第 5 帧为 83.33 ms。每格按浅色、深色顺序给出 8 位 RGB 平均绝对误差。0 表示比较区域内像素相同，255 是上限。底栏矩形坐标从 0 起算，包含左上，排除右下。统计保留圆角处背景，无图像缩放或整体平移。

| 首页样式 | 整页 | 底栏区域 | 测量矩形 |
| --- | ---: | ---: | --- |
| 玻璃悬浮栏 | 0.052 / 0.062 | 0.306 / 0.246 | (42, 1431) 到 (678, 1526) |
| 普通悬浮栏 | 0.061 / 0.060 | 0.313 / 0.215 | (42, 1435) 到 (678, 1526) |
| 贴底导航栏 | 0.040 / 0.062 | 0.138 / 0.183 | (0, 1460) 到 (720, 1563) |

以同一批 Compose 图为基准，上一构建 B19 的玻璃悬浮栏区域误差为 0.852 / 0.492，普通悬浮栏为 0.842 / 0.873，贴底栏为 0.472 / 0.501。B20 三款首页底栏的区域误差均下降。玻璃款在图标页为 0.289 / 0.340，在色彩页为 0.511 / 0.564，背景内容改变后仍有差异。

玻璃悬浮栏有图标和文字，普通悬浮栏只显示图标，贴底栏横向铺满。以上三份参考均由 [AppContent.kt](https://github.com/compose-miuix-ui/miuix/blob/abf5e6d526352382cd71c78c518ef249dbc3d51e/example/shared/src/commonMain/kotlin/AppContent.kt#L740-L856) 依据对应的 AppState 绘制。

普通悬浮栏和贴底栏使用 25 dp 模糊。先在最后一级滤镜上分别混入 60% 的 `surfaceContainer` 和 80% 的 `surface`，再放大、量化和加噪。玻璃款另用上游玻璃材质和对应半径。各级取样范围从最终可见矩形反推，滤镜读到有效区外的透明像素后按覆盖率归一化。普通顶栏仍可接收未经着色的纹理。

## 同尺寸、同帧的整页误差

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

## 二级页面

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

[底栏回放](GESTURES.md)另测 24 条轨迹和 174 对关键帧截图。B20 首次回放的 3,000 帧选中页和横向整数像素位移一致，738 个滚轮纵向位置中有 12 个不同。图形渲染成本另见[性能测量](PERFORMANCE.md)。

## 普通侧栏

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

## 测量条件

- 上游通过 [ImageComposeScene](../tools/compose-reference/DesktopReference.kt) 执行真实 App、AppTheme、布局和绘图代码。脚本在 `target` 下单独克隆检出的源码，给分页器和返回栈传入初始页。每个用例创建新场景。两端均显式指定主题。Rust 侧使用 `--fixed-theme`，因此“跟随系统”处于关闭状态。日常启动保留跟随系统的默认值。
- Rust 为 Windows x64 发布构建，使用 wgpu 和程序自身的 `--snapshot`。程序 SHA-256 前 16 位分别为 `b8b85eff3cb96d9c`（B20）和 `b83f3c09a652b2af`（B19）。Kotlin、Gradle 和 Python 只用于测试，运行桌面示例无需安装它们。
- 本机安装 MiSans 4.003。两端正文基准用 Medium，另注册 Semibold 和 Bold。Rust 的部分控件还会自动使用 Regular。字体、显卡、系统设置和资源版本都可能影响数值。参见[字重实验](FONTS.md)。
- 比较工具校验帧号、尺寸、缩放、上游版本和各张 PNG 的 SHA-256。报告带 Rust 程序的 SHA-256。每张图另计任一 RGB 通道相差超过 16 的像素比例。差异图将绝对差放大四倍以便肉眼检查。另列任意通道发生变化的像素比例、峰值坐标和误差集中的矩形，报告可以放大局部。
- 这里是离屏实测。第 5 帧的 83.33 ms 是采样时间，不能用来推算渲染耗时或窗口刷新率。低误差不保证交互正确，也不保证所有组件一致。

## Windows 上复现

需要 Rust、Tauri 2 构建依赖、Git、Python 3、Pillow、NumPy、JDK 21、上游构建所需的 Android SDK 及本机 MiSans。Kotlin 默认在 `C:/Windows/Fonts` 查找三个字重的 TTF，也可用 `MIUIX_REFERENCE_FONTS` 指定目录。从仓库根目录运行以下命令。

```powershell
git clone https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout --detach abf5e6d526352382cd71c78c518ef249dbc3d51e
cargo build --release --locked -p miuix-desktop
$exe = 'target/release/miuix-desktop.exe'
python -B tools/compose-reference/capture.py --source ../miuix-upstream --rust $exe
python -B tools/compose-reference/compare.py --json target/comparison/metrics.json --html target/desktop.html
python -B tools/compose-reference/capture.py --reuse --routes --rust $exe
python -B tools/compose-reference/compare.py --routes --json target/routes/metrics.json --html target/routes.html
python -B tools/compose-reference/capture.py --reuse --rust $exe --rail=original --size 1024 768 1.25 --output target/railMedium
python -B tools/compose-reference/capture.py --reuse --rust $exe --rail=original --size 1280 800 1 --output target/railWide
foreach ($case in "railMedium", "railWide") {
    python -B tools/compose-reference/compare.py --rail=original --reference "target/$case/compose" --rust "target/$case/rust" --json "target/$case/metrics.json" --html "target/$case.html"
}
python -B tools/compose-reference/test_capture.py
python -B tools/compose-reference/test_compare.py
```

首次成功后使用 `--reuse` 复用独立副本。若已缓存所有依赖，可加 `--offline`。可用 `--gradle` 指定本机 Gradle 9.9.4 的 `gradle.bat` 路径。上游提交或 Kotlin 测试代码变更时需用 `--source` 重新准备独立副本。脚本不修改传入的上游仓库。

```powershell
python -B tools/compose-reference/capture.py --reuse --rust $exe --size 1024 768 1.25 --output target/medium
python -B tools/compose-reference/capture.py --reuse --rust $exe --size 1280 800 1 --output target/wide
python -B tools/compose-reference/capture.py --reuse --rust $exe --size 1280 800 1 --frame 60 --output target/settled
foreach ($case in 'medium','wide','settled') {
    python -B tools/compose-reference/compare.py --reference "target/$case/compose" --rust "target/$case/rust" --html "target/$case.html" --json "target/$case/metrics.json"
}
```

只更新 Rust 时，可省略 `capture.py` 的 `--source` 和 `--reuse`，保留 `--rust`、原输出目录、尺寸、帧号及 `--routes` 或 `--rail` 选项。报告把全部 PNG 内嵌在单个 HTML 中，离线打开即可并排、拖动分界或查看差异。

只看 Rust 首页玻璃悬浮栏时，构建后直接运行下列命令。`--snapshot-time` 的单位是秒，省略时默认取 0.05 秒，早于本表的第 5 帧。

```powershell
& $exe --snapshot target/glass.png --viewport=720x1563@1.75 --snapshot-time=0.08333333333333333 --fixed-theme --bar=glass
```

## 原生窗口

以下两项 B20 测试在 Windows 上通过。需有图形桌面及适配器，沿用上文构建的 `$exe`。

```powershell
& $exe --smoke-test
& $exe --smoke-test --two-windows --custom-caption
```

[测试](../desktop/src/host/smoke.rs)在隐藏的 Tauri 2 原生窗口中调整主窗口尺寸，检查菜单和带退出动画的对话框能否对齐、关闭并恢复原绘制目标。双窗测试还会关闭 Color 子窗口，再验证主窗口能独立绘制下一帧。

[窗口宿主](../desktop/src/host.rs)按窗口分别安排重绘。弹窗跟随主窗口移动时，单纯的位置变化只触发对齐。弹窗覆盖客户区期间，主窗口收到的绘制通知不会替弹窗请求新帧。失焦会取消未结束的触点，窗口与所属弹窗之间的焦点转移保留输入状态。

隐藏窗口不接收真实键鼠输入。焦点和触摸事件另有合成输入测试，实际跨屏拖动、系统焦点切换、触摸板和输入法候选框仍需在可见窗口验证。
