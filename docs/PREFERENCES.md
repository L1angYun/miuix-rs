# 偏好设置与菜单

这里把 Miuix [`miuix-preference` 的 commonMain 源码](https://github.com/compose-miuix-ui/miuix/tree/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain)（`b461048b`）映射到 [`miuix` 的公开接口](../src/lib.rs#L133)。两张表覆盖 19 个 Kotlin 文件，其中 `StartActionSlot` 和 `DropdownEntriesContent` 是内部实现。玻璃下拉来自 `miuix-glass`，单独说明。

**按交互选入口。** 直接修改布尔值用 `SwitchPreference` 或 `CheckboxPreference`。从列表选择并在行尾显示结果用 `SpinnerPreference`。只需要菜单箭头用 `DropdownMenu`。需要区分重复选择、展开状态或标题点击时，调用控件的 `.show(...)` 读取详细结果。

## 偏好行

| 上游文件 | Rust 入口 | 用法 |
| --- | --- | --- |
| [SwitchPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SwitchPreference.kt#L44) | [SwitchPreference](../src/preferences.rs#L104) | 绑定 `&mut bool`。点击行或开关会切换一次，拖动开关的圆钮在松开时提交。通过 `changed()` 判断值是否改变。 |
| [CheckboxPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/CheckboxPreference.kt#L46) | [CheckboxPreference](../src/preferences.rs#L271) | 绑定 `&mut bool`，也可用 `read_only(title, checked)`。`.indeterminate(true)` 显示混合状态，值改变后由调用方清除该标志。 |
| [RadioButtonPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/RadioButtonPreference.kt#L50) | [RadioButtonPreference](../src/preferences.rs#L377) | 传入当前是否选中，在 `clicked()` 时由调用方更新选择。可用 `.clickable(false)` 保留选中配色并关闭行点击。 |
| [ArrowPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/ArrowPreference.kt#L50) | [ArrowPreference](../src/preferences.rs#L465) | 可添加 `.value_text(...)`。默认可点击，`.clickable(false)` 保留箭头。`.show(ui, actions)` 的 `response` 表示行响应，`inner` 是尾部闭包返回值。 |
| [SliderPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SliderPreference.kt#L84-L333) | [SliderPreference](../src/preferences.rs#L535) 和 [RangeSliderPreference](../src/preferences.rs#L558) | 分别绑定 `&mut f32` 与 `&mut [f32; 2]`。`.clickable()` 单独启用标题点击。 |
| [OverlayDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/OverlayDropdownPreference.kt#L58) | [SpinnerPreference::new](../src/menus.rs#L540) | 传入标题、`&mut usize` 和 `&[&str]`。默认显示选中值，`.show_value(false)` 隐藏值。 |
| [WindowDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/WindowDropdownPreference.kt#L56) | [SpinnerPreference::window](../src/menus.rs#L613) | 在上面的构造器后加 `.window(true)`，请求宿主提供窗口。 |
| [OverlaySpinnerPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/OverlaySpinnerPreference.kt#L60) | [SpinnerPreference::from_items](../src/menus.rs#L544) 和 [from_entries](../src/menus.rs#L552) | 选项可带图标和摘要。默认弹出列表，`.dialog("完成")` 改为选择对话框。 |
| [WindowSpinnerPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/WindowSpinnerPreference.kt#L57) | [SpinnerPreference::dialog](../src/menus.rs#L619) | `.window(true)` 适用于弹出列表，也能与 `.dialog(...)` 组合。 |
| [internal/StartActionSlot.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/internal/StartActionSlot.kt#L16) | [choice_row](../src/preferences.rs#L194) | 前置控件和非空自定义前置内容各自带 5 个逻辑点的尾间距。空插槽不增加间距。 |

### 插槽、只读状态和 RTL

[Preference](../src/surfaces.rs#L311) 对应上游的 BasicComponent。`.inside_margin(egui::Margin::same(16))` 是默认内边距，也可单独设置四边。用 `.start_action(...)` 放置前置内容，`.show(ui, trailing)` 绘制尾部，`.bottom_action(...)` 在标题区下方放置整行内容。需要行点击时加 `.clickable()`。自定义按钮可独立接收点击。

`.content(...)` 可替换中间的标题和摘要，前后操作区和底部内容仍按行布局。`BasicComponentColors` 配置正常和禁用两种颜色。`CheckboxPreference::controlled` 接受三态值，由调用方根据点击结果更新状态。两种滑块偏好行的 `untitled` 省略整个标题区，传入空标题仍保留该区域。

开关、复选框、单选钮、箭头和两种滑块偏好行共享[这些选项](../src/preferences.rs#L47)，尾部内容使用 `.end_actions(...)`。`.hold_down_state(true)` 保持按下效果，不触发点击。只读行保留正常配色，`ui.add_enabled(false, row)` 禁用整行及其子控件。开关偏好行只提供可写绑定。显示只读开关可用下面的组合。

```rust
use miuix::{egui, Preference, Switch};

fn sync_status(ui: &mut egui::Ui, synced: bool) {
    Preference::new("自动同步").show(ui, |ui| {
        ui.add(Switch::read_only(synced));
    });
}
```

[行布局](../src/surfaces/measured.rs#L30)先测前置内容，再分配尾部与标题区。非空插槽与标题之间留 8 个逻辑点。尾部从逻辑末端向标题排列，宽度上限是扣除前置区域和间距后可用宽度的 60%。[多行值和箭头](../src/preferences/end_actions.rs#L62)随内容一起测量，值使用当前主题的 `body2`。下拉值按逻辑末端对齐，导航箭头在 RTL 中镜像。

使用 `ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| { … })` 可验证从右到左的布局。`CheckboxLocation`、`RadioButtonLocation` 都是 [ChoiceLocation](../src/preferences.rs#L183) 的别名，默认 `Start` 在 RTL 下为右侧，`.location(ChoiceLocation::End)` 改到左侧。开关默认遵循阅读方向，`.reverse_direction(true)` 固定左侧为选中端，`false` 固定右侧。布局镜像不保证双向文字的字形和排版与 Compose 完全相同。

### 滑块的值与编辑结束

单值与范围偏好行都接受 `.thickness(points)`、`.steps(n)`、`.key_points(&values)`、`.show_key_points(true)` 和 `.magnet_threshold(fraction)`。默认轨道厚度为 28 个逻辑点。`steps` 统计两端之间的停靠点，`0` 为连续调节。连续模式的指针操作可吸附到自定义关键值，默认阈值是整个范围的 2%。`.value_text(...)` 显示调用方提供的字符串，`.bottom_action(...)` 插在标题与轨道之间。

- [单值滑块](../src/controls.rs#L1083)的 `.reverse_direction(true)` 会反转当前水平阅读方向。在 RTL 下开启反转后，值由左向右增加。
- [范围滑块](../src/ranges.rs#L73)需要有限且严格递增的区间，两端点按下限、上限排列。两个滑块可重合，显示时会约束越界值，单纯绘制不会改写数组。它跟随阅读方向，没有单独的反转选项。
- `.clickable()` 在标题区增加箭头。用 [`.show(ui)`](../src/preferences.rs#L718) 区分 `response.clicked()` 和 `inner.changed()`。要处理编辑结束，对[单值](../src/preferences.rs#L615)或[范围](../src/preferences.rs#L670)调用 `.show_with_finished(ui)`，读取 [SliderResponse](../src/controls.rs#L601)。点击当前值、已接受的拖动结束或被取消、键盘改变数值都可能报告 `finished`。它与数值是否改变是两件事。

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

只需要轨道时，直接使用 [Slider::show](../src/controls.rs#L1058) 或 [RangeSlider::show](../src/ranges.rs#L295)。此时直接读取 `result.response.changed()` 与 `result.finished`。

## 菜单、弹窗与对话框

| 上游文件 | Rust 入口 | 用法 |
| --- | --- | --- |
| [OverlayDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayDropdownMenu.kt#L32) | [DropdownMenu](../src/menus.rs#L210) | 整行触发，尾部显示下拉箭头。可用 `new`、`from_items` 或 `from_entries`。 |
| [WindowDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowDropdownMenu.kt#L32) | [DropdownMenu::window](../src/menus.rs#L311) | 加 `.window(true)` 请求窗口呈现。 |
| [OverlayIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayIconDropdownMenu.kt#L28) | [IconDropdownMenu](../src/menus/icon.rs#L17) | `new(symbol, &entries)` 创建图标触发器。`.content_description(...)` 指定无障碍名称。普通列表忽略子项。 |
| [WindowIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowIconDropdownMenu.kt#L28) | [IconDropdownMenu::window](../src/menus/icon.rs#L78) | 图标触发器加 `.window(true)`。 |
| [OverlayIconCascadingDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayIconCascadingDropdownMenu.kt#L30) | [IconCascadingDropdownMenu](../src/menus/icon.rs#L21) | [`DropdownItem::children`](../src/menus.rs#L78) 提供一级子菜单。选择父项时打开子菜单，更深层子项会被忽略。 |
| [WindowIconCascadingDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowIconCascadingDropdownMenu.kt#L30) | [IconCascadingDropdownMenu::show](../src/menus/icon.rs#L213) | 加 `.window(true)`，主菜单和子菜单共用窗口呈现方式。 |
| [OverlayDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/OverlayDropdownPopup.kt#L38) | [列表入口](../src/menus.rs#L423) 和 [对话框入口](../src/menus.rs#L358) | 同一文件还定义 OverlayDropdownDialog。Rust 行触发器用 `SpinnerPreference`，需要对话框时加 `.dialog("完成")`。 |
| [WindowDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/WindowDropdownPopup.kt#L39) | [ListPopup::window](../src/list_popup.rs#L102) 和 [Dialog::window](../src/dialog.rs#L339) | 上游同时定义 WindowDropdownDialog。行触发器用 `.window(true)`，按需配合 `.dialog(...)`。 |
| [DropdownEntriesContent.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/DropdownEntriesContent.kt#L24) | [菜单行与分组分隔线](../src/menus/rows.rs#L507) | 弹出列表和对话框共用绘制逻辑。公开数据类型为 [DropdownEntry](../src/menus.rs#L96) 和 [DropdownItem](../src/menus.rs#L37)。 |

### 构造和选择

`DropdownMenu` 与 `SpinnerPreference` 均支持 [`.summary(...)`、`.inside_margin(...)`、`.start_action(...)` 和 `.bottom_action(...)`](../src/menus.rs#L267)。尾部保留给值和箭头。弹出列表按这两者的组合区域定位，增加底部内容时锚点仍在标题区。`.max_height(...)` 限制列表高度，`.back_progress(...)` 提供返回手势预览。

| 数据来源 | 谁保存选中状态 | 如何处理结果 |
| --- | --- | --- |
| `new(title, &mut index, &labels)` | 调用方持有索引，控件在选择时写回 | `response.changed()` 表示索引变化，`activated` 也会报告重复选择。 |
| `from_items(title, &mut index, &items)` | 绑定索引优先于各项的 `selected` 标志 | 支持 `.icon(...)`、`.summary(...)` 和 `.enabled(false)`。索引越界时没有选中值，绘制不会改写索引。 |
| `from_entries(title, &entries)` | 调用方每帧提供 `.selected(...)` 标志 | 用 `activated` 更新模型。这里的 `changed()` 报告选项激活，不能用它推断外部模型是否改变。 |

[DropdownResponse](../src/menus.rs#L116) 的 `activated` 为 `Option<(usize, usize)>`，保留从零开始的原始组号和项号。空组不绘制，所有组为空时禁用触发器。禁用组会禁用组内所有选项。普通列表、普通图标菜单和选择对话框按传入的组数决定默认收起行为，至多一组时选后收起，多组时保持展开，空组也计入组数。用 `.collapse_on_selection(bool)` 覆盖。`expanded` 表示当前开合状态，变为 `false` 后仍可能播放退场动画。

`SpinnerPreference::from_entries` 按原顺序将所有已选且非空白的标题用换行连接。上游 DropdownPreference 的单个 `DropdownEntry` 重载只取第一个已选项。普通 Rust 行没有该重载，要限制为单选可用 `from_items` 绑定索引。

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

这个示例在点击选项时立即更新状态。“完成”按钮只负责关闭。列表有自己的滚动区域，关闭按钮位于列表下方。空间过小时外层对话框也可滚动。

### 键盘与两级菜单

普通菜单打开时优先聚焦[首个已选且可用的选项](../src/menus.rs#L677)，没有时选择首个可用项。上下方向键循环移动焦点并跳过禁用项。按 Enter 激活。级联菜单在从左到右的布局中按右方向键进入子菜单、左方向键返回，RTL 时左右键互换。子菜单展开时，按 Esc、返回键或点击面板外侧先[退回主菜单](../src/menus/cascade.rs#L523)。

[CascadingDropdownResponse](../src/menus/icon.rs#L24) 的 `activated` 对一级叶子项返回 `Some((group, item, None))`，对子项返回 `Some((group, parent, Some(child)))`。`submenu` 记录当前展开子菜单的父项。级联菜单默认在激活叶子项后收起，即使有多组也如此。

### 宿主和自定义弹出层

- `DropdownMenu`、`SpinnerPreference` 的列表模式、普通 `IconDropdownMenu` 以及标准玻璃下拉行默认覆盖宿主窗口。`.render_in_root_scaffold(false)` 将弹层和外围点击范围限制到[最近的 Scaffold](../src/menus.rs#L699)。参见[多面板示例](../desktop/src/routes/multi.rs#L99)。普通级联图标菜单没有这个方法。普通菜单的窗口模式和选择对话框也不读取该局部范围。
- Rust 用行和图标构造器组合上游的 Overlay 与 Window 变体。普通菜单未逐项提供上游的 `onClick` 和 `onExpandedChange` 回调，调用方读取 `activated` 和 `expanded`。普通图标触发器传入 `Symbol`。控件、标题、摘要和尾部操作均有相应配色入口。触觉请求由[宿主接收](COVERAGE.md#触觉反馈)。
- [独立级联菜单](../src/menus/cascade/popup.rs)用 `OverlayCascadingListPopup::new(&anchor, &entries)` 绑定任意控件的响应。`.open(&mut open)` 双向绑定，`.visible(open)` 由调用方控制。`.surface(...)` 接管两级面板背景和阴影，能读取子菜单当前过渡轮廓。`.window(true)` 启用窗口模式。`.on_item_click(...)` 接收叶子项索引，关闭请求和退出完成可分别处理。
- 需要自定义触发器时用 [ListPopup::new(&trigger)](../src/list_popup.rs#L81)，每帧调用 `.show(...)` 或 `.show_rows(count, row)`。`.open(&mut open)` 绑定可见状态，点击锚点仍会切换该值。`.bounds(rect)` 接收屏幕坐标，`.rtl(true)` 镜像水平对齐与滚动条。可分别通过 `.on_dismiss_request(...)` 和 `.on_dismiss_finished(...)` 处理关闭请求与退场完成。

## 玻璃下拉与受控开合

| 上游文件 | Rust 入口 | 适用场景 |
| --- | --- | --- |
| [GlassDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPreference.kt#L65) | [GlassDropdownPreference](../src/glass_dropdown_preference.rs#L98) | 标准偏好行，默认显示当前值。`new` 和 `from_items` 绑定索引，`from_entry` 取第一个已选项，`from_entries` 合并所有非空白的已选标题。 |
| [GlassDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPopup.kt#L65) | [GlassDropdownPopup](../src/glass_popup/dropdown.rs#L33) | 从已有 `Response` 展开，`.show(&entries)` 返回被激活的原始组号和项号。`.show_content(...)` 可自绘内容，由闭包处理点击并用 `ui.close()` 请求关闭。 |
| [GlassIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/b461048b56b03983076a7c86d242410c8a1d3553/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassIconDropdownMenu.kt#L46) | [GlassIconDropdownMenu](../src/glass_icon_dropdown.rs#L67) | `.show(ui)` 同时创建按钮与菜单。`.show_at(&trigger)` 复用已有响应，`.show_anchored(&anchor)` 使用 [GlassPopupAnchor](../src/glass_popup/transform.rs#L16) 捕获的按钮画面。 |

标准玻璃行支持 `.inside_margin(...)`、`.icon(...)` 和 `.bottom_action(...)`。[`.start_action(width, content)`](../src/glass_dropdown_preference.rs#L243) 替代前置图标，按实际内容占位，`width` 是宽度上限。行和弹层继承当前字体设置和阅读方向。打开后，行保留按下效果，值和箭头淡出，标题和其他操作仍可见。用 `.on_expanded_change(...)` 观察开合变化。

使用 [`.row(...)`](../src/glass_dropdown_preference.rs#L179) 时，调用方绘制可点击的整行，并在行尾调用一次传入的渲染函数，以便记录实时锚点和淡出区域。自定义行自行负责标题、前置内容和内边距，底部操作会另行追加。直接构建玻璃弹层时可用 `.right_to_left(true)` 指定方向，用 `.window_bounds(rect)` 指定全局宿主范围。玻璃菜单没有 `.window(true)`。若传入背景纹理，应排除弹层自身，避免重复采样。

玻璃图标菜单有两种[子菜单数据来源](../src/glass_icon_dropdown.rs#L126)，均只展开一层。

- `.submenu((0, 1), 1)` 将第 1 组挂到第 0 组的第 1 项下。子项仍通过 `activated` 和 `.on_item_click(...)` 报告原始组号与项号。`.selected(&mut pair)` 可绑定单选结果。默认是否选后收起按扣除已挂接子组后的主组数量决定。
- `DropdownItem::children` 内联子项通过 `.on_child_click(...)` 报告 `(group, parent, child)`，不会写入两级索引的 `activated`。子菜单使用[独立弹层](../src/glass_secondary_popup.rs#L192)，可用 `.secondary_surface(...)` 指定材质。返回主菜单时恢复父项焦点。若选后保留展开，也可调用 [`GlassIconDropdownMenu::back(&result.response)`](../src/glass_icon_dropdown.rs#L296)。

### 关闭请求与动画结束

三种玻璃入口共用[开合接口](../src/glass_popup.rs#L64)。默认点击触发器切换开合。传入 `.open(bool)` 后由调用方决定可见状态。主菜单收到外围点击、返回或选后收起时调用 `.on_dismiss_request(...)`。继续传入 `true` 可保持菜单打开。程序直接传入 `false` 不额外发出关闭请求。`.on_item_click(...)` 会在关闭请求之前报告选择，重复选中也会报告。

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

`GlassDropdownPopup::show_controlled(show, &entries)` 等价于 `.open(show).show(&entries)`。`.back_progress(fraction)` 接受 0 到 1 的预测返回进度，归零可以取消预览。退场时继续逐帧调用，并在每帧注册 `.on_dismiss_finished(...)`。完全收起时调用一次当帧的回调，中途重开会取消本次完成通知。参见[玻璃菜单生命周期测试](../src/glass_popup/lifecycle_tests.rs#L232)。

## 对话框和窗口宿主

[Dialog::show_open](../src/dialog.rs#L643) 与 [GlassDialog::show](../src/glass_dialog.rs#L509) 共用可见状态和退场逻辑。每帧用同一个 `.id(...)` 传入 `&mut open`。`ui.close()`、允许的外部点击或返回操作会把 `open` 设为 `false`，当帧报告 `dismiss_requested`。`.allow_dismiss(false)` 仍允许内容按钮调用 `ui.close()`。收起时两者都重绘保存的画面，不再执行内容闭包。继续调用到 [DialogResponse](../src/dialog.rs#L55) 的 `finished` 为真，`inner` 和 `rect` 分别是可选的内容返回值和绘制范围。

[普通对话框](../src/dialog.rs#L261)默认最大宽度为 420 个逻辑点，视口宽度至少 840 且高度至少 480 时居中，否则靠底显示。`.large_screen(true)` 可强制居中，`.max_width(...)` 改变宽度上限。只需要同步接口时，在可见时调用 [`Dialog::show(ctx, content)`](../src/dialog.rs#L435)，并检查 `ModalResponse::should_close()`。

默认 Overlay 由当前界面绘制。普通菜单、`ListPopup` 和 `Dialog` 的 `.window(true)` 需要宿主配合。每帧在 `Context::run` 返回后立即读取一次 [`take_window_popup(&ctx)`](../src/menus.rs#L666)，读取会取走该帧标记。带动画的窗口对话框在退场过程中继续请求窗口。桌面示例由[宿主](../desktop/src/host.rs#L302)管理与主窗口客户区等大的 [Tauri 从属窗口](../desktop/src/host/dialog.rs#L21)。其他宿主需要自行实现窗口呈现。

## 示例与验证范围

- 在桌面示例的[组件分组](../desktop/src/routes.rs#L49)选择 **miuix-preference → Preferences**。上方是[偏好行](../desktop/src/examples.rs#L570)，下方是[菜单示例](../desktop/src/examples/preference_menus.rs#L169)。按 End 到底部，在 **Cascading Menus** 中点击更多按钮，选择 **Sort by → Newest**。也可在子菜单中按 Esc 检查是否先返回一级。
- 玻璃示例见 **miuix-glass → [Glass Component](../desktop/src/glass_page.rs#L554)**。独立[对话框示例](../desktop/src/examples/dialog.rs#L58)位于 **miuix-ui → Dialog**，可用 **GlassDialog → Show Another Dialog** 检查嵌套。
- 源码中的回归用例覆盖[只读与禁用](../src/preferences/interaction_tests.rs#L306)、[多行值与 RTL](../src/preferences/end_actions/tests.rs#L258)、[滑块结束事件](../src/preferences/interaction_tests.rs#L801)和[局部玻璃弹层的外围点击](../src/preferences/interaction_tests.rs#L250)。

```sh
cargo run --locked -p miuix-desktop -- --route=Preferences
cargo run --locked -p miuix-desktop -- --menu-snapshots target/menus
python tools/menu-gallery.py target/menus --html target/menus-preview.html
cargo run --locked -p miuix-desktop -- --dialog-snapshots target/dialogs
```

[菜单截图流程](../desktop/src/routes/menu_snapshots.rs#L122)通过指针事件操作普通和级联图标菜单，并检查窗口请求。[离线浏览工具](../tools/menu-gallery.py#L173)可将结果汇总为 HTML。[对话框截图流程](../desktop/src/routes/dialog_snapshots.rs#L321)覆盖 Preferences 的分组选项和独立长列表。两者采集的都是 Rust 离屏画面，无法单独验证与上游的像素差异、原生窗口焦点、层级或跨屏定位。
