# 底栏手势回放

**B20 首次严格比对未通过。** 24 条轨迹共 3,000 帧，选中页和横向像素位移逐帧匹配。滚轮的 738 帧中有 12 帧纵向位移不同，最大相差 37 像素。玻璃悬浮栏的明暗两条滚轮轨迹在首次录制时都匹配，独立复测仍有波动。

参照 [Compose Desktop abf5e6d5](https://github.com/compose-miuix-ui/miuix/tree/abf5e6d526352382cd71c78c518ef249dbc3d51e) 的实际 Home 页。两端均为 720 × 1563 像素、1.75 倍显示密度、60 Hz 虚拟帧时钟和本机 MiSans。每个场景独立启动。短按和持续按压从 Home 切到 Icon 再返回。横拖从 Home 到 Color，松手后玻璃悬浮栏选中 Color，另两种栏留在 Home。

Compose Desktop 的矩形回调也会经由 Swing 调度。B20 的[录制器](../tools/compose-reference/GestureProbe.kt)用 `EventQueue.invokeAndWait` 将每个场景的创建、输入、布局、绘制和关闭放在事件派发线程的一次任务中。虚拟时钟仍控制帧时间和按压超时。[Rust 回放器](../desktop/src/demo/bar_snapshots/replay.rs)按记录的时间和坐标发送鼠标事件，应用自行计算选中项和动画。横向比较采用绘制时取整的物理像素，内部浮点进度仍可能不同。

## 验证结果

174 组关键帧原图都有像素差异。表中为 8 位 RGB 平均绝对误差，先逐图计算，再对同组关键帧取算术平均。四个手势列只统计[底栏矩形](DESKTOP.md#三种底栏)。每种栏的 58 组图包含浅色和深色各 7 次短按采样、8 次持续按压采样、8 次横拖采样和 6 次滚轮采样。

| 底栏 | 帧数 | 全图 | 底栏 | 短按 | 持续按压 | 拖动 | 滚轮 | 单帧最大底栏差异 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 玻璃悬浮栏 | 58 | 0.089 | 0.343 | 0.328 | 0.326 | 0.385 | 0.325 | 0.564 |
| 普通悬浮栏 | 58 | 0.087 | 0.276 | 0.280 | 0.279 | 0.263 | 0.285 | 0.343 |
| 贴底导航栏 | 58 | 0.075 | 0.177 | 0.192 | 0.189 | 0.159 | 0.167 | 0.316 |
| 合计 | 174 | 0.084 | 0.265 | 0.266 | 0.265 | 0.269 | 0.259 | 0.564 |

底栏差异最大的是深色玻璃栏横拖后的第 82 帧 `dark-glass-drag-settled`。比较保留背景、边界、文字及按压动画的全部差异。

### 滚轮轨迹

每条滚轮轨迹从第 3 帧到第 125 帧，共 123 帧。Compose 在第 4 帧收到 +3 的滚轮输入，第 65 帧收到 −3。以各端第 3 帧的 `Basic Component` 标题顶边为起点，上移为正。首次录制有 726/738 帧匹配，浅色贴底栏、深色普通悬浮栏和深色贴底栏各有以下四帧不同。

| 纵向位移（像素） | 第 5 帧 | 第 6 帧 | 第 70 帧 | 第 71 帧 |
| --- | ---: | ---: | ---: | ---: |
| 首次 Compose 录制中有差异的三条轨迹 | 48 | 74 | 26 | 0 |
| Rust 回放 | 11 | 48 | 63 | 26 |
| Rust 减 Compose | −37 | −26 | +37 | +26 |

保留同一次 Rust 回放，将首次完整录制和另 5 个独立 JVM 的滚轮录制逐一与它比较。6 轮中纵向位移不同的帧数依次为 **12、20、12、8、20、20**。36 条滚轮轨迹均完成往返。每轮的 6 份滚轮事件记录和 36 张滚轮关键帧 PNG 与首次录制逐文件相同。截图取自第 3、4、9、16、64、125 帧，恰好避开全部差异帧。

[复测诊断](../tools/compose-reference/gesture_variants.py)显示，714 个位置在 6 轮中保持稳定，全部与 Rust 匹配。另 24 个位置集中于每个场景的上述四帧，只观测到表中两组位移。下表列出每条轨迹从头到尾匹配的录制轮次。

| 底栏 | 浅色 | 深色 |
| --- | --- | --- |
| 玻璃悬浮栏 | 1、3、4 | 1 |
| 普通悬浮栏 | 1、4 | 2、3、4、5、6 |
| 贴底导航栏 | 4 | 3 |

**没有一轮同时匹配全部 6 个场景。** 严格判定始终采用首次录制。

B19 使用旧上游 `b461048b`，5 轮分别有 8、16、12、130、12 帧不同。第 4 轮浅色普通悬浮栏未响应反向滚轮。B20 的 6 轮未再观察到该现象。上游和录制线程均有变化，无法据此确定原因。

## 复现

先按[桌面环境说明](DESKTOP.md#windows-上复现)准备当前上游的 Kotlin 副本和 Rust 发布版。从仓库根目录运行。若仅有 B19 副本，把首次命令的 `--reuse` 换成 `--source ../miuix-upstream`，确保上游已检出 `abf5e6d5`。

```powershell
python -B tools/compose-reference/gestures.py --reuse --rust target/release/miuix-desktop.exe --output target/gestures --html target/gesture-report
python -B tools/compose-reference/test_gestures.py
python -B tools/compose-reference/test_gesture_variants.py
```

严格比较有差异时，第一条命令仍会写入 `target/gestures/metrics.json` 和离线报告，然后返回退出码 1。查看 `timeline.mismatches` 可见全部差异帧。打开 `target/gesture-report` 下的 `click.html`、`hold.html`、`drag.html` 或 `scroll.html`，可对照原图、底栏裁剪和差异图，或跳转到未截图的轨迹帧。只更新 Rust 时去掉 `--reuse` 并保留原输出目录。脚本会核对参考文件和事件清单。

首次录制和回放完成后，可再启动 5 个 JVM，只复测滚轮。请保留 `target/gestures`，使用全新的复测目录并配置好 `JAVA_HOME`。

```powershell
$base = python -B -c "import sys;sys.path.insert(0,'tools/compose-reference');import capture;print(capture.BUILD)"
$copies = 2..6 | ForEach-Object {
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
