# 偏好设置与菜单

本页按 [miuix-preference 的 commonMain 目录](https://github.com/compose-miuix-ui/miuix/tree/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain)（`853eaa3`）清点 19 个 Kotlin 文件，含两个内部实现。表中类型由 [miuix](../src/lib.rs) 导出。这里只核对源码入口和组合方式，未据此判定视觉、动画或平台行为一致。

## 偏好行

| 上游文件 | Rust 入口与用法 |
| --- | --- |
| [SwitchPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SwitchPreference.kt) | [SwitchPreference](../src/preferences.rs) 绑定 `&mut bool`，用 `changed()` 读取变化。 |
| [CheckboxPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/CheckboxPreference.kt) | [CheckboxPreference](../src/preferences.rs) 绑定 `&mut bool`，用 `.location(CheckboxLocation::End)` 把控件移到末尾。 |
| [RadioButtonPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/RadioButtonPreference.kt) | [RadioButtonPreference](../src/preferences.rs) 接收选中状态，调用方在 `clicked()` 时更新选择。位置由 `RadioButtonLocation` 设置。 |
| [ArrowPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/ArrowPreference.kt) | [ArrowPreference](../src/preferences.rs) 支持 `.value_text(...)` 和自定义尾部控件，行点击与尾部响应分开。 |
| [SliderPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/SliderPreference.kt) | [SliderPreference、RangeSliderPreference](../src/preferences.rs) 分别绑定 `&mut f32` 和 `&mut [f32; 2]`。用 `.show(ui).inner` 获取滑块的 `changed()` 和 `drag_stopped()`，后者只表示拖动结束。 |
| [OverlayDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/OverlayDropdownPreference.kt) | [SpinnerPreference::new](../src/menus.rs) 接收字符串列表并显示当前值。只显示箭头可用 `.show_value(false)` 或 `DropdownMenu`。 |
| [WindowDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/WindowDropdownPreference.kt) | [SpinnerPreference](../src/menus.rs) 或 `DropdownMenu` 加 `.window(true)`。 |
| [OverlaySpinnerPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/OverlaySpinnerPreference.kt) | [SpinnerPreference::from_items](../src/menus.rs) 接收带图标与摘要的选项。加 `.dialog("完成")` 切换至对话框。 |
| [WindowSpinnerPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/WindowSpinnerPreference.kt) | [SpinnerPreference](../src/menus.rs) 加 `.window(true)`，可与 `.dialog(...)` 组合。 |
| [internal/StartActionSlot.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/internal/StartActionSlot.kt) | 内部布局。复选框与单选钮由 [ChoiceLocation](../src/preferences.rs) 控制首尾位置。[Preference](../src/surfaces.rs) 仅提供尾部闭包，未公开通用前置插槽。 |

用 `ui.add_enabled(false, row)` 禁用整行。上游各行的配色对象、边距、底部插槽、保持按下和触觉反馈等参数未逐一开放。

## 菜单、弹窗与对话框

| 上游文件 | Rust 入口与用法 |
| --- | --- |
| [OverlayDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayDropdownMenu.kt) | [DropdownMenu](../src/menus.rs) 用整行触发，末尾显示箭头。 |
| [WindowDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowDropdownMenu.kt) | [DropdownMenu](../src/menus.rs) 加 `.window(true)`。 |
| [OverlayIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayIconDropdownMenu.kt) | [IconDropdownMenu::new](../src/menus/icon.rs) 接收 `Symbol` 和分组切片，`.content_description(...)` 设置无障碍名称。 |
| [WindowIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowIconDropdownMenu.kt) | [IconDropdownMenu](../src/menus/icon.rs) 加 `.window(true)`。 |
| [OverlayIconCascadingDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/OverlayIconCascadingDropdownMenu.kt) | [IconCascadingDropdownMenu](../src/menus/icon.rs) 通过 `DropdownItem::children` 打开二级菜单，忽略更深层的子项。 |
| [WindowIconCascadingDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/menu/WindowIconCascadingDropdownMenu.kt) | [IconCascadingDropdownMenu](../src/menus/icon.rs) 加 `.window(true)`。 |
| [OverlayDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/OverlayDropdownPopup.kt) | 同时定义 OverlayDropdownPopup 和 OverlayDropdownDialog。带行触发器时分别用 [DropdownMenu 和 SpinnerPreference](../src/menus.rs)，后者加 `.dialog("完成").dialog_title("排序")`。 |
| [WindowDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/WindowDropdownPopup.kt) | 同一文件中的 WindowDropdownPopup、WindowDropdownDialog 沿用[以上组合](../src/menus.rs)，均加 `.window(true)`。没有独立的同名受控组件。 |
| [DropdownEntriesContent.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/popup/DropdownEntriesContent.kt) | 内部渲染复用[菜单行](../src/menus/rows.rs)，公开数据类型为 [DropdownEntry、DropdownItem](../src/menus.rs)。 |

### 选择与回调

- 行菜单用 `new` 或 `from_items` 绑定选中索引。分组用 `from_entries`，调用方设置各项的 `.selected(...)` 并处理 `.show(ui).activated`。普通菜单默认单组选后收起、多组保持展开。级联图标菜单默认选后收起，包括多组，可用 `.collapse_on_selection(false)` 覆盖。
- [DropdownResponse](../src/menus.rs) 的 `activated` 返回原始组号和项号，重复选择同一项也会报告。[CascadingDropdownResponse](../src/menus/icon.rs) 还包含可选的子项号和当前 `submenu`。这些返回值替代逐项 `onClick`。普通菜单可比较前后两帧的 `expanded` 观察开合，不能据此判断退场动画已完成。
- 若需控制弹窗状态和关闭时机，用 [ListPopup](../src/list_popup.rs) 的 `.open(&mut open)`、`.on_dismiss_request(...)`、`.on_dismiss_finished(...)`，持续逐帧调用 `.show(...)` 并自行绘制选项。普通图标菜单没有上游任意内容闭包和级联 `surface` 重载。

### 玻璃菜单的边界

以下入口属于上游 `miuix-glass`，不计入上述 19 个文件。

- [GlassDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPreference.kt) 对应 [GlassDropdownPreference](../src/glass_dropdown_preference.rs)，支持 `.on_expanded_change(...)`。[GlassDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPopup.kt) 对应 [GlassDropdownPopup](../src/glass_popup/dropdown.rs)，`.show(&entries)` 返回激活项，未公开上游受控的 `show`、关闭请求和退场完成回调。
- [GlassIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassIconDropdownMenu.kt) 对应 [GlassIconDropdownMenu](../src/glass_icon_dropdown.rs)。用 `.submenu((0, 1), 1)` 将第 1 组挂到第 0 组的第 1 项下，索引从 0 开始。这里使用组间关联，不能直接套用普通级联菜单的 `.children(...)`。可用 `.show_at(&trigger)` 复用触发器，未提供独立窗口开关或上游的 `onDismissRequest`。底层 [GlassSecondaryPopup](../src/glass_secondary_popup.rs) 另有关闭请求和完成回调。

## 示例与验证范围

从[首页](../desktop/src/home.rs)的[组件分组](../desktop/src/routes.rs)进入 **miuix-preference → Preferences**，或运行 `cargo run --locked -p miuix-desktop -- --route=Preferences`。[偏好行示例](../desktop/src/examples.rs) 下方是[菜单示例](../desktop/src/examples/preference_menus.rs)。按 End 到底，在 **Cascading Menus** 点右侧更多按钮，再选 **Sort by → Newest**。Home 返回顶部，滑块聚焦时可用 Ctrl+End 或 Ctrl+Home。玻璃示例在 **miuix-glass → [Glass Component](../desktop/src/glass_page.rs)** 的 Dropdown 区和顶栏齿轮菜单。

默认 Overlay 在当前界面绘制。`.window(true)` 要求[宿主](../desktop/src/host.rs)紧接 `Context::run` 读取 `take_window_popup`。桌面示例使用与主窗口客户区等大的 [Tauri 从属窗口](../desktop/src/host/dialog.rs)，共享输入与 egui 状态。仅设置标志不会自动创建系统窗口。

```sh
cargo run --locked -p miuix-desktop -- --menu-snapshots target/menus
python tools/menu-gallery.py target/menus --html target/menus-preview.html
```

[截图流程](../desktop/src/routes/menu_snapshots.rs)通过指针事件操作普通和级联图标菜单，检查窗口请求。[离线对照页](../tools/menu-gallery.py)展示 34 张 Rust 离屏图，恢复帧只采集了 Window 级联菜单。这里不含上游原图或系统窗口截图，无法验证原生窗口的焦点、层级和跨屏定位。
