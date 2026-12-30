<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 滑杆离线读数

`slider_readback.py` 仅从已有录制目录读取清单、原始 TSV 和 PNG，向标准输出写 JSON。使用与 `control_compare.py` 相同的 NumPy 和 Pillow，不启动应用或编译。可一次比较多个归档，或指定分开存放的两端目录。

~~~powershell
$tool = 'tools/compose-reference/slider_readback.py'
python -B $tool target/sliderlab25 target/slider-extra25
python -B $tool --compose D:/archive/compose --rust D:/one/rust --rust D:/two/rust --details
python -B tools/compose-reference/test_slider_readback.py
~~~

归档根目录应包含 `compose/` 及可选的 `rust/`、`build-*/rust/`。独立目录直接指向各自包含 `manifest.json` 的文件夹。只有 Compose 时只做单端校验。多个 Rust 构建分别报告。Compose 的 sha256 指清单，Rust 的 sha256 指录制时的执行文件。每个 Rust 清单必须引用配对的 Compose 清单，并共享它的上游及录制参数。工具通过全部输入 TSV 的摘要确认完整轨迹，支持沿用同一轨迹的不同版本。只收录固定的 720 × 1563、1.75 倍、60 Hz、明暗双主题两套归档。

- 横向 844 张。原先的 24 张稀疏观察与密集观察重复，保留在 all 中并逐一核对原始图片摘要，nonRepeated 单列其余 820 张。横向中心使用蓝色轨道中白色手柄的红通道覆盖率，中间七条弦定位。带刻度时改测白芯，半径仅为下界。汇总延续每图首柄的口径，详细结果列出两个可见端点。
- 补充 178 张。覆盖竖向连续滑杆、步进、磁吸、禁用，以及范围重叠和交接。用双阈值估算轨道内可见芯部的形心和等效半径。部分交叠时，仅当两侧圆弧、拟合残差与并集掩膜吻合才分开读取。完全重合按一个可见轮廓计数，结合后续分离方向校验归属，不推断被遮挡的中心。汇总包含所有可读轮廓。
- 中心以物理像素计，横向 axis 为 x，竖向为 y，均从屏幕左上起算。首次命中同时检查轨道位置、后续放大或位移和首段效果。首个步进未跨档时额外检查拖动轨道变暗。图像不能确认内部状态、回调次数或触觉反馈。

regionMae 先算每帧原始区域的 RGB 绝对差均值，再对所有帧等权平均。芯部无法配对时保留图像误差并省略不完整的几何均值。`--details` 列出每个观察的帧号、中心、半径和差值。`--inventory` 仅验证清单、文件集合和 TSV，跳过 PNG 内容与交互校验。退出码 1 表示归档无效，2 表示检测到读数异常或差异超过诊断阈值。原始截图与轨迹始终保留。
