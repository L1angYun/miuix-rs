# 底栏手势回放

以 [Compose Desktop b461048b](https://github.com/compose-miuix-ui/miuix/tree/b461048b56b03983076a7c86d242410c8a1d3553) 的实际 Home 页为参照。两端均为 720 × 1563 像素、1.75 倍显示密度、60 Hz 帧时钟和本机 MiSans。每个场景从独立窗口状态起步，覆盖浅色和深色。

[录制器](../tools/compose-reference/GestureProbe.kt)将指针输入交给上游应用，保存事件序列、时间、选中页、横向位移和原始画面。[Rust 回放器](../desktop/src/demo/bar_snapshots/replay.rs)按同样的顺序发送输入，选中项和动画完全由应用计算。录制和回放的结果分开保存。

## 验证结果

174 个关键帧的选中页和最终绘制的整数像素横向位移均匹配。位移按应用绘制时的取整规则计算，内部浮点进度仍可能不同。表中为 8 位 RGB 平均绝对误差。每个位置先比较原图，再对同一组的关键帧取算术平均。0 才是像素相同。底栏矩形见[静态对照](DESKTOP.md#三种底栏)。

| 底栏 | 帧数 | 全图 | 底栏 | 短按 | 长按 | 拖动 | 滚轮 | 单帧最大底栏差异 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 玻璃悬浮栏 | 58 | 0.528 | 0.883 | 0.918 | 0.918 | 0.922 | 0.745 | 1.086 |
| 普通悬浮栏 | 58 | 0.504 | 1.008 | 1.015 | 1.015 | 1.007 | 0.992 | 1.288 |
| 贴底导航栏 | 58 | 0.453 | 0.560 | 0.575 | 0.570 | 0.534 | 0.562 | 0.667 |
| 合计 | 174 | 0.495 | 0.817 | 0.836 | 0.834 | 0.821 | 0.766 | 1.288 |

本轮差异最大的底栏帧是 `dark-original-scroll-middle`，对应第 16 帧。选中页、横向位移、玻璃折射、文字边缘和按压弹簧分别检查。滚轮的纵向动作不能仅由横向位移判断，应同时查看标题折叠、列表首项与手柄。

## 复现

首次运行请先按[桌面环境说明](DESKTOP.md#Windows-上复现)准备 Kotlin 副本和 Rust 发布版。下列命令使用相同的参考工程和时钟。

```powershell
python -B tools/compose-reference/gestures.py --reuse --rust target/release/miuix-desktop.exe --output target/gestures --html target/gesture-report
python -B tools/compose-reference/test_gestures.py
```

打开生成目录下的 `click.html`、`hold.html`、`drag.html` 和 `scroll.html` 可对照原图、局部裁剪和差异图。全部画面已内嵌，可离线查看。只更新 Rust 时去掉 `--reuse` 并保留原输出目录。脚本会比对参考文件和事件清单，并在匹配失败时返回非零退出码。

结果只覆盖这组固定输入。不同刷新率、系统手势、手指抬起的速度、多点触摸和输入法弹窗仍需在设备上验证。命令行离屏回放不包含系统合成时延。
