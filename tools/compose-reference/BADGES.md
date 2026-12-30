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
