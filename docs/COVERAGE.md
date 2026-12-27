# Miuix 原生 Rust 移植进度

以 [上游 73b8e85](https://github.com/compose-miuix-ui/miuix/tree/73b8e854c59cb1d8e45de24fffa39ddd47e10835) 和本目录所在的 Rust 版本为基准。每个文件只计一次，点击组件名可查 Kotlin 代码，点击对应入口可查 Rust 定义。

| 清点范围 | 上游文件 | 有对应公开组件 | 缺独立组件 |
| --- | ---: | ---: | ---: |
| 基础 UI | 35 | 32 | 3 |
| 玻璃组件和修饰器 | 26 | 15 | 11 |
| 合计 | 61 | 47 | 14 |

基础 UI 统计 miuix-ui 的 basic 目录全部 Kotlin 文件。玻璃部分统计 miuix-glass 的 commonMain 中名称以 Glass 开头且包含公开顶层函数的 Kotlin 文件。若一个文件有多个变体，仅检查是否有主要组件或承担相同作用的公开 Rust 类型。内置子操作、示例组合、通用绘图方法和仅由宿主实现的效果单列为缺独立组件。入口数不能代表视觉、行为或全部 API 的完成度。

## 此表之外仍需移植或验证的工作

- 导航还缺共享元素形变、多窗格过渡、系统返回桥接和页面内部状态持久化，重复路由与退场层的身份处理需进一步核对。
- 桌面版已能启动 Tauri 原生窗口。原生子窗口与输入法预编辑仍缺失，部分弹窗使用同一窗口内的 egui 图层。
- 多级偏好菜单、玻璃模糊与滚动反馈有差异。Android 壁纸取色和触觉反馈未接入。920 个符号已导入，所有中间字重尚未逐一比图。
- 14 张冷启动图都存在像素差异。Home 的玻璃底栏浅色误差 4.64、深色 4.51。深色 Color 页直接启动为 49.26，从浅色切换过去为 3.59。数字均为 8 位 RGB 通道的平均绝对误差，范围 0 到 255。详见[逐页测量和重现步骤](PORTING.md)。
- 本地 268 项测试通过，包括单独运行的 5 项 GPU 测试。17 个示例路由完成截图检查。没有逐帧验证所有动画和实体触摸设备。

## 缺独立入口的 14 项

| 上游文件 | Rust 入口或相关实现 | 实测范围或差异 |
| --- | --- | --- |
| [Icon.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Icon.kt) | [src/symbols.rs](../src/symbols.rs) | Symbol 直接绘制图标，未提供通用图像组件 |
| [ListPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ListPopup.kt) | [src/menus.rs](../src/menus.rs) | 下拉菜单内有列表，缺少通用列表弹窗入口 |
| [Text.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Text.kt) | [src/typography.rs](../src/typography.rs) | 使用 TextStyle 与 egui 文本布局 |
| [Glass.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/Glass.kt) | [src/material.rs](../src/material.rs) | 玻璃效果由材质组件和宿主渲染管线共同提供，缺通用修饰器 |
| [GlassBottomSheet.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassBottomSheet.kt) | [desktop/src/glass_page.rs](../desktop/src/glass_page.rs) | 示例复用普通 BottomSheet |
| [GlassBottomSheetSurface.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassBottomSheetSurface.kt) | [desktop/src/glass_page.rs](../desktop/src/glass_page.rs) | 面板表面由示例组合绘制 |
| [GlassDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPopup.kt) | [desktop/src/glass_page.rs](../desktop/src/glass_page.rs) | 示例内绘制下拉菜单 |
| [GlassDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPreference.kt) | [desktop/src/settings.rs](../desktop/src/settings.rs) | 设置页复用现有菜单 |
| [GlassIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassIconDropdownMenu.kt) | [desktop/src/glass_page.rs](../desktop/src/glass_page.rs) | 图标菜单仅在示例组合 |
| [GlassPanel.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassPanel.kt) | [src/material.rs](../src/material.rs) | 缺少单独的面板接口 |
| [GlassPress.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassPress.kt) | [src/press_feedback.rs](../src/press_feedback.rs) | 通用按压反馈和各控件独立实现 |
| [GlassSecondaryPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassSecondaryPopup.kt) | [desktop/src/glass_page.rs](../desktop/src/glass_page.rs) | 缺少可复用的二级弹窗组件 |
| [GlassTopAppBar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassTopAppBar.kt) | [desktop/src/demo.rs](../desktop/src/demo.rs) | 折叠顶栏在示例中绘制 |
| [GlassTransformPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassTransformPopup.kt) | [desktop/src/glass_page.rs](../desktop/src/glass_page.rs) | 缺少锚点形变弹窗 |

## 已有对应公开组件的 47 项

| 上游文件 | Rust 入口或相关实现 | 实测范围或差异 |
| --- | --- | --- |
| [Badge.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Badge.kt) | [Badge](../src/surfaces.rs#L300) | 数字、圆点和导航徽标 |
| [BreadcrumbBar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/BreadcrumbBar.kt) | [BreadcrumbBar](../src/actions.rs#L186) | 面包屑导航 |
| [Button.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Button.kt) | [Button](../src/surfaces.rs#L97) | 文字按钮及主要、次要样式 |
| [Card.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Card.kt) | [Card](../src/surfaces.rs#L170) | 容器和前景主题色 |
| [Checkbox.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Checkbox.kt) | [Checkbox](../src/controls.rs#L144) | 三态选框 |
| [ColorPalette.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ColorPalette.kt) | [ColorPalette](../src/color.rs#L29) | 行列、透明度 |
| [ColorPicker.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ColorPicker.kt) | [ColorPicker](../src/color.rs#L204) | HSV、OkHSV、OkLab、OkLch |
| [Component.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Component.kt) | [Preference](../src/surfaces.rs#L367) | 设置项的标题、摘要和首尾插槽 |
| [Divider.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Divider.kt) | [Divider](../src/surfaces.rs#L241) | 分隔线 |
| [Dropdown.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Dropdown.kt) | [DropdownMenu](../src/menus.rs#L146) | 单选和分组下拉 |
| [FloatingActionButton.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/FloatingActionButton.kt) | [FloatingActionButton](../src/actions.rs#L19) | 浮动操作按钮 |
| [FloatingToolbar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/FloatingToolbar.kt) | [FloatingToolbar](../src/toolbar.rs#L245) | 浮动工具栏 |
| [IconButton.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/IconButton.kt) | [IconButton](../src/actions.rs#L16) | 图标按钮 |
| [NavigationBar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/NavigationBar.kt) | [NavigationBar](../src/navigation.rs#L29) | 含贴底、原版悬浮和标签模式 |
| [NavigationRail.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/NavigationRail.kt) | [NavigationRail](../src/navigation.rs#L26) | 展开与折叠 |
| [NumberPicker.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/NumberPicker.kt) | [NumberPicker](../src/pickers.rs#L36) | 数字滚轮 |
| [ProgressIndicator.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ProgressIndicator.kt) | [ProgressIndicator](../src/controls.rs#L595) | 进度指示器 |
| [PullToRefresh.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/PullToRefresh.kt) | [PullToRefresh](../src/scaffold.rs#L574) | 下拉刷新 |
| [RadioButton.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/RadioButton.kt) | [RadioButton](../src/controls.rs#L188) | 单选 |
| [Scaffold.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Scaffold.kt) | [Scaffold](../src/scaffold.rs#L98) | 容器布局与安全区 |
| [ScrollBar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ScrollBar.kt) | [VerticalScrollBar](../src/scaffold.rs#L312) | 仅覆盖竖向滚动条 |
| [SearchBar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/SearchBar.kt) | [SearchBar](../src/input.rs#L374) | 搜索与清除 |
| [SearchClearButton.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/SearchClearButton.kt) | [SearchClearButton](../src/input.rs#L32) | 可独立调用，并支持清除后恢复搜索焦点 |
| [Slider.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Slider.kt) | [Slider](../src/controls.rs#L289) | 含纵向，范围选择见 ranges.rs |
| [SmallTitle.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/SmallTitle.kt) | [SmallTitle](../src/surfaces.rs#L258) | 分组标题 |
| [Snackbar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Snackbar.kt) | [Snackbar](../src/surfaces.rs#L704) | 短时消息 |
| [Surface.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Surface.kt) | [Surface](../src/toolbar.rs#L52) | 表面绘制 |
| [Switch.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Switch.kt) | [Switch](../src/controls.rs#L59) | 开关 |
| [TabRow.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/TabRow.kt) | [TabRow](../src/surfaces.rs#L485) | 标签行 |
| [TextField.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/TextField.kt) | [TextField](../src/input.rs#L161) | 输入和焦点，宿主缺输入法预编辑 |
| [Tooltip.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Tooltip.kt) | [TooltipBox](../src/toolbar.rs#L406) | 提示框，富内容仍需核对 |
| [TopAppBar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/TopAppBar.kt) | [TopAppBar](../src/appbar.rs#L19) | 顶部应用栏 |
| [GlassActionBar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassActionBar.kt) | [GlassActionBar](../src/glass_actions.rs#L222) | 操作栏与独立背景采样 |
| [GlassCard.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassCard.kt) | [GlassCard](../src/material.rs#L351) | 玻璃卡片 |
| [GlassDialog.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDialog.kt) | [GlassDialog](../src/glass_dialog.rs#L469) | 支持嵌套和遮罩前采样 |
| [GlassDialogButton.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDialogButton.kt) | [GlassDialogButton](../src/glass_dialog.rs#L100) | 弹窗按钮 |
| [GlassDialogSurface.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDialogSurface.kt) | [GlassDialogSurface](../src/glass_dialog.rs#L263) | 弹窗表面 |
| [GlassFloatingActionButton.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassFloatingActionButton.kt) | [GlassFloatingActionButton](../src/material.rs#L434) | 浮动操作按钮 |
| [GlassFloatingToolbar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassFloatingToolbar.kt) | [GlassFloatingToolbar](../src/glass_actions.rs#L351) | 浮动工具栏 |
| [GlassIconButton.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassIconButton.kt) | [GlassIconButton](../src/material.rs#L431) | 图标按钮 |
| [GlassNavigationBar.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassNavigationBar.kt) | [GlassNavigationBar](../src/glass.rs#L62) | 默认五项悬浮导航 |
| [GlassNavigationRail.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassNavigationRail.kt) | [GlassNavigationRail](../src/glass_rail.rs#L42) | 侧栏、展开折叠和徽标过渡 |
| [GlassPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassPopup.kt) | [GlassPopup](../src/glass_popup.rs#L140) | 锚点弹窗、独立退场绘制，前景模糊仍有差异 |
| [GlassSearchOverlay.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassSearchOverlay.kt) | [GlassSearchOverlay](../src/glass_search.rs#L122) | 搜索覆盖层 |
| [GlassSurface.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassSurface.kt) | [GlassSurface](../src/material.rs#L60) | 玻璃表面 |
| [GlassTabRow.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassTabRow.kt) | [GlassTabRow](../src/glass_controls/tabs.rs#L28) | 滚动和分段标签 |
| [GlassTextField.kt](https://github.com/compose-miuix-ui/miuix/blob/73b8e854c59cb1d8e45de24fffa39ddd47e10835/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassTextField.kt) | [GlassTextField](../src/glass_controls/field.rs#L23) | 玻璃输入框 |
