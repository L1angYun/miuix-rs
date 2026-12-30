<!-- SPDX-License-Identifier: GPL-3.0-only -->
# NumberPicker 数字选择器

B22 的 [`NumberPicker`](../src/pickers.rs#L93) 在整数闭区间里选值。允许用户直接修改数据时，绑定一个 `&mut i32` 即可。需要校验、审批或异步确认时，启用受控模式，由父级决定是否接受请求。下列函数在宿主的 egui 面板中调用，依赖和中文字体配置见[组件库接入](../README.md#组件库)。

## 直接绑定

分钟轮可以从 59 继续滚到 00。让调用方跨帧保存 `minute`，函数返回本次调用前后数值是否不同。

```rust
fn minutes(ui: &mut miuix::egui::Ui, minute: &mut i32) -> bool {
    ui.add(
        miuix::NumberPicker::new(minute, 0..=59)
            .width(96.0)
            .wrap_around(true)
            .label(|n| format!("{n:02}")),
    )
    .changed()
}
```

[`changed()`](../src/pickers/value.rs#L59) 只反映净变化。需要联动其他列时，用 [`on_value_change`](../src/pickers.rs#L134) 依次处理拖动采样得到的不同选值。相邻同值会去重，一次大幅移动可能跳过中间行。

例如从 1 月 31 日拖到 2 月又回到 1 月，即使同一帧内月份最终没变，日期也应保留 2 月的最后一天。若直接跳到 3 月，日期仍为 31 日。参见[日期联动测试](../tests/number_picker_columns.rs#L51)和[桌面示例](../desktop/src/examples.rs#L611)。

## 受控模式下的确认和拒绝

[`controlled(true)`](../src/pickers.rs#L145) 仍接受可变引用，但组件仅读取父级传入的值。`changed()` 保持为 `false`。每次构建控件时都要启用受控模式。回调可省略，若需接收请求则在本次调用中提供。在 `ui.add` 返回后更新已确认值，下次绘制时再传入。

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
| [拒绝全部请求](../tests/number_picker_controlled.rs#L168) | 拖动时可预览其他行，停稳后回到父级传入的值。 |
| [延迟或合并确认](../tests/number_picker_controlled.rs#L188) | 惯性期间，父级改传待确认的值，滚轮继续滚动，移除首个匹配项及之前的请求。 |
| [覆盖当前选择](../tests/number_picker_controlled.rs#L204) | 惯性期间，父级改传一个既不在待确认队列中又不同于末次请求的值，会停止滚动并对齐新值。 |
| [手指仍在拖动时改值](../tests/number_picker_controlled.rs#L252) | 预览继续跟随手指，停稳后按父级最新值对齐。 |

[确认匹配](../src/pickers/value.rs#L83)只比较按区间修正后的整数，重复传入相同值不会消耗队列。异步确认时应由父级过滤过期结果。比如确认 8 时已一并移除了 6 和 7，此后再传回 6 可能被视为外部改值。

## 禁用和显示范围

`ui.add_enabled` 可以在保留布局的同时关闭交互。下面用 [`labels`](../src/pickers.rs#L218) 从区间下界开始依次提供名称，缺少名称的项回退到数字。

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

- [惯性中禁用](../tests/number_picker_sync.rs#L211)会停止滚动并保留已提交值。重新启用后从该值继续操作。[更改范围](../tests/number_picker_sync.rs#L201)时，旧的拖动与惯性状态都会清除，滚轮按新范围重新定位。
- [输入越界](../src/pickers/value.rs#L43)时按最近端点显示。只有启用的直接绑定会写回修正值，此时 `changed()` 可能为真，回调不会触发。空区间显示横线并保留原值。
- 默认占满可用宽度，显示 5 行。`visible_item_count` 至少为 3，偶数向上取奇数。[`item_height`](../src/pickers.rs#L181) 设置相邻行中心间距，默认 42 个逻辑点。非正数和非有限值会被忽略，小于 1 的正数按 1 计算。取整前的总高度为 `(行数 − 1) × 间距 + 42`。

## 输入与可访问性

- [快速松手](../tests/number_picker_input.rs#L213)触发惯性时，滚轮在处理松手的当次绘制中就报告预测目标，与上次相同则跳过回调。之后经过各行可产生触觉反馈，动画本身不会再逐行请求改值。若要立即关窗，先处理松手事件并保存选值或确认请求。
- 触摸轻点不会选行。鼠标默认可以点选可见行，`click_to_select(false)` 关闭点选，仍支持拖动、滚轮和键盘。惯性中[重新拖动](../tests/number_picker_input.rs#L251)会从当前可见行继续。
- [获得焦点后](../src/pickers.rs#L544)，↑ 和 ↓ 分别减、加 1，Page Up 和 Page Down 分别减、加 10，Home 和 End 跳至下界和上界。循环默认关闭。
- 非空区间通过 [`WidgetInfo::slider`](../src/pickers.rs#L930) 提供数值、可操作状态和带范围的标签。只有一个可选值时，滚轮不可操作。例如星期轮选中周三时，数值为 3，标签为 `周三, 1 - 7`。受控模式报告父级传入并按区间修正的值，预览行可以与它不同。
- [焦点与选值测试](../src/pickers/input_tests.rs#L868)检查 egui 的辅助功能事件。实际朗读依赖宿主接入平台辅助功能服务。

上游在 `c27bc93` 引入的九项桌面用例在 Rust 侧分为[拖动与松手](../tests/number_picker_input.rs)、[循环与同步](../tests/number_picker_sync.rs)和[拒绝请求](../tests/number_picker_controlled.rs)三组。逐帧比较方法见[控件交互复测](CONTROLS.md#逐帧复测数字选择器)，截图只能反映当帧画面，提交时机要看回调和绑定值。
