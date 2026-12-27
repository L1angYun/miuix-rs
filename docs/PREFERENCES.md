# 偏好设置与菜单

本页按 [miuix-preference 的 commonMain 目录](https://github.com/compose-miuix-ui/miuix/tree/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain)（`853eaa3`）清点 19 个 Kotlin 文件，含两个内部实现。表中类型由 [miuix](../src/lib.rs) 导出。这里只核对源码入口和组合方式，未据此判定视觉、动画或平台行为一致。

## 偏好行

`Preference::inside_margin` 使用四边独立的内边距。滑块行将标题到轨道的间距与底部留白分别计算。`SliderPreference` 和 `RangeSliderPreference` 支持通过 `key_points` 指定关键值，用 `magnet_threshold` 调整吸附范围。水平滑块还可设置轨道厚度。

多面板中可在 `SpinnerPreference` 或 `DropdownMenu` 上调用 `.render_in_root_scaffold(false)`，把列表和遮罩限制在最近的 Scaffold 内。[四面板示例](../desktop/src/routes/multi.rs)演示独立选择。[玻璃偏好行](../src/glass_dropdown_preference.rs)的 `.row(...)` 接受自定义行与尾部内容，保留锚点位置、淡出和焦点恢复。


| 上游文件 | Rust 入口与用法 |
| --- | --- |
| [SwitchPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SwitchPreference.kt) | [SwitchPreference](../src/preferences.rs) 绑定 `&mut bool`。点按行或拖动开关后用 `changed()` 读取变化。`.reverse_direction(true)` 将选中端移到左侧。 |
| [CheckboxPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/CheckboxPreference.kt) | [CheckboxPreference](../src/preferences.rs) 绑定 `&mut bool`，`.location(CheckboxLocation::End)` 将控件移至尾部。`read_only(title, checked)` 保留启用配色但不切换。使用 `.indeterminate(true)` 时，调用方在值改变后清除混合状态。 |
| [RadioButtonPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/RadioButtonPreference.kt) | [RadioButtonPreference](../src/preferences.rs) 接收选中状态，调用方在 `clicked()` 时更新选择。位置由 `RadioButtonLocation` 设置，`.clickable(false)` 只展示当前状态。 |
| [ArrowPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/ArrowPreference.kt) | [ArrowPreference](../src/preferences.rs) 支持 `.value_text(...)` 和 `.clickable(false)`。用 `.show(ui, trailing)` 时，`response.clicked()` 表示行点击，`inner` 是尾部闭包的返回值。 |
| [SliderPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SliderPreference.kt) | [SliderPreference、RangeSliderPreference](../src/preferences.rs) 分别绑定 `&mut f32` 和 `&mut [f32; 2]`。`.clickable()` 为标题区增加箭头和独立点击响应。`.show(ui).inner` 提供滑块的 `changed()` 和 `drag_stopped()`，后者只表示拖动结束。 |
| [OverlayDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/OverlayDropdownPreference.kt) | [SpinnerPreference::new](../src/menus.rs) 接收字符串列表并显示当前值。只显示箭头可用 `.show_value(false)` 或 `DropdownMenu`。 |
| [WindowDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/WindowDropdownPreference.kt) | [SpinnerPreference](../src/menus.rs) 或 `DropdownMenu` 加 `.window(true)`。 |
| [OverlaySpinnerPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/OverlaySpinnerPreference.kt) | [SpinnerPreference::from_items](../src/menus.rs) 接收带图标与摘要的选项。加 `.dialog("完成")` 切换至对话框。 |
| [WindowSpinnerPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/WindowSpinnerPreference.kt) | [SpinnerPreference](../src/menus.rs) 加 `.window(true)`，可与 `.dialog(...)` 组合。 |
| [internal/StartActionSlot.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/internal/StartActionSlot.kt) | [内部布局](../src/preferences.rs)按前置内容的实际宽度留位。复选框和单选钮默认在开头，位于自定义前置内容之前。`CheckboxLocation` 和 `RadioButtonLocation` 都是 `ChoiceLocation` 的别名。 |

### 插槽与点击

[Preference](../src/surfaces.rs) 用 `.start_action(|ui| { … })` 放置前置内容，用 `.bottom_action(|ui| { … })` 在标题和摘要下方放置整行内容。空的前置插槽不占宽度。尾部闭包传给 `.show(ui, trailing)`，按从右到左排列。添加 `.clickable()` 后，点按行内独立按钮不会同时触发行点击。

开关、复选框、单选钮、箭头、单值和范围滑块这六种[偏好行](../src/preferences.rs)都支持 `.start_action(...)`、`.end_actions(...)`、`.bottom_action(...)` 和 `.hold_down_state(bool)`。滑块的底部插槽位于轨道上方。保持按下只改变视觉反馈，`ui.add_enabled(false, row)` 则禁用整行。相关行为见[插槽和输入测试](../src/preferences/interaction_tests.rs)。

普通 `DropdownMenu` 和 `SpinnerPreference` 没有这组通用插槽。各行也未逐一开放上游的配色对象、边距和触觉反馈参数。

## 菜单、弹窗与对话框

| 上游文件 | Rust 入口与用法 |
| --- | --- |
| [OverlayDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayDropdownMenu.kt) | [DropdownMenu](../src/menus.rs) 用整行触发，末尾显示箭头。 |
| [WindowDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowDropdownMenu.kt) | [DropdownMenu](../src/menus.rs) 加 `.window(true)`。 |
| [OverlayIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayIconDropdownMenu.kt) | [IconDropdownMenu::new](../src/menus/icon.rs) 接收 `Symbol` 和分组切片，`.content_description(...)` 设置无障碍名称。 |
| [WindowIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowIconDropdownMenu.kt) | [IconDropdownMenu](../src/menus/icon.rs) 加 `.window(true)`。 |
| [OverlayIconCascadingDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayIconCascadingDropdownMenu.kt) | [IconCascadingDropdownMenu](../src/menus/icon.rs) 通过 `DropdownItem::children` 打开二级菜单，忽略更深层的子项。 |
| [WindowIconCascadingDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowIconCascadingDropdownMenu.kt) | [IconCascadingDropdownMenu](../src/menus/icon.rs) 加 `.window(true)`。 |
| [OverlayDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/OverlayDropdownPopup.kt) | 同时定义 OverlayDropdownPopup 和 OverlayDropdownDialog。行触发器分别用 [DropdownMenu](../src/menus.rs) 和 `SpinnerPreference::from_entries(...).dialog("完成").dialog_title("排序")`。 |
| [WindowDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/WindowDropdownPopup.kt) | WindowDropdownPopup、WindowDropdownDialog 沿用[以上组合](../src/menus.rs)，均加 `.window(true)`。选项对话框内部使用 [Dialog::show_open](../src/dialog.rs)。 |
| [DropdownEntriesContent.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/DropdownEntriesContent.kt) | 内部渲染复用[菜单行](../src/menus/rows.rs)，公开数据类型为 [DropdownEntry、DropdownItem](../src/menus.rs)。 |

### 选择与回调

- 行菜单用 `new` 或 `from_items` 绑定选中索引。分组用 `from_entries`，调用方设置各项的 `.selected(...)` 并处理 `.show(ui).activated`。普通菜单默认单组选后收起、多组保持展开。级联图标菜单默认选后收起，包括多组，可用 `.collapse_on_selection(false)` 覆盖。
- [DropdownResponse](../src/menus.rs) 的 `activated` 返回原始组号和项号，重复选择同一项也会报告。[CascadingDropdownResponse](../src/menus/icon.rs) 的 `activated` 对一级选项返回 `(group, item, None)`，对子项返回 `(group, parent, Some(child))`，`submenu` 标识当前子菜单的父项。普通菜单用这些返回值代替逐项 `onClick`。`expanded` 可以观察开合，但不能据此判断退场动画已完成。
- `SpinnerPreference` 的 `.dialog("完成")` 设置的是关闭按钮。选项在点按时就报告 `activated`，即使加了 `.collapse_on_selection(false)`，也无需等到点按“完成”才更新。`.max_height(...)` 限制选项列表高度，关闭按钮固定在列表下方。
- Rust 没有独立同名的 Overlay/Window DropdownPopup 和 DropdownDialog。需要自定义触发器和内容时，可用 [ListPopup](../src/list_popup.rs) 的 `.open(&mut open)`、`.on_dismiss_request(...)`、`.on_dismiss_finished(...)`，每帧调用 `.show(...)` 或 `.show_rows(...)`。点击锚点仍会切换绑定的状态。普通图标菜单没有上游任意内容闭包和级联 `surface` 重载。

### 玻璃菜单与受控开合

以下入口属于上游 `miuix-glass`，不计入上述 19 个文件。

- [GlassDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPreference.kt) 对应 [GlassDropdownPreference](../src/glass_dropdown_preference.rs)。`.start_action(width, content)` 指定前置宽度并替代 `.icon(...)`，`.bottom_action(...)` 在行下方追加控件。`.on_expanded_change(...)` 报告实际开合变化。
- [GlassDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPopup.kt) 对应 [GlassDropdownPopup](../src/glass_popup/dropdown.rs)。`.show(&entries)` 返回激活的 `(组号, 项号)`。`.show_controlled(show, &entries)` 等价于 `.open(show).show(&entries)`。自绘行可用 `.show_content(...)`，自行处理点击并用 `ui.close()` 请求关闭。
- [GlassIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassIconDropdownMenu.kt) 对应 [GlassIconDropdownMenu](../src/glass_icon_dropdown.rs)。可用 `.show_at(&trigger)` 复用已有响应，或用 `.show_anchored(&anchor)` 从 [GlassPopupAnchor](../src/glass_popup/transform.rs) 展开。`.submenu((0, 1), 1)` 把第 1 组挂到第 0 组的第 1 项下，保留原组号和项号。也可用 `DropdownItem::children` 内联子项，此时 `.on_child_click(...)` 接收 `(组号, 父项号, 子项号)`，`activated` 不报告内联子项。两种方式均只展开一级子菜单，返回主菜单不触发整组关闭。

三者共用[开合和回调接口](../src/glass_popup.rs)。默认点击触发器切换开合。传入 `.open(bool)` 后由调用方控制，在主菜单中点击外部、返回或选后收起会调用 `.on_dismiss_request(...)`。若继续传入 `true`，菜单保持可交互。程序主动传入 `false` 不会再发关闭请求。`.on_item_click(...)` 在关闭请求之前报告原始索引，重复选中也会报告。

`.back_progress(fraction)` 接受 0 到 1 的进度值，归零可取消返回预览。退场期间继续逐帧构建菜单并注册 `.on_dismiss_finished(...)`，完全收起时调用一次当帧的回调。中途重开会取消本次完成通知。见[生命周期测试](../src/glass_popup/lifecycle_tests.rs)。这些玻璃菜单没有 `.window(true)` 开关。自定义二级弹层还可使用 [GlassSecondaryPopup](../src/glass_secondary_popup.rs)。

下面的受控示例由调用方打开菜单，并在收到关闭请求时将 `open` 设回 `false`。即使菜单已开始收起，每帧仍调用 `sort_popup`。

```rust
fn sort_popup(ui: &mut egui::Ui, open: &mut bool, selected: &mut usize) {
    use miuix::{DropdownEntry, DropdownItem, GlassDropdownPopup};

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

## 对话框和窗口宿主

[Dialog](../src/dialog.rs) 的 `.show_open(ctx, &mut open, content)` 使用调用方保存的可见状态。即使 `open` 刚变为 `false`，也要继续使用同一个 `.id(...)` 调用，直到 `DialogResponse` 的 `finished` 在收起完成的那一帧变为 `true`。对话框退场时重绘已保存的画面，不再调用内容闭包。`inner` 是可选的内容返回值，`rect` 是当前绘制范围。`ui.close()`、允许的外部点击或返回操作会将 `open` 设为 `false`，并在该帧报告 `dismiss_requested`。`.allow_dismiss(false)` 仍允许内容按钮通过 `ui.close()` 关闭。`.back_progress(fraction)` 控制预测返回预览，归零取消。

默认最大宽度为 420 个逻辑点。视口宽度至少 840 且高度至少 480 时居中，否则靠底显示。用 `.large_screen(true)` 强制居中，`.max_width(...)` 改变宽度上限，`.summary(...)` 添加摘要。自带滚动列表和固定按钮时，可用 `.scrollable(false)` 关闭外层滚动。

使用普通 `Dialog` 的同步接口时，仅在可见时调用 `.show(ctx, content)`，并检查 `ModalResponse::should_close()`。[GlassDialog](../src/glass_dialog.rs) 的带动画入口是 `.show(ctx, &mut open, content)`，退场时仍会调用内容闭包，但禁用交互。

默认 Overlay 在当前界面绘制。普通菜单、`ListPopup` 和 `Dialog` 的 `.window(true)` 请求[宿主](../desktop/src/host.rs)提供窗口。每帧在 `Context::run` 返回后立即读取一次 [take_window_popup(&ctx)](../src/menus.rs)，该调用会取走当帧标记。`Dialog::show_open` 在退场过程中仍请求窗口，完成时停止。桌面示例使用与主窗口客户区等大的 [Tauri 从属窗口](../desktop/src/host/dialog.rs)，共享输入与 egui 状态。仅设置标志不会自动创建系统窗口。

## 示例与验证范围

从[首页](../desktop/src/home.rs)的[组件分组](../desktop/src/routes.rs)进入 **miuix-preference → Preferences**，或运行 `cargo run --locked -p miuix-desktop -- --route=Preferences`。[偏好行示例](../desktop/src/examples.rs) 下方是[菜单示例](../desktop/src/examples/preference_menus.rs)。按 End 到底，在 **Cascading Menus** 点右侧更多按钮，再选 **Sort by → Newest**。Home 返回顶部，滑块聚焦时可用 Ctrl+End 或 Ctrl+Home。玻璃示例在 **miuix-glass → [Glass Component](../desktop/src/glass_page.rs)** 的 Dropdown 区和顶栏齿轮菜单。

独立[对话框示例](../desktop/src/examples/dialog.rs)在 **miuix-ui → Dialog**，也可运行 `cargo run --locked -p miuix-desktop -- --route=Dialog`。Overlay 和 Window 各有普通、宽版和强制居中三种布局。打开 **Wide Dialog** 后把窗口调到宽大于高即可看到双栏。Overlay 的 **GlassDialog → Show Another Dialog** 可测试嵌套弹层。见[点按测试](../desktop/src/examples/dialog_tests.rs)。

```sh
cargo run --locked -p miuix-desktop -- --menu-snapshots target/menus
python tools/menu-gallery.py target/menus --html target/menus-preview.html
cargo run --locked -p miuix-desktop -- --dialog-snapshots target/dialogs
```

[菜单截图流程](../desktop/src/routes/menu_snapshots.rs)通过指针事件操作普通和级联图标菜单，检查窗口请求。[离线对照页](../tools/menu-gallery.py)展示 34 张 Rust 离屏图，恢复帧只采集了 Window 级联菜单。

[对话框截图流程](../desktop/src/routes/dialog_snapshots.rs)采集 `WindowDropdownDialog`。分组场景操作真实 Preferences 路由，长列表场景使用独立的 24 项相册示例。浅色和深色各覆盖手机竖屏、横屏和宽屏，每种场景各保存 `enter`、`mid`、`open`、`selected`、`exit`、`restored` 六帧，共 72 张 PNG。两套截图均为 Rust 离屏渲染，未包含上游原图或系统窗口截图，无法据此验证原生窗口的焦点、层级和跨屏定位。
