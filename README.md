# miuix-rs

[Miuix](https://github.com/compose-miuix-ui/miuix) 的原生 Rust 移植。组件使用 egui 排版，通过 wgpu 和 WGSL 绘制。可在[已有 Tauri 2 应用中添加原生窗口](docs/TAURI.md)，也可以独立使用组件库。原生窗口不创建 WebView，运行时无需 Node.js、Kotlin 或 JVM。

<p>
  <img src="docs/home.png" alt="Rust 浅色首页和五项悬浮导航栏" width="31%">
  <img src="docs/settings.png" alt="Rust 设置页" width="31%">
  <img src="docs/home-dark.png" alt="Rust 深色首页" width="31%">
</p>

以上是原生 Rust 示例。B34 按 [Miuix 132b6d3](https://github.com/compose-miuix-ui/miuix/tree/132b6d3571920e4207403f388d6c2a823ba7cc8f) 更新了安全输入、调色开关、设置页和玻璃边缘采样。B35 增加默认关闭的 AccessKit 无障碍语义，并在原生宿主中接入 Windows UI Automation。上游的 596 项公开声明可在[对照索引](docs/API_INDEX.md)中查找，索引按文件建立，不代表每个行为都已复现。

[桌面对照](docs/DESKTOP.md#b34-首页底栏)测了玻璃悬浮、普通悬浮和贴底三种底栏。B33 录制的深浅色常规单指手势共 9,024 帧，位移全部吻合。补充手势有 103 / 3,282 帧不同，最大偏差 14 像素。文字、玻璃合成和部分动画仍有差异。详见 [Kotlin 与 Rust 同帧对照](docs/DESKTOP.md)、[三种底栏手势回放](docs/GESTURES.md)、[控件交互](docs/CONTROLS.md)、[组件清单](docs/COVERAGE.md)、[上游声明索引](docs/API_INDEX.md)、[图标改名表](docs/SYMBOLS.md)、[模块差异](docs/PORTING.md)、[性能测量](docs/PERFORMANCE.md)和[逐项复查记录](docs/ITERATIONS.md)。

## 启动

安装 Rust stable 和 [Tauri 桌面构建依赖](https://v2.tauri.app/start/prerequisites/)，然后运行

```sh
git clone https://github.com/L1angYun/miuix-rs.git
cd miuix-rs
cargo run --release --locked -p miuix-desktop
```

要把组件放进自己的 Tauri 应用，可先运行 [中文设置窗口](desktop/examples/native.rs)或[玻璃面板](desktop/examples/glass.rs)。接入时关闭默认的 `demo` 功能，在原来的 `setup` 中调用 `NativeWindow::attach`。[接入指南](docs/TAURI.md)提供依赖配置、重绘和原生弹层示例。

```sh
cargo run --release --locked -p miuix-desktop --example native
cargo run --release --locked -p miuix-desktop --example glass
```

完整示例默认打开 Home。底部依次为 Home、Icon、Color、TextStyle、Settings。按住悬浮栏横向拖动可以预览选中项，松开切换。进入 Settings，关闭 Use FloatingNavigationBar 可切换到贴底导航。FloatingNavigationBar Style 可在 Glass 和 Original 之间切换。宽屏使用侧栏，窗口宽度达到 1200 个逻辑像素时默认展开。

主题设置支持动态配色，可选择种子色和调色板风格。首页向下滚动可打开各组件示例。图标页支持搜索、字重调节、预览和复制。桌面示例优先读取 `MIUIX_FONT` 指定的 TTF 或 TTC 文件。未指定或读取失败时，Windows 先尝试 `MiSans-Medium.ttf`，再尝试微软雅黑和黑体。macOS 和 Linux 从预设路径查找中文字体。若均无法读取，保留 egui 默认字体，中文可能缺字。仓库不分发字体。[MiSans 对照实验](docs/FONTS.md)分别测量控件、底栏标签和图标区域。

| 示例参数 | 用途 |
| --- | --- |
| `--dark` | 深色启动 |
| `--fixed-theme` | 关闭跟随系统，配合 `--dark` 固定明暗选择 |
| `--rail=original`、`--rail=glass` | 设置宽屏侧栏样式 |
| `--custom-caption` | 使用 Miuix 标题栏和拖动、缩放、最小化、最大化、还原及关闭按钮。默认使用系统窗框 |
| `--two-windows` | 另开原生 Color 子窗口，可与自绘标题栏同时使用 |
| `--page=0` 到 `--page=6` | 五个主页面、主题设置、关于 |
| `--route=Preferences` | 直接打开偏好组件演示，同样可用 Slider、Dialog、BottomSheet 等 |
| `"--route=Glass Component"` | 玻璃材质、搜索、四组标签、操作栏、弹出菜单和嵌套对话框 |
| `--route=ColorPicker` | HSV、OkHSV、OkLab 和 OkLch 通道编辑与色码复制 |
| `--route=ColorPalette` | 可调行列数的色板和透明度滑块 |
| `--gallery` | 中文桌面组件预览 |
| `--snapshot home.png --readme` | 以 README 截图尺寸输出首页，不模拟 Android 系统栏 |
| `--snapshot wide.png --wide` | 宽屏布局 |
| `--bar=docked`、`--bar=original`、`--bar=glass` | 窄屏下使用贴底、原版悬浮、玻璃悬浮导航，可加 `--badges` 显示徽标 |
| `--route="Navigation test"` | 直接体验连续推入、组件展开、手势返回和长文本布局 |
| `--route=Dialog` | 体验普通、宽版、居中和玻璃对话框，支持窗口内叠层及独立窗口 |
| `--bar-snapshots bar-frames` | 实际点按三种底栏，保存从 Home 切至 Icon 再返回的 42 张明暗过程图。[离线查看](docs/PORTING.md#复现) |
| `--bar-visibility visibility` | 保存隐藏、重新显示和切换底栏样式时的 60 张过程图。[离线查看](docs/PORTING.md#复现) |
| `--action-snapshots action-frames` | [悬浮底栏尾部按钮](docs/PORTING.md#悬浮底栏尾部按钮)随标签选择收起、恢复并进入搜索的 32 张过程图 |
| `--dialog-snapshots dialogs` | 采集手机、横屏和宽屏下 72 张[对话框过程图](docs/PORTING.md#对话框) |
| `--menu-snapshots menus` | 按实际点击顺序保存 34 张明暗主题普通和级联菜单过程图，[离线浏览方法](docs/PORTING.md#复现) |
| `--transition-snapshots transitions` | 用指针点击和 Escape 返回，保存浅、深色下 32 张导航过程截图 |
| `--viewport=720x1563@1.75` | 指定 `--snapshot` 或 `--snapshots` 的物理像素尺寸与缩放倍数 |
| `--snapshot-time=2.55` | 从启动起按 60 Hz 推进到指定秒数再截图。允许 0 到 60 秒，默认 0.05 秒 |
| `--snapshots captures` | 输出七个页面的深浅色冷启动截图 |
| `--snapshots switched --switch-theme` | 保留页面，切换系统主题后截图。可用[离线对比工具](docs/PORTING.md#复现)同时查看两套结果 |

<p>
  <img src="docs/glass.png" alt="玻璃组件示例" width="31%">
  <img src="docs/color-picker.png" alt="通道编辑器" width="31%">
  <img src="docs/color-palette.png" alt="可调色板" width="31%">
</p>

在 Preferences 按 End 跳到图标菜单。点击 Window Cascading Menu 右侧的三点，再点 Sort by，可在独立的 Tauri 弹层窗口中逐级选择或返回。参见[菜单过程图](docs/PORTING.md#偏好选择和级联菜单)和[偏好组件清单](docs/PREFERENCES.md)。

## 组件库

```toml
[dependencies]
miuix = { git = "https://github.com/L1angYun/miuix-rs.git" }
```

需要无障碍树时启用默认关闭的 `accesskit` 功能：

```toml
miuix = { git = "https://github.com/L1angYun/miuix-rs.git", features = ["accesskit"] }
```

自带 `miuix-desktop` 宿主已启用该功能，Windows 下会为每个原生窗口惰性注册 UI Automation。外部 egui 宿主需启用此功能并调用 `ctx.enable_accesskit()`，把平台动作作为 `Event::AccessKitActionRequest` 送回，并转发每帧的 `PlatformOutput::accesskit_update`。未启用功能时不创建无障碍树。

首帧前，参照[离屏示例](examples/host_theme.rs)将中文字体加入 `egui::FontFamily::Proportional` 字体栈并调用 `ctx.set_fonts(...)`。若注册了独立的[字重字体栈](docs/FONTS.md#字体与字号)，也要为这些栈配置中文回退。每帧在 `ctx.run(...)` 回调中调用 `settings`。本例固定为浅色，跟随系统时请在创建面板前改用 [ThemeController::apply](docs/COVERAGE.md#翻页与主题)。昵称和开关状态由应用保存。

```rust
use miuix::{Card, Palette, SwitchPreference, TextFieldPreference, egui};

fn settings(ctx: &egui::Context, enabled: &mut bool, name: &mut String) {
    Palette::LIGHT.apply(ctx);
    egui::CentralPanel::default().show(ctx, |ui| {
        Card::new().show(ui, |ui| {
            ui.add(TextFieldPreference::new("昵称", name).placeholder("请输入昵称"));
            ui.add(SwitchPreference::new("通知", enabled).summary("接收应用消息"));
        });
    });
}
```

升级时，`Text::new` 默认读取 `TextStyles::of(ui).main`。`TextStyle` 只设置字号、字重和行高。普通文字优先用 `.color(...)` 或 `.color_producer(...)`，其次用 `.style_color(...)`，都未指定时继承内容色。要让一组文字和图标共用颜色，可在容器内调用 `with_content_color`。

在上面的面板中调用 `preview(ui)`，只有卡片使用深色配色和放大的正文。`Colors::scope` 保留父级的主题模式与内容色，由 `Card` 绘制底色并提供配套的前景色。若要同时切换模式和默认内容色，改用 `ThemeController::scope`。这两种作用域本身都不绘制背景。

```rust
fn preview(ui: &mut miuix::egui::Ui) {
    use miuix::typography::{TextStyle, TextStyles};
    use miuix::{Card, Colors, Text};

    let mut styles = TextStyles::of(ui);
    styles.main = TextStyle::new(18.0).medium().line_height(1.3);
    styles.scope(ui, |ui| {
        Colors::fixed(true).scope(ui, |ui| {
            Card::new().show(ui, |ui| {
                ui.add(Text::new("夜间模式"));
                ui.add(Text::new("每天 22:00 开启").style(TextStyles::of(ui).footnote1));
            });
        });
    });
    ui.add(Text::new("其他设置"));
}
```

[组件库](src/lib.rs)可在其他 egui 宿主中使用。[LayerBackdrop](src/backdrop.rs) 可以记录子树并在同帧采样，[GlassEffect](src/glass_effect.rs) 支持材质和内容混合回调。也可以通过 `backdrop_texture` 提供屏幕空间纹理。Tauri 示例的[渲染器](desktop/src/gpu.rs)提供实时背景捕获与模糊，相关纹理标识仅在这个宿主内有效。软件路径对外部纹理和自定义绘制回调有额外限制，见[移植范围](docs/COVERAGE.md)。

以下示例可以在自己的 egui 宿主中使用。

- [可变图标](docs/SYMBOLS.md)演示按名称查找、设置字重和在从右向左的布局中显示返回按钮。
- [数字选择器](docs/NUMBER_PICKER.md)涵盖双向绑定、受控值与拒绝请求。
- [导航](docs/NAVIGATION.md)展示转场与返回手势。
- [弹层](docs/OVERLAYS.md)说明对话框、面板和菜单的生命周期。
- [玻璃材质](docs/MATERIALS.md)说明背景采样、着色器参数和重建设备时的处理。
- [基础能力](docs/FOUNDATIONS.md)和[其余公开声明](docs/ADDITIONAL.md)列出主题、平台和宿主接口的差异。

## 验证

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --locked -p miuix-desktop -- --ignored --test-threads=1
cargo run --locked -p miuix-desktop -- --smoke-test
cargo run --locked -p miuix-desktop -- --smoke-test --two-windows --custom-caption
```

后三条需要本机图形适配器，窗口测试还需要图形桌面。双窗测试要求两个窗口分别渲染三帧，再关闭子窗口，主窗口渲染第四帧。Windows GitHub Actions 运行前三条。

Windows 的 AccessKit 桥接另用独立 Tauri 示例验证：`python tools/test-accessibility.py --repeat 3`。需要 Python 3.11+、本机 Cargo 缓存和可用的原生图形适配器；脚本创建隐藏窗口检查 UI Automation 暴露的名称、调用、焦点、编辑角色和值。`--check-only` 只构建该示例而不创建窗口。受保护通道无法观测时退出码为 4，不算通过。

920 个符号已随仓库提供。维护[符号导入器](tools/import-symbols.mjs)时，可按[本地核对](docs/SYMBOLS.md#本地核对)单独运行 Node.js 测试。

Windows 桌面示例通过 [IMM 适配层](desktop/ime-win32)接收预编辑和提交，并向系统报告光标位置。窗口无法挂接适配层时，仍可通过 Tao 接收最终提交。自建 egui 宿主请参照 [RawInput 事件与焦点处理](docs/PORTING.md#窗口和输入)。

## 许可

About → Third Party Licenses 按 Windows x64 默认构建列出依赖名称、版本和 Cargo 声明的许可证。可用 `python tools/generate-licenses.py --check` 在已缓存依赖的环境中复核。[启动图标的来源和许可](desktop/assets/logo.NOTICE)随仓库保留。

本项目使用 [GNU GPL v3.0 only](LICENSE)，独立于小米和上游维护者。上游采用 [Apache License 2.0](licenses/Apache-2.0.txt)。图标数据、示例资源和改写来源见 [NOTICE](NOTICE)。
