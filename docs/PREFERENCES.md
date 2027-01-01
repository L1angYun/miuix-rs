# 偏好设置与菜单

本文对照 Miuix [`miuix-preference` 的 commonMain 源码](https://github.com/compose-miuix-ui/miuix/tree/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain)（`132b6d3`），列出[文本输入](../src/lib.rs#L134)、[菜单](../src/lib.rs#L142)与[偏好行](../src/lib.rs#L150)的公开接口。偏好行和菜单的两张源码对照表覆盖该模块的 21 个 Kotlin 文件，其中 `StartActionSlot` 和 `DropdownEntriesContent` 是内部实现。基础行与选项来自 `miuix-ui`，玻璃下拉来自 `miuix-glass`。B20 所用的 `abf5e6d` 和后续的 `fd21be9` 都只有 19 个文件。两版的截图与回放不包含在 `bc8c16f` 加入对照的 `TextFieldPreference`。

修改布尔值用 `SwitchPreference` 或 `CheckboxPreference`。在行内编辑单行文字用 `TextFieldPreference`。显示当前值用 `DropdownPreference`，只显示下拉箭头用 `DropdownMenu`。需要选择对话框时用 `SpinnerPreference::dialog`。已有触发器时，直接把它的 `Response` 交给 `DropdownPopup`。

## 偏好行

| 上游文件 | Rust 入口 | 用法 |
| --- | --- | --- |
| [SwitchPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SwitchPreference.kt#L44) | [SwitchPreference](../src/preferences.rs#L112) | 绑定 `&mut bool`。点击行或开关会切换一次，拖动开关的圆钮在松开时提交。通过 `changed()` 判断值是否改变。 |
| [CheckboxPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/CheckboxPreference.kt#L46) | [CheckboxPreference](../src/preferences.rs#L306) | 绑定 `&mut bool`，也可用 `read_only(title, checked)`。`.indeterminate(true)` 显示混合状态，值改变后由调用方清除该标志。三态受控选择用 `controlled(title, state)`，根据 `clicked()` 更新外部状态。 |
| [RadioButtonPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/RadioButtonPreference.kt#L50) | [RadioButtonPreference](../src/preferences.rs#L412) | 传入当前是否选中，在 `clicked()` 时由调用方更新选择。可用 `.clickable(false)` 保留选中配色并关闭行点击。 |
| [ArrowPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/ArrowPreference.kt#L50) | [ArrowPreference](../src/preferences.rs#L500) | 可添加 `.value_text(...)`。默认可点击，`.clickable(false)` 保留箭头。`.show(ui, actions)` 的 `response` 表示行响应，`inner` 是尾部闭包返回值。 |
| [TextFieldPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/TextFieldPreference.kt#L66) | [TextFieldPreference](../src/input/preference.rs#L231) | 绑定 `&mut String`。点击标题或留白可聚焦输入框，`response.id` 是编辑器 ID，`response.rect` 覆盖整行。用 `changed()` 观察文本修改。 |
| [SecureTextFieldPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SecureTextFieldPreference.kt#L64) | [SecureTextFieldPreference](../src/input/preference/secure.rs#L51) | 密码输入行。支持 `text_obfuscation_mode`、自定义遮蔽字符、末端操作和密码键盘提示。切换明文显示由调用方管理。 |
| [SliderPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SliderPreference.kt#L84) | [SliderPreference](../src/preferences.rs#L570) 和 [RangeSliderPreference](../src/preferences.rs#L593) | [范围滑块](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SliderPreference.kt#L231)绑定 `&mut [f32; 2]`，单值滑块绑定 `&mut f32`。`.clickable()` 单独启用标题点击。 |
| [OverlayDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/OverlayDropdownPreference.kt#L58) | [DropdownPreference](../src/preferences/dropdown.rs#L41) | `new` 和 `from_items` 绑定索引。`from_entry` 取首个选中项，`from_entries` 合并各组选中值。`.show_value(false)` 只隐藏行尾的值。 |
| [WindowDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/WindowDropdownPreference.kt#L56) | [DropdownPreference::window](../src/preferences/dropdown.rs#L149) | 在上述构造器后加 `.window(true)`，请求宿主提供窗口。 |
| [OverlaySpinnerPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/OverlaySpinnerPreference.kt#L60) | [SpinnerPreference](../src/menus.rs#L607) 和 [SpinnerPreference::from_entry](../src/preferences/dropdown.rs#L217) | 支持图标、摘要和分组。默认弹出列表，`.dialog("完成")` 改为选择对话框。 |
| [WindowSpinnerPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/WindowSpinnerPreference.kt#L57) | [SpinnerPreference::window](../src/menus.rs#L686) | `.window(true)` 适用于弹出列表，也能与 `.dialog(...)` 组合。 |
| [internal/StartActionSlot.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/internal/StartActionSlot.kt#L16) | [choice_row](../src/preferences.rs#L244) | 前置控件和非空自定义前置内容各自带 5 个逻辑点的尾间距。空插槽不增加间距。 |

### 插槽、只读状态和 RTL

[Preference](../src/surfaces.rs#L276) 对应上游的 [BasicComponent](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Component.kt#L61)。`.inside_margin(egui::Margin::same(16))` 是默认内边距，也可单独设置四边。用 `.start_action(...)` 放置前置内容，`.show(ui, trailing)` 绘制尾部，`.bottom_action(...)` 在标题区下方放置整行内容。需要行点击时加 `.clickable()`。自定义按钮可独立接收点击。

`.content(...)` 可替换中间的标题和摘要，前后操作区和底部内容仍按行布局。[BasicComponentColors](../src/surfaces.rs#L229) 分别设置启用和禁用颜色。用 `.switch_colors(...)`、`.checkbox_colors(...)` 或 `.radio_button_colors(...)` 更改指示器。单选行的 [RadioButtonPreferenceColors](../src/preferences/colors.rs#L35) 控制选中前后的文字颜色。箭头和滑块行可用 `.end_action_colors(...)` 设置末端颜色。

滑块偏好行的 `untitled` 省略标题行，仍可在轨道上方显示摘要和操作。传入空标题会保留标题行。

开关、复选框、单选钮、箭头和两种滑块偏好行共享[行设置](../src/preferences.rs#L53)，尾部内容使用 `.end_actions(...)`。`.hold_down_state(true)` 保持按下效果，不触发点击。只读行保留正常配色。`ui.add_enabled(false, row)` 禁用整行及其子控件。

开关行会[合并行与开关的响应](../src/preferences.rs#L193)。指针经过开关时整行有悬停反馈，点尾部的独立按钮不会切换开关。开关偏好行只提供可写绑定。显示只读开关可用下面的组合。

```rust
use miuix::{egui, Preference, Switch};

fn sync_status(ui: &mut egui::Ui, synced: bool) {
    Preference::new("自动同步").show(ui, |ui| {
        ui.add(Switch::read_only(synced));
    });
}
```

[行布局](../src/surfaces/measured.rs#L30)先测前置内容，再分配尾部与标题区。默认在非空插槽与标题之间留 8 个逻辑点。尾部从逻辑末端向标题排列，宽度上限是扣除前置区域和间距后可用宽度的 60%。[多行值和箭头](../src/preferences/end_actions.rs#L92)随内容一起测量。内置尾部值采用 `body2` 的字号，字重和行高继承 `main`。下拉值按逻辑末端对齐，导航箭头在 RTL 中镜像。箭头行和带箭头的滑块行在没有附加数值时，会把[较矮的自定义尾部控件](../src/preferences/end_actions/tests.rs#L474)与箭头垂直居中对齐。

使用 `ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| { … })` 可验证从右到左的布局。`CheckboxLocation`、`RadioButtonLocation` 都是 [ChoiceLocation](../src/preferences.rs#L205) 的别名，默认 `Start` 在 RTL 下为右侧，`.location(ChoiceLocation::End)` 改到左侧。开关默认遵循阅读方向，`.reverse_direction(true)` 固定左侧为选中端，`false` 固定右侧。布局镜像不保证双向文字的字形和排版与 Compose 完全相同。

### 单行输入与键盘

[上游布局](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/TextFieldPreference.kt#L175)和 [Rust 布局](../src/input/preference.rs#L378)都把标题宽度限制在含内边距的整行宽度的一半以内。标题可换行，正常宽度下与编辑器相隔 13 个逻辑点。行高至少 56 个逻辑点，默认四边内距各 16 个逻辑点。

文本与占位符在从左到右的界面靠右，在 RTL 界面靠左，数字输入也遵守界面方向。编辑器为空时显示单行占位符，超宽时显示省略号。占位符不写入绑定字符串，也不参与选择和撤销。输入法预编辑时隐藏占位符，整块输入区域移出视口时[跳过占位符排版](../src/input/preference/tests_visual.rs#L177)。

[桌面示例](../desktop/src/examples.rs#L1013)对应[上游网络设置示例](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/example/shared/src/commonMain/kotlin/component/TextFieldSection.kt#L135)，位于 **Arrow** 之后、**Dropdown** 之前。四个可编辑字段初始均为空，显示的是[占位符](../desktop/src/examples.rs#L830)。最后一行的 `Text` 是实际文本。

| 输入行 | 初始显示 | 键盘类型提示 | 按 Enter 后 |
| --- | --- | --- | --- |
| IP address | `192.168.1.128` | `Text` | 聚焦 Router |
| Router | `192.168.1.1` | `Text` | 聚焦 Prefix length |
| Prefix length | `24` | `Number` | 聚焦 DNS 1 |
| DNS 1 (unless overridden by Private DNS) | `8.8.8.8` | `Text` | 结束编辑 |
| Disabled | `Text` | 无 | 无法聚焦 |

编辑时，[Home 和 End](../desktop/src/examples.rs#L1101) 由输入框处理，即使同时按住 Ctrl 也不会滚动到页面首尾。下面的示例设置了两行之间的焦点顺序，并在绘制表单后读取键盘提示。

```rust
use miuix::{
    egui, PreferenceImeAction, PreferenceKeyboardOptions, PreferenceKeyboardType,
    TextFieldPreference,
};

fn network_fields(
    ui: &mut egui::Ui,
    prefix: &mut String,
    dns: &mut String,
) -> Option<PreferenceKeyboardOptions> {
    ui.add(
        TextFieldPreference::new("Prefix length", prefix)
            .placeholder("24")
            .keyboard_type(PreferenceKeyboardType::Number)
            .ime_action(PreferenceImeAction::Next),
    );
    ui.add(
        TextFieldPreference::new("DNS 1 (unless overridden by Private DNS)", dns)
            .placeholder("8.8.8.8")
            .ime_action(PreferenceImeAction::Done),
    );
    PreferenceKeyboardOptions::focused(ui.ctx())
}
```

**`Number` 仅向宿主提示数字键盘。** 桌面示例没有据此切换系统软键盘，也没有过滤 **Prefix length** 的输入。[数字键盘提示测试](../src/input/preference/tests_edit.rs#L362)在设置了 `Number` 的输入框内粘贴 `2a`，两个字符都会保留。要限制可输入字符，另用 `.input_transformation(...)` 处理插入片段，并在提交时验证完整值。

#### 宿主如何读取键盘提示

可用 `.keyboard_options(...)` 同时设置键盘类型和动作。Rust 提供 `Text` 和 `Number` 两种类型，以及 `Default`、`Next` 和 `Done` 三种动作。这些接口只提供提示，是否以及如何调用系统软键盘由宿主决定。

- 在界面内绘制完表单后，用 [PreferenceKeyboardOptions::focused](../src/input/preference.rs#L159) 读取当前视口本轮绘制的提示。
- 宿主在顶层 `Context::run` 返回后立即调用 [PreferenceKeyboardOptions::after_run](../src/input/preference.rs#L177)，传入本次输入的视口标识。若发生重复布局，只读取最后一轮的结果。视口失焦、当前轮次未绘制有焦点的输入框，或输入框只读、禁用时，返回 `None`。定位原生输入法的光标时，另读同一次返回的 `platform_output.ime`。

#### 编辑、焦点和配色

- 单独按下 Enter 时，[`Next`](../src/input/preference.rs#L483) 默认交给同一视口、同一图层中接下来绘制的可编辑输入偏好行。可用 `.next_focus(id)` 指定其他控件。`Done` 和 `Default` 结束编辑。`.on_keyboard_action(...)` 接收无参数回调。回调先执行，已转移或清除焦点时跳过默认动作。输入法确认候选词时，Enter 留给输入法。参见[预编辑与提交测试](../src/input/preference/tests_edit.rs#L196)和[焦点交接测试](../src/input/preference/tests_edit.rs#L418)。
- 动态增删行时用 `.id(...)` 保持编辑器标识稳定。通过 `.state(&mut state)` 传入 `egui::text_edit::TextEditState` 可保留选区和编辑历史，正文仍绑定 `String`。
- [输入转换](../src/input/preference.rs#L273)作用于本次插入的片段，包括粘贴和输入法提交。返回空串会拒绝此次插入并[保留选区](../src/input/preference/tests_edit.rs#L275)。上游的 `InputTransformation` 可直接操作编辑缓冲区。Rust 闭包只接收插入片段并返回替换文字。
- `.read_only(true)` 保留选择和复制，`.enabled(false)` 禁止聚焦。
- `.title_color(...)` 单独设置标题。[TextFieldPreferenceColors](../src/input/preference.rs#L22) 提供正常与禁用状态的文字、占位符颜色和光标颜色。[默认配色](../src/input/preference.rs#L31)用 `on_background` 显示文字，用同色的半透明版本显示占位符，光标使用 `primary`。禁用文字与禁用占位符均使用 `disabled_on_secondary_variant`。`.text_color(...)` 与 `.cursor_color(...)` 可分别覆盖启用文字和光标的颜色。

### 滑块的值与编辑结束

单值与范围偏好行都接受 `.thickness(points)`、`.steps(n)`、`.key_points(&values)`、`.show_key_points(true)` 和 `.magnet_threshold(fraction)`。默认轨道厚度为 28 个逻辑点。`steps` 统计两端之间的停靠点，`0` 为连续调节。连续模式的指针操作可吸附到自定义关键值，默认阈值是整个范围的 2%。`.haptic_effect(...)` 选择轨道的触觉反馈，`.value_text(...)` 显示调用方提供的字符串，`.bottom_action(...)` 插在标题与轨道之间。

- [单值滑块](../src/controls.rs#L1459)的 `.reverse_direction(true)` 会反转当前水平阅读方向。在 RTL 下开启反转后，值由左向右增加。
- [范围滑块](../src/ranges.rs#L72)需要有限且严格递增的区间，两端点按下限、上限排列。两个滑块可重合，显示时会约束越界值，单纯绘制不会改写数组。它跟随阅读方向，没有单独的反转选项。
- `.clickable()` 在标题区增加箭头。用 [`.show(ui)`](../src/preferences.rs#L753) 区分 `response.clicked()` 和 `inner.changed()`。要处理编辑结束，对[单值](../src/preferences.rs#L650)或[范围](../src/preferences.rs#L705)调用 `.show_with_finished(ui)`，读取 [SliderResponse](../src/controls.rs#L954)。点击当前值、已接受的拖动结束或被取消、键盘改变数值都可能报告 `finished`。它与数值是否改变是两件事。

```rust
use miuix::{egui, RangeSliderPreference};

fn price_range(ui: &mut egui::Ui, range: &mut [f32; 2]) -> bool {
    let label = format!("{} – {}", range[0], range[1]);
    let row = RangeSliderPreference::new("价格", range, 0.0..=100.0)
        .steps(9)
        .show_key_points(true)
        .thickness(32.)
        .value_text(&label)
        .show_with_finished(ui);
    row.inner.finished
}
```

只需要轨道时，直接使用 [Slider::show](../src/controls.rs#L1595) 或 [RangeSlider::show](../src/ranges.rs#L299)。此时直接读取 `result.response.changed()` 与 `result.finished`。

## 菜单、弹窗与对话框

| 上游文件 | Rust 入口 | 用法 |
| --- | --- | --- |
| [OverlayDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayDropdownMenu.kt#L32) | [DropdownMenu](../src/menus.rs#L226) | 整行触发，尾部显示下拉箭头。支持索引、单组和多组选项。 |
| [WindowDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowDropdownMenu.kt#L32) | [DropdownMenu::window](../src/menus.rs#L331) | 加 `.window(true)` 请求窗口呈现。 |
| [OverlayIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayIconDropdownMenu.kt#L28) | [IconDropdownMenu](../src/menus/icon.rs#L17)、[IconDropdownMenu::custom](../src/menus/icon.rs#L70) | `new` 使用内置符号，`custom` 接收无障碍名称、选项分组和绘制回调。单级菜单忽略子项。 |
| [WindowIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowIconDropdownMenu.kt#L28) | [IconDropdownMenu::window](../src/menus/icon.rs#L154) | 图标触发器加 `.window(true)`。 |
| [OverlayIconCascadingDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayIconCascadingDropdownMenu.kt#L30) | [IconCascadingDropdownMenu](../src/menus/icon.rs#L21) | [`DropdownItem::children`](../src/menus.rs#L87) 提供一级子菜单。选择父项时打开子菜单，更深层子项会被忽略。 |
| [WindowIconCascadingDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowIconCascadingDropdownMenu.kt#L30) | [IconCascadingDropdownMenu::show](../src/menus/icon.rs#L328) | 加 `.window(true)`，主菜单和子菜单共用窗口呈现方式。 |
| [OverlayDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/OverlayDropdownPopup.kt#L38) | [OverlayDropdownPopup](../src/menus/dropdown_popup.rs#L53) 和 [SpinnerPreference::dialog](../src/menus.rs#L692) | 用已有锚点展开分组选项。同文件的 [OverlayDropdownDialog](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/OverlayDropdownPopup.kt#L118) 在 Rust 中由选择行的 `.dialog(...)` 提供。 |
| [WindowDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/WindowDropdownPopup.kt#L39) | [DropdownPopup::window](../src/menus/dropdown_popup.rs#L90) 和 [Dialog::window](../src/dialog.rs#L507) | 独立菜单或行菜单加 `.window(true)`。对应 [WindowDropdownDialog](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/WindowDropdownPopup.kt#L116) 时，组合 `SpinnerPreference::window` 与 `.dialog(...)`。 |
| [DropdownEntriesContent.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/DropdownEntriesContent.kt#L24) | [菜单行与分组分隔线](../src/menus/rows.rs#L563) | 弹出列表和对话框共用绘制逻辑。公开数据类型为 [DropdownEntry](../src/menus.rs#L105) 和 [DropdownItem](../src/menus.rs#L46)。 |

### 构造和选择

`DropdownMenu`、`DropdownPreference` 与 `SpinnerPreference` 均支持 [`.summary(...)`、`.inside_margin(...)`、`.start_action(...)` 和 `.bottom_action(...)`](../src/menus.rs#L287)。使用 [`.content(...)`](../src/preferences/dropdown.rs#L28) 替换标题与摘要。整行接收点击，列表仍以[实测的值与箭头区域](../src/menus.rs#L484)为锚点。`.max_height(...)` 限制列表高度，`.back_progress(...)` 提供返回手势预览。普通弹出列表用[前八个子项](../src/menus/rows.rs#L216)测量初始尺寸，分组分隔线也占一项。后续选项仍可滚动访问。

| 数据来源 | 谁保存选中状态 | 如何处理结果 |
| --- | --- | --- |
| `new(title, &mut index, &labels)` | 调用方持有索引，控件在选择时写回 | `response.changed()` 表示索引变化，`activated` 也会报告重复选择。 |
| `from_items(title, &mut index, &items)` | 绑定索引优先于各项的 `selected` 标志 | 支持 `.icon(...)`、`.swatch(...)`、`.summary(...)` 和 `.enabled(false)`。索引越界时没有选中值，绘制不会改写索引。 |
| `from_entry(title, &entry)` | 调用方提供一个分组和各项的选中标志 | 用 `activated` 更新模型。该组的索引为 0。 |
| `from_entries(title, &entries)` | 调用方每帧提供 `.selected(...)` 标志 | 用 `activated` 更新模型。这里的 `changed()` 报告选项激活，不能用它推断外部模型是否改变。 |

[DropdownResponse](../src/menus.rs#L125) 的 `activated` 为 `Option<(usize, usize)>`，保留从零开始的原始组号和项号。空组不绘制，所有组为空时，内置行和图标触发器禁用。外部锚点的点击行为仍由调用方决定。禁用组会禁用组内所有选项。普通列表、普通图标菜单和选择对话框按传入的组数决定默认收起行为，至多一组时选后收起，多组时保持展开，空组也计入组数。可用 `.collapse_on_selection(bool)` 覆盖。`expanded` 表示当前开合状态，变为 `false` 后仍可能播放退场动画。

[DropdownPreference::from_entry](../src/preferences/dropdown.rs#L64) 只显示第一个选中项的标题，即使它为空。`DropdownPreference::from_entries` 和 `SpinnerPreference` 的两种分组构造器都按原顺序用换行连接所有已选且非空白的标题。参见[单组与多组选项测试](../src/preferences/interaction_tests.rs#L50)。

普通行菜单在用户点击展开时发出 `ContextClick` [触觉反馈请求](../src/menus.rs#L523)，选项激活时发出 `Confirm`，[重复选择也会触发](../src/menus.rs#L1289)。实际震动由宿主处理。

```rust
use miuix::{egui, DropdownEntry, DropdownItem, SpinnerPreference};

fn columns(ui: &mut egui::Ui, visible: &mut [bool; 2]) {
    let items = [
        DropdownItem::new("日期").selected(visible[0]),
        DropdownItem::new("大小").selected(visible[1]),
    ];
    let groups = [DropdownEntry::new(&items)];
    let menu = SpinnerPreference::from_entries("显示列", &groups)
        .dialog("完成")
        .dialog_title("选择显示列")
        .collapse_on_selection(false)
        .show(ui);
    if let Some((0, index)) = menu.activated {
        visible[index] = !visible[index];
    }
}
```

示例在激活选项时立即更新状态。“完成”按钮只负责关闭。[对话框布局](../src/menus.rs#L418)先给关闭按钮留出实测高度，再计算列表可用空间。列表独立滚动，连标题和按钮都放不下时外层也可滚动。

### 自绘选项与图标

上游 [DropdownImpl](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Dropdown.kt#L86) 和 [SpinnerItemImpl](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Dropdown.kt#L269) 可用 [DropdownRow](../src/menus/rows/standalone.rs#L79) 独立绘制。`DropdownRow::new(...)` 接受字符串或 `DropdownItem`。`.position(index, count)` 按不含分隔线的行序号设置首尾间距，也可用 `.edges(first, last)` 直接指定。`.has_submenu(true)` 显示方向箭头并响应向前方向键，打开子菜单和更新选择由调用方处理。单独绘制上游 [DropdownArrowEndAction](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Dropdown.kt#L48) 可用 [同名装饰控件](../src/menus/rows/standalone.rs#L174)。

普通菜单的[选项文字](../src/menus/rows.rs#L83)在测量宽度和换行时使用同一套样式。标题取 `body1` 字号和中等字重，摘要取 `body2` 字号并继承 `main` 的字重，两者都继承 `main` 的行高。`.colors(...)` 设置选项颜色，触发行的标题和摘要另用 `.title_color(...)` 与 `.summary_color(...)`。独立行用 `.dialog_mode(true)` 启用对话框间距和最小高度，配合 [DropdownColors::dialog(ui)](../src/menus/rows/standalone.rs#L27) 使用对话框选中色。

普通与玻璃菜单都可用 `.row_icons(&icons)` 指定[自绘图标](../src/menus/row_icons.rs#L34)。`DropdownIcon::new(group, item, &paint)` 按原始索引替换内置图标或色块，内联子项再加 `.child(index)`。独立行用 `.icon_content(&paint)`。绘制函数只接收画笔、区域和颜色，点击与焦点归整行。图片加载和重绘请求由调用方处理。

### 键盘与两级菜单

普通菜单打开时优先聚焦[首个已选且可用的选项](../src/menus.rs#L768)，没有时选择首个可用项。上下方向键循环移动焦点并跳过禁用项。按 Enter 或空格激活。[同一帧同时点击和确认](../src/menus/cascade/tests.rs#L695)时，级联菜单只激活点击的选项。级联菜单在从左到右的布局中按右方向键进入子菜单、左方向键返回，RTL 时左右键互换。子菜单展开时，按 Esc、返回键或点击面板外侧先[退回主菜单](../src/menus/cascade.rs#L608)。

子菜单持有键盘焦点时，若父项被禁用，菜单会[退回主菜单并聚焦可用项](../src/menus/cascade/tests.rs#L1557)。若父项仍可用但子项已清空，焦点回到父项。此时同一帧的确认键不会选中新聚焦的选项。

[CascadingDropdownResponse](../src/menus/icon.rs#L24) 的 `activated` 对一级叶子项返回 `Some((group, item, None))`，对子项返回 `Some((group, parent, Some(child)))`。`submenu` 记录当前展开子菜单的父项。级联菜单默认在激活叶子项后收起，即使有多组也如此。

### 已有触发器与自定义弹层

[DropdownPopup](../src/menus/dropdown_popup.rs#L36) 与 `OverlayDropdownPopup` 是同一类型。默认点击锚点切换开合，`.open(&mut open)` 将开合状态写回变量。要用右键等其他方式触发，可改用 `.visible(open)`，由调用方响应关闭请求。继续传入 `true` 会保持展开。

```rust
use miuix::{egui, DropdownEntry, DropdownItem, DropdownPopup};

fn document_menu(ui: &mut egui::Ui, open: &mut bool) -> Option<(usize, usize)> {
    let anchor = ui.button("文档");
    if anchor.secondary_clicked() {
        *open = true;
    }
    let items = [DropdownItem::new("复制"), DropdownItem::new("重命名")];
    let entries = [DropdownEntry::new(&items)];
    DropdownPopup::new(&anchor, &entries)
        .visible(*open)
        .on_dismiss_request(|| *open = false)
        .show(ui)
        .activated
}
```

选后收起时，[先报告选项再请求关闭](../src/menus/dropdown_popup/tests.rs#L119)，即先调用 `.on_item_click(...)`，再调用 `.on_dismiss_request(...)`。退场期间仍要逐帧调用 `.show(ui)` 并提供 `.on_dismiss_finished(...)`。动画完成时通知一次，中途重开会取消本次通知。

- 行菜单、两种图标菜单、独立下拉、级联菜单和标准玻璃下拉行默认覆盖宿主窗口。`.render_in_root_scaffold(false)` 将弹层及外围点击范围限制到[最近的 Scaffold](../src/menus.rs#L790)。见[多面板示例](../desktop/src/routes/multi.rs#L103)。上游 [分组选择对话框](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/OverlayDropdownPopup.kt#L153) 接受 `renderInRootScaffold`。Rust 的 [SpinnerPreference 选择对话框](../src/menus.rs#L409) 也能限制在最近的面板，其他面板可继续操作。独立窗口仍使用整个视口。
- [DropdownPreference::on_item_click](../src/preferences/dropdown.rs#L93) 在重复选择时也报告索引。该行和两种图标菜单支持 `.on_expanded_change(...)`。`DropdownMenu` 与 `SpinnerPreference` 从 `.show(ui)` 的返回值读取 `activated` 和 `expanded`。上游 [DropdownItem](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Dropdown.kt#L371) 可存放单项 `onClick` 闭包。Rust 在菜单级别报告索引，由调用方分派操作。
- [独立级联菜单](../src/menus/cascade/popup.rs#L21)用 `OverlayCascadingListPopup::new(&anchor, &entries)` 绑定任意控件的响应。`.open(&mut open)` 双向绑定，`.visible(open)` 由调用方控制。若收到返回请求后仍保持主菜单展开，[焦点会保留在原选项](../src/menus/cascade/tests.rs#L637)，同帧确认键不会打开子菜单。`.surface(...)` 接管两级面板背景和阴影，能读取子菜单当前过渡轮廓。`.window(true)` 启用窗口模式。用 [`OverlayCascadingListPopup::back(&anchor)`](../src/menus/cascade/popup.rs#L176) 请求返回一级。`.on_item_click(...)` 接收叶子项索引，关闭请求和退出完成可分别处理。
- 完全自绘弹层可用 [ListPopup::new_in(ui, &trigger)](../src/list_popup.rs#L140) 继承局部圆角设置。[ListPopup::new(&trigger)](../src/list_popup.rs#L152) 缺少父界面信息，可用 `.squircle_enabled(...)` 明确指定。独立 [DropdownPopup 的内部列表](../src/menus/dropdown_popup.rs#L146) 会随调用方的局部圆角设置变化。每帧调用 `ListPopup` 的 `.show(...)` 或 `.show_rows(count, row)`。`.bounds(rect)` 接收屏幕坐标，`.rtl(true)` 镜像水平对齐与滚动条。
- `ListPopup` 和独立级联菜单都支持 `.margin_sides(...)` 设置四边留白，[位置回调](../src/list_popup.rs#L246) 可调整主面板位置。级联子面板继续跟随父项。只需要自行计算尺寸与位置时可用 [MenuPlacement](../src/menus/placement.rs#L28)。

## 玻璃下拉与受控开合

| 上游文件 | Rust 入口 | 适用场景 |
| --- | --- | --- |
| [GlassDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPreference.kt#L66) | [GlassDropdownPreference](../src/glass_dropdown_preference.rs#L110) | 标准偏好行，默认显示当前值。`new` 和 `from_items` 绑定索引，`from_entry` 取第一个已选项，`from_entries` 合并所有非空白的已选标题。 |
| [GlassDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPopup.kt#L66) | [GlassDropdownPopup](../src/glass_popup/dropdown.rs#L35) | 从已有 `Response` 展开，`.show(&entries)` 返回被激活的原始组号和项号。`.show_content(...)` 可自绘内容，由闭包处理点击并用 `ui.close()` 请求关闭。 |
| [GlassIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/132b6d3571920e4207403f388d6c2a823ba7cc8f/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassIconDropdownMenu.kt#L47) | [GlassIconDropdownMenu](../src/glass_icon_dropdown.rs#L67) | `from_button` 接收自定义玻璃按钮，`.show(ui)` 同时绘制按钮与菜单。`.show_at(&trigger)` 复用已有响应，`.show_anchored(&anchor)` 使用 [GlassPopupAnchor](../src/glass_popup/transform.rs#L18) 捕获的按钮画面。 |

[GlassPopupItem](../src/glass_popup/item.rs#L25) 可以单独放在 `show_content` 中。`from_item` 沿用传入项的图标、摘要、选中和启用状态。自定义菜单用[前八行](../src/glass_popup/lifecycle_tests.rs#L90)估算尺寸，后续行仍可滚动选择。箭头只作提示，自定义行需自行处理点击、打开子菜单或用 `ui.close()` 请求关闭。

标准玻璃行支持 `.inside_margin(...)`、`.icon(...)` 和 `.bottom_action(...)`。[`.start_action(width, content)`](../src/glass_dropdown_preference.rs#L258) 替代前置图标，按实际内容占位，`width` 是宽度上限。行和弹层继承当前字体设置和阅读方向。打开后，行保留按下效果，值和箭头淡出，标题和其他操作仍可见。用 `.on_expanded_change(...)` 观察开合变化。

使用 [`.row(...)`](../src/glass_dropdown_preference.rs#L194) 时，调用方绘制可点击的整行，并在行尾调用一次传入的渲染函数，以便记录实时锚点和淡出区域。自定义行自行负责标题、前置内容和内边距，底部操作会另行追加。直接构建玻璃弹层时可用 `.right_to_left(true)` 指定方向，用 `.window_bounds(rect)` 指定全局宿主范围。玻璃菜单没有 `.window(true)`。若传入背景纹理，应排除弹层自身，避免重复采样。

使用 `GlassTransformPopup::anchored(&anchor)` 自绘弹层时，可用 [`.simplified(true)`](../src/glass_popup/transform.rs#L187) 省去展开动画中的按钮副本。预测返回和关闭时仍会显示副本，退场位置会[跟随移动的按钮](../src/glass_popup/lifecycle_tests.rs#L743)。仅传入 `Response` 构造的弹层没有可复制的按钮画面。

玻璃图标菜单有两种[子菜单组织方式](../src/glass_icon_dropdown.rs#L145)，均只展开一层。

- `.submenu((0, 1), 1)` 将第 1 组挂到第 0 组的第 1 项下。子项仍通过 `activated` 和 `.on_item_click(...)` 报告原始组号与项号。`.selected(&mut pair)` 可绑定单选结果。默认是否选后收起按扣除已挂接子组后的主组数量决定。
- `DropdownItem::children` 内联子项通过 `.on_child_click(...)` 报告 `(group, parent, child)`，不会写入两级索引的 `activated`。子菜单使用[独立弹层](../src/glass_secondary_popup.rs#L169)，可用 `.secondary_surface(...)` 指定材质。返回主菜单时恢复父项焦点。若选后保留展开，也可调用 [`GlassIconDropdownMenu::back(&result.response)`](../src/glass_icon_dropdown.rs#L324)。

要在子菜单打开期间刷新主菜单，用 [`.content_version(revision)`](../src/glass_icon_dropdown.rs#L181) 标记更新。标题、选中状态或图标改变时更新版本值，其他帧保持稳定。可见的子菜单始终读取本帧内容。参见[保留主菜单滚动和子菜单键盘焦点的测试](../src/glass_popup/lifecycle_tests.rs#L906)。

### 关闭请求与动画结束

三种玻璃入口共用[开合接口](../src/glass_popup.rs#L201)。默认点击触发器切换开合。传入 `.open(bool)` 后由调用方决定可见状态。主菜单收到外围点击、返回或选后收起时调用 `.on_dismiss_request(...)`。继续传入 `true` 可保持菜单打开。程序直接传入 `false` 不额外发出关闭请求。`.on_item_click(...)` 会在关闭请求之前报告选择，重复选中也会报告。

```rust
use miuix::{egui, DropdownEntry, DropdownItem, GlassDropdownPopup};

fn sort_popup(ui: &mut egui::Ui, open: &mut bool, selected: &mut usize) {
    let trigger = ui.button("排序");
    if trigger.clicked() {
        *open = true;
    }
    let items = [
        DropdownItem::new("名称").selected(*selected == 0),
        DropdownItem::new("日期").selected(*selected == 1),
    ];
    let _ = GlassDropdownPopup::new(&trigger)
        .open(*open)
        .on_item_click(|(_, index)| *selected = index)
        .on_dismiss_request(|| *open = false)
        .show(&[DropdownEntry::new(&items)]);
}
```

`GlassDropdownPopup::show_controlled(show, &entries)` 等价于 `.open(show).show(&entries)`。`.back_progress(fraction)` 接受 0 到 1 的预测返回进度，归零可以取消预览。退场时继续逐帧调用，并在每帧注册 `.on_dismiss_finished(...)`。完全收起时调用一次当帧的回调，中途重开会取消本次完成通知。参见[玻璃菜单生命周期测试](../src/glass_popup/lifecycle_tests.rs#L1573)。

[GlassPopupSizing](../src/glass_popup.rs#L104) 可限制弹层尺寸。用 [set_glass_popup_filter](../src/glass_popup.rs#L66) 接入宿主的前景模糊。没有滤镜时，菜单仍执行尺寸和透明度动画。

## 对话框和窗口宿主

[Dialog::show_open](../src/dialog.rs#L911) 与 [GlassDialog::show](../src/glass_dialog.rs#L574) 共用可见状态和退场逻辑。每帧用同一个 `.id(...)` 传入 `&mut open`。`ui.close()`、允许的外部点击或返回操作会把 `open` 设为 `false`，当帧报告 `dismiss_requested`。`.allow_dismiss(false)` 仍允许内容按钮调用 `ui.close()`。收起时两者都重绘保存的画面，不再执行内容闭包。继续调用到 [DialogResponse](../src/dialog.rs#L90) 的 `finished` 为真，`inner` 和 `rect` 分别是可选的内容返回值和绘制范围。

[普通对话框](../src/dialog.rs#L410)默认最大宽度为 420 个逻辑点，视口宽度至少 840 且高度至少 480 时居中，否则靠底显示。`.large_screen(true)` 可强制居中，`.max_width(...)` 改变宽度上限。只需要同步接口时，在可见时调用 [`Dialog::show(ctx, content)`](../src/dialog.rs#L632)，并检查 `ModalResponse::should_close()`。

[Dialog::show_in_ui](../src/dialog/host.rs#L265) 和 [GlassDialog::show_in_ui](../src/glass_dialog.rs#L561) 配合 `.render_in_root_scaffold(false)` 可将遮罩限制在最近的 Scaffold，其他面板仍可交互。没有 Scaffold、只提供 `Context` 或启用独立窗口时使用整个视口。退场前保持调用方的界面标识稳定。

默认 Overlay 由当前界面绘制。普通菜单、`ListPopup`、`BottomSheet` 和 `Dialog` 的 `.window(true)` 需要宿主配合。根视口在 `Context::run` 返回后立即读取一次 [`take_window_popup(&ctx)`](../src/menus.rs#L748)，其他视口各自调用 [`take_window_popup_for(&ctx, viewport_id)`](../src/menus.rs#L754)。请求按视口和绘制轮次隔离，读取会取走该帧标记。带动画的窗口对话框在退场过程中继续请求窗口。桌面示例由[原生窗口宿主](../desktop/src/host.rs#L687)管理与主窗口客户区等大的 [Tauri 从属窗口](../desktop/src/host/dialog.rs#L38)。其他宿主需要自行实现窗口呈现。

## 示例与验证范围

- 在桌面示例的[组件分组](../desktop/src/routes.rs#L91)选择 **miuix-preference → Preferences**。上方是[偏好行](../desktop/src/examples.rs#L824)，下方是[菜单示例](../desktop/src/examples/preference_menus.rs#L169)。焦点移出输入框和滑块后按 End 到底部，在 **Cascading Menus** 中点击更多按钮，选择 **Sort by → Newest**。也可在子菜单中按 Esc 检查是否先返回一级。
- 玻璃示例见 **miuix-glass → [Glass Component](../desktop/src/glass_page.rs#L688)**。独立[对话框示例](../desktop/src/examples/dialog.rs#L61)位于 **miuix-ui → Dialog**，可用 **GlassDialog → Show Another Dialog** 检查嵌套。
- 输入行回归覆盖[编辑与菜单定位](../desktop/src/examples/preference_menu_tests.rs#L109)、[只读复制和禁用](../src/input/preference/tests_edit.rs#L314)、[RTL 数字与占位符](../src/input/preference/tests_visual.rs#L225)、[窄输入框内的数字](../src/input/preference/tests_visual.rs#L317)、[长标题换行](../src/input/preference/tests_visual.rs#L285)和 [AltGr 组合输入](../src/input/preference/tests_edit.rs#L531)。
- 源码中的回归用例覆盖[只读与禁用](../src/preferences/interaction_tests.rs#L472)、[多行值与 RTL](../src/preferences/end_actions/tests.rs#L285)、[滑块结束事件](../src/preferences/interaction_tests.rs#L1345)、[开关拖动只提交一次](../src/preferences/interaction_tests.rs#L971)、[键盘切换和禁用](../src/preferences/interaction_tests.rs#L1112)、[触摸关闭不穿透](../src/menus/touch_tests.rs#L282)和[局部玻璃弹层的外围点击](../src/preferences/interaction_tests.rs#L416)。

```sh
cargo run --locked -p miuix-desktop -- --route=Preferences
cargo run --locked -p miuix-desktop -- --menu-snapshots target/menus
python tools/menu-gallery.py target/menus --html target/menus-preview.html
cargo run --locked -p miuix-desktop -- --dialog-snapshots target/dialogs
```

[菜单截图流程](../desktop/src/routes/menu_snapshots.rs#L128)通过指针事件操作普通和级联图标菜单，并检查窗口请求。[离线浏览工具](../tools/menu-gallery.py#L171)可将结果汇总为 HTML。[对话框截图流程](../desktop/src/routes/dialog_snapshots.rs#L316)覆盖 Preferences 的分组选项和独立长列表。两者采集的都是 Rust 离屏画面，无法单独验证与上游的像素差异、原生窗口焦点、层级或跨屏定位。

[输入行离屏用例](../tools/compose-reference/controls.py#L104)覆盖两种主题。`preference-field` 点击 **Router**，提交“米”再按退格键删除。`preference-disabled` 点击 **Disabled**，检查它没有取得焦点。[Rust 回放](../desktop/src/demo/bar_snapshots/replay/controls.rs#L134)核对目标行与焦点，[Compose 探针](../tools/compose-reference/ControlProbe.kt#L66)通过语义操作在光标处插入已提交的文字。它们不验证系统候选窗或软键盘布局。Windows 桌面端另有[输入法事件处理](../desktop/src/events.rs#L296)和[候选窗定位](../desktop/src/host/ime.rs#L97)。

在 B22 的 30 对输入偏好截图中，每对等权的整页平均绝对误差为 0.082，控件区域为 0.014。跳转到行时保留展开的标题，避免列表随标题额外上移。占位文字和已输入文字的比较见[字体测量](FONTS.md#玻璃底栏与输入文字)，全部操作见[控件回放](CONTROLS.md)。

以 `bc8c16f` 为参照的历史回放共比较 30 对输入行关键帧，覆盖浅色和深色。先对每帧控件区域内的 [RGB 通道绝对差](../tools/compose-reference/control_compare.py#L84)求平均，再对同场景各帧求平均。通道取值范围为 0 到 255。**Router** 区域的 20 对平均误差为 0.1611，包含 **DNS** 和 **Disabled** 的区域共 10 对，平均误差为 0.1015。这组结果仅适用于当时的实现，不能据此判断 `132b6d3` 的误差。
