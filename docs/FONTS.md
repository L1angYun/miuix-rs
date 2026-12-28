# 首页的 MiSans 字重对照

在这台 Windows 机器上，五种静态 MiSans 字重中，Medium 的玻璃底栏最接近上游 README。按钮、偏好摘要和首页的辅助文字改用 Regular 后，底栏上方区域的误差也有所下降。参考图没有记录设备的具体字体文件、版本或渲染参数，无法由这个结果反推原图用了哪个字重。

## 上游如何选择字体

[示例主题](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/example/shared/src/commonMain/kotlin/ui/Theme.kt)默认沿用主题的文字样式。[玻璃导航](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassNavigationBar.kt)使用 [footnote2](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/theme/TextStyles.kt)，没有为选中态额外加粗。标签在系统字体缩放低于 1.6 时为 11 dp，达到阈值后为 16 dp，最多两行。普通贴底栏的选中规则不同。

[Web 示例](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/example/shared/src/webMain/kotlin/webfont/WebFontPreload.kt)提供自己的 MiSans 字体映射，其中 400 和 500 对应可变字体轴值 330 和 430。下表使用本机静态文件，Medium 文件的 OS/2 字重为 380。字体名称相同并不能保证轮廓和字距相同。

## 实测

在 720 × 1563 像素、1.75 倍缩放下分别输出明暗两张首页。每格依次给出浅色和深色的平均绝对误差，按 8 位 RGB 通道计算，数值越小越接近。自动搭配由[桌面宿主](../desktop/src/gallery.rs)注册，其他行只通过 `MIUIX_FONT` 更换基础字体。测试不更换单独注册的粗体。使用 MiSans 4.003 静态字体。

| 配置 | 底栏上方 | 玻璃底栏 | 标签区域 | 图标区域 |
| --- | ---: | ---: | ---: | ---: |
| 自动搭配 | 1.72 / 1.82 | 3.23 / 3.03 | 5.03 / 4.78 | 2.80 / 2.31 |
| Normal | 4.99 / 7.77 | 5.73 / 5.33 | 11.39 / 10.09 | 3.51 / 2.96 |
| Regular | 4.98 / 7.76 | 5.74 / 5.39 | 11.42 / 10.23 | 3.51 / 3.00 |
| Medium | 1.93 / 2.01 | 3.23 / 3.03 | 5.03 / 4.78 | 2.80 / 2.31 |
| Demibold | 5.50 / 8.27 | 7.04 / 6.51 | 15.41 / 13.76 | 3.61 / 3.00 |
| Semibold | 5.74 / 8.49 | 8.34 / 7.54 | 18.75 / 16.59 | 4.07 / 3.25 |

底栏上方取整张图的第 80 至 1417 行。[逐页测量](PORTING.md#截图比较)中的主体还包含底栏，两表口径不同。其余三列均取横向第 42 至 677 列。底栏取第 1418 至 1512 行，标签取第 1476 至 1505 行，图标取第 1425 至 1475 行。坐标从 0 开始，区域内包含背景和玻璃材质。文字宽度也会影响图标与文字共同居中的位置。

### 为什么相同字重也有差异

宿主识别到 `MiSans-Medium.ttf` 后，将它同时注册为 [navigation_family](../src/typography.rs#L194)。[底栏渲染](../src/glass/caption.rs)对适用的单行 ASCII 标签累加未取整字宽，在实际缩放倍数下绘制字形。缓存区分整数和半像素中心，选中颜色变化可复用覆盖率。发生换行、截断、混合文字或超出槽宽时，继续由 egui 处理。

与 [dd5a8ea](https://github.com/L1angYun/miuix-rs/tree/dd5a8ea218743a3f0ca4bea0edda8371719dd809) 相比，自动配置的标签区误差从浅色 7.88、深色 7.20 降到 5.03 和 4.78。上表中的 Normal、Regular、Demibold 和 Semibold 未启用该字体专用路径，所以各行比较的是整套渲染配置。当前没有逐字形复现系统排版和字体微调。

### 与当前桌面源码对照

[桌面测量](DESKTOP.md)另外在 Kotlin 与 Rust 中指定相同的 MiSans 文件，在同一帧取样。真实桌面模式使用字体的度量信息和字形位置计算行框、换行和标题宽度。README 手机模式按移动端字行布局。桌面首页玻璃底栏的平均通道误差为浅色 0.269、深色 0.295。Skia 和 Rust 的字形栅格化、半透明叠加、轮廓和背景取样都可能贡献差异。

## 复现

需要本地上游检出、Pillow 和 NumPy。脚本直接运行原生发布版，临时图片放在当前仓库的 `target` 目录，完成后清理。缺少的字体会跳过，可用 `--fonts` 指定静态字体所在目录。

```sh
cargo build --release --locked -p miuix-desktop
python tools/compare-fonts.py ../miuix-upstream target/release/miuix-desktop.exe
```

桌面模式下，满足条件的单字体行通过 rustybuzz 排版，按四分之一物理像素的水平位置生成字形遮罩。[字形图集](../src/typography/mask/atlas.rs)最多保存三张 512 × 512 的 RGBA 纹理，每个上下文合计 3 MiB，不含驱动开销。停用 120 个绘制轮次后回收。单页短行能复用顶点，最多缓存 128 项。缓存只保留排版对象的弱引用，连续两个绘制轮次未用的项会失效。字体回退和复杂排版仍可走 egui 的文字绘制路径。

组件库使用者可以通过 [control_family](../src/typography.rs) 为按钮和偏好控件单独提供常规字重。没有该字体族时，控件沿用文字样式的字体。示例未设置 `MIUIX_FONT` 且自动加载 MiSans Medium 时，才会查找同目录下的 MiSans Regular。仓库不分发字体。
