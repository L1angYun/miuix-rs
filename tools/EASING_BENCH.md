<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 缓动曲线与导航栏的 CPU 开销

[示例](../examples/easing_cost.rs) 直接调用所链接库的 `fast_out_slow_in`、`GlassTween` 与 `NavigationBar`，无需窗口、GPU 或系统字体。在仓库根目录运行以下命令，分别输出计时和独立的浮点采样 CSV。

~~~text
cargo run --locked --release -p miuix --example easing_cost
cargo run --locked --release -p miuix --example easing_cost -- --audit
~~~

## 成对测量

在两份或三份待比较的源码中放入同一份示例，分别执行 `cargo build --locked --release -p miuix --example easing_cost`。固定工具链、锁文件、编译选项与机器。若要单独评估求解器，仅改变库中对应实现。将不同构建的 `target/release/examples/easing_cost` 程序分别保留在独立路径，Windows 上带 `.exe` 后缀。待编译结束后，用实际路径替换下列 A、B、C。首行自测只估计噪声。

~~~text
python -B tools/easing_bench.py "B" "B" --output target/easing --self-check --rounds 4
python -B tools/easing_bench.py "A" "B" --output target/easing
python -B tools/easing_bench.py "A" "B" "C" --output target/easing
python -B tools/easing_bench.py --verify "target/easing/easing-实际目录名"
~~~

[比较脚本](easing_bench.py) 只用 Python 3.9+ 标准库。默认 12 个区块，每个区块串行启动每个版本各一次。两端按 AB、BA、BA、AB 循环三次，三端按 ABC、CBA、BCA、ACB、CAB、BAC 循环两次。可用 `--rounds` 指定完整循环覆盖的区块数，最多 192。每进程每场景预热 2 批，计时 9 批。每份新记录以 `metrics.json` 写成为准。`--verify` 只读取该目录下的 CSV 与 JSON，重新计算汇总并检查原始文件摘要。旧格式没有文件摘要，只能复核采样结构、统计值和曲线比较结果。

## 如何读数

- `summary.csv` 的每组耗时为批耗时除以组数。各进程先取九批中位数，同一区块内算 `100 × (后者 / 前者 − 1)`，再取区块中位数 `median_delta_pct`。负值表示后者耗时更低。`mad_pp` 为区块百分比差的中位绝对偏差，单位为百分点。结合两种先后顺序的中位数与自测判断波动。
- `active` 和 `callback` 对同一组打乱的内部值直接调用或通过函数指针调用。`mixed_branch` 和 `endpoints` 分别含一半和全部端点。`nav60`、`nav90`、`nav120` 逐个采样 300 ms 导航动画。以上各组计一次调用。
- `nav11` 按五项导航和底距模拟 11 条轨道，静止轨道跳过曲线。`sheet2` 同步采样位移和暗幕，`press` 包含 20 ms 延迟及 160 ms 动画。每组计一次更新，原始 CSV 的 `calls`、`exits` 是整批逻辑调用数及其中的端点数。
- `widget90` 在真实 egui 上下文中预跑第 3 帧，计时第 4 至 22 帧，每组计一帧。包含导航栏布局，未计 GPU、窗口合成与刷新等待。微基准降幅不能直接换算成应用帧率。
- `metrics.json` 保存程序摘要、运行顺序和 4,103 个独立输入的比较。B 始终是数值参照，允许不同版本的输出有差异。查看 `max_abs_vs_B`、采样逆序数、超界数及第 22 帧中间图标相对顶距 `widget90_y22`。导航回归用例的目标是 12 px。离散采样无法证明整个区间的精度。
