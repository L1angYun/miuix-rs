<!-- SPDX-License-Identifier: GPL-3.0-only -->
# 浮层打开时的文字更新

`overlay_opening.py` 在 Compose Desktop 的 `OverlayContentUpdateTest` 三个用例中保留原断言，并在每个断言前读取一次语义树。每个控件各有四行读数。它们反映指定测试时刻文字节点的状态，无法证明像素可见性或 Rust 端表现。

在仓库根目录使用 Windows PowerShell。需要已有 `capture.py --source` 准备的 Kotlin 工作目录。默认用 `capture.BUILD`，也可通过 `--build` 指定同一上游版本及采集工具准备的目录。

~~~powershell
$tool = 'tools/compose-reference/overlay_opening.py'
python -B -X utf8 $tool --check
python -B -X utf8 $tool --output target/overlay-opening
python -B -X utf8 $tool --verify target/overlay-opening
python -B -X utf8 $tool --trace target/overlay-opening/nodes.tsv
python -B -X utf8 -m unittest discover -s tools/compose-reference -p test_overlay_opening.py
~~~

只有 `--output` 会启动 Gradle。可使用 `--gradle` 指定本地 Gradle 9.9.4，缓存备齐桌面测试依赖后可加 `--offline`。请使用工作目录外的全新输出目录，避免同时在同一 Kotlin 目录构建。临时测试源码、初始化脚本和测试报告均指向输出目录。Gradle 仍会更新普通编译产物及缓存。仅当任务成功并通过全部校验后写入 `result.json`。

`--check` 校验工作目录及生成的 Kotlin 源码。`--verify` 离线复核生成文件、读数和清单的一致性。`--trace` 单独检查 UTF-8 TSV，接受带 BOM 和 CRLF 的文件，无法核实来源。

| 阶段 | 输入 | 语义树中的 Loading / Ready / Complete 数量 |
| --- | --- | --- |
| before | Loading | 0 / 0 / 0 |
| first | Ready | 0 / 1 / 0 |
| idle | Ready | 0 / 1 / 0 |
| after | Complete | 0 / 0 / 1 |

`elapsedMs` 由测试时钟给出。Dialog 和 BottomSheet 打开两帧后记录 before，ListPopup 打开三帧后记录。输入更新后再前进一帧记录 first。恢复自动推进并等待空闲后记录 idle，随后再次更新并等待空闲记录 after。后两次等待的时长可变。
