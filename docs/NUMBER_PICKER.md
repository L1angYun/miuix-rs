<!-- SPDX-License-Identifier: GPL-3.0-only -->
# NumberPicker 数字选择器

[`NumberPicker`](../src/pickers.rs) 从 `i32` 闭区间中选值。可以直接编辑数据，也可以启用受控模式，让父级决定是否接受每次请求。依赖和中文字体配置见[组件库接入](../README.md#组件库)。

## 桌面字形

缩放时按连续比例计算字宽和基线，保留每个数字的水平子像素位置。当前轮廓比例用 1/1024 步长近似，这是根据 Windows 桌面样本选出的拟合值。其他字体、密度和光栅化后端需要单独测量。

[B33 复测](CONTROLS.md#b33-关键帧与边界)的 770 帧选值仍全部相同，数字区平均绝对误差为 0.01798。B28 在 1.75 倍密度下测量明暗两套页面。770 帧的选值均相同，数字区平均绝对误差由 0.13732 降至 0.01798。详见[控件测量](CONTROLS.md#b28-关键帧与边界)和[纹理开销测试](../tools/PICKER_BUDGET.md)。

## 体验桌面示例

在仓库根目录运行以下命令，或从 Home 打开 NumberPicker。

```sh
cargo run --release --locked -p miuix-desktop -- --route=NumberPicker
```

[示例页](../desktop/src/examples.rs)默认打开 **Time**，初始值为 `16∶30`。上下拖动数字，观察下方 **Selected**。快速松手后它会立即显示目标时间，此时滚轮可能还在转。切换 **Settings → Demo** 可编辑其他值，三种模式在当前页面内分别保存选值。

| Demo | 列与范围 | 编辑规则 |
| --- | --- | --- |
| Time | 小时 0–23，分钟 0–59 | 两列独立循环。分钟从 59 回到 00，小时保持原值。 |
| Date | 年 1900–2100，月 1–12，日 1–当月末日 | 年或月变动时立即检查当月天数，含闰年。 |
| Custom | 1–7 | 依次显示星期一至星期日，隐藏补零开关。 |

示例默认开启 **Enabled**、**Wrap Around** 和 **Leading Zero**。关闭补零只改变标签和读数的格式。**Visible Items** 可选 3、5 或 7 行，**Item Height** 可调 36–56 个逻辑点。示例关闭了鼠标点选，库里的独立控件默认允许鼠标点选，默认关闭循环。

## 直接绑定

把小时和分钟分别保存在宿主状态里。先绘制两列，再读取两个响应，避免第一列变化时因 `||` 短路而跳过第二列。下面的离屏示例还验证了越界输入的处理。即使开启循环，传入的 60 分也会先修正到 59 分。只有继续向前选一格，分钟才会回到 00。

```rust
use miuix::{NumberPicker, egui};

fn dial(ui: &mut egui::Ui, value: &mut i32, max: i32) -> egui::Response {
    ui.add(
        NumberPicker::new(value, 0..=max)
            .width(96.0)
            .wrap_around(true)
            .click_to_select(false)
            .label(|n| format!("{n:02}")),
    )
}

fn time_editor(ui: &mut egui::Ui, hour: &mut i32, minute: &mut i32) -> bool {
    let changed = ui
        .horizontal(|ui| {
            let hours = dial(ui, hour, 23);
            ui.label("∶");
            let minutes = dial(ui, minute, 59);
            hours.changed() || minutes.changed()
        })
        .inner;
    ui.label(format!("Selected  {hour:02}∶{minute:02}"));
    changed
}

fn main() {
    let ctx = egui::Context::default();
    let (mut hour, mut minute) = (7, 60);
    let mut changed = false;
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            changed |= time_editor(ui, &mut hour, &mut minute);
        });
    });
    assert!(changed);
    assert_eq!((hour, minute), (7, 59));
}
```

[`Response::changed()`](../src/pickers/value.rs) 只反映本次调用前后的净变化。需要联动其他列时，用 `on_value_change` 依次处理拖动采样得到的不同选值。相邻同值会去重，一次大幅移动可能跳过中间行。

例如从 1 月 31 日拖到 2 月又回到 1 月，即使同一帧内月份最终没变，日期也应保留 2 月的最后一天。若直接跳到 3 月，日期仍为 31 日。[双列测试](../tests/number_picker_columns.rs)还验证了小时列变更范围时，分钟列仍可以独立循环。

## 受控模式下的确认和拒绝

每次构建控件时调用 [`controlled(true)`](../src/pickers.rs)。组件仍接收可变引用，但仅读取父级传入的值，`changed()` 保持为 `false`。需要接收请求时，在本次调用中设置 `on_value_change`。等 `ui.add` 返回后再写回已确认值，下次绘制时传入。

下面的座位数选择器只检查本次 `ui.add` 收到的最后一个请求。若请求超过余量，父级保留原值。若业务需要逐次审核，可在回调中把每个请求写入队列。

```rust
fn seats(ui: &mut miuix::egui::Ui, confirmed: &mut i32, available: i32) {
    let mut request = None;
    ui.add(
        miuix::NumberPicker::new(confirmed, 0..=20)
            .controlled(true)
            .on_value_change(|n| request = Some(n)),
    );
    if let Some(n) = request.filter(|&n| n <= available) {
        *confirmed = n;
        ui.ctx().request_repaint();
    }
}
```

| 父级操作 | 滚轮表现 |
| --- | --- |
| 拒绝全部请求 | 拖动时可预览其他行。停稳后回到父级确认值，下次拖动也从这个值开始。 |
| 延迟或合并确认 | 惯性期间收到待确认的值时继续滚动，移除首个匹配项及之前的请求。 |
| 覆盖当前选择 | 惯性期间传入一个既不在待确认队列中又不同于末次请求的值，会停止滚动并对齐新值。 |
| 手指仍在拖动时改值 | 预览继续跟随手指，停稳后按父级最新值对齐。 |
| 拖动中更改可选区间 | 受控模式保留拖动位置，按新区间下界和行号显示选项。仅更改区间不会触发回调，继续拖动或松手时按新区间请求选值。 |

[确认匹配](../src/pickers/value.rs)只比较按区间修正后的整数，重复传入相同值不会消耗队列。异步确认时应由父级过滤过期结果。比如确认 8 时已一并移除了 6 和 7，此后再传回 6 可能被视为外部改值。

## 禁用和显示范围

`ui.add_enabled` 可以在保留布局的同时关闭交互。下面用 [`labels`](../src/pickers.rs) 从区间下界开始依次提供名称，缺少名称的项回退到数字。

```rust
fn weekday(ui: &mut miuix::egui::Ui, day: &mut i32, enabled: bool) {
    let names = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
    ui.add_enabled(
        enabled,
        miuix::NumberPicker::new(day, 1..=7)
            .labels(&names)
            .click_to_select(false),
    );
}
```

- 惯性中禁用会停止滚动。直接绑定保留已提交值，受控模式回到最近的父级确认值。重新启用后从该值继续操作。更改区间时，两种模式都会停止惯性。直接绑定默认取消拖动，设置 `preserve_drag_on_range_change(true)` 后可和受控模式一样保留正在进行的拖动。Date 示例的日列启用了此选项。
- [输入越界](../src/pickers/value.rs)时按最近端点显示。只有启用的直接绑定会写回修正值，此时 `changed()` 可能为真，回调不会触发。空区间显示横线并保留原值。只有一个可选值时不可操作。
- 循环支持负数和 `i32::MIN..=i32::MAX`。若业务代码需要计算非空区间长度，用 `i64::from(hi) - i64::from(lo) + 1`，完整区间共 2³² 项。控件仅绘制可见区域附近的标签。
- 默认占满可用宽度，显示 5 行。`visible_item_count` 至少为 3，偶数向上取奇数。`item_height` 设置相邻行中心间距，默认 42 个逻辑点。非正数和非有限值会被忽略，小于 1 的正数按 1 计算。取整前的总高度为 `(行数 − 1) × 间距 + 42`。

## 输入与可访问性

- 快速松手触发[惯性](../src/pickers/fling.rs)时，当次绘制就报告预测目标，与上次相同则跳过回调。之后经过各行可产生触觉反馈，动画本身不会再逐行请求改值。若要立即关窗，先处理松手事件并保存选值或确认请求。
- 触摸轻点不会选行。设置 `click_to_select(false)` 关闭鼠标点选，仍支持拖动、滚轮和键盘。惯性或回弹中再次拖动，超过拖动阈值后会先请求当前可见行（与上次请求相同则跳过），再处理新位移。循环滚轮若启用了跨区间保留拖动，重新抓取时也会保留完整圈数。例如从 31 日向前滚到 1 日，停稳前重新抓住并切换到 28 天的月份，原始行号 31 对应 4 日。仅更改范围不会触发请求。
- 获得焦点后，↑ 和 ↓ 分别减、加 1，Page Up 和 Page Down 分别减、加 10，Home 和 End 跳至下界和上界。
- 非空区间通过 `WidgetInfo::slider` 提供数值、可操作状态和带范围的标签。例如星期轮选中周三时，数值为 3，标签为 `周三, 1 - 7`。受控模式报告按区间修正的父级确认值。在焦点保持期间，单纯的预览和被拒绝的请求不会触发 `ValueChanged`。父级稍后确认新值时，控件可在下一次布局报告变化。实际朗读依赖宿主接入平台辅助功能服务。

## 验证选值

上游 [NumberPickerTest.kt 的九项用例](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-ui/src/desktopTest/kotlin/top/yukonga/miuix/kmp/basic/NumberPickerTest.kt)在 Rust 中对应以下三组公共接口测试。另有[多列与焦点测试](../tests/number_picker_columns.rs)验证布局重试和延迟确认。

| 测试 | 核验行为 |
| --- | --- |
| [拖动与松手](../tests/number_picker_input.rs) | 按住时逐次报告、松手后立即关闭、停稳值与提交值一致、惯性中重新抓取 |
| [循环与同步](../tests/number_picker_sync.rs) | 双向跨界、外部改值打断惯性、区间平移、禁用后重启 |
| [拒绝请求](../tests/number_picker_controlled.rs) | 父级忽略请求后恢复原值 |

在仓库根目录运行以下命令。[示例检查脚本](../tools/test-quickstarts.ps1)用仅直接依赖 `miuix` 的临时项目运行本文 Rust 代码块。

```powershell
cargo test --locked -p miuix --test number_picker_input --test number_picker_sync --test number_picker_controlled --test number_picker_columns
./tools/test-quickstarts.ps1
```

[逐帧回放](CONTROLS.md#逐帧复测数字选择器)使用默认的 Time 模式和两位补零格式。`compose/picker-values.tsv` 保存选中时间和区域坐标。[Rust 回放](../desktop/src/demo/bar_snapshots/replay/controls.rs)从当帧实际绘制的 **Selected** 行读取 `HH∶mm`，在 `rust/picker-values.tsv` 中保存截图名和时间。两端都有读数时，[对照工具](../tools/compose-reference/controls.py)在 `metrics.json` 的 `pickerSelection` 中列出匹配数、总数和不一致的帧。旧版 Rust 只有 PNG 时，报告省略这项统计。读数一致仍可能存在滚轮位置或字形差异。
