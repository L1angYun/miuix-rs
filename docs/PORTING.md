# 迁移和实测记录

基准为 [compose-miuix-ui/miuix 的 853eaa3](https://github.com/compose-miuix-ui/miuix/tree/853eaa33cd23378ad3e1857cedb794f1c841fb89)。行为参考该提交的 Kotlin 源码，视觉基准使用同一提交 README 中的 [浅色](https://github.com/compose-miuix-ui/miuix/tree/853eaa33cd23378ad3e1857cedb794f1c841fb89/assets/light) 和 [深色](https://github.com/compose-miuix-ui/miuix/tree/853eaa33cd23378ad3e1857cedb794f1c841fb89/assets/dark) 截图。两者有冲突时保留源码行为。当前结果有可见差异，尚未全量移植。

本轮从上一版开始的 40 组复现、修正和回归检查，见[逐项记录](ITERATIONS.md)。包括滚轮打断、侧栏反向展开、键盘焦点、原生输入法和四个子面板各自的下拉菜单。

## 默认导航

窄屏默认使用 [GlassNavigationBar](../src/glass.rs)。Home、Icon、Color、TextStyle 和 Settings 分别使用 HomeScreen、Photos、DecorationMaintenance、Book 和 AppSettings 图标。左右各留 24 个逻辑像素，胶囊最小高度为 54。桌面默认底距为 21，长标签可折成两行。选中指示器两侧有独立弹簧，拖动先预览，抬起后提交。触摸阈值以内越过相邻项时只改变按压反馈。`touch_slop` 可调整阈值，`on_select` 可处理重复选中同一项。

玻璃栏先在槽位内居中图文列，再按同一列的实际宽度分别居中图标与标签。在 1.75 倍缩放下，列宽和槽宽的奇偶性不同会使独立居中的文字错开 1 个物理像素。使用字体的实际字形宽度累加后统一取整，减少逐字取整造成的位置偏移。贴底栏分别计算每个槽位的物理像素宽度，底部安全区也先按物理像素计算。选中标签模式变化会清除已经离开的动画状态。

设置页可切换三种底栏。贴底款 [NavigationBar](../src/navigation/bars.rs) 支持图标配文字、仅图标、仅选中项显示文字。原版 [FloatingNavigationBar](../src/navigation/bars.rs) 只显示图标，可选居中、靠起点、靠终点。两者在开启模糊时分别覆盖 80% 和 60% 的主题底色。下图为同一窗口尺寸、同一页面的 Rust 实测，依次为贴底、原版悬浮、玻璃悬浮。上游首页参考图只用于第三种。

<p>
  <img src="docked.png" alt="贴底" width="31%">
  <img src="original.png" alt="原版悬浮" width="31%">
  <img src="glass-bar.png" alt="玻璃悬浮" width="31%">
</p>

下图为从 Home 点按 Icon 后的第 5 帧，以每秒 60 帧输入。三种底栏共 42 张过程图，覆盖按下、松开、两次动画采样、到达 Icon 和回到 Home。三种样式的明暗两套共六组，返回帧和初始帧的 PNG 散列分别相同。过程图只能验证 Rust 自身的状态恢复。

<p>
  <img src="docked-early.png" alt="贴底栏切换中" width="31%">
  <img src="original-early.png" alt="原版悬浮栏切换中" width="31%">
  <img src="glass-early.png" alt="玻璃悬浮栏切换中" width="31%">
</p>

宽度达到 840，或宽度达到 600 且高宽比小于 1.2 时启用侧栏。宽度达到 1200 时默认展开。底栏和收起的侧栏通过 [PagerState](../src/pager.rs) 移动页面，展开的玻璃侧栏直接切换。底栏指示器和页面有各自的弹簧，切页中可以重新选择目的页。分页器支持触屏短划、水平滚动和 Shift 加滚轮翻页。下图为原生宽屏渲染。

![宽屏玻璃导航](wide.png)

## 模块范围

| 上游 | Rust 代码和可操作内容 | 仍有差异 |
| --- | --- | --- |
| miuix-ui | [控件](../src/controls.rs)、[输入和独立搜索清除按钮](../src/input.rs)、[基础组件](../src/surfaces.rs)、[文本](../src/text.rs)、[图标](../src/icon.rs)、[列表弹窗](../src/list_popup.rs)、[横纵滚动条](../src/scaffold/scrollbar.rs)、[布局和下拉刷新](../src/scaffold.rs)、[滚轮](../src/pickers.rs)、[底部弹层](../src/sheets.rs)、[14 个文字样式](../src/typography.rs)、[色彩转换](../src/color_space.rs)、[颜色选择器和调色板](../src/color.rs)、[下沉和倾斜反馈](../src/press_feedback.rs) | 字体塑形、触控惯性和部分提示框仍需对照。倾斜变换只处理网格顶点，不变换自定义绘制回调 |
| miuix-icons-symbol | [920 个轮廓](../src/symbols)、[光栅化及字重插值](../src/symbols.rs)。支持 150–700 字重 | 字重主节点做了遍历测试，未对所有中间字重逐像素验证 |
| miuix-core / miuix-squircle | [几何](../src/geometry.rs)、[主题](../src/theme.rs)、[53 个颜色角色及动态配色](../src/theme/scheme.rs)、[动画](../src/motion.rs)、[缓动和弹簧参数](../src/easing.rs) | 部分子控件仍用矩形裁剪。更改圆角的设置只影响部分示例 |
| miuix-blur / miuix-material | [wgpu 渲染](../desktop/src/gpu.rs)、[背景捕获](../desktop/src/blur.rs)、[WGSL](../desktop/src/blur.wgsl)、[示例参数](../desktop/src/effects.rs) | 半分辨率玻璃模糊与系统渲染器不同。玻璃示例支持六种预设和弹层背景重新采样。前景隔离和设备倾斜光照只覆盖部分效果 |
| miuix-glass | [底栏](../src/glass.rs)、[可折叠侧栏](../src/glass_rail.rs)、[表面、卡片和图标按钮](../src/material.rs)、[标签和输入框](../src/glass_controls.rs)、[操作栏与工具栏](../src/glass_actions.rs)、[对话框](../src/glass_dialog.rs)、[搜索栏](../src/glass_search.rs)、[顶栏](../src/glass_top_app_bar.rs)、[底部面板](../src/glass_bottom_sheet.rs)、[形变弹窗](../src/glass_popup/transform.rs)、[二级菜单](../src/glass_secondary_popup.rs)、[按压效果](../src/glass_press.rs)、[交互示例](../desktop/src/glass_page.rs) | 底部面板与普通面板共用手势和动画状态。形变弹窗已分离位置、尺寸、图标与菜单内容的透明度和模糊。锚点回弹和多级菜单转场仍需逐帧对照 |
| miuix-preference | [偏好行和范围滑块](../src/preferences.rs)、[玻璃下拉偏好行](../src/glass_dropdown_preference.rs)、[下拉菜单和选择器](../src/menus.rs) | 分组选择、图标和两级菜单支持覆盖层与窗口模式，详见[变体清单](PREFERENCES.md) |
| miuix-nav | [类型化返回栈](../src/nav.rs)、[路由保存与恢复](../src/nav/snapshot.rs)、[分层转场与拖动返回](../src/nav/display.rs)、[路由示例](../desktop/src/routes.rs) | 支持预测返回、[来源形变](../src/nav/renderer.rs)、[AOSP 转场](../src/nav/cross_activity.rs)和退场重入。系统返回回调、页面内部状态持久化和多窗格过渡仍有差异 |
| miuix-window | [Tauri 双窗口与事件分发](../desktop/src/host.rs)、[标题栏和缩放边缘](../src/window.rs)、[输入适配](../desktop/src/events.rs) | 主窗和 Color 子窗分别维护绘制、输入和缩放。窗口版菜单使用各自的[原生弹层窗口](../desktop/src/host/dialog.rs)，其他弹窗仍有部分使用 egui 图层。[Windows 输入法](../desktop/src/host/ime.rs)已接入预编辑、取消和提交去重。[原生封装](../desktop/ime-win32/src/lib.rs)只在窗口线程调用 IMM。实际候选框位置和原生窗口材质仍需核对 |

用 `--two-windows --custom-caption` 可同时打开主窗和 Color 子窗，并使用 32 个逻辑像素高的 Miuix 标题栏。两个窗口最小尺寸均为 380 × 600。标题栏独立于页面转场，窗口全屏时隐藏。双窗冒烟测试会在子窗销毁后继续绘制主窗，尚未在多台不同缩放比例的显示器间测试拖动。

Tauri 使用固定版本的 `wry_plugin` 接口。示例在 Windows x64 上验证。系统字体、DPI 和显卡后端都会影响像素结果。动态配色用 [material-colors](https://docs.rs/material-colors/0.5.0/material_colors/) 生成色阶，按上游 MonetMapping 映射到各个角色。示例支持 10 种调色板风格，按风格选择可用的颜色规范。无自选种子色时沿用上游桌面回退色 `#6750A4`。Android 壁纸取色和触觉反馈未接入。关于页显示本项目版本、仓库和许可证。

## 偏好选择和级联菜单

在 Home → Preferences 按 End 到底部。点击 Window Cascading Menu 右侧的三点，再点 Sort by 打开子菜单。选择 Newest 会更新排序并关闭菜单，点子菜单标题、点外部空白处或按 Esc 先返回一级。方向键可跳过禁用项，Enter 确认。按 Home 回到首组设置。[偏好组件清单](PREFERENCES.md)列出了各个变体对应的 Rust 入口和差异。

<p>
  <img src="menu-primary.png" alt="窗口版级联菜单的第一层" width="31%">
  <img src="menu-morph.png" alt="从排序项展开菜单的中间帧" width="31%">
  <img src="menu-secondary.png" alt="二级排序菜单" width="31%">
</p>

[菜单布局和动画](../src/menus/cascade.rs)从实际点击行展开第二层，保留锚点、分组索引和独立的箭头弹簧。菜单关闭后只绘制缓存的形状，下次点击立即传给下方控件。

`--menu-snapshots` 使用 735 × 1470 像素、1.75 倍缩放，按顺序触发图标、子菜单和叶子项。共生成 34 张 Rust GPU 渲染图，覆盖明暗主题、普通与级联菜单以及两种宿主。截图过程断言宿主请求和选择行为。另用 `--smoke-test` 在隐藏的原生窗口中验证绘制与关闭。上游 README 未提供这些中间帧，实机跨屏和可见窗口切换仍待核验。

## 对话框

进入 Home → Dialog，试用[示例](../desktop/src/examples/dialog.rs)中的普通、宽版、居中和玻璃对话框。进入 Home → Preferences → WindowDropdownDialog 可测试分组选择。列表滚动时，底部操作按钮保持可见。当标题换行后空间不够时，整个面板可滚动。

<p>
  <img src="dialog-grouped.png" alt="横屏分组选择" width="48%">
  <img src="dialog-long.png" alt="深色长列表滚到最后一个选项" width="48%">
</p>

[经典对话框](../src/dialog.rs)在窗口宽度达到 840 且高度达到 480 个逻辑点时默认居中，最大宽度 420，高度上限为窗口高度的三分之二。窄屏下默认居下，外边距为 12。宿主可传入系统栏和键盘占用的空间。[动画](../src/dialog/motion.rs)支持预测返回、取消、反向打开和减少动态效果。退场时仅绘制捕获的内容。

`--dialog-snapshots` 在 735 × 1470、840 × 480 和 1024 × 720 三种尺寸运行明暗两套主题。分组选项来自 Preferences，24 项长列表来自独立测试页面。每种组合记录进入、中间、展开、选中、退出和恢复六帧。72 张图均为离屏 GPU 渲染。测试会检查选中末项后的位置、Done 按钮以及弹层窗口请求。上游 README 没有这些中间帧。

独立的 `--smoke-test` 通过隐藏的原生 Tauri 窗口验证菜单、经典对话框、关闭请求、退场和父窗恢复，覆盖单窗、双窗、自定义标题栏和大屏居中。可见窗口的焦点与遮挡行为尚待验证。

## 导航和触摸

在 Settings → Theme Settings → Navigation 切换 Miuix、AOSP 和 Expansion。普通页面使用全局选项。进入 Home → Navigation test，点击 Component expansion 下的整行、圆角卡片、圆形或五角星，均从点击的控件展开。按 Esc 或点击左上角返回。开启 Enable Swipe Back 后，可向右拖动，松手提交或取消。Block Input During Transition 开启后，非整数深度的页面会拦截点击。

<p>
  <img src="navigation.png" alt="导航示例与四个展开入口" width="31%">
  <img src="star-handoff.png" alt="从星形来源展开" width="31%">
  <img src="star-enter.png" alt="展开过程中逐渐显示目标页面" width="31%">
</p>

三个画面来自 Rust 端一次实际点击的不同帧。`--transition-snapshots transitions` 使用 735 × 1470 像素、1.75 倍缩放，输出 32 张过程图。星形返回后的浅色、深色画面分别与对应点击前的 PNG 一致。这项回归检查自身的恢复行为，上游 README 未提供这些中间帧的参考图。

- [来源录制](../src/nav/source.rs)保留原图形，使用当前帧的可见位置作为返回终点。返回开始时来源不在视口内则从中心收缩，返回途中移出则保留最近位置并淡出。上层和来源通过 [GPU 合成](../desktop/src/gpu.rs)分别裁剪，支持凹轮廓。动态调整宽高比、多个来源竞争和变换过程中点击仍需继续核对。
- [生命周期与重入](../src/nav/display.rs)允许唯一键在退场过程中再次入栈，复用原页面状态。重复键仍分配独立实例。桌面示例覆盖连续推入三页、一次返回导航入口、预测返回提交与取消，以及手势后的输入释放。

- 对照 [0897f51](https://github.com/compose-miuix-ui/miuix/commit/0897f51)，中断后的导航弹簧刚度改为 300。向原方向继续时保留速度，反向时清除会使页面倒退的初速。取消返回期间暂停交互。提交后新栈顶可以接收输入，过中点后标记为恢复。该标记仅供宿主管理页面生命周期。
- 对照 [73b8e85](https://github.com/compose-miuix-ui/miuix/commit/73b8e854c59cb1d8e45de24fffa39ddd47e10835)，普通列表弹窗关闭后立即释放触摸。玻璃菜单保留最后一帧内容做退场绘制，停止创建行、滚动条和焦点目标。回归测试覆盖点击空白处关闭和选择行关闭后的连续点击。
- `NavController::try_save_state_with` 与 `try_restore_state_with` 由应用传入路由编解码函数，保存有序路由列表。解码失败保留原栈，示例不会自动写入用户目录。

## 示例页面

下图依次为数字滚轮、下拉刷新、四个独立下拉面板和嵌套导航。原图均来自同一发布版。列表按触摸、鼠标和键盘输入检查，实际参数及差异见[逐项记录](ITERATIONS.md)。

<p>
  <img src="number-picker.png" alt="时间滚轮及参数" width="23%">
  <img src="refresh.png" alt="刷新阈值和下拉菜单" width="23%">
  <img src="scaffolds.png" alt="四个独立面板" width="23%">
  <img src="nested.png" alt="嵌套导航返回规则" width="23%">
</p>

## 截图比较

实测环境为 Windows x64，系统已安装 MiSans Regular、Medium、Demibold 和 Bold。见[字重与测量方法](FONTS.md)。截图来自发布版 wgpu 离屏渲染，窗口也使用同一绘制路径。每张图 720 × 1563，缩放为 1.75。预留手机顶部和底部安全区，不绘制系统时钟、电池、信号或手势条。

下表为每页独立冷启动时的 8 位 RGB 通道平均绝对误差，越小越接近参考，零才表示比较区域内像素完全相同。主体区域取整张图的第 80 至 1529 行，包含底栏。底栏另外统计矩形区域 x ∈ [42,678)，y ∈ [1418,1513)。比较不做平移、缩放、重新着色或内容遮罩。

| 页面 | 浅色主体 | 深色主体 | 浅色底栏 | 深色底栏 |
| --- | ---: | ---: | ---: | ---: |
| Home | 1.37 | 1.62 | 4.13 | 4.12 |
| Icon | 7.87 | 6.74 | 5.68 | 5.18 |
| Color | 3.54 | 49.28 | 5.40 | 50.28 |
| TextStyle | 6.00 | 5.42 | 4.73 | 4.32 |
| Settings | 4.94 | 4.41 | 3.91 | 3.76 |
| Theme Settings | 3.53 | 3.46 | — | — |
| About | 3.41 | 3.15 | — | — |

**切换主题的对照实验**

[ColorPage.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/example/shared/src/commonMain/kotlin/ColorPage.kt) 按当前颜色对象记住色块列表。[MiuixTheme.kt](https://github.com/compose-miuix-ui/miuix/blob/853eaa33cd23378ad3e1857cedb794f1c841fb89/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/theme/MiuixTheme.kt) 会原地更新这个对象。翻页时相邻页也保留，切换系统主题后卡片底色即时更新，色块列表在页面卸载后重建。Rust 示例复现此行为。

从浅色切至深色时，Color 页对深色参考图的主体和底栏误差为 **3.62 / 6.07**。从深色切至浅色时，对浅色参考图分别为 **48.64 / 46.24**。参考图没有录制前的操作记录，这个实验只能说明切换历史会显著影响结果。两条路径分开测量，均不替代上表的冷启动数据。

- Icon 页按当前符号名排序，包含 README 参考图首屏未展示的 Abstract 和 Ac。TextStyle 页的行高、字距和换行与 Compose 有差异。
- 上表覆盖静止画面。自动化测试另行检查快速短划、取消、旋转、弹窗和滑块的输入优先级，以及动画结束帧的连续点按。触控板已用合成事件验证，尚未在实体设备上逐帧对照。

## 复现

将上游检出到相邻目录。截图比较脚本使用 Python、Pillow 和 NumPy。正常构建和使用组件库无需 Python 或 Node.js。

```sh
git clone https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout 853eaa33cd23378ad3e1857cedb794f1c841fb89
cargo run --release --locked -p miuix-desktop -- --bar-snapshots target/bar-frames
python tools/bar-gallery.py target/bar-frames --html target/bars.html
cargo run --release --locked -p miuix-desktop -- --transition-snapshots target/transitions
cargo run --release --locked -p miuix-desktop -- --menu-snapshots target/menus
python tools/menu-gallery.py target/menus --html target/menus.html
cargo run --release --locked -p miuix-desktop -- --dialog-snapshots target/dialogs
python tools/dialog-gallery.py target/dialogs --html target/dialogs.html
cargo run --release --locked -p miuix-desktop -- --snapshots target/captures
cargo run --release --locked -p miuix-desktop -- --snapshots target/switched --switch-theme
python tools/compare-screenshots.py ../miuix-upstream target/captures --switched target/switched --html target/compare.html
cargo test --workspace --locked
# 在有可用 wgpu 设备的机器上另行运行
cargo test --locked -p miuix-desktop gpu::tests -- --ignored
```

打开 `target/bars.html` 可以同时查看三种底栏，放大局部，或查看 720 × 1563 的原图。打开 `target/dialogs.html` 可按尺寸、主题和列表切换对话框阶段，`target/menus.html` 可查看两种宿主的菜单过程。打开离线的 `target/compare.html`，点击页面、主题与启动方式即可切换 28 组对照，拖动分界线可查看同一位置。生成报告的版本链接取自两个工作目录的当前提交，比较前请确认构建版本和目录一致。

更新符号时在仓库根目录执行 `node tools/import-symbols.mjs ../miuix-upstream`。生成结果随仓库提交，运行时不下载图标。
