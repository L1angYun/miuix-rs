# 首页滚轮布局双序复测

这个实验只驱动首页鼠标滚轮。它保留原始手势录制及严格比较结果，另外保存两份无额外观测的 Kotlin 录制和若干份终帧实验。比较对象是正文标题相对第 3 帧上移的物理像素数。

## 命令

在仓库根目录运行。沿用 gestures.py 已准备的当前上游、example/shared/gestures.args、原有 Python 依赖和完整 JDK 21。把 $recording 指向已核验的 compose 目录，其中应有 manifest.json 和 timeline.tsv。若 JAVA_HOME 指向旧版本，请在第一条 Python 命令后加 --jdk 和 JDK 21 根目录。

~~~powershell
$recording = 'target/gestures/compose'
$experiment = 'target/wheel-boundary'
python -B tools/compose-reference/wheel_boundary.py --recorded $recording --output $experiment
python -B tools/compose-reference/wheel_boundary.py --recorded $recording --analyze $experiment
~~~

输出目录必须尚不存在。首次检查可用 --frames 5 70，只改变终帧实验的数量，两次普通录制仍完整执行。默认终帧为 5、6、70、71。第二条命令仅读取既有文件，核对输入、驱动和输出摘要，重新计算 report.json 并检查一致性，无需 Java。

## 无额外观测的录制

raw-forward 和 raw-reverse 各在一个新 JVM 中逐个调用原版 Kotlin Probe.run。正序为浅色玻璃、浅色普通、浅色贴底、深色玻璃、深色普通、深色贴底。反序只颠倒这六个场景，场景内部时间始终递增。每个场景仍在同一个 EDT 回合完成，使用 720×1563、密度 1.75 和 60 Hz 虚拟时钟。第 4 帧移动指针并滚动 +3，第 65 帧滚动 −3。两次都执行至第 125 帧，沿用原版的六次截图及逐帧语义检查。

report.json 中 recorded 保留输入录制，raw 分列两个顺序的完整轨迹。各数组下标 0 对应第 3 帧。rawVsRecorded 记录每次复测相对原始录制不同的帧号，rawOrderDifferences 只列正序和反序之间的差异。原始录制可能包含其他手势，本实验两次复测只运行滚轮，因此顺序差异本身不能证明某种主题导致了延迟。

## 终帧实验

每个终帧和顺序单独启动 JVM，沿用同一 Kotlin Probe.event 和 Probe.render 以及相同的输入、时间和截图时点。stop-帧号-顺序 目录按场景存放输出。每个场景到达指定帧后依次采样四次，此后立刻释放场景，不再推进时间或绘制下一帧。

| 阶段 | 本次读取前的操作 |
| --- | --- |
| rendered | 原始 render 返回 |
| reread | 再读一次相同状态 |
| notify | 送达待处理的快照通知 |
| measure | 调用 measureAndLayout |

terminalExperiments 按顺序、帧号和场景分列这四次读数。terminalByOrder 和 terminalSummary 中各阶段的 BodyChanges 均与紧邻前一步相比。instrumentedVsRaw 比较探针第一次读数与相同顺序的普通录制，便于判断观测本身或复测波动的影响。不同终帧的数据属于不同进程，不能拼成一条新的普通轨迹。

model.tsv 在滚轮发送前后和绘制后记录顶栏状态、列表首项与实际测量的顶部留白。changedDuringSend 表示发送返回前至少一项已经变化。同值读数不能证明输入尚未处理。boundary.tsv 另存焦点、密度、标题和正文位置、语义滚动轴、待布局标志及标题分支高度。barHeight 是标题与列表分支分开处的候选高度，缺失记为 −1。

previousToCurrentHeight 统计重测时列表留白从前一帧候选高度改用当前候选高度、正文等量移动且候选高度保持不变的次数。residualPx 用正文位移减去留白减少量和首项滚动增量。若首项索引已变则留空。两个强制步骤连续执行，不能据此单独归因。探针反射读取原 Kotlin 和 Compose 的内部字段，升级上游后应重新核对绑定。
