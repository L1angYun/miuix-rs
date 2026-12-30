<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 画刷图像上传对照

[brush_pair.py](brush_pair.py) 用 Python 3.9+ 标准库串行启动两份 Rust 单元测试程序。它只选择 [gpu::pressure::brush_pressure](../desktop/src/gpu/pressure.rs)，无需打开窗口。采集需要本机可用的 wgpu 硬件适配器。离线复查不需要适配器、Rust 或原程序。

## 构建与运行

在基线和候选两份源码的仓库根目录分别执行下列命令。两份代码都要包含相同的 BRUSH1 探针。使用相同的 Rust 工具链、构建参数、依赖和运行环境。

~~~text
cargo test --locked --release -p miuix-desktop --lib --features demo --no-run
~~~

取本次 Cargo 输出中对应 src/lib.rs 的 miuix_tauri 测试程序路径，Windows 下带 .exe。若复用同一构建目录，先把基线程序复制到独立路径，保留执行权限。请勿传入桌面应用 miuix-desktop。下例中的 A、B 分别替换为基线、候选测试程序的路径。根据系统将 python 替换为 python3。

~~~text
python -B tools/brush_pair.py "A" "A" --output target/brush --cases scan33 --rounds 2 --frames 64 --allow-self
python -B tools/brush_pair.py "A" "B" --output target/brush --cases scan32 scan33 scan64 --rounds 4 --frames 128
python -B tools/brush_pair.py "A" "B" --output target/brush
~~~

第一条自测只估计波动。默认拒绝内容相同的程序。每场景默认 4 对，首场景交替 AB、BA，下一场景反转起始顺序。每端每次启动独立进程，预热 64 帧后采集 128 帧。轮数须为 2 至 32 的偶数，采样帧数须为 64 至 3584 的 64 倍数。脚本只在子进程设置 MIUIX_BRUSH_CASE 和 MIUIX_BRUSH_FRAMES。普通 GPU 回归不设置这两个变量，仅做短程检查，不能用作计时样本。

| 场景 | 每帧输入 |
| --- | --- |
| scan32、scan33、scan64 | 固定顺序绘制全部 32、33、64 张源图 |
| replace1、replace32 | 共 32 张，每帧新建 1 张或整批图像及画刷快照 |
| pulse64 | 两套各 32 张，每 32 帧仅切换一帧，随后恢复 |
| rotate32 | 32 张图每帧轮换首图，集合相同 |
| rolling64 | 64 张图中显示连续 32 张，逐帧前移一张 |
| reverse33 | 33 张图逐帧正反交替 |

## 读数和复查

每次采集在输出目录中新建一个 pressure-* 子目录。以终端最后打印的 metrics.json 为完成标志。每次采集都核对退出码、测试名、适配器信息（含设备报告的驱动字段）、场景参数、连续帧号、上传数、载荷及分段计时。超时、测试失败、样本不全、适配器变化或程序摘要前后变化都会中止。保留已写的日志和非空标准错误，已有成功目录不受影响。

- 每次启动保留原始 .log 和逐帧 .csv。runs.csv 按启动汇总，phases.csv 单列短暂切换、恢复、下一帧、其余帧以及正反方向。pairs.csv 保留同场景同轮的配对差。metrics.json 分别列出合并全部原始帧的分布、AB 和 BA 分组以及全部配对差的中位数。
- 时间列单位为毫秒。prepare 是图像和快照更新，ui 包括输入与画刷准备，submit 是两次绘制提交，wait 是最终完成等待，other 是区间间隙。P95 取最近秩。吞吐用累计工作量除以累计整帧耗时。每帧两个 egui 上下文共享一个渲染器，串行提交后等待完成。
- saved 为 A 减 B，draws_s_gain_pct 是 B 相对 A 的每秒绘制量增幅。AB 与 BA 趋势不一致时需考虑顺序波动。payload_MiB_s 按直接图像上传调用的逻辑载荷计算，每张 128 × 128 × 4 字节。它不能推断总线带宽、独立 GPU 执行时间或显存峰值。

将下面的 pressure-xxx 替换为完整录制的实际子目录。复查读取原始日志，重算所有 CSV 和汇总，核对文件摘要。它不会运行清单中的路径，也无法证明原程序的来源。第二条运行离线模拟测试。

~~~text
python -B tools/brush_pair.py --verify target/brush/pressure-xxx
python -B -m unittest discover -s tools -p "test_brush_pair.py"
~~~
