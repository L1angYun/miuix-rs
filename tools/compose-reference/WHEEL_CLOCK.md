# 首页滚轮的高刷新率重放

这是独立的离屏实验。使用浅色玻璃首页，窗口为 720×1563，密度 1.75。每组单独启动一个 JVM，先验证协程计时器，再在同一次 EDT 调用中完成建场、滚轮输入、绘制、语义检查和释放。Rust 端需要带 `--replay-wheel-clock` 的 miuix-desktop。两端没有测量显示器实际呈现率。

当前录制和对照环境为 Windows x64。预备运行时包含 Windows x64 的 Skiko 库，默认命令使用 gradlew.bat 和 java.exe。Rust 的 LineWheel 也只在 Windows 接管行滚轮。可在其他系统上尝试离线核验现有文件，结果不能代表 macOS 或 Linux 的原生滚动行为。

各组使用固定虚拟时刻，与主机显示器频率无关。每个输入帧执行一次 UI 更新，更新内部可能发生多次布局。Rust 只在六个指定阶段输出 GPU 截图。首个滚轮前同帧发送一次 Move，反向滚轮沿用同一位置，没有模拟离开、重新进入、系统悬停计时或触控板输入。

## 命令

从仓库根目录运行，使用与 `gestures.py` 相同的 Python 依赖和 JDK 21。首次录制时将 `$source` 指向 `capture.REVISION` 指定版本的上游检出。示例用本地 Gradle 缓存，已有 Gradle 可另传 `--gradle`。每次输出均使用新目录。

~~~powershell
$tool = 'tools/compose-reference/wheel_clock.py'
$source = '../miuix'
$rust = 'target/debug/miuix-desktop.exe'
python -B $tool --source $source --offline --output target/wheel-first
python -B $tool --recorded target/wheel-first/compose
python -B $tool --recorded target/wheel-first/compose --rust $rust --output target/wheel-replay
~~~

首条命令可直接加 `--rust $rust`，同一目录便有 compose 和 rust。后两条命令只读取保存的 Kotlin 轨迹，不启动 Java。需要独立复测时可复用专用构建目录并重新编译。

异常退出也可能返回 1。应同时检查进程状态和新输出目录中的 `rust/metrics.json`，确认全部十组 strictFirst 均存在后再读取差异。启动失败、截断、校验异常或进程被终止时，不把临时目录或控制台中的部分行当作结果。若参考已发布，可用 `--recorded` 保留它并将后续重放写到新目录。

~~~powershell
python -B $tool --reuse --offline --output target/wheel-repeat
python -B -m unittest discover -s tools/compose-reference -p test_wheel_clock.py
~~~

`capture.prepare` 在 `target/wheel-clock-版本-摘要` 创建专用副本。仅此副本把 `WheelClock.kt` 追加到 `GestureProbe.kt`，把 Probe.render 的帧时刻来源切换到 WheelClock.nanos。沿用原有 Probe、调度器、输入坐标、逐帧检查和截图，不依赖 Java 反射。复制和核验共用同一覆盖内容，编译前和录制后均运行 `capture.check_prepared`。常规 60 Hz 工具仍使用原来的源码和构建目录。普通录制、旧版参考和独立复测无法代替首次高刷录制。

## 两套时间表

|模式|首次滚轮 ns|反向滚轮 ns|60 / 90 / 120 / 144 / 165 / 240 Hz 总调用数|从 idle 起逐帧计分|
|---|---:|---:|---|---|
|pinned|66,666,667|1,083,333,333|126 / 188 / 247 / 297 / 339 / 489|123 / 185 / 244 / 294 / 336 / 486|
|uniform|83,333,333|1,083,333,333|126 / — / 251 / 301 / — / 501|122 / — / 242 / 290 / — / 482|

pinned 保留 60 Hz 的前五帧、两次输入及六个截图的绝对时刻。其余时刻在相邻观察点间按目标间隔推进，144 Hz 在第 33、149、152 帧分别缩短至 5,555,556、1,388,889、2,777,777 ns。uniform 全程使用等间隔时间网格，首次输入放在 1/12 秒，idle 和 settled 都取下一次滚轮前一帧；90 与 165 Hz 无法把 1/12 秒落在整数帧上，因此只录制 pinned。所有时间先按有理数计算，再一次舍入至纳秒。协程和事件时间向下取整至毫秒，绘制保留纳秒。两种模式单列。

## 结果核对

`compose/manifest.json` 保存版本、驱动和输入文件散列及每组的观测值。组内 `clock.tsv` 是计划，`ns.txt` 和 `returned.tsv` 分别记录取用时刻和调用返回后的帧号、纳秒、毫秒及阶段。uiFrames 逐项核对实际取用时刻，Compose 还要求每帧有返回记录。第 3 帧起每帧有一行 `timeline.tsv`，六张 PNG 的正文语义节点也须与这些行一致。先按原 60 Hz 规则检查 pinned-60，再逐组核对事件顺序、坐标、滚轮量、导航目标和各自的时间表。

`rust/metrics.json` 中 strictFirst 按两端各自 idle 的正文坐标计算位移。相同帧号、相同纳秒的位移必须完全相同，不移帧、不插值。差异保留帧号、纳秒和双方像素值。成功重放后若仍有差异，写完全部十组结果再返回 1。输入不合规时校验报错，不发布新的 Rust 计分。仅录制或核验参考时返回 0 表示参考完整。
