<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 导航角标对照

[上游 cc064ac](https://github.com/compose-miuix-ui/miuix/commit/cc064acc8e113b3d131ca4c9cef78c5b6bc223c2) 调整了内容角标的宽高、字号和槽位边界。首页默认不带角标，单看首页截图无法验证这些改动。

[BadgeMetrics.kt](BadgeMetrics.kt) 在独立的 Compose Desktop 场景中读取组件位置、文字布局和实际绘制的白字。Rust 用 [badge_metrics](../../examples/badge_metrics.rs) 记录布局和 MiSans 图集中的字形覆盖，用 [glass_badge_metrics](../../examples/glass_badge_metrics.rs) 检查玻璃栏的槽位、图标和裁剪。两端都不打开可见窗口。

## 复测

在仓库根目录用 PowerShell 运行。需要与[桌面录制](../../docs/DESKTOP.md)相同的 JDK、Gradle 环境和上游检出目录。三份 MiSans 字体取自同一个本地目录，文件名为 `MiSans-Medium.ttf`、`MiSans-Semibold.ttf`、`MiSans-Bold.ttf`。

```powershell
$env:MIUIX_REFERENCE_FONTS = 'C:/Windows/Fonts'
cargo build --locked --example badge_metrics --example glass_badge_metrics
$tool = 'tools/compose-reference/badges.py'
$badge = 'target/debug/examples/badge_metrics.exe'
$glass = 'target/debug/examples/glass_badge_metrics.exe'
python -B -X utf8 $tool --source ../miuix --rust $badge $glass --output target/badge-run
```

`--source` 使用单独的 Gradle 工作目录。可指定 `--gradle` 和 `--offline`。再次测 Rust 端时，可复用第一次的原始表和校验清单。每次指定新的输出目录。

```powershell
python -B -X utf8 $tool --recorded target/badge-run/compose --rust $badge $glass --output target/badge-replay
```

返回码 0 表示本次采样的项目全部吻合，1 表示存在差异，2 表示录制或校验失败。存在差异时仍保留表格和 `rust/metrics.json`。清单记录上游提交、采集器、输入字体和输出文件的摘要。

## 统计口径

- 通用角标测量密度 1、1.75、2，字体倍率 1、1.2、2，分别渲染圆点、`0`、`1`、`88`、`99+`，共 45 组。`geometry` 要求宽高、锚点边长、无限制与受限制的位置都相同。
- `ink` 比较字形覆盖达到 128/255 的像素数和包围框。`masks` 逐像素比较覆盖量。前者一致仍然可能有抗锯齿差异。Rust 读取纹理上传内容，不包含 GPU 的后续采样或系统色彩管理。
- 玻璃悬浮栏在 220 dp 容器中测量首项和末项。每个密度和字体倍率都测试左右两种阅读方向，共 36 组。位置相对于栏体左上角，右、下边界不含在内。另在 Rust 上验证一遍图标位置和截去部分徽标时的实际裁剪。
- 内容角标按 1.3 em 设置行高，将系统字体倍率限制在 1.2。只有角标文字受此上限约束。底栏文字仍按自己的倍率排版，所以更大的字体依然可能增加栏高。

## 贴底导航

[布局采集器](NavigationBadgeMetrics.kt)和[逐帧采集器](NavigationBadgeMotion.kt)在上游桌面场景中读取栏体宽高、每个导航项和角标的边界。Rust 端用同一个[示例程序](../../examples/navigation_badge_metrics.rs)输出对应的物理像素。表格每行代表一个导航项在一个采样时刻的记录。相同行数不能代表文字颜色、抗锯齿或背景效果一致。

沿用上面的字体目录和编译环境，另建两份输出。两种录制的表头、时钟和清单不同，各自复测时都可以把 `--source ../miuix` 换成对应的 `--recorded <原输出>/compose`。

```powershell
cargo build --locked --example navigation_badge_metrics
$nav = 'tools/compose-reference/navigation_badges.py'
$exe = 'target/debug/examples/navigation_badge_metrics.exe'
python -B -X utf8 $nav --source ../miuix --rust $exe --output target/nav-badges
python -B -X utf8 $nav --motion --source ../miuix --rust $exe --output target/nav-motion
```

默认输出 `metrics.json`。测试 3、4、5 个导航项，双向布局，三档密度和三档字体倍率，覆盖图文、纯图标和只显示选中项文字。每组选择 9 个时刻。B27 对照 [40b062d](https://github.com/compose-miuix-ui/miuix/commit/40b062d86f0d8708cf16680ce57e3360e1f5f420) 时，静止 1,944 条、切换 2,592 条、补间 1,296 条，合计 5,832 条记录的三组几何读数都相同。

`--motion` 输出 `motion.json`，只测选中项显示文字的模式。[独立校验](navigation_badge_motion.py)核对纳秒时间、选中项、系统底部预留量和预期记录集合。以 60、90、120 Hz 分别测量连续改选、单独改变系统留白、两者同时发生。每种时钟使用四组密度和字号组合。此处的刷新率是输入时钟，实际机器的吞吐量另行测量。

B27 的 40,608 条记录中，栏体和导航项全部相同，40,602 条角标边界相同。其余 6 条均出现在 90 Hz 的组合场景。密度、字体倍率都为 1 时，第 22 帧的中间项角标上下边各低 1 像素。三个项数与两个阅读方向都复现，未放宽容差。

通用角标的 45 组布局和墨迹统计都相同，39 组覆盖掩码相同。玻璃栏另测的 36 组边界也都相同。

## B28 的复测

用 Miuix [3834c4f](https://github.com/compose-miuix-ui/miuix/tree/3834c4f779a2009968786870632f47cd2d7748b3) 和 MiSans Medium 重新录制。贴底栏的 5,832 条布局记录和 40,608 条连续动画记录均匹配，包含上轮 90 Hz 下改选和留白同时变化的 6 处偏差。本轮提高了快出慢入曲线求值的精度。这个结果只涉及几何读数。

玻璃栏 36 组角标边界和图标裁剪检查通过。通用角标的 45 组边界与墨迹统计都吻合，40 组掩码逐像素相同。另 5 组仍有覆盖率差异。
