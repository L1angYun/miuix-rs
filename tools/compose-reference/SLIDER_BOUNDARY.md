<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 滑杆点按边界对照

[13 组输入](slider_boundary.tsv)覆盖水平、垂直、范围滑杆的步进中点和磁吸阈值，包括从右向左布局、方向反转、二者抵消及非零下界。两组轨道点按与手柄点按共用相同坐标，便于判断偏差是否与抓取位置有关。输入表不含期望值。

[Compose 探针](SliderBoundaryProbe.kt) 在上游组件上观察实际布局、按下与释放的局部坐标，依次记录 `onValueChange` 和 `onValueChangeFinished`。[Rust 示例](../../examples/slider_boundary.rs) 使用公开控件的 `response.rect`、输入事件、`changed()` 及 `finished`。每个场景只点按一次，按下与释放分帧发送。Rust 按帧返回结果，不能据此推断同一帧内多次拖动的回调顺序。

## 运行

在仓库根目录运行。使用与[桌面录制](../../docs/DESKTOP.md)一致的 JDK 21、Gradle 和上游目录。上游版本由 [capture.py](capture.py) 的 `REVISION` 指定。录制工具在 `target` 下准备独立工作目录，不改传入的源目录。

~~~powershell
cargo build --locked --example slider_boundary
$tool = 'tools/compose-reference/slider_boundary.py'
$rust = 'target/debug/examples/slider_boundary.exe'
python -B -X utf8 $tool --source ../miuix --rust $rust --output target/slider-boundary-run
~~~

首次可省略 `--rust` 只采集 Compose，支持 `--gradle` 和 `--offline`。复用已录制的 Compose 表时无需 JVM，输出需指定新目录。

~~~powershell
python -B -X utf8 $tool --recorded target/slider-boundary-run/compose --rust $rust --output target/slider-boundary-next
python -B -X utf8 tools/compose-reference/test_slider_boundary.py
~~~

## 查看结果

两端使用 1 倍密度、128 × 28 或 28 × 128 像素的独立场景。60 Hz 时钟从第 0 帧开始，第 3 帧移动鼠标，第 4 帧按下，第 5 帧释放，到第 7 帧结束。

- `compose/manifest.json` 记录版本及脚本、场景输入、原始表的摘要。复测时校验这些摘要。
- `compose/trace.tsv` 和 `rust/trace.tsv` 逐例保存轨道宽高、局部按下与释放位置以及事件。单独的 `finish` 表示手势完成且没有值变化。`change:xxxxxxxx` 保留原始单精度浮点位，范围值用第二段十六进制数记录上界。
- `metrics.json` 记录完全匹配的数量、差异案例的两端事件序列、浮点位及十进制值。即使仅差一个浮点末位也会单列。

退出码 0 表示完成单端录制或双端完全一致，1 表示回调差异，2 表示输入、归档、几何、手势完成状态或执行异常。需要画面与动画读数时，另见[滑杆离线读数](SLIDER_READBACK.md)。

## 边界读数与舍入顺序

上游 `3834c4f7` 的 `target/sliderK38/compose` 与 B28 的 `target/sliderPair31f` 记录中，13 例的尺寸、点按坐标和事件序列全部一致。10 例先变值再完成，只有 `reverse-out`、`vertical-rtl`、`range-out` 单独返回 `finish`。

- 反向点按 x = 87 时，`reverse-in` 和 `track-in` 都吸附到 25。x = 102 时，两例都未吸附到 10，但 `reverse-out` 的初值已是 12，`track-out` 则从 100 变为 12。未吸附仍可能触发值回调。
- `rtl-cancel` 和 `vertical-reverse` 的初值 27 从 `41d80000` 变为 `41d80001`。`range-rtl-out` 的下界从 `3e810625` 变为 `3e810626`，上界保持 `3f59999a`。这三例只增加一个单精度浮点间隔，直接沿用按下时的值会漏报。

点按手柄也要用 Float 计算局部中心和抓取偏移。先从点按坐标扣除偏移和半径，除以有效行程并限制到 0 至 1，再按方向镜像，得到逻辑分数 `t`。例如反向点按 x = 102 时，`1f - 88f / 100f` 与 `12f / 100f` 的单精度结果不同，足以改变磁吸判断。

[Slider.kt 的取值逻辑](https://github.com/compose-miuix-ui/miuix/blob/3834c4f779a2009968786870632f47cd2d7748b3/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Slider.kt#L1729-L1784) 优先处理步进，先将 Float 乘积 `t * (steps + 1)` 四舍五入到整数档位，再用 Double 插值并转回 Float。`step-h` 和 `step-v` 都得到 `3eaaaaab`，即最接近 1/3 的单精度值。连续模式仅在归一化距离严格小于阈值时吸附，否则用 Float 分别计算 `(1 - t) * min` 和 `t * max` 后相加。
