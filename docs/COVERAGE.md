# Miuix 原生 Rust 移植进度

以 [上游 853eaa3](https://github.com/compose-miuix-ui/miuix/tree/853eaa33cd23378ad3e1857cedb794f1c841fb89) 和本目录所在的 Rust 版本为基准。每个文件只计一次，点击组件名可查 Kotlin 代码，点击对应入口可查 Rust 定义。

| 清点范围 | 上游文件 | 有对应公开组件 | 缺独立组件 |
| --- | ---: | ---: | ---: |
| 基础 UI | 35 | 35 | 0 |
| 玻璃组件和修饰器 | 26 | 26 | 0 |
| 合计 | 61 | 61 | 0 |

基础 UI 统计 miuix-ui 的 basic 目录全部 Kotlin 文件。玻璃部分统计 miuix-glass 的 commonMain 中名称以 Glass 开头且包含公开顶层函数的 Kotlin 文件。若一个文件有多个变体，仅检查是否有主要组件或承担相同作用的公开 Rust 类型。范围不包含导航、主题、偏好设置和各平台的窗口适配。入口数不能代表视觉、行为或全部 API 的完成度。

## 此表之外仍需移植或验证的工作

- 导航已接入四种来源形状、AOSP 转场、手势取消与唯一键重入。多窗格过渡、Android 系统返回桥接、页面内部状态持久化和中途变更来源宽高比仍需核对或补齐。
- 桌面示例支持独立的 Tauri 主窗和 Color 子窗，窗口版菜单和对话框可在各自的原生弹层窗口中绘制。隐藏窗口下已验证菜单关闭、对话框进出场与宿主恢复，前台焦点和遮挡尚未核对。Windows 已接入 IME 预编辑、取消和候选框定位，候选框的实际显示位置和实体输入法仍待验证。部分弹窗仍使用同一窗口内的 egui 图层。
- 另行核对了偏好模块的 19 个 Kotlin 文件。普通和两级图标菜单已接入，玻璃材质、滚动和收起动画仍有差异。Android 壁纸取色和触觉反馈未接入。920 个符号已导入，所有中间字重尚未逐一比图。
- README 的 14 张冷启动对照图都存在像素差异。Home 的玻璃底栏浅色误差 3.28、深色 3.29。深色 Color 页直接启动为 49.39，从浅色切换过去为 3.60。数字均为 8 位 RGB 通道的平均绝对误差，范围 0 到 255。详见[逐页测量和重现步骤](PORTING.md)。
- [原版 Compose Desktop 与 Rust 的直接测量](DESKTOP.md)覆盖 3 种视口。720 × 1563 下首页玻璃栏浅色和深色误差为 1.417 和 1.530，图标悬浮栏为 0.909 和 1.328，贴底栏为 0.749 和 0.919。同一份 MiSans 字体仍有字形、光照和抗锯齿差异。
- 本地 1,079 项 Rust 测试通过，包括单独运行的 22 项 GPU 测试。17 个示例路由、42 张底栏切页过程图、60 张底栏显隐过程图、32 张尾部按钮过程图、32 张导航过程图、34 张菜单过程图和 72 张对话框过程图完成渲染检查。没有逐帧验证所有动画和实体触摸设备。

## 61 个上游文件与 Rust 入口

| 上游文件 | Rust 入口或相关实现 | 已移植内容或差异 |
| --- | --- | --- |
| [Badge.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Badge.kt) | [Badge](../src/surfaces/badge.rs#L20) | 数字、圆点、颜色参数、RTL、导航徽标和自定义内容 |
| [BreadcrumbBar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/BreadcrumbBar.kt) | [BreadcrumbBar](../src/actions/breadcrumb.rs#L139) | 可滚动路径、键盘、选中与禁用、RTL |
| [Button.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Button.kt) | [Button](../src/surfaces.rs#L129) | 文字按钮及主要、次要样式 |
| [Card.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Card.kt) | [Card](../src/surfaces.rs#L230) | 容器和前景主题色 |
| [Checkbox.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Checkbox.kt) | [Checkbox](../src/controls.rs#L80) | 三态选框 |
| [ColorPalette.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ColorPalette.kt) | [ColorPalette](../src/color.rs#L29) | 行列、透明度 |
| [ColorPicker.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ColorPicker.kt) | [ColorPicker](../src/color.rs#L204) | HSV、OkHSV、OkLab、OkLch |
| [Component.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Component.kt) | [Preference](../src/surfaces.rs#L388) | 设置项的标题、摘要和首尾插槽 |
| [Divider.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Divider.kt) | [Divider](../src/surfaces.rs#L301) | 分隔线 |
| [Dropdown.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Dropdown.kt) | [DropdownMenu](../src/menus.rs#L170) | 单选、分组、色块、普通和两级图标菜单 |
| [FloatingActionButton.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/FloatingActionButton.kt) | [FloatingActionButton](../src/actions.rs#L46) | 浮动操作按钮 |
| [FloatingToolbar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/FloatingToolbar.kt) | [FloatingToolbar](../src/toolbar.rs#L245) | 浮动工具栏 |
| [Icon.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Icon.kt) | [Icon](../src/icon.rs#L45) | 符号、位图、纹理和自定义绘制 |
| [IconButton.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/IconButton.kt) | [IconButton](../src/actions.rs#L43) | 图标按钮 |
| [ListPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ListPopup.kt) | [ListPopup](../src/list_popup.rs#L59) | 锚点定位、遮罩、窗口呈现和退出时触摸释放 |
| [NavigationBar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/NavigationBar.kt) | [NavigationBar](../src/navigation.rs#L35) | 含贴底、原版悬浮和标签模式 |
| [NavigationRail.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/NavigationRail.kt) | [NavigationRail](../src/navigation.rs#L32) | 展开与折叠 |
| [NumberPicker.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/NumberPicker.kt) | [NumberPicker](../src/pickers.rs#L79) | 五行数字滚轮、循环、惯性、中断和结束提交 |
| [ProgressIndicator.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ProgressIndicator.kt) | [ProgressIndicator](../src/controls/progress.rs#L67) | 确定和不确定进度、线性及圆形 |
| [PullToRefresh.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/PullToRefresh.kt) | [PullToRefresh](../src/scaffold.rs#L428) | 下拉刷新 |
| [RadioButton.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/RadioButton.kt) | [RadioButton](../src/controls.rs#L128) | 单选 |
| [Scaffold.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Scaffold.kt) | [Scaffold](../src/scaffold.rs#L122) | 容器布局与安全区 |
| [ScrollBar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/ScrollBar.kt) | [VerticalScrollBar](../src/scaffold/scrollbar.rs#L115) | 横纵滚动条、拖动、键盘和自定义适配器 |
| [SearchBar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/SearchBar.kt) | [SearchBar](../src/input/search.rs#L38) | 展开、收起、外侧操作、建议列表、搜索与清除 |
| [SearchClearButton.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/SearchClearButton.kt) | [SearchClearButton](../src/input.rs#L33) | 可独立调用，并支持清除后恢复搜索焦点 |
| [Slider.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Slider.kt) | [Slider](../src/controls.rs#L398) | 横向及纵向，关键点和磁吸。范围选择见 ranges.rs |
| [SmallTitle.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/SmallTitle.kt) | [SmallTitle](../src/surfaces.rs#L318) | 分组标题 |
| [Snackbar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Snackbar.kt) | [Snackbar](../src/surfaces/snackbar.rs#L45) | 多个并发消息、独立操作和横向关闭 |
| [Surface.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Surface.kt) | [Surface](../src/toolbar.rs#L51) | 表面绘制 |
| [Switch.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Switch.kt) | [Switch](../src/controls.rs#L52) | 开关 |
| [TabRow.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/TabRow.kt) | [TabRow](../src/surfaces/tabs.rs#L12) | 标签行 |
| [Text.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Text.kt) | [Text](../src/text.rs#L114) | 纯文本、富文本、行数和溢出处理 |
| [TextField.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/TextField.kt) | [TextField](../src/input/field.rs#L51) | 多行、浮动标签、只读、UTF-16 编辑校验。Windows IME 预编辑见宿主 |
| [Tooltip.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/Tooltip.kt) | [TooltipBox](../src/toolbar/tooltip.rs#L23) | TooltipBox 和 RichTooltipBox、停留、操作与关闭 |
| [TopAppBar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/basic/TopAppBar.kt) | [TopAppBar](../src/appbar.rs#L19) | 顶部应用栏 |
| [Glass.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/Glass.kt) | [GlassEffect](../src/glass_effect.rs#L40) | 玻璃材质、背景采样和边缘处理 |
| [GlassActionBar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassActionBar.kt) | [GlassActionBar](../src/glass_actions.rs#L279) | 操作栏与独立背景采样 |
| [GlassBottomSheet.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassBottomSheet.kt) | [GlassBottomSheet](../src/glass_bottom_sheet.rs#L41) | 拖动关闭、返回进度和标题插槽 |
| [GlassBottomSheetSurface.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassBottomSheetSurface.kt) | [GlassBottomSheetSurface](../src/glass_bottom_sheet/surface.rs#L32) | 面板材质、圆角和背景遮罩 |
| [GlassCard.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassCard.kt) | [GlassCard](../src/material.rs#L555) | 玻璃卡片、主题底色、按压阴影和子内容裁剪 |
| [GlassDialog.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDialog.kt) | [GlassDialog](../src/glass_dialog.rs#L469) | 支持嵌套和遮罩前采样 |
| [GlassDialogButton.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDialogButton.kt) | [GlassDialogButton](../src/glass_dialog.rs#L100) | 弹窗按钮 |
| [GlassDialogSurface.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDialogSurface.kt) | [GlassDialogSurface](../src/glass_dialog.rs#L263) | 弹窗表面 |
| [GlassDropdownPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPopup.kt) | [GlassDropdownPopup](../src/glass_popup/dropdown.rs#L29) | 分组选择和位移、缩放分离的弹簧 |
| [GlassDropdownPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassDropdownPreference.kt) | [GlassDropdownPreference](../src/glass_dropdown_preference.rs#L97) | 偏好设置行、当前值、选择和禁用项 |
| [GlassFloatingActionButton.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassFloatingActionButton.kt) | [GlassFloatingActionButton](../src/material.rs#L688) | 浮动操作按钮 |
| [GlassFloatingToolbar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassFloatingToolbar.kt) | [GlassFloatingToolbar](../src/glass_actions.rs#L408) | 浮动工具栏 |
| [GlassIconButton.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassIconButton.kt) | [GlassIconButton](../src/material.rs#L685) | 图标按钮 |
| [GlassIconDropdownMenu.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassIconDropdownMenu.kt) | [GlassIconDropdownMenu](../src/glass_icon_dropdown.rs#L68) | 图标触发、分组、子菜单和返回 |
| [GlassNavigationBar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassNavigationBar.kt) | [GlassNavigationBar](../src/glass.rs#L86) | 默认五项悬浮导航 |
| [GlassNavigationRail.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassNavigationRail.kt) | [GlassNavigationRail](../src/glass_rail.rs#L47) | 侧栏、展开折叠中断、分隔线和徽标过渡 |
| [GlassPanel.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassPanel.kt) | [GlassPanel](../src/glass_panel.rs#L25) | 独立面板、材质和背景回退 |
| [GlassPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassPopup.kt) | [GlassPopup](../src/glass_popup.rs#L290) | 锚点弹窗、独立退场绘制，前景模糊仍有差异 |
| [GlassPress.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassPress.kt) | [GlassPress](../src/glass_press.rs#L44) | 缩放、手势中断与可见性保护 |
| [GlassSearchOverlay.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassSearchOverlay.kt) | [GlassSearchOverlay](../src/glass_search.rs#L195) | 搜索覆盖层 |
| [GlassSecondaryPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassSecondaryPopup.kt) | [GlassSecondaryPopup](../src/glass_secondary_popup.rs#L185) | 二级菜单定位、退出回调和返回进度 |
| [GlassSurface.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassSurface.kt) | [GlassSurface](../src/material.rs#L78) | 玻璃表面 |
| [GlassTabRow.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassTabRow.kt) | [GlassTabRow](../src/glass_controls/tabs.rs#L33) | 普通、滚动和分段标签，支持 RTL 和拖动阈值 |
| [GlassTextField.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassTextField.kt) | [GlassTextField](../src/glass_controls/field.rs#L30) | 玻璃输入框、后缀、整次编辑校验 |
| [GlassTopAppBar.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassTopAppBar.kt) | [GlassTopAppBar](../src/glass_top_app_bar.rs#L46) | 标题折叠、操作按钮和渐变模糊 |
| [GlassTransformPopup.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassTransformPopup.kt) | [GlassTransformPopup](../src/glass_popup/transform.rs#L47) | 锚点过渡、图标和内容的错时淡入淡出，仍需核验前景模糊 |
