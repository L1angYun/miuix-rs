# Kotlin 和 Rust 桌面对照

这里直接比较[上游 b461048b](https://github.com/compose-miuix-ui/miuix/tree/b461048b56b03983076a7c86d242410c8a1d3553) 的 Compose Desktop 示例与 Rust 桌面程序。两端都不留手机状态栏和手势区，整张图片计入统计。[手机 README 截图的对照](PORTING.md#截图比较)另列。

## 三种底栏

窗口为 720 × 1563 物理像素，缩放 1.75 倍，第 5 帧为 83.33 ms。每格按浅色、深色顺序给出 8 位 RGB 平均绝对误差。0 表示比较区域内像素相同，255 是上限。底栏矩形坐标从 0 起算，包含左上，排除右下。统计保留圆角处背景，无图像缩放或整体平移。

| 首页样式 | 整页 | 底栏区域 | 测量矩形 |
| --- | ---: | ---: | --- |
| 玻璃悬浮栏 | 0.049 / 0.065 | 0.269 / 0.295 | (42, 1431) 到 (678, 1526) |
| 普通悬浮栏 | 0.061 / 0.061 | 0.303 / 0.257 | (42, 1435) 到 (678, 1526) |
| 贴底导航栏 | 0.041 / 0.062 | 0.159 / 0.202 | (0, 1460) 到 (720, 1563) |

玻璃悬浮栏有图标和文字，普通悬浮栏只显示图标，贴底栏在屏幕两侧铺满。上游 README 首页只展示玻璃款。以上三份参考均由 [AppContent.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/example/shared/src/commonMain/kotlin/AppContent.kt) 依据对应的 AppState 绘制。玻璃折射、抗锯齿、字形轮廓与阴影仍有差异。

普通悬浮栏和贴底栏使用 25 dp 模糊。先在最后一级滤镜上分别混入 60% 的 `surfaceContainer` 和 80% 的 `surface`，再放大、量化和加噪。玻璃款另用上游玻璃材质和对应半径。各级取样范围从最终可见矩形反推，滤镜读到有效区外的透明像素后按覆盖率归一化。普通顶栏仍可接收未经着色的纹理。

## 同尺寸、同帧的整页误差

| 页面 | 720 × 1563，1.75× | 1024 × 768，1.25× | 1280 × 800，1× | 1280 × 800，1×，1 秒 |
| --- | ---: | ---: | ---: | ---: |
| 首页 | 0.049 / 0.065 | 0.037 / 0.063 | 0.031 / 0.041 | 0.031 / 0.041 |
| 图标 | 0.120 / 0.169 | 0.140 / 0.188 | 0.119 / 0.146 | 0.119 / 0.146 |
| 色彩 | 0.069 / 0.080 | 0.025 / 0.035 | 0.031 / 0.034 | 0.031 / 0.034 |
| 文字样式 | 0.039 / 0.055 | 0.030 / 0.040 | 0.034 / 0.041 | 0.034 / 0.041 |
| 设置 | 0.130 / 0.167 | 0.017 / 0.041 | 0.056 / 0.073 | 0.058 / 0.076 |
| 主题设置 | 0.161 / 0.207 | 0.341 / 0.371 | 0.145 / 0.153 | 0.145 / 0.153 |
| 关于 | 2.038 / 1.765 | 1.572 / 1.376 | 0.948 / 0.803 | 1.015 / 0.790 |

相较 d88b223，三种底栏首页的区域误差都有下降。紧凑窗口的配色页浅色和深色各增加约 0.006，深色设置页增加约 0.004。这里保留整页结果，避免底栏改善掩盖其他区域的变化。

前三列均为第 5 帧，末列为第 60 帧。第 0 帧时间为 0。首页窄屏采用玻璃悬浮栏，中等宽度显示收起的侧栏，宽屏显示展开侧栏。宽屏采样保留默认玻璃侧栏，三种底栏选项产生同一视图，报告合并为一个首页按钮。折叠后的侧栏由当前文字宽度决定，展开时保留 262 dp 的内容间距。

关于页保留各自的真实名称、版本和许可。其背景同时依赖渲染帧和协程延时。若离屏渲染耗时超过调色阶段的等待时长，沿用机器墙钟会令参考图提前变色。[帧时钟](../tools/compose-reference/ReferenceClock.kt)让两种时间一起推进。重新运行 1 秒的宽屏样本，两次 Kotlin 的 18 张 PNG 文件逐一相同。该检验只覆盖这里采集的场景。

## 二级页面

从 Home 进入相应路由。两端设置相同初始导航栈，按 720 × 1563 物理像素、1.75 倍缩放取第 5 帧。表中是整张图按 8 位 RGB 计算的平均绝对误差。页面内弹窗、拖动和列表屏外部分需另行验证。部分示例会显示真实的项目名称与版本，原图和统计均保留这些内容。

| 路由 | 浅色 / 深色 |
| --- | ---: |
| PullToRefresh | 0.034 / 0.077 |
| Dialog | 0.009 / 0.031 |
| BottomSheet | 0.008 / 0.022 |
| Snackbar | 0.005 / 0.019 |
| Slider | 0.044 / 0.128 |
| ColorPicker | 0.084 / 0.096 |
| ColorPalette | 0.066 / 0.106 |
| NumberPicker | 0.126 / 0.148 |
| Preferences | 0.013 / 0.035 |
| Texture Blur | 0.505 / 0.622 |
| Foreground Blur | 0.337 / 0.281 |
| Progressive Blur | 0.274 / 0.348 |
| Glass Component | 0.383 / 0.397 |
| Navigation test | 0.017 / 0.058 |
| MultiScaffold Test | 0.005 / 0.011 |
| Nested Navigation Test | 0.007 / 0.023 |
| Overscroll + Load More Test | 0.006 / 0.009 |

[底栏回放](GESTURES.md)逐帧检查 24 条轨迹的 3,000 帧，并对照 174 组截图。首次严格比对有 8 帧纵向位置不同。图形渲染成本另见[性能测量](PERFORMANCE.md)。

## 普通侧栏

两端都选择 `--rail=original`，对照第 5 帧。中屏取 1024 × 768、1.25 倍缩放，侧栏收起，占 100 个物理像素。宽屏取 1280 × 800、1 倍缩放，默认展开，占 240 个物理像素。侧栏误差只统计该区域，不计其右侧的分隔线。每格为浅色 / 深色。

| 页面 | 中屏整页 | 中屏侧栏 | 宽屏整页 | 宽屏侧栏 |
| --- | ---: | ---: | ---: | ---: |
| 首页 | 0.077 / 0.096 | 0.530 / 0.545 | 0.029 / 0.041 | 0.046 / 0.059 |
| 图标 | 0.275 / 0.310 | 0.529 / 0.541 | 0.183 / 0.210 | 0.046 / 0.059 |
| 色彩 | 0.073 / 0.076 | 0.529 / 0.541 | 0.028 / 0.033 | 0.046 / 0.059 |
| 文字样式 | 0.066 / 0.075 | 0.529 / 0.545 | 0.032 / 0.041 | 0.046 / 0.059 |
| 设置 | 0.138 / 0.160 | 0.530 / 0.543 | 0.054 / 0.073 | 0.046 / 0.058 |
| 主题设置 | 0.189 / 0.211 | 0.530 / 0.543 | 0.129 / 0.146 | 0.046 / 0.058 |
| 关于 | 1.614 / 1.433 | 0.530 / 0.543 | 0.915 / 0.804 | 0.046 / 0.058 |

## 测量条件

- 上游通过 [ImageComposeScene](../tools/compose-reference/DesktopReference.kt) 执行真实 App、AppTheme、布局和绘图代码。脚本在 `target` 下单独克隆检出的源码，给分页器和返回栈传入初始页。每个用例创建新场景。两端均显式指定主题。Rust 侧使用 `--fixed-theme`，因此“跟随系统”处于关闭状态。日常启动保留跟随系统的默认值。
- Rust 为 Windows x64 发布构建，使用 wgpu 和程序自身的 `--snapshot`。Kotlin、Gradle 和 Python 只用于测试，运行桌面示例无需安装它们。
- 本机安装 MiSans 4.003。两端正文基准用 Medium，另注册 Semibold 和 Bold。Rust 的部分控件还会自动使用 Regular。字体、显卡、系统设置和资源版本都可能影响数值。参见[字重实验](FONTS.md)。
- 比较工具校验帧号、尺寸、缩放、上游版本和各张 PNG 的 SHA-256。报告带 Rust 程序的 SHA-256。每张图另计任一 RGB 通道相差超过 16 的像素比例。差异图将绝对差放大四倍以便肉眼检查。另列任意通道发生变化的像素比例、峰值坐标和误差集中的矩形，报告可以放大局部。
- 这里是离屏实测。原生窗口、输入法候选框、触摸板、鼠标与系统栏另行验证。低误差不保证交互正确，也不保证所有组件一致。

## Windows 上复现

需要 Rust、Tauri 2 构建依赖、Git、Python 3、Pillow、NumPy、JDK 21、上游构建所需的 Android SDK 及本机 MiSans。从仓库根目录运行以下命令。

```powershell
git clone https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout --detach b461048b56b03983076a7c86d242410c8a1d3553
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

首次成功后使用 `--reuse` 复用独立副本。若已缓存所有依赖，可加 `--offline`。可用 `--gradle` 指定本机对应版本的 `gradle.bat` 路径。测试脚本或基准变更时需重新准备独立副本。脚本不修改传入的上游仓库。

```powershell
python -B tools/compose-reference/capture.py --reuse --rust $exe --size 1024 768 1.25 --output target/medium
python -B tools/compose-reference/capture.py --reuse --rust $exe --size 1280 800 1 --output target/wide
python -B tools/compose-reference/capture.py --reuse --rust $exe --size 1280 800 1 --frame 60 --output target/settled
foreach ($case in 'medium','wide','settled') {
    python -B tools/compose-reference/compare.py --reference "target/$case/compose" --rust "target/$case/rust" --html "target/$case.html" --json "target/$case/metrics.json"
}
```

只更新 Rust 时可仅给 `capture.py` 传 `--rust` 并保持原输出目录、尺寸和帧号。报告把全部 PNG 内嵌在单个 HTML 中，离线打开即可并排、拖动分界或查看差异。
