# 迁移范围与实测记录

B34 的源码基准是 [Miuix 132b6d3](https://github.com/compose-miuix-ui/miuix/tree/132b6d3571920e4207403f388d6c2a823ba7cc8f)。组件库用 Rust 和 egui 实现交互与布局，桌面示例用 Tauri 2 创建原生窗口，wgpu 和 WGSL 负责绘制。运行时不创建 WebView，无需 JVM 或 Node.js。Rust 移植采用 [GPL-3.0-only](../LICENSE)，上游版权与改写说明见 [NOTICE](../NOTICE) 和 [Apache-2.0 原文](../licenses/Apache-2.0.txt)。

从 B32 或更早版本升级时，先看[输入、导航与材质变更](#从-b32-升级)。[组件对照表](COVERAGE.md)列出 Kotlin 组件与 Rust 入口，[基础接口与平台差异](FOUNDATIONS.md)和[补充清单](ADDITIONAL.md)说明需要宿主接入的功能。[文本输入偏好行](#文本输入偏好行)提供表单焦点与键盘操作示例。

[手机截图比较](#截图比较)保留 B22 的测量结果。[桌面对照](DESKTOP.md)、[控件关键帧](CONTROLS.md)、[手势回放](GESTURES.md)和[性能记录](PERFORMANCE.md)分别说明各自的采样条件。复测时请核对上游提交、程序摘要和输入轨迹。版本变更见[迭代记录](ITERATIONS.md)。

## 默认导航

[上游 AppContent.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/example/shared/src/commonMain/kotlin/AppContent.kt#L794-L833)和[桌面底栏](../desktop/src/demo/bottom.rs)在窄屏默认使用 [GlassNavigationBar](../src/glass.rs)。Home、Icon、Color、TextStyle 和 Settings 依次使用 HomeFill、Photos、DecorationMaintenance、Book 和 SettingsFill 图标。示例用 `.horizontal_margin(24.)` 在胶囊左右各留 24 个逻辑像素，最小高度 54，默认底距 21。长标签可折成两行。

[槽位布局](../src/glass/layout.rs)让绘制和命中测试共用物理像素边界。图标和标签各自在图文列中居中，标签累加字形前进宽度后统一取整。1.75 倍缩放时，若列宽和槽宽奇偶不同，直接在槽内居中会差 1 个物理像素。贴底栏也按物理像素分配槽宽和安全区。

- 指示器两侧各用一条弹簧。移动未越过 `touch_slop` 时只更新按压反馈，越过后预览目的项，抬起才提交。`on_select` 包含重复选中，`controlled(true)` 让宿主决定是否接受请求。指示器跟随宿主传回的索引。[交互测试](../src/glass/interaction_tests.rs)覆盖按键、同帧多次松手、丢弃布局轮次和拒绝选择。
- 多指操作由第一个触点在抬起时提交，栏内其余手指离开后才能开始下一次手势。鼠标拖出窗口或窗口失焦时取消。[状态](../src/glass/session.rs)按视口和组件标识隔离。[透明切角](../src/glass/shape_tests.rs)不接受新按下，已接管的拖动可经过切角。父容器接管拖动或目的项数量改变时，[本次选择取消](../src/glass/interaction_tests.rs)，已有的指示器动效可以继续。
- `shape` 指定四角轮廓，逻辑角随布局方向镜像，`GlassShape::absolute` 固定物理方向。指示器仍为胶囊。`edge_stroke(None)` 和 `shadow_style(None)` 可分别关闭高光和阴影。[GlassActionBar](../src/glass_actions.rs)支持自绘图标、无障碍名称、徽标和 `on_action`。一帧激活多项时，回调逐次报告，返回值只给出最后一项。

设置页可切换三种底栏。[NavigationBar](../src/navigation/bars.rs) 可显示图标和文字、仅图标或仅选中项文字。[FloatingNavigationBar](../src/navigation/bars.rs) 只显示图标，可居中、靠起点或靠终点。开启模糊时，桌面渲染器在最后一次纵向滤镜中分别混入 80% 的 `surface` 和 60% 的 `surfaceContainer`。下图为历次 Rust 采样中的贴底、原版悬浮和玻璃悬浮三种样式。上游 README 首页图只对应玻璃款。

<p>
  <img src="docked.png" alt="贴底" width="31%">
  <img src="original.png" alt="原版悬浮" width="31%">
  <img src="glass-bar.png" alt="玻璃悬浮" width="31%">
</p>

历史回放以每秒 60 帧输入，从 Home 点按 Icon，下图取第 5 帧。三种样式、两套主题共六组，42 张过程图覆盖按下、松开、两次动画采样、到达 Icon 和回到 Home。另有 60 张显隐与样式切换图。六组返回 Home 时的 PNG 散列与各自起始帧相同，重新显示和恢复样式后也与起始帧像素相同。这些检查只验证 Rust 自身的恢复行为。

<p>
  <img src="docked-early.png" alt="贴底栏切换中" width="31%">
  <img src="original-early.png" alt="原版悬浮栏切换中" width="31%">
  <img src="glass-early.png" alt="玻璃悬浮栏切换中" width="31%">
</p>

[宽屏判定](../desktop/src/demo/rail.rs)使用平台窗口的逻辑尺寸。宽度达到 840，或达到 600 且高宽比小于 1.2 时切换到侧栏。宽度达到 1200 时默认展开。底栏和收起的侧栏通过 [PagerState](../src/pager.rs) 移动页面，展开的玻璃侧栏直接切换。页面与指示器的弹簧彼此独立，途中可改选。[GlassNavigationRail](../src/glass_rail.rs) 可用 `scroll_offset` 保存纵向滚动位置，折叠时横拖选项，展开时竖拖滚动。

分页器支持触屏短划、水平滚动和 Shift 加滚轮。内嵌横向区域通过 `register_horizontal_child` 登记边界。桌面后端缺少稳定的触控板结束事件，仍用静止超时触发吸附。

![宽屏玻璃导航](wide.png)

### 悬浮底栏尾部按钮

打开 Home → Glass Component。在底栏选择 Add，右侧搜索按钮收起，胶囊向右延伸。选择 Image，搜索按钮重新出现。等按钮展开后点击即可编辑查询。这里使用 [GlassNavigationLayout](../src/glass_actions/navigation_layout.rs) 的 `show_retained_at`。传入稳定的操作标识后，旧按钮会保持原有尺寸完成退场。退场期间不接收点击和键盘焦点。

<p>
  <img src="action-home.png" alt="Home 右侧可见搜索按钮" width="31%">
  <img src="action-add.png" alt="进入 Add 时按钮缩小" width="31%">
  <img src="action-image.png" alt="回到 Image 后按钮重新展开" width="31%">
</p>

`--action-snapshots` 为每种主题记录 16 帧，末帧验证搜索编辑框。CSV 记录的网格宽度含抗锯齿边缘，不能直接当作逻辑宽度。

宽屏下，Glass Component 和 Icon 页的搜索层都位于[玻璃侧栏](../desktop/src/demo/rail.rs)下方。搜索期间仍可展开或收起侧栏，搜索区域随侧栏和窗口宽度调整。独立菜单和对话框位于侧栏上方。

## 模块范围

| 上游 | Rust 代码和可操作内容 | 仍有差异 |
| --- | --- | --- |
| miuix-ui | [控件](../src/controls.rs)、[输入和独立搜索清除按钮](../src/input.rs)、[基础组件](../src/surfaces.rs)、[并发消息](../src/surfaces/snackbar.rs)、[文本](../src/text.rs)、[图标](../src/icon.rs)、[列表弹窗](../src/list_popup.rs)、[横纵滚动条](../src/scaffold/scrollbar.rs)、[布局和下拉刷新](../src/scaffold.rs)、[滚轮](../src/pickers.rs)、[底部弹层](../src/sheets.rs)、[14 个文字样式](../src/typography.rs)、[色彩转换](../src/color_space.rs)、[颜色选择器和调色板](../src/color.rs)、[下沉和倾斜反馈](../src/press_feedback.rs) | 字体塑形、触控惯性和部分提示框仍需对照。倾斜变换只处理网格顶点，不变换自定义绘制回调 |
| miuix-icons-symbol | [920 个符号](../src/symbols/outlines.rs)、[光栅化及字重插值](../src/symbols.rs)，支持 150–700 字重。[示例](../desktop/src/demo.rs)在桌面模式启用矢量覆盖，`--readme` 保留面积覆盖 | 字重主节点有遍历测试，中间字重未逐个做像素对照 |
| miuix-core / miuix-squircle | [几何](../src/geometry.rs)、[圆角作用域](../src/theme/squircle.rs)、[主题](../src/theme.rs)、[53 个颜色角色及动态配色](../src/theme/scheme.rs)、[动画](../src/motion.rs)、[缓动和弹簧](../src/easing.rs) | 圆角偏好只作用于读取该偏好的组件。独立绘制的纹理和 GPU 回调由宿主管理 |
| miuix-blur / miuix-material | [wgpu 渲染](../desktop/src/gpu.rs)、[背景捕获](../desktop/src/blur.rs)、[WGSL](../desktop/src/blur.wgsl)、[示例参数](../desktop/src/effects.rs)、[软件背景裁剪](../src/backdrop/clip.rs) | GPU 示例有六种预设，软件材质提供 [35 组预设](../src/glass_style/presets.rs)。两条路径的折射、抗锯齿及前景隔离仍有差异，未接入设备倾斜传感器 |
| miuix-glass | [底栏](../src/glass.rs)、[尾部按钮布局](../src/glass_actions/navigation_layout.rs)、[可折叠侧栏](../src/glass_rail.rs)、[表面、卡片和图标按钮](../src/material.rs)、[标签和输入框](../src/glass_controls.rs)、[操作栏与工具栏](../src/glass_actions.rs)、[对话框](../src/glass_dialog.rs)、[搜索栏](../src/glass_search.rs)、[顶栏](../src/glass_top_app_bar.rs)、[底部面板](../src/glass_bottom_sheet.rs)、[形变弹窗](../src/glass_popup/transform.rs)、[二级菜单](../src/glass_secondary_popup.rs)、[按压效果](../src/glass_press.rs)、[交互示例](../desktop/src/glass_page.rs) | 底部面板与普通面板共用手势和动画状态。形变弹窗已分离位置、尺寸、图标与菜单内容的透明度和模糊。锚点回弹和多级菜单转场仍需逐帧对照 |
| miuix-preference | [偏好行和范围滑块](../src/preferences.rs)、[文本输入偏好行](../src/input/preference.rs)、[玻璃下拉偏好行](../src/glass_dropdown_preference.rs)、[下拉菜单和选择器](../src/menus.rs) | 分组选择、图标和两级菜单支持覆盖层与窗口模式，详见[变体清单](PREFERENCES.md) |
| miuix-nav | [类型化返回栈](../src/nav.rs)、[路由快照](../src/nav/snapshot.rs)、[分层转场](../src/nav/display.rs)、[跨窗返回](../src/nav/display/window.rs)、[路由示例](../desktop/src/routes.rs) | 原生预测返回需要宿主接入。快照只保存路由，页面内部状态与多窗格过渡需由应用处理 |
| miuix-window | [Tauri 双窗和事件分发](../desktop/src/host.rs)、[标题栏和缩放边缘](../src/window.rs)、[输入](../desktop/src/events.rs)、[原生弹层](../desktop/src/host/dialog.rs)、[Windows 输入法](../desktop/src/host/ime.rs) | 预编辑、取消和提交去重经[窗口线程的 IMM 封装](../desktop/ime-win32/src/lib.rs)处理。实际候选框位置、跨显示器缩放和原生材质仍需实机核对 |

### 构建和依赖

| 用途 | 依赖与验证 |
| --- | --- |
| 嵌入 egui 应用 | [工作区](../Cargo.toml)默认构建 `miuix`。组件库采用 Rust 2024，直接使用[重新导出的 `miuix::egui`](../src/lib.rs) 即可。另行依赖 egui 时请与本库的 0.32.3 保持一致，避免不同版本的 `Ui` 和 `Response` 混用。宿主需在首帧前设置含目标语言字形的字体 |
| 启动桌面示例 | 安装 Rust stable 和 [Tauri 桌面构建依赖](https://v2.tauri.app/start/prerequisites/)，用 `cargo run --release --locked -p miuix-desktop`。原生窗口通过 [`wry_plugin`](../desktop/src/host.rs) 接入渲染器。[桌面清单](../desktop/Cargo.toml)启用 `unstable` 接口并固定 `tauri` 与 `tauri-runtime` 为 2.13.1，`tauri-runtime-wry` 为 2.14.0。升级时一起核对这三项和锁文件 |
| 检查移植 | [Windows CI](../.github/workflows/check.yml)单独构建库，用仅显式链接 `miuix` 的 rustdoc 检查库首页与 README 示例，再运行工作区测试和 Clippy。离屏 GPU 检查和 Compose 对照的命令见[复现](#复现) |

### 从 B32 升级

- 处理密码时可用 [SecureTextField](../src/input/secure.rs)、[GlassSecureTextField](../src/glass_controls/secure.rs) 和 [SecureTextFieldPreference](../src/input/preference/secure.rs)。三者都接受单行输入。桌面默认立即遮蔽，应用可以用 `TextObfuscationMode::set_system_reveal_last_typed` 提供系统偏好，也可以在字段上指定 `Hidden`、`RevealLastTyped` 或 `Visible`。短显持续 1.5 秒，粘贴不触发短显。调用方仍负责保管和清除绑定的字符串，显示遮罩不提供加密存储。
- 宿主收到自动填充事件后，用 [set_autofilled](../src/input/autofill.rs) 标记对应编辑器。高亮随值变化清除。默认示例没有连接系统密码管理器。
- 要在重建时恢复同一路由的多个实例，可以给 [NavDisplay](../src/nav/display/state.rs) 传入 `NavPageStates`。保存时仅保留栈中的条目，退出动画不会让已弹出的页面回到快照中。宿主负责选择可保存字段、编码和持久化。原有只保存路由的用法仍然可用。
- 颜色选择器可以分别隐藏预览和透明度滑块。需要在透明度为零时保留通道值，可绑定 `straight_rgb`。只有预乘颜色且没有原始通道或历史记录时，无法恢复全透明像素原来的 RGB。
- 半透明材质按原始视口尺寸计算屏幕坐标。缩小的模糊图层向上取整分配，限制采样到有效像素。原始分辨率的透明遮罩保留边缘覆盖率。已有自定义合成器请一并检查末行和末列。

### 从 B27 升级

B28 对照的上游 [f68fd9f](https://github.com/compose-miuix-ui/miuix/commit/f68fd9fbecbdcad401f540a546d32298a73b6cc1) 仅改动中英文圆角指南。录制环境固定在代码相同的 [3834c4f](https://github.com/compose-miuix-ui/miuix/tree/3834c4f779a2009968786870632f47cd2d7748b3)，两版的平台差异见[圆角说明](SQUIRCLE.md)。

- 普通底栏连续切换时的缓动精度提高。玻璃侧栏现在能在独立图层里接收滚轮。自定义窗口若已按轮廓绘制，可用 `WindowComponentFrame::scope_with_corner_click_filter` 排除松手点位于裁去圆角内的普通点击，悬停和拖动起点仍需单独处理。
- 默认弹层退场仍回放已录制的画面。需要动态内容时可改用 [`PopupLayout::show_with_exit`](OVERLAYS.md)。底部面板的 `background_ui` 和 `header_background_ui` 支持在背景层放置交互控件。
- [数字选择器](NUMBER_PICKER.md)的区间在拖动中变化时，可选择保留当前拖动。跨多列提交日期时请依次应用回调。释放滚动容器前若需在上下文仍有效时清空越界位移，可调用 [`OverscrollObserver::detach_all`](../src/scaffold/overscroll/observer.rs)。仅接收物理像素的回调可用 `from_pixels`。
- 重复绘制同一段 WGSL 可用 [`RuntimeShader::cached`](SHADERS.md) 复用程序，同时保留每次调用独立的参数和纹理。可参照[作用域示例](../desktop/examples/scoped_shader.rs)。既有着色器无需改动。

### 从 B26 升级

- 桌面窗口需要应用内缩放时，在配置或绘制回调里使用 [`NativeWindow::request_zoom`](../desktop/src/host/native.rs)。宿主在下一批输入到来前统一转换坐标，按住指针或触摸时等到释放。使用该接口后避免再调用 `ctx.set_zoom_factor`。不需要额外缩放的应用可保留原配置。
- 贴底导航改选时，选中项立即更新，标签补间与上游一样从下一次动画帧计时。自定义时钟的测试应提供这个起始帧。左右镜像布局也使用角标实测宽度限制位置。详见[逐帧对照](../tools/compose-reference/BADGES.md)。
- [背景采样](COVERAGE.md)增加旋转和分块路径。需要把当前背景作为 WGSL 输入时，可按[折射透镜](../desktop/examples/backdrop_shader.rs)使用 `BackdropInput::capture` 和 `RuntimeShader::with_backdrop`。源内容由软件采样，后续着色器在 GPU 上执行。输入与画刷只能在本次绘制中使用。
- 最新上游按三种轮廓复用连续圆角计算。这里缓存默认平滑度的归一化角点，保留非默认参数的独立求值。上游的 Android 离屏边界对齐只适用于相应渲染后端，桌面路径仍按实际像素裁剪。

### 从 B25 升级

- [内容角标](../tools/compose-reference/BADGES.md)会把字体放大倍率限制在 1.2，按 1.3 倍字号设置行高。复查之前手工补过宽度或位置的角标，特别是窄槽位、末项及从右往左的布局。
- 级联菜单处理返回预览时，下方的半屏面板保持原位。应用如果也在分发返回事件，应避免让同一次提交逐层关闭面板。
- 数字选择器按物理像素定位。滚动区域在拖动中途改缩放、标题高度或滚动位置后，会以当前布局重新计算后续位移。可用[手势回放](GESTURES.md#b26-底栏回放)复查自定义页面。

### 从 B24 升级

- 在原生宿主中使用 [WGSL 画刷](SHADERS.md)，通过具名输入提供图片和子画刷。宿主支持的 WGSL 与上游 SkSL 使用不同的着色语言，需要改写源码。桌面组件仍可以单独关闭 `demo` 功能使用。
- 需要注入可变图标时，可参考[自绘图标](../examples/variable_symbol.rs)。角度、字重与实际轮廓由调用者提供的绘制器解析。
- 弹层打开和重开时，可按[首帧复测步骤](../tools/compose-reference/OVERLAY_OPENING.md)核对锚点与遮罩。嵌套输入框会向宿主报告候选框位置，跨屏和真实输入法仍需实机复核。
- 滚动区域允许独立关闭弹性越界，保留下拉刷新。升级后建议检查原有的手势拦截和自定义刷新头。

### 从 B23 升级

- 已有 Tauri 2 应用可以把 `miuix-desktop` 作为库依赖，关闭默认 `demo` 功能。在原有的 `setup` 中用 `miuix_tauri::NativeWindow::attach` 挂载原生窗口。窗口内容使用同一份 `miuix_tauri::miuix`，无需移植示例路由。接口、保留标签、生命周期和限制见[接入指南](TAURI.md)。
- 后台线程可持有 `NativeWake` 请求重绘。隐藏或最小化后若由宿主重新显示窗口，调用 `visibility_changed`。弹层与主表面共用窗口内的 egui 上下文。隐藏预热不会要求弹层获取焦点。
- 需要上游 Windows 行滚轮效果时使用 `line_wheel`。触摸板的点位移保留原来的单位。自绘滚动容器可用 `OverscrollObserver` 观察偏移变化，详见[滚动接口](../src/scaffold/overscroll.rs)。
- 搜索展开或转场时，暂时冻结输入与显示禁用色分开处理。用鼠标回拖开关时，轻微位移更早跟手，触摸仍有独立阈值。跨显示器缩放会中断当前指针序列。
- [上游声明索引](API_INDEX.md)列出纳入核对的源码文件与表格入口。能在表里找到一个文件，只说明已定位它的实现范围。视觉和交互的实测范围另见[同帧对照](DESKTOP.md)、[边界测试](CONTROLS.md#b24-关键帧与边界)和[单指回放](GESTURES.md#b24-单指回放结果)。

### 从 B22 升级

| 入口 | 默认行为变化与迁移方法 |
| --- | --- |
| [GlassNavigationBar](../src/glass.rs) | 扣除安全边距后默认铺满可用宽度。原来依赖默认外边距的代码可加 `.horizontal_margin(24.)`。若外层已有留白，请按目标总间距调整。`default_window_insets_padding(false)` 不会取消显式外边距 |
| [GlassActionBar](../src/glass_actions.rs) | 操作胶囊默认居中，不另留水平外边距。最大宽度为每项 82 点加两侧各 8 点，合计不超过 344 点。可用 `horizontal_margin` 增加外边距 |
| [BottomSheet::surface](../src/sheets.rs) | 上拉时表面连续延伸到窗口底部或键盘上缘，`is_overscroll` 始终为假。依赖分段回调时改用 `surface_with_overscroll`，此时补绘条的圆角为零，`is_overscroll` 为真。返回的面板矩形仍只包含标题和正文 |
| [普通列表](../src/list_popup.rs)与[级联菜单](../src/menus/cascade/popup.rs) | 内置定位跟随完整锚点。父控件滚动至部分可见时，主菜单继续随它移动。自定义 `position_provider` 仍接收经过图层变换的裁剪命中框。玻璃形变菜单按可见部分定位 |
| [普通输入框](../src/input/field.rs)与[玻璃输入框](../src/glass_controls/field.rs) | 在密码模式下，从外部换成不同的值、完成编辑并释放焦点或窗口失焦，都会结束当前撤销记录。用户主动删除后仍可撤销，切换明文显示也保留记录。切换账号时请为不同编辑会话分配独立的控件 ID |

### B23 的公共接口

| 用途 | 调用方式与边界 |
| --- | --- |
| [按压反馈](../src/press_feedback.rs) | `Card`、`GlassCard` 和 `Surface` 保留 `press_feedback` 预设。用 `press_feedback_with` 传入 `PressFeedback::sink(0.90).spring(0.85, 500.)` 可自定下沉比例、阻尼比和刚度。`PressFeedback::tilt(5.)` 按角度指定倾斜幅度。视觉变换不改变命中范围 |
| [四角几何](../src/geometry.rs) | `miuix::geometry::squircle_corners` 从物理左上角开始，按顺时针顺序接收四个半径，返回各角半径、两轴延伸距离和平滑参数。尺寸非正或非有限时返回 `None`。`sanitize_extension` 将延展比例限制在 1 到 2 之间 |
| [双轴滚动](../src/scaffold/overscroll.rs) | 自绘画布逐帧调用 `OverscrollEffect::apply`，保留逻辑偏移量，绘制时再加上返回的 `translation`。未使用的滚轮位移会传给父层。相同区域不要再套用 `egui::ScrollArea`。单轴列表继续用 `OverscrollArea` |
| [自绘弹层](../src/list_popup/custom.rs) | `PopupLayout::show` 接收可变可见状态和内容闭包。内容与遮罩可分别指定淡入淡出时长，触摸拦截、背景调暗和返回处理可独立开关。外部点击不会自动关闭。退场时继续用同一标识调用，弹层回放保留的绘制内容 |

### 从 B21 升级到 B22

B22 新增 [`Symbol::Font`](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-icons-symbol/src/commonMain/kotlin/top/yukonga/miuix/kmp/icon/symbol/Font.kt#L10-L13)。穷举 `match` 时补上该分支。`Symbol::ALL` 在 `FoldingScreenMyDevice` 和 `FontSizeWeight` 之间插入这一项。原有 919 个符号的名称和轮廓不变，持久化时可用 `Symbol::name()`，避免依赖目录下标。

### B21 的调用兼容性

[图标迁移表](SYMBOLS.md)列出从 B20 到 B21 的 199 个新名字和已移除的 `Recent`，其中 12 个旧名字仍然有效但指向别的图形。

| 现有调用 | 迁移时要检查的行为 |
| --- | --- |
| [导航转场](../src/nav/transition.rs) | `NavTransition` 新增 `Custom(&'static NavGraphicsTransition)`。穷举 `match` 时补上这个分支。回调使用函数指针，策略按描述符地址比较。相同策略请复用同一个 `static`，可用 `NavDisplay::entry_transition` 为不同路由选择策略 |
| [导航栏](../src/navigation.rs)、[普通标签](../src/surfaces/tabs.rs)和[玻璃标签](../src/glass_controls/tabs.rs) | 仍可传入可变选中索引。启用 `controlled(true)` 后，应用自行更新索引。`on_select` 报告用户激活，包括再次点击。程序改写索引不触发回调。`TabRowState` 单独保存普通标签的滚动位置 |
| [列表弹窗](../src/list_popup.rs)和[独立下拉菜单](../src/menus/dropdown_popup.rs) | `open(&mut bool)` 保留锚点切换。`visible(bool)` 由调用方触发并决定是否接受关闭请求。`ListPopup` 保留 `margins(Vec2)`，新增 `margin_sides` 与 `position_provider`。自定义位置仍受宿主范围约束 |
| [玻璃按钮](../src/material.rs) | 图标按钮与浮动操作按钮的内容类型有默认值。原构造方式仍可用。`custom` 接收可访问名称和闭包，闭包类型由编译器推断。`clip_content(true)` 将前景网格也裁到材质轮廓内，GPU 回调仍使用矩形裁剪 |
| [圆角设置](../src/theme/squircle.rs) | 对照 [LocalSquircleEnabled.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-squircle/src/commonMain/kotlin/top/yukonga/miuix/kmp/squircle/LocalSquircleEnabled.kt#L22)，`Squircle::new(false).scope` 可在子树内改用圆弧角。最近一层生效，控件显式设置优先。独立列表弹窗用 `ListPopup::new_in` 继承所属 UI 的偏好 |
| [普通输入框](../src/input/field.rs)与[玻璃输入框](../src/glass_controls/field.rs) | 切换明文显示用 `password_with_visibility(visible)`，明文状态仍限单行，禁止复制和剪切。`password(false)` 会退出密码模式。切换可见性保留撤销记录，密码历史不随外部 `TextEditState` 迁移，见[编辑测试](../src/input/field/tests/clipboard_history.rs) |

### 背景采样和玻璃面板

对照 [DrawBackdropModifier.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-blur/src/commonMain/kotlin/top/yukonga/miuix/kmp/blur/DrawBackdropModifier.kt#L1189-L1265)，滤镜输入范围与最终可见区域分开计算。底栏转场时以完整轮廓确定采样网格。[共享背景](../desktop/src/blur/bands.rs)合并相邻采样区并保留滤镜边界。[桌面渲染器](../desktop/src/blur.rs)按绘制次序处理独立背景、导航裁剪和弹层重新采样。降采样时跳过细微防色带噪声，预算允许时在放大后添加较强颗粒。[软件玻璃](../src/glass_effect.rs)在模糊分辨率计算调色与折射，再双线性还原。

对照 [GlassBottomSheet.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassBottomSheet.kt#L187-L211)，[半屏和全屏示例](../desktop/src/routes/sheets.rs)均用 `GlassIconButton`。静态标题栏只保留图标，滚动标题栏随内容滚动显示按钮材质。[渐进模糊](../src/glass_bottom_sheet/header.rs)先采集面板与正文，再叠加从 36% 渐隐到透明的 `surfaceContainer`。缺少渐进纹理时用面板底色渐变。

### 输入和基础控件

- [TextField](../src/input/field.rs) 和 [GlassTextField](../src/glass_controls/field.rs) 的 `output_formatter` 只改显示。[TextFieldOutput](../src/input/field/output.rs) 按原文 Unicode 标量定位，选区、复制和删除仍对应原文。密码模式跳过格式化器。
- [SearchBar::input_field](../src/input/search.rs) 可替换整个输入区域。自定义闭包返回编辑器响应和提交信号，搜索栏仍处理展开与返回。[玻璃搜索](../src/glass_search.rs)清空后重新聚焦，窄屏下清除按钮即使变窄仍保留完整的命中高度。Enter 收起键盘，Cancel、Esc 或返回操作关闭搜索。
- [TabRow](../src/surfaces/tabs.rs) 按需排版标签。Home、End 移到屏外目标时当帧提供无障碍名称。[TabRowState](../src/surfaces/tabs/viewport.rs) 允许直接或平滑滚到指定项，滚动本身不修改选中项。更改缩放时[玻璃分段标签](../src/glass_controls/tests/tab_rows.rs)取消当前按压。
- [SnackbarHostState](../src/surfaces/snackbar.rs) 中被完全遮住的待显示项首次进入视口才开始计时。自定义内容需指定 `custom_body` 高度，用 `show_with` 或 `show_in_ui_with` 绘制。退场立即停用操作，收缩到零后释放位置。
- [NumberPicker](../src/pickers.rs) 默认允许鼠标点选可见行。`click_to_select(false)` 保留拖动、滚轮和键盘选择。受控模式下，父级决定是否接受选值，焦点和数值变化事件报告已确认的值。惯性中的预览行可能暂时与它不同。[滚动条](../src/scaffold/scrollbar.rs)可接收顶栏状态，在标题折叠时更新滑块与可见范围。

### 卡片的按压反馈

[`ThemeController::default()`](../src/theme/scheme.rs) 跟随系统明暗，宿主未提供系统主题时使用浅色。两种主题下，`Card`、`GlassCard` 和 `Surface` 默认都不缩放或倾斜。用 `.press_feedback(PressFeedbackType::Sink)` 启用下沉，换成 `Tilt` 则向按下的位置倾斜。两者只改变绘制效果，布局和点击范围保持不变。

下面的函数可在每帧的绘制回调中调用。它返回本次点击信号，菜单是否打开由应用保存。若项目只依赖 [`miuix_tauri`](TAURI.md#在已有项目中使用)，在代码前加一行 `use miuix_tauri::miuix;`。

```rust
use miuix::{Card, PressAnimationSpec, PressFeedback, ThemeController, egui};

pub fn file_options(ctx: &egui::Context, menu_open: bool) -> bool {
    ThemeController::default().apply(ctx);
    let timing = PressAnimationSpec::tween(140, 20, |t| t * (2.0 - t));
    let effect = PressFeedback::sink(0.94).animation_spec(timing);
    egui::CentralPanel::default()
        .show(ctx, |ui| {
            Card::new()
                .padding(16)
                .clickable(true)
                .show_indication(true)
                .press_feedback_with(effect)
                .hold_down(menu_open)
                .show(ui, |ui| ui.label("文件选项"))
                .response
                .clicked()
        })
        .inner
}
```

- **幅度和弹簧**　[`Sink`](../src/press_feedback.rs) 默认缩至原尺寸的 94%，阻尼比为 0.8，刚度为 600。`Tilt` 默认每轴 8°，阻尼比为 0.6，刚度为 400。长边超过 160 逻辑点时效果减弱，例如长边 320 点时默认下沉缩至 96%。`sink` 接受 0 到 1 的目标比例。可用 `PressFeedback::tilt(5.0).spring(0.85, 500.0)` 调整倾角和弹簧，阻尼比与刚度都须为有限正数。
- **自定义缓动**　`tween(时长, 延迟, 缓动函数)` 的时间单位是毫秒。示例按下和复位时都先等 20 毫秒，再用 140 毫秒完成补间。时长为零时，延迟结束就到达目标。缓动函数可用 `fn(f32) -> f32` 或不捕获变量的闭包，输入从 0 到 1，输出两端应分别为 0 和 1，中间可以过冲。`animation_spec` 也接受 `miuix::SpringSpec<f32>` 和 `miuix::glass::GlassTween`。
- **键盘与保持**　卡片获得焦点后，按住 Enter 或空格即可看到反馈，松键、失焦或按 Esc 会结束键盘按压。`hold_down(true)` 能在菜单打开期间保持外观，不产生点击。倾斜需要先按下指针或按键来确定方向。`show_indication(true)` 单独控制悬停、焦点和按压时的着色。
- **中途反向**　松开后马上再按，补间从当前值重新计时，弹簧还会保留速度。换掉反馈类型、幅度或动画规格会重置动画状态，建议等反馈复位后再切换配置。
- **重绘开销**　动画会自行请求重绘。如果后台任务改变了 `menu_open`，请调用 `ctx.request_repaint()` 通知界面。同一帧重复布局时，同一控件的缓动函数最多采样一次。下沉直接缩放图形，倾斜需要把内容转成三角网格并逐顶点投影，内容复杂时可优先选下沉。在绘制卡片前设置 `ui.style_mut().animation_time = 0.0;` 可让反馈立即到位。设为正值时仍按所选动画规格计时。

## 偏好选择和级联菜单

### 文本输入偏好行

打开 Home → Preferences 或用 `--route=Preferences` 启动。按[上游分组顺序](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/example/shared/src/commonMain/kotlin/ComponentPage.kt#L115-L128)，在 Arrow 和 Dropdown 之间找到 TextFieldPreference 卡片。[网络设置示例](../desktop/src/examples.rs)与 [TextFieldSection.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/example/shared/src/commonMain/kotlin/component/TextFieldSection.kt#L74-L123) 用同一组标题和占位符。前四行的初值均为空。

| 行 | 占位符或初值 | 操作 |
| --- | --- | --- |
| IP address | `192.168.1.128` | Enter 移到 Router |
| Router | `192.168.1.1` | Enter 移到 Prefix length |
| Prefix length | `24` | 请求数字键盘，Enter 移到 DNS |
| DNS 1 (unless overridden by Private DNS) | `8.8.8.8` | 标题可换行，Enter 结束编辑 |
| Disabled | 初值 `Text` | 点击后不获取焦点，不能编辑 |

[上游 TextFieldPreference.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-preference/src/commonMain/kotlin/top/yukonga/miuix/kmp/preference/TextFieldPreference.kt#L58-L174) 把标题宽度限制为整行宽度的一半。[Rust 控件](../src/input/preference.rs)将剩余宽度留给单行编辑器。文字和占位符按布局方向靠末端，数字也遵循这个规则。点击标题或内边距会聚焦同一个编辑器。`ui.add(TextFieldPreference::new(title, &mut value))` 返回 `Response`，其 `id` 对应编辑器，`rect` 覆盖整行。动态列表应使用稳定的 `id`，可用 `state` 传入 `TextEditState`。

- [编辑器](../src/input/preference/editor.rs)支持 `read_only(true)` 下选中和复制，`enabled(false)` 会释放焦点。`input_transformation` 处理插入内容，包含粘贴和输入法提交。`PreferenceKeyboardType::Number` 只向宿主提示键盘类型，示例不校验网络地址或数字。
- `PreferenceImeAction::Next` 默认移到同一视口、同一图层内随后绘制的可编辑偏好行。`next_focus` 可指定其他目标。`Default` 和 `Done` 结束编辑。`on_keyboard_action` 先执行，若回调已经移动焦点，控件保留该选择。宿主在绘完表单后可调用 `PreferenceKeyboardOptions::focused(ctx)`。在顶层 `Context::run` 返回后立即使用 `PreferenceKeyboardOptions::after_run(ctx, viewport)` 读取最后一轮布局的设置，光标位置取自同一帧的 `platform_output.ime`。
- [编辑测试](../src/input/preference/tests_edit.rs)覆盖预编辑、转换和焦点交接，[布局测试](../src/input/preference/tests_visual.rs)覆盖双向布局、长标题、占位符与配色。[示例测试](../desktop/src/examples/preference_menu_tests.rs)检查分组位置和各行独立编辑。编辑期间 Home 和 End 仍交给文本框。

### 菜单和分组选择

在 Home → Preferences 退出编辑后按 End，点 Window Cascading Menu 的三点，再点 Sort by 打开子菜单。选择 Newest 更新排序并关闭菜单。点子菜单标题、外部空白或按 Esc 先回到一级。方向键跳过禁用项，Enter 确认，Home 回到首组设置。各变体见[偏好组件清单](PREFERENCES.md)。

<p>
  <img src="menu-primary.png" alt="窗口版级联菜单的第一层" width="31%">
  <img src="menu-morph.png" alt="从排序项展开菜单的中间帧" width="31%">
  <img src="menu-secondary.png" alt="二级排序菜单" width="31%">
</p>

[级联菜单](../src/menus/cascade.rs)从点击行展开，保留锚点和组内索引。可用 [DropdownIcon](../src/menus/row_icons.rs) 指定父项或子项图标。[普通菜单](../src/menus/touch_tests.rs)在接受关闭后释放输入。对照[上游修订 73b8e85](https://github.com/compose-miuix-ui/miuix/commit/73b8e854c59cb1d8e45de24fffa39ddd47e10835)，[玻璃菜单](../src/glass_popup/lifecycle_tests.rs)退场只绘制保留的内容，不再注册行、滚动条和焦点目标。受控菜单若拒绝关闭，仍保有输入。

子菜单盖住 [GlassTransformPopup](../src/glass_popup/transform.rs) 时，父菜单默认复用上次绘制。需要更新动态行时传入 `content_version`，版本变化会按原尺寸和滚动位置在禁用输入的 UI 中重新记录一次。绘制闭包可能再次执行，业务动作应由有效的控件响应触发。

[SpinnerPreference](../src/menus.rs) 使用 `dialog` 并传入 `render_in_root_scaffold(false)` 后，覆盖层只遮住所属 Scaffold。`window(true)` 仍按窗口呈现。玻璃子菜单刚打开时收到返回，先交给子菜单处理，详见[弹窗生命周期测试](../src/glass_popup/lifecycle_tests.rs)。

`--menu-snapshots` 按 735 × 1470 像素、1.75 倍缩放触发图标、子菜单和叶子项。34 张 Rust GPU 图覆盖明暗主题、普通与级联菜单及两种宿主，并检查窗口请求和选择结果。

## 对话框

Home → Dialog 可试用[普通、宽版、居中和玻璃对话框](../desktop/src/examples/dialog.rs)。Home → Preferences → WindowDropdownDialog 可测试分组选择。列表滚动时底部操作按钮保持可见，标题换行后空间不足则滚动整个面板。

<p>
  <img src="dialog-grouped.png" alt="横屏分组选择" width="48%">
  <img src="dialog-long.png" alt="深色长列表滚到最后一个选项" width="48%">
</p>

[经典对话框](../src/dialog.rs)在窗口至少 840 × 480 个逻辑像素时默认居中，最大宽度 420，高度上限为窗口的三分之二。窄屏默认居下，外边距 12。[动画](../src/dialog/motion.rs)支持预测返回、取消、反向打开和减少动态效果。`show_open` 每帧接收可见性，退场期间复用已捕获的面板，收到 `finished` 后可以停止调用。[GlassDialog::capture_backdrop](../src/glass_dialog.rs) 在退场期间也向渲染器传递当帧遮罩颜色。没有背景纹理时玻璃表面使用不透明底色。

### 局部遮罩和底部面板

对照 [OverlayDialog.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/overlay/OverlayDialog.kt#L55-L96) 和 [BottomSheetContentLayout.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/layout/BottomSheetContentLayout.kt#L118-L161)，对话框和底部面板的普通、玻璃两种样式都可用 `render_in_root_scaffold(false)` 配合 `show_in_ui`。默认覆盖根视口。仅传 `Context` 或找不到所属 Scaffold 时仍按视口处理。支持独立窗口的组件在窗口模式下也使用视口。

- [对话框宿主](../src/dialog/host.rs)将遮罩与点击范围限制在最近的 Scaffold，包括该面板自己的工具栏。相邻面板仍可点击，外部标题栏和键盘占位不会重复扣除。局部面板完全被裁掉时不会提升到根视口。打开和退场期间保持所属 UI 标识稳定，见[局部焦点和遮罩测试](../src/dialog/host/tests.rs)。
- [BottomSheet](../src/sheets.rs) 的 `window_bounds` 按屏幕坐标进一步限制客户区。[GlassBottomSheet](../src/glass_bottom_sheet.rs) 复用该宿主，背景纹理仍按屏幕坐标采样。`scroll_bar_visibility` 只控制滚动条显示。窗口模式下，`BottomSheet::window_frame` 的圆角约束遮罩、同层网格、面板拖动与滚轮输入。自绘 GPU 回调和子控件命中仍需自行处理曲线边界。测试覆盖[局部面板移动、覆盖区与焦点](../src/sheets/pane_tests.rs)，以及[拖动被打断后重新接管](../src/sheets/interaction_tests.rs)。
- Home → BottomSheet 可比较普通、全屏玻璃、半屏玻璃和独立窗口。手柄与正文滚动交接后按末段速度和位移决定关闭或回弹。[松手测试](../src/sheets/velocity_tests.rs)分别检查加速、反向、停顿和释放采样。弹簧以松手帧为零，按累计整毫秒采样，普通与玻璃面板沿用各自的[运动参数](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/layout/SheetMotion.kt#L62-L80)。

`--dialog-snapshots` 在 735 × 1470、840 × 480 和 1024 × 720 三种尺寸下使用明暗两套主题。Preferences 分组和独立页面的 24 项长列表各记录进入、中间、展开、选中、退出和恢复六帧，共 72 张离屏 GPU 图。检查包含末项位置、Done 按钮和窗口请求。

## 导航和触摸

在 Settings → Theme Settings → Navigation 切换 Miuix、[AOSP](../src/nav/cross_activity.rs) 和 Expansion。普通页面使用全局选项。进入 Home → Navigation test，点击 Component expansion 下的整行、圆角卡片、圆形或五角星，均从点击的控件展开。按 Esc 或点击左上角返回。开启 Enable Swipe Back 后，可向右拖动，松手提交或取消。Block Input During Transition 开启后，非整数深度的页面会拦截点击。

<p>
  <img src="navigation.png" alt="导航示例与四个展开入口" width="31%">
  <img src="star-handoff.png" alt="从星形来源展开" width="31%">
  <img src="star-enter.png" alt="展开过程中逐渐显示目标页面" width="31%">
</p>

`--transition-snapshots transitions` 按 735 × 1470 像素、1.75 倍缩放输出 32 张 Rust 过程图。上图来自同一次点击。星形返回后，两套主题的 PNG 分别与各自点击前一致。

- [来源录制](../src/nav/source.rs)为[形变转场](../src/nav/renderer.rs)保留图形，返回终点取当前可见位置。返回开始时来源已在屏外则从中心收缩，途中离开则保留最近位置并淡出。[GPU 合成](../desktop/src/gpu.rs)分别裁剪上层与来源，支持凹轮廓。动态宽高比、多个来源竞争和变换中点击仍需核对。
- [NavDisplay](../src/nav/display.rs) 在退场途中重新推入唯一键时复用页面状态，重复键仍有独立实例。`set_on_back` 接管离散返回、预测返回提交和滑动提交。回调可保留栈或弹出多项，根页与取消手势不触发回调。`clear_on_back` 恢复单次出栈。
- 自绘可滑动关闭的表面时，给每个实例保存一个 [`miuix::nav::NavSwipeDismiss`](../src/nav/display/swipe.rs)。逐帧用未平移的完整边界调用 `update`，按返回的 `progress` 绘制。松手提交时 `committed` 立即为真，取消回弹结束时 `cancel_finished` 为真。宿主决定何时移除表面，重新打开时新建实例。
- [NavDisplay::show_with_context](../src/nav/display.rs) 和 `show_with_expansion_context` 传入 [NavTransitionContext](../src/nav/transition.rs)，包含退场期间保留的路由键、阅读方向和手势采样。`window_to_local` 将窗口坐标换算到宿主原点，撤销祖先的缩放和平移。自绘嵌套页面用 `update_in` 读取所属 UI 的变换和裁剪。
- [NavDisplayEffects](../src/nav/display/effects.rs) 分别控制圆角、遮罩、底色与转场中输入。自行遍历 `layers` 的宿主需绘制背景并处理各层裁剪。默认裁剪当前层的 egui 网格，含自定义 GPU 回调的页面需先将同一层合成后再裁剪。
- [NavMotion](../src/nav/motion.rs) 分开配置提交、取消与程序切页。默认提交和取消的弹簧刚度为 300，见[NavDriver.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-nav/src/commonMain/kotlin/top/yukonga/miuix/kmp/nav/runtime/NavDriver.kt#L73-L82)。[跨窗事件桥](../src/nav/display/window.rs)按来源窗口焦点和缩放处理返回，失焦时取消。嵌套栈优先由活动页内层处理返回，见[手势测试](../src/nav/gesture_tests.rs)。
- `NavController::try_save_state_with` 和 `try_restore_state_with` 使用应用传入的编解码函数[保存和恢复有序路由](../src/nav/snapshot.rs)。解码失败保留原栈。示例不会自动写入用户目录。
- 对照 [NavTransition.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-nav/src/commonMain/kotlin/top/yukonga/miuix/kmp/nav/transition/NavTransition.kt#L56-L86)，[自定义转场](../src/nav/transition.rs)按页面深度、视口、手势和速度返回横纵位移比例与透明度。可另配遮罩、运动参数和下层保留深度。`NavTransitionSpec` 区分入栈、出栈和预测返回。手势取消和松手后的动画沿用预测返回策略。[连续返回测试](../src/nav/display/transition_tests.rs)检查上一页退出完成的同帧再次返回时，采用新栈顶的运动参数。
- 嵌套页面的[手势起点](../src/nav/display/presentation_tests.rs)必须在可见裁剪区，进度按完整页面行程计算。[跨窗返回测试](../src/nav/display/window/tests.rs)覆盖一次绘制间隔内失焦后立即恢复的情况。原手势已取消，随后到达的松手不会提交返回。

## 示例页面

下列历史 Rust 截图依次展示数字滚轮、下拉刷新、四个独立下拉面板和嵌套导航。

<p>
  <img src="number-picker.png" alt="时间滚轮及参数" width="23%">
  <img src="refresh.png" alt="刷新阈值和下拉菜单" width="23%">
  <img src="scaffolds.png" alt="四个独立面板" width="23%">
  <img src="nested.png" alt="嵌套导航返回规则" width="23%">
</p>

### 主题、关于和许可证

[主题设置](../desktop/src/settings.rs)支持 10 种调色板风格，按风格选择可用的颜色规范。[动态配色](../src/theme/scheme.rs)用 [material-colors](https://docs.rs/material-colors/0.5.0/material_colors/) 生成色阶并按 MonetMapping 映射颜色角色。桌面没有自选种子色时使用 `#6750A4`。Global Scale 的[输入框](../desktop/src/settings/scale.rs)确认后限制在 80% 至 110%，空值沿用原设置。[触觉事件](../src/haptic.rs)由宿主读取，桌面示例不驱动设备振动。

Android 宿主可在启动和系统配色改变时，用 [`ThemeController::set_android_palette`](../src/theme/scheme/android.rs) 提交 `AndroidPalette` 快照。未指定种子色的 Monet 模式会读取快照，也可直接调用 `Colors::platform_dynamic_in(ctx, dark)`。传入 `None` 或 API 级别低于 31 时回退到 `Colors::platform_dynamic`。读取系统资源、解析设置和监听变化由宿主负责。

Settings → About 显示本项目名称与 Cargo 版本。Theme Settings、About 和 Third Party Licenses 使用[设置页导航栈](../desktop/src/settings/navigation.rs)，逐层返回。对话框打开时先处理弹层，见[导航回归](../desktop/src/demo/settings_navigation_tests.rs)。

| 操作 | 桌面行为 |
| --- | --- |
| [View Source / Join Group](../desktop/src/settings/about.rs) | 分别请求系统打开本项目 GitHub 仓库和示例配置的 Telegram 群组 |
| License | 在本地对话框中显示可选中、可复制的 [GPL-3.0-only 全文](../LICENSE) |
| Third Party Licenses → Miuix | 在[可独立滚动的对话框](../desktop/src/settings/licenses.rs)中显示 NOTICE 与 Apache-2.0 全文 |
| Third Party Licenses → 任意依赖卡片 | 单击或聚焦后按 Enter 打开 crates.io 对应名称和版本的页面。松开鼠标时按住 Shift 可复制同一链接。若系统启动外部应用失败，[事件分发器](../desktop/src/events.rs)会尝试把链接写入剪贴板 |

[上游 LicensePage.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/example/shared/src/commonMain/kotlin/LicensePage.kt#L124-L130) 读取上游依赖的项目网站。Rust 示例内置 [Windows x64 MSVC 默认特性的 Cargo 清单](../desktop/src/settings/licenses/windows.tsv)，按仅常规依赖、常规与构建共用、仅构建依赖分组，构建依赖含过程宏。每项显示版本和声明的许可证表达式。示例只打开两个固定地址和与清单精确匹配的版本链接。[点击与键盘测试](../desktop/src/settings/licenses/tests.rs)覆盖分组、换行、滚动后定位和复制。

更新 Cargo.lock 后可在 Windows x64 MSVC 上用 [generate-licenses.py](../tools/generate-licenses.py) 离线刷新清单。`python tools/generate-licenses.py --check` 只核对差异，需 Python 3.11 以上、`nightly-2026-11-03` 和已缓存的依赖。常规构建直接读取随仓库提交的清单。

### 窗口和输入

运行 `cargo run --locked --example host_theme`，可在[离屏示例](../examples/host_theme.rs)中检查昵称输入。预编辑 `mi` 时绑定的字符串仍为空，提交后变为“米”。示例用合成事件检查文本和光标输出，系统候选窗的位置仍需实机验证。

- **按顺序投递事件。** 保留同一个 `Context`、字段 ID 和绑定字符串。每帧把新事件按发生顺序放进 `RawInput.events`，只交给 `Context::run` 一次。普通字符用 `Event::Text`，粘贴用 `Event::Paste`。输入法用 `Event::Ime` 传递 `Enabled`、`Preedit`、`Commit` 和 `Disabled`。取消时清空预编辑或发 `Disabled`。同一提交不要再发 `Text`，选词用的 Enter 也不要当作表单提交。
- **保留焦点变化。** 更新 `RawInput.focused`，并按顺序保留 `Event::WindowFocused(false)` 和恢复焦点事件，即使两次变化发生在同一帧。[Windows 宿主](../desktop/src/host/ime.rs)遇到提交与点击或 Tab 切换焦点同批到达时，先让原编辑器处理输入法事件，再处理焦点转移。[同帧全选、复制与预编辑](../src/input/field/tests/ime_handoff.rs)可能需要再绘制一次，宿主应响应重绘请求。重绘前替换文本或选区会丢弃原来的延后预编辑。
- **定位候选窗。** 从最终输出的 `platform_output.ime` 读取 `cursor_rect`，乘以同一帧的 `pixels_per_point` 转成窗口客户区像素。[IMM 适配层](../desktop/ime-win32/src/lib.rs)只向系统提供位置，候选列表由系统绘制。Tao 回退路径只提供最终提交。浮动标签和无标题偏好行的占位符会填入 egui 的 `WidgetInfo.hint_text`，系统读屏效果需另行验证。

`--two-windows --custom-caption` 打开主窗与 Color 子窗。两窗各自处理渲染、缩放与输入，最小尺寸均为 380 × 600。32 个逻辑像素高的[标题栏](../desktop/src/caption.rs)按窗口 DPI 缩放，不随示例的 Global Scale 改变。标题栏独立于页面转场，全屏时隐藏。

[桌面宿主](../desktop/src/host.rs)为主窗和 Color 子窗分别维护原生弹层窗口，窗口版菜单、经典对话框和普通底部面板按请求切换呈现目标。玻璃面板示例使用窗口内覆盖层。集成其他宿主时，在最终绘制轮次后调用 [take_window_popup](../src/menus.rs) 读取根视口请求，其他视口使用 `take_window_popup_for`。组件库本身不创建系统窗口。

历史冒烟测试 `--smoke-test` 在隐藏的原生窗口中验证菜单、经典对话框、关闭请求、退场和父窗恢复，覆盖单窗、双窗、自定义标题栏及大屏居中。双窗测试在子窗销毁后继续绘制主窗。可见窗口焦点、跨屏拖动和实际遮挡仍待核验。

## 截图比较

以下是 **B22 实测**，程序 SHA-256 前缀 `810a3d30`，当时的[上游版本为 2cbbe81](https://github.com/compose-miuix-ui/miuix/tree/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb)。上游 README 的[浅色](https://github.com/compose-miuix-ui/miuix/tree/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/assets/light)和[深色](https://github.com/compose-miuix-ui/miuix/tree/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/assets/dark)手机参考图从 `b461048` 到 `2cbbe81` 未变。手机安全区和采样时刻与[桌面基准](DESKTOP.md)不同。

[参考图更新](https://github.com/compose-miuix-ui/miuix/commit/302bd32e811edee44f91095d6d8b87d26f68294b)后，上游调整了[高层容器颜色](https://github.com/compose-miuix-ui/miuix/commit/801c18a53e2039c50bf4b17c658635aaa763113a)，又将[主题设置顶距](https://github.com/compose-miuix-ui/miuix/commit/2e2ca71445b5114385e08d4f8f104937ca8c361f)从 12 dp 改为 8 dp。1.75 倍下预览因此上移 7 个像素。B22 跟随源码，保留与旧图的差异。

Windows x64 安装了 MiSans Regular、Medium、Demibold、Semibold 和 Bold，见[字重与测量](FONTS.md)。发布版 wgpu 离屏输出 720 × 1563、缩放 1.75 的图像，预留手机上下安全区，省略系统时钟、电池、信号和手势条。

每页独立冷启动。下表为 8 位 RGB 通道平均绝对误差，零表示比较区域像素完全相同。主体取第 80 至 1529 行，包含底栏。底栏另取 x ∈ [42,678)，y ∈ [1418,1513)。不平移、缩放、重新着色或遮罩内容。

| 页面 | 浅色主体 | 深色主体 | 浅色底栏 | 深色底栏 |
| --- | ---: | ---: | ---: | ---: |
| Home | 1.79 | 1.87 | 3.24 | 3.05 |
| Icon | 7.81 | 6.77 | 4.82 | 4.37 |
| Color | 3.66 | 49.44 | 4.29 | 50.84 |
| TextStyle | 5.17 | 4.60 | 3.80 | 3.32 |
| Settings | 5.61 | 6.23 | 2.96 | 2.84 |
| Theme Settings | 10.49 | 11.78 | — | — |
| About | 12.25 | 11.14 | — | — |

### 关于页的采样时刻

B22 的 [About](../desktop/src/settings/about.rs) 从零时刻启动，根据时间和滚动位置更新背景。主表采样于启动后 0.05 秒。更早版本固定配色并按主题偏移动画起点，所得 3.41 和 3.15 无法直接比较。

历史构建 B20 另用 `--snapshot-time=2.55` 截取浅色、`--snapshot-time=0.9333333333333333` 截取深色，主体误差为 7.10 和 5.08。上游未提供拍摄时刻，无法确认相位一致。

### 切换主题的对照实验

[ColorPage.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/example/shared/src/commonMain/kotlin/ColorPage.kt#L72-L77) 按颜色对象记住色块列表，[MiuixTheme.kt](https://github.com/compose-miuix-ui/miuix/blob/2cbbe8106ba3213f2bbd5d23015d24f99b8599cb/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/theme/MiuixTheme.kt#L29-L34) 原地更新这个对象。相邻页保留期间，切换系统主题立即更新卡片底色，色块列表等页面卸载后才重建。

B22 切换后 50 ms 的 Color 页主体与底栏误差分别为浅入深 **4.80 / 22.80**、深入浅 **49.51 / 59.17**。取样时颜色仍在过渡。再次以 `--switch-theme --snapshot-time=1` 从两种初始主题分别切换，1 秒后两组结果为 **3.75 / 4.86** 和 **48.70 / 45.20**。这些读数表明底栏下的内容和切换顺序会显著影响透出来的背景。上游手机图没有操作记录，无法确认是哪种路径，故与上表冷启动数据分开列出。

Icon 页按符号名排序，包含参考图首屏未展示的 Abstract 和 Ac。TextStyle 页的行高、字距和换行与 Compose 有差异。合成触控板事件不能替代实体设备逐帧对照。

## 复现

以下命令用当前工作树生成 Rust 过程图并对照上游 README 手机截图。要复测 B22 或更早的历史数据，请使用对应的构建与参考版本。截图脚本需要 Python、Pillow 和 NumPy。[Compose Desktop 静态图](DESKTOP.md)和[底栏手势](GESTURES.md)另有双端复现步骤。

```sh
git clone https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout --detach 132b6d3571920e4207403f388d6c2a823ba7cc8f
cargo run --release --locked -p miuix-desktop -- --bar-snapshots target/bar-frames
python tools/bar-gallery.py target/bar-frames --html target/bars.html
cargo run --release --locked -p miuix-desktop -- --bar-visibility target/visibility
python tools/bar-gallery.py target/visibility --visibility --html target/visibility.html
cargo run --release --locked -p miuix-desktop -- --action-snapshots target/action-frames
python tools/action-gallery.py target/action-frames --html target/actions.html
cargo run --release --locked -p miuix-desktop -- --transition-snapshots target/transitions
cargo run --release --locked -p miuix-desktop -- --menu-snapshots target/menus
python tools/menu-gallery.py target/menus --html target/menus.html
cargo run --release --locked -p miuix-desktop -- --dialog-snapshots target/dialogs
python tools/dialog-gallery.py target/dialogs --html target/dialogs.html
cargo run --release --locked -p miuix-desktop -- --snapshot target/about.png --page=6 --readme --snapshot-time=2.55
cargo run --release --locked -p miuix-desktop -- --snapshots target/captures
cargo run --release --locked -p miuix-desktop -- --snapshots target/switched --switch-theme
python tools/compare-screenshots.py ../miuix-upstream target/captures --switched target/switched --html target/compare.html
cargo test --workspace --locked
# 在有可用 wgpu 设备的机器上另行运行
cargo test --locked -p miuix-desktop -- --ignored --test-threads=1
```

打开 `target/bars.html` 可同时查看三种底栏或放大 720 × 1563 原图。`visibility.html`、`actions.html`、`dialogs.html` 和 `menus.html` 分别回放显隐、尾部按钮、对话框和菜单。`target/compare.html` 可按页面、主题和启动方式切换 28 组对照并拖动分界线。报告的版本链接来自两边工作目录的当前提交，请同时核对二进制与源码。

[控件回放](../tools/compose-reference/controls.py)使用与手势回放相同的参考环境。Windows x64 上额外准备 JDK 21、上游构建所需的 Android SDK 和本机 MiSans。默认使用上游的 Gradle 9.9.4 包装器。[参考构建](../tools/compose-reference/capture.py)只向独立副本写入测量代码，核对提交及测试文件后才能 `--reuse`。首次用 `--source`，同一版本与测量代码已有副本时改用 `--reuse`。换场景集时另选输出目录。

以下命令分别比较面板关闭与回弹、网络设置可编辑行与禁用行。两端按 60 Hz、720 × 1563、1.75 倍缩放运行。脚本核对原图、输入轨迹清单及 Rust 程序摘要。[比较脚本](../tools/compose-reference/control_compare.py)分别计算全图和预先指定区域的平均误差、变化像素数与最大通道差。

```sh
cargo build --release --locked -p miuix-desktop
python tools/compose-reference/controls.py --source ../miuix-upstream --rust target/release/miuix-desktop.exe --cases sheet-dismiss half-sheet-rebound --output target/sheet-controls --html target/sheet-controls.html
python tools/compose-reference/controls.py --reuse --rust target/release/miuix-desktop.exe --cases preference-field preference-disabled --output target/preference-controls --html target/preference-controls.html
```

`preference-field` 点按 Router，提交“米”后用 Backspace 删除。`preference-disabled` 点按 Disabled。[Compose 端](../tools/compose-reference/ControlProbe.kt)按 `textFieldPreference` 键定位列表项，核对行号与语义节点。[Rust 端](../desktop/src/demo/bar_snapshots/replay/controls.rs)按标题实测间距滚动，用原始按下和松开坐标校验目标编辑区，并检查焦点。两端均未预设编辑焦点。此回放验证应用接收已提交文字的路径，实体输入法的候选窗仍需实机检查。

更新符号时在仓库根目录执行 `node tools/import-symbols.mjs ../miuix-upstream`。生成结果随仓库提交，运行时不下载图标。
