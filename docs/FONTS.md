# 首页的 MiSans 字重对照

在这台 Windows 机器上，五种静态 MiSans 字重中，Medium 的玻璃底栏最接近上游 README。按钮、偏好摘要和首页的辅助文字改用 Regular 后，底栏上方区域的误差也有所下降。参考图没有记录设备的具体字体文件、版本或渲染参数，无法由这个结果反推原图用了哪个字重。

## 上游如何选择字体

[示例主题](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/example/shared/src/commonMain/kotlin/ui/Theme.kt)默认沿用主题的文字样式。[玻璃导航](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassNavigationBar.kt)使用 [footnote2](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/theme/TextStyles.kt)，没有为选中态额外加粗。标签在系统字体缩放低于 1.6 时为 11 dp，达到阈值后为 16 dp，最多两行。普通贴底栏的选中规则不同。

[Web 示例](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/example/shared/src/webMain/kotlin/webfont/WebFontPreload.kt)提供自己的 MiSans 字体映射，其中 400 和 500 对应可变字体轴值 330 和 430。下表使用本机静态文件，Medium 文件的 OS/2 字重为 380。字体名称相同并不能保证轮廓和字距相同。

## 实测

在 720 × 1563 像素、1.75 倍缩放下分别输出明暗两张首页。每格依次给出浅色和深色的平均绝对误差，按 8 位 RGB 通道计算，数值越小越接近。自动搭配由[桌面宿主](../desktop/src/gallery.rs)注册，其他行只通过 `MIUIX_FONT` 更换基础字体。测试不更换单独注册的粗体。使用 MiSans 4.003 静态字体。

| 配置 | 底栏上方 | 玻璃底栏 | 标签区域 | 图标区域 |
| --- | ---: | ---: | ---: | ---: |
| 自动搭配 | 1.21 / 1.49 | 4.13 / 4.12 | 7.88 / 7.20 | 2.70 / 2.38 |
| Normal | 1.59 / 1.81 | 5.41 / 5.12 | 11.03 / 9.72 | 3.22 / 2.77 |
| Regular | 1.31 / 1.57 | 5.35 / 5.15 | 11.03 / 9.85 | 3.12 / 2.74 |
| Medium | 1.47 / 1.72 | 4.13 / 4.12 | 7.88 / 7.20 | 2.70 / 2.38 |
| Demibold | 1.80 / 2.06 | 6.54 / 6.19 | 14.95 / 13.37 | 3.04 / 2.62 |
| Semibold | 2.22 / 2.46 | 7.88 / 7.22 | 18.28 / 16.20 | 3.58 / 2.88 |

底栏上方取整张图的第 80 至 1417 行。[逐页测量](PORTING.md#截图比较)中的主体还包含底栏，两表口径不同。其余三列均取横向第 42 至 677 列。底栏取第 1418 至 1512 行，标签取第 1476 至 1505 行，图标取第 1425 至 1475 行。坐标从 0 开始，区域内包含背景和玻璃材质。文字宽度也会影响图标与文字共同居中的位置。

## 复现

需要本地上游检出、Pillow 和 NumPy。脚本直接运行原生发布版，临时图片放在当前仓库的 `target` 目录，完成后清理。缺少的字体会跳过，可用 `--fonts` 指定静态字体所在目录。

```sh
cargo build --release --locked -p miuix-desktop
python tools/compare-fonts.py ../miuix-upstream target/release/miuix-desktop.exe
```

组件库使用者可以通过 [control_family](../src/typography.rs) 为按钮和偏好控件单独提供常规字重。没有该字体族时，控件沿用文字样式的字体。示例未设置 `MIUIX_FONT` 且自动加载 MiSans Medium 时，才会查找同目录下的 MiSans Regular。仓库不分发字体。
