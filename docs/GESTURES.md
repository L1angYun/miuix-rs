# 底栏手势回放

以 [Compose Desktop b461048b](https://github.com/compose-miuix-ui/miuix/tree/b461048b56b03983076a7c86d242410c8a1d3553) 的实际 Home 页为参照。两端均为 720 × 1563 像素、1.75 倍显示密度、60 Hz 帧时钟和本机 MiSans。每个场景从独立窗口状态起步，覆盖浅色和深色。

[录制器](../tools/compose-reference/GestureProbe.kt)将指针输入交给上游应用，保存事件序列、时间、选中页、横向位移、滚轮首项相对起点的纵向位移和原始画面。[Rust 回放器](../desktop/src/demo/bar_snapshots/replay.rs)按同样的顺序发送输入，选中项和动画完全由应用计算。录制和回放的结果分开保存。

## 验证结果

24 条轨迹共 3,000 帧，选中页和最终绘制的整数像素横向位移逐帧匹配。另对照 174 组关键帧原图。位移按应用绘制时的取整规则计算，内部浮点进度仍可能不同。表中为 8 位 RGB 平均绝对误差。每个位置先比较原图，再对同一组的关键帧取算术平均。0 才是像素相同。底栏矩形见[静态对照](DESKTOP.md#三种底栏)。

| 底栏 | 帧数 | 全图 | 底栏 | 短按 | 持续按压 | 拖动 | 滚轮 | 单帧最大底栏差异 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 玻璃悬浮栏 | 58 | 0.094 | 0.371 | 0.365 | 0.364 | 0.435 | 0.301 | 0.791 |
| 普通悬浮栏 | 58 | 0.091 | 0.291 | 0.300 | 0.299 | 0.279 | 0.287 | 0.350 |
| 贴底导航栏 | 58 | 0.079 | 0.196 | 0.207 | 0.205 | 0.179 | 0.192 | 0.330 |
| 合计 | 174 | 0.088 | 0.286 | 0.291 | 0.289 | 0.298 | 0.260 | 0.791 |

本轮差异最大的底栏帧是 `dark-glass-drag-settled`，对应第 82 帧。玻璃导航栏在上游关闭了折射。比较时仍保留背景采样、边界、文字和按压动画造成的全部差异。

### 滚轮轨迹

首次严格比对时，738 个纵向位置中 730 个相同。浅色贴底栏和深色普通悬浮栏各在第 5、6、70、71 帧不同，Rust 相对 Kotlin 的差值依次为 −37、−26、+37、+26 像素。脚本保留各帧的实际值并返回非零退出码。

同一组输入在五个独立的 Kotlin JVM 中重复运行，分别有 8、16、12、130、12 帧与该次 Rust 回放不同。第 4 轮的浅色普通悬浮栏没有对反向滚轮作出响应，3 张关键帧发生变化。[多次录制的诊断程序](../tools/compose-reference/gesture_variants.py)保留原始观测和异常标记，独立列出以下统计。

- 计入全部观测，600 个位置稳定，138 个位置在重复录制时有变化。
- 单列能完成往返的轨迹，714 个稳定位置全部相同，另 24 个位置有变化，Rust 值都出现在上游实测值中。变化集中在标题折叠后内容留白生效的时刻。
- 6 个场景分别都能找到一条逐帧相同的上游完整轨迹。没有同一次 JVM 录制同时匹配所有 6 条，不能按帧拼接成一次通过的结果。

## 复现

首次运行请先按[桌面环境说明](DESKTOP.md#Windows-上复现)准备 Kotlin 副本和 Rust 发布版。下列命令使用相同的参考工程和时钟。

```powershell
python -B tools/compose-reference/gestures.py --reuse --rust target/release/miuix-desktop.exe --output target/gestures --html target/gesture-report
python -B tools/compose-reference/test_gestures.py
python -B tools/compose-reference/test_gesture_variants.py
```

打开生成目录下的 `click.html`、`hold.html`、`drag.html` 和 `scroll.html` 可对照原图、局部裁剪和差异图。报告按当前主题和底栏显示逐帧轨迹、数值表及差异帧跳转。轨迹中的当前帧和实际保存原图的帧分别标明。全部画面已内嵌，可离线查看。只更新 Rust 时去掉 `--reuse` 并保留原输出目录。脚本会比对参考文件和事件清单，并在匹配失败时返回非零退出码。

要复查上游自身的波动，可在首次录制成功后继续运行。请使用全新的复测目录，保留 `target/gestures`。下面的命令假设已配置 `JAVA_HOME`。

```powershell
$base = python -B -c "import sys;sys.path.insert(0,'tools/compose-reference');import capture;print(capture.BUILD)"
$copies = 2..5 | ForEach-Object {
    $dest = Join-Path $PWD "target/scroll-repeat-$_"
    New-Item -ItemType Directory -Path $dest -ErrorAction Stop | Out-Null
    Push-Location (Join-Path $base "example/shared")
    try {
        & "$env:JAVA_HOME/bin/java.exe" "@gestures.args" $dest 720 1563 1.75 all all scroll | Out-Host
        if ($LASTEXITCODE) { throw "JVM exited with $LASTEXITCODE" }
    } finally { Pop-Location }
    $dest
}
python -B tools/compose-reference/gesture_variants.py --output target/gestures --repeat $copies
```

复测结果写入单独的 `gesture-variants.json`，不会改写首次比对的 `metrics.json`。首次严格比对有差异时，复测程序也会返回非零退出码。

结果只覆盖这组固定输入。不同刷新率、系统手势、手指抬起的速度、多点触摸和输入法弹窗仍需在设备上验证。命令行离屏回放不包含系统合成时延。
