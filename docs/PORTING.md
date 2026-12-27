# 迁移和实测记录

基准为 [compose-miuix-ui/miuix 的 11f6898](https://github.com/compose-miuix-ui/miuix/tree/11f6898ce364ff38a8b5f4bfb0e0c3a66094aa06)。行为参考该提交的 Kotlin 源码，视觉基准使用同一提交 README 中的 [浅色](https://github.com/compose-miuix-ui/miuix/tree/11f6898ce364ff38a8b5f4bfb0e0c3a66094aa06/assets/light) 和 [深色](https://github.com/compose-miuix-ui/miuix/tree/11f6898ce364ff38a8b5f4bfb0e0c3a66094aa06/assets/dark) 截图。两者有冲突时保留源码行为。当前结果有可见差异，尚未全量移植。

## 默认导航

窄屏默认使用 [GlassNavigationBar](../src/glass.rs)。Home、Icon、Color、TextStyle 和 Settings 分别使用 HomeScreen、Photos、DecorationMaintenance、Book 和 AppSettings 图标。左右各留 24 个逻辑像素，胶囊最小高度为 54。桌面默认底距为 21，长标签可折成两行。选中指示器两侧有独立弹簧，拖动先预览，抬起后提交。

宽度达到 840，或宽度达到 600 且高宽比小于 1.2 时启用侧栏。宽度达到 1200 时默认展开。底栏和收起的侧栏通过 [PagerState](../src/pager.rs) 移动页面，展开的玻璃侧栏直接切换。底栏指示器和页面有各自的弹簧，切页中可以重新选择目的页。分页器支持触屏短划、水平滚动和 Shift 加滚轮翻页。下图为原生宽屏渲染。

![宽屏玻璃导航](wide.png)

## 模块范围

| 上游 | Rust 代码和可操作内容 | 仍有差异 |
| --- | --- | --- |
| miuix-ui | [控件](../src/controls.rs)、[输入](../src/input.rs)、[基础组件](../src/surfaces.rs)、[布局和下拉刷新](../src/scaffold.rs)、[滚轮](../src/pickers.rs)、[底部弹层](../src/sheets.rs)、[14 个文字样式](../src/typography.rs)、[色彩转换](../src/color_space.rs)、[颜色选择器和调色板](../src/color.rs)、[下沉和倾斜反馈](../src/press_feedback.rs) | 字体塑形、触控惯性和部分提示框仍需对照。倾斜变换只处理网格顶点，不变换自定义绘制回调 |
| miuix-icons-symbol | [920 个轮廓](../src/symbols)、[光栅化及字重插值](../src/symbols.rs)。支持 150–700 字重 | 字重主节点做了遍历测试，未对所有中间字重逐像素验证 |
| miuix-core / miuix-squircle | [几何](../src/geometry.rs)、[主题](../src/theme.rs)、[动画](../src/motion.rs)、[缓动和弹簧参数](../src/easing.rs) | 部分子控件仍用矩形裁剪。更改圆角的设置只影响部分示例 |
| miuix-blur / miuix-material | [wgpu 渲染](../desktop/src/gpu.rs)、[背景捕获](../desktop/src/blur.rs)、[WGSL](../desktop/src/blur.wgsl)、[示例参数](../desktop/src/effects.rs) | 半分辨率玻璃模糊与系统渲染器不同。玻璃示例支持六种预设和弹层背景重新采样。前景隔离和设备倾斜光照只覆盖部分效果 |
| miuix-glass | [底栏](../src/glass.rs)、[可折叠侧栏](../src/glass_rail.rs)、[表面、卡片和图标按钮](../src/material.rs)、[标签和输入框](../src/glass_controls.rs)、[操作栏与工具栏](../src/glass_actions.rs)、[对话框](../src/glass_dialog.rs)、[交互示例](../desktop/src/glass_page.rs) | 底部面板复用 BottomSheet。搜索、变形弹窗和多级菜单的独立玻璃 API 仍未全部实现 |
| miuix-preference | [五类偏好行](../src/preferences.rs)、[下拉菜单和选择器](../src/menus.rs) | 各种多级菜单、独立窗口和覆盖层的组合尚未全面覆盖 |
| miuix-nav | [类型化返回栈](../src/nav.rs)、[分层转场与拖动返回](../src/nav/display.rs)、[路由示例](../desktop/src/routes.rs) | 支持预测进度、取消、速度衔接和退场前状态保留。系统返回回调、共享元素形变、持久化和多窗格过渡仍有差异 |
| miuix-window | [Tauri 原生单窗口及运行时插件](../desktop/src/host.rs)、[输入适配](../desktop/src/events.rs) | 独立弹窗使用 egui 窗口。输入法支持提交文本，预编辑串和多原生窗口尚未打通 |

Tauri 使用固定版本的 `wry_plugin` 接口。示例在 Windows x64 上验证。系统字体、DPI 和显卡后端都会影响像素结果。桌面版使用手动强调色，未移植 Android Monet 和触觉反馈。关于页显示本项目版本、仓库和许可证。

## 截图比较

实测环境为 Windows x64，系统已安装 MiSans Medium、Demibold 和 Bold。截图来自发布版 wgpu 离屏渲染，窗口也使用同一绘制路径。每张图 720 × 1563，缩放为 1.75。预留手机顶部和底部安全区，不绘制系统时钟、电池、信号或手势条。

下表为 8 位 RGB 通道平均绝对误差，越小越接近参考，零才表示比较区域内像素完全相同。主体区域取整张图的第 80 至 1529 行，包含底栏。底栏另外统计矩形区域 x ∈ [42,678)，y ∈ [1418,1513)。比较不做平移、缩放、重新着色或内容遮罩。

| 页面 | 浅色主体 | 深色主体 | 浅色底栏 | 深色底栏 |
| --- | ---: | ---: | ---: | ---: |
| Home | 1.63 | 1.87 | 4.64 | 4.51 |
| Icon | 7.97 | 6.84 | 6.23 | 5.59 |
| Color | 9.22 | 50.28 | 7.33 | 51.21 |
| TextStyle | 9.77 | 8.42 | 5.39 | 4.88 |
| Settings | 4.97 | 4.44 | 4.46 | 4.20 |
| Theme Settings | 4.42 | 4.30 | — | — |
| About | 3.43 | 3.16 | — | — |

- 深色 Color 的参考图显示了多组浅色样本。[ColorPage.kt](https://github.com/compose-miuix-ui/miuix/blob/11f6898ce364ff38a8b5f4bfb0e0c3a66094aa06/example/shared/src/commonMain/kotlin/ColorPage.kt) 读取当前主题，[Colors.kt](https://github.com/compose-miuix-ui/miuix/blob/11f6898ce364ff38a8b5f4bfb0e0c3a66094aa06/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/theme/Colors.kt) 的深色主色和错误容器分别为 `#277AF7` 和 `#2E0603`。Rust 页按这些色值绘制，底栏也会采到不同背景。
- Icon 页按当前符号名排序，包含 README 参考图首屏未展示的 Abstract 和 Ac。TextStyle 页的行高、字距和换行与 Compose 有差异。
- 截图覆盖静止画面。自动化测试另行检查快速短划、取消、旋转、弹窗和滑块的输入优先级，以及动画结束帧的连续点按。触控板已用合成事件验证，尚未在实体设备上逐帧对照。

## 复现

将上游检出到相邻目录。截图比较脚本使用 Python、Pillow 和 NumPy。正常构建和使用组件库无需 Python 或 Node.js。

```sh
git clone https://github.com/compose-miuix-ui/miuix.git ../miuix-upstream
git -C ../miuix-upstream checkout 11f6898ce364ff38a8b5f4bfb0e0c3a66094aa06
cargo run --release --locked -p miuix-desktop -- --snapshots target/captures
python tools/compare-screenshots.py ../miuix-upstream target/captures
cargo test --workspace --locked
# 在有可用 wgpu 设备的机器上另行运行
cargo test --locked -p miuix-desktop gpu::tests -- --ignored
```

更新符号时在仓库根目录执行 `node tools/import-symbols.mjs ../miuix-upstream`。生成结果随仓库提交，运行时不下载图标。
