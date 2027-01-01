<!-- SPDX-License-Identifier: GPL-3.0-only -->
# NumberPicker 纹理生命周期和上传

[桌面测试](../desktop/src/demo/bar_snapshots/replay/controls/picker_budget.rs) 内置 [DENSE_PICKERS](compose-reference/controls.py) 的五种手势与 Compose 选值。浅色和深色各跑一遍，每场使用独立 egui 上下文。无需 GPU、参考图片、外部录制或 Python。建议在同一 Windows 机器、同一套 MiSans 字体和相同构建参数下对照，保持 MIUIX_FONT 未设置。

在项目根目录运行。第一条普通测试用一张 4×3 纹理校验新增、局部写入、丢弃无引用更新和释放。完整采集同时需要 `--ignored` 和环境变量，未指定路径时跳过。每次采集使用全新的 TSV 绝对路径。

~~~powershell
cargo test --locked -p miuix-desktop --lib picker_uploads_distinguish
$env:MIUIX_PICKER_BUDGET_TSV = Join-Path $PWD 'target/picker-a.tsv'
cargo test --locked -p miuix-desktop --lib picker_dense_budget -- --ignored --nocapture
~~~

固定 720×1563、1.75 倍密度、60 Hz。10 场合计推进 820 次，逐次检查 770 个捕获的时钟、选中值及纹理数收支。通过后生成 3,080 行数据。每个捕获的 `all` 是 `atlas`、`mask` 和 `other` 三类的合计。当前或上一帧有元数据的文字图集和整行字形掩码分别归入前两类。其余包含 egui 自带图集和同一间隔内创建、释放且无法分类的纹理。

- 控制台 `PICKER1` 分别汇总 10 个首帧与 760 个后续帧。首帧合并 tick 0–5 的更新。上传字节的 p95 使用含零帧的最近秩。
- `created` 统计裁剪前首次收到完整写入的不同纹理 ID，`frees` 统计释放命令。每场最后仍存活的纹理随上下文销毁，不追加释放帧。
- `full` 和 `partial` 统计桌面渲染器过滤已退役更新后保留的整张和局部写入次数。已有纹理也可整张重写。`upload_B` 为这些图像的负载字节，`pruned_B` 为被过滤字节。
- `live` 与 `live_B` 是捕获时 egui 管理器记录的存活纹理数与逻辑字节数。本测试没有测量实际显存、总线流量或渲染耗时。

## B33 复测

剔除首帧后，760 帧共创建 198 张纹理，发出 6 条释放命令，保留 198 次完整写入和 2,376 次局部写入。更新负载为 25,055,000 字节，逻辑存活峰值为 2,752,172 字节。和 B28 的 25,078,352 字节相比减少 23,352 字节，约 0.09%。本组数据中，小块差分没有减少写入次数。用于对比的 CPU 图像有单独的容量上限，不计入逻辑纹理字节。
