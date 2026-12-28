# Kotlin 和 Rust 桌面对照

这里直接比较[上游 b461048b](https://github.com/compose-miuix-ui/miuix/tree/b461048b56b03983076a7c86d242410c8a1d3553) 的 Compose Desktop 示例与 Rust 桌面程序。两端都不留手机状态栏和手势区，整张图片计入统计。[手机 README 截图的对照](PORTING.md#截图比较)另列。

## 三种底栏

窗口为 720 × 1563 物理像素，缩放 1.75 倍，第 5 帧为 83.33 ms。每格按浅色、深色顺序给出 8 位 RGB 平均绝对误差。0 表示比较区域内像素相同，255 是上限。底栏矩形坐标从 0 起算，包含左上，排除右下。统计保留圆角处背景，无图像缩放或整体平移。

| 首页样式 | 整页 | 底栏区域 | 测量矩形 |
| --- | ---: | ---: | --- |
| 玻璃悬浮栏 | 0.433 / 0.462 | 0.984 / 0.735 | (42, 1431) 到 (678, 1526) |
| 普通悬浮栏 | 0.438 / 0.477 | 0.928 / 1.088 | (42, 1435) 到 (678, 1526) |
| 贴底导航栏 | 0.372 / 0.423 | 0.541 / 0.530 | (0, 1460) 到 (720, 1563) |

玻璃悬浮栏有图标和文字，普通悬浮栏只显示图标，贴底栏在屏幕两侧铺满。上游 README 首页只展示玻璃款。以上三份参考均由 [AppContent.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/example/shared/src/commonMain/kotlin/AppContent.kt) 依据对应的 AppState 绘制。玻璃折射、抗锯齿、字形轮廓与阴影仍有差异。

## 同尺寸、同帧的整页误差

| 页面 | 720 × 1563，1.75× | 1024 × 768，1.25× | 1280 × 800，1× | 1280 × 800，1×，1 秒 |
| --- | ---: | ---: | ---: | ---: |
| 首页 | 0.433 / 0.462 | 0.332 / 0.337 | 0.466 / 0.298 | 0.466 / 0.298 |
| 图标 | 0.615 / 0.591 | 0.926 / 0.828 | 1.029 / 0.796 | 1.029 / 0.796 |
| 色彩 | 0.920 / 0.777 | 0.448 / 0.463 | 0.757 / 0.519 | 0.757 / 0.519 |
| 文字样式 | 1.546 / 1.282 | 1.249 / 1.001 | 1.141 / 0.796 | 1.141 / 0.796 |
| 设置 | 0.915 / 0.819 | 0.677 / 0.541 | 0.791 / 0.503 | 0.792 / 0.505 |
| 主题设置 | 0.779 / 0.733 | 0.556 / 0.509 | 0.673 / 0.447 | 0.673 / 0.447 |
| 关于 | 2.212 / 1.901 | 1.776 / 1.532 | 1.162 / 0.951 | 1.229 / 0.940 |

前三列均为第 5 帧，末列为第 60 帧。第 0 帧时间为 0。首页窄屏采用玻璃悬浮栏，中等宽度显示收起的侧栏，宽屏显示展开侧栏。宽屏采样保留默认玻璃侧栏，三种底栏选项产生同一视图，报告合并为一个首页按钮。折叠后的侧栏由当前文字宽度决定，展开时保留 262 dp 的内容间距。

关于页保留各自的真实名称、版本和许可。其背景同时依赖渲染帧和协程延时。若离屏渲染耗时超过调色阶段的等待时长，沿用机器墙钟会令参考图提前变色。[帧时钟](../tools/compose-reference/ReferenceClock.kt)让两种时间一起推进。重新运行 1 秒的宽屏样本，两次 Kotlin 的 18 张 PNG 文件逐一相同。该检验只覆盖这里采集的场景。

## 二级页面

从 Home 进入相应路由。两端设置相同初始导航栈，按 720 × 1563 物理像素、1.75 倍缩放取第 5 帧。表中是整张图按 8 位 RGB 计算的平均绝对误差。页面内弹窗、拖动和列表屏外部分需另行验证。部分示例会显示真实的项目名称与版本，原图和统计均保留这些内容。

| 路由 | 浅色 / 深色 |
| --- | ---: |
| PullToRefresh | 0.872 / 0.759 |
| Dialog | 0.682 / 0.564 |
| BottomSheet | 0.504 / 0.414 |
| Snackbar | 0.410 / 0.362 |
| Slider | 0.284 / 0.350 |
| ColorPicker | 0.306 / 0.295 |
| ColorPalette | 0.361 / 0.365 |
| NumberPicker | 0.406 / 0.382 |
| Preferences | 0.537 / 0.541 |
| Texture Blur | 1.149 / 1.211 |
| Foreground Blur | 1.378 / 1.133 |
| Progressive Blur | 0.739 / 0.787 |
| Glass Component | 1.207 / 1.102 |
| Navigation test | 1.909 / 1.589 |
| MultiScaffold Test | 0.228 / 0.221 |
| Nested Navigation Test | 1.366 / 1.111 |
| Overscroll + Load More Test | 0.689 / 0.575 |

[底栏回放](GESTURES.md)另取 174 帧检查手势状态和位置。图形渲染成本另见[性能测量](PERFORMANCE.md)。

## 普通侧栏

两端都选择 `--rail=original`，对照第 5 帧。中屏取 1024 × 768、1.25 倍缩放，侧栏收起，占 100 个物理像素。宽屏取 1280 × 800、1 倍缩放，默认展开，占 240 个物理像素。侧栏误差只统计该区域，不计其右侧的分隔线。每格为浅色 / 深色。

| 页面 | 中屏整页 | 中屏侧栏 | 宽屏整页 | 宽屏侧栏 |
| --- | ---: | ---: | ---: | ---: |
| 首页 | 0.252 / 0.293 | 0.673 / 0.667 | 0.287 / 0.318 | 0.317 / 0.303 |
| 图标 | 0.864 / 0.804 | 0.672 / 0.664 | 0.824 / 0.790 | 0.317 / 0.303 |
| 色彩 | 0.341 / 0.395 | 0.672 / 0.663 | 0.557 / 0.514 | 0.316 / 0.301 |
| 文字样式 | 1.205 / 0.993 | 0.672 / 0.667 | 0.964 / 0.803 | 0.316 / 0.300 |
| 设置 | 0.697 / 0.604 | 0.672 / 0.666 | 0.567 / 0.474 | 0.318 / 0.308 |
| 主题设置 | 0.451 / 0.443 | 0.672 / 0.666 | 0.450 / 0.420 | 0.318 / 0.308 |
| 关于 | 1.719 / 1.508 | 0.672 / 0.666 | 1.086 / 0.930 | 0.318 / 0.308 |

## 测量条件

- 上游通过 [ImageComposeScene](../tools/compose-reference/DesktopReference.kt) 执行真实 App、AppTheme、布局和绘图代码。脚本在 `target` 下单独克隆检出的源码，给分页器和返回栈传入初始页。每个用例创建新场景。两端均显式指定主题。Rust 侧使用 `--fixed-theme`，因此“跟随系统”处于关闭状态。日常启动保留跟随系统的默认值。
- Rust 为 Windows x64 发布构建，使用 wgpu 和程序自身的 `--snapshot`。Kotlin、Gradle 和 Python 只用于测试，运行桌面示例无需安装它们。
- 本机安装 MiSans 4.003。两端正文基准用 Medium，另注册 Semibold 和 Bold。Rust 的部分控件还会自动使用 Regular。字体、显卡、系统设置和资源版本都可能影响数值。参见[字重实验](FONTS.md)。
- 比较工具校验帧号、尺寸、缩放、上游版本和各张 PNG 的 SHA-256。报告带 Rust 程序的 SHA-256。每张图另计任一 RGB 通道相差超过 16 的像素比例。差异图将绝对差放大四倍以便肉眼检查。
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
