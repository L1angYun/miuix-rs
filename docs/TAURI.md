# 把 Miuix 加进 Tauri 2

在现有应用的 `setup` 中调用一次 [`NativeWindow::attach`](../desktop/src/host/native.rs)，即可用 Rust 绘制一个原生窗口。应用仍持有事件循环、命令、插件、状态和退出策略。窗口内容由 egui 排版，wgpu 负责绘制。Miuix 不为内容创建 WebView，也不接管已有窗口。

## 运行示例

从本仓库根目录运行任一命令。示例使用仓库里的应用配置。第一次编译需要 [Tauri 桌面构建依赖](https://v2.tauri.app/start/prerequisites/) 和可用的图形适配器。

```sh
cargo run --locked -p miuix-desktop --example native
cargo run --locked -p miuix-desktop --example glass
cargo run --locked -p miuix-desktop --example runtime_shader
cargo run --locked -p miuix-desktop --example backdrop_shader
```

[设置窗口](../desktop/examples/native.rs)包括昵称输入框、通知开关和系统明暗主题。[玻璃面板](../desktop/examples/glass.rs)在彩色图形上叠加背景模糊，关闭开关即可观察差异。

[双色壁纸](../desktop/examples/runtime_shader.rs)用滑块调整右半张图片的着色强度。[折射透镜](../desktop/examples/backdrop_shader.rs)用两段 WGSL 放大指针下的背景并绘制透镜边缘。示例窗口依赖默认的 `demo` 功能，关闭默认功能后仍可在自己的应用中使用 [WGSL 画刷](SHADERS.md)。在绘制回调中查询 `RuntimeShader::is_supported(ctx)`，`configure` 执行时渲染器尚未就绪。

## 在已有项目中使用

保留 Tauri 应用自己的配置、图标、构建脚本和入口。在应用的 Rust 包中加入依赖。仓库包名为 `miuix-desktop`，导入名为 `miuix_tauri`。仓库内的路径依赖可替换成下面的 Git 依赖。提交应用自己的 `Cargo.lock` 固定选择的版本。

```toml
[dependencies]
tauri = "=2.13.1"
miuix_tauri = { package = "miuix-desktop", git = "https://github.com/L1angYun/miuix-rs", default-features = false }

[build-dependencies]
tauri-build = "=2.8.1"
```

库使用 [Tauri 的 Wry 事件扩展](https://docs.rs/tauri/2.13.1/tauri/struct.App.html#method.wry_plugin)和[原生窗口构造器](https://docs.rs/tauri/2.13.1/tauri/window/struct.WindowBuilder.html)。这两个入口依赖未稳定的接口，故当前锁定 Tauri 和运行时版本。`default-features = false` 关闭示例页面、截图工具和示例的 Tauri 资源构建步骤。宿主的 `build.rs` 仍调用 `tauri_build::build()`。

下面的函数可以直接从已有的 `setup` 调用。纯原生程序可使用 `tauri::Builder::default().setup(add_settings).run(tauri::generate_context!())`，并在 `tauri.conf.json` 中设置 `"app": { "windows": [] }`。混合应用可以保留原有的窗口列表。

```rust
use miuix_tauri::{
    NativeWindow, egui,
    miuix::{Card, SwitchPreference, ThemeController},
    tauri,
};

fn add_settings(app: &mut tauri::App) -> miuix_tauri::Result<()> {
    let mut enabled = true;
    let mut enlarged = true;
    NativeWindow::new("通知设置")
        .inner_size(420., 300.)
        .configure(|ctx| NativeWindow::request_zoom(ctx, 1.25))
        .attach(app, move |ctx, _window| {
            ThemeController::default().apply(ctx);
            egui::CentralPanel::default().show(ctx, |ui| {
                Card::new().show(ui, |ui| {
                    ui.add(SwitchPreference::new("消息通知", &mut enabled));
                    if ui
                        .add(SwitchPreference::new("放大界面", &mut enlarged))
                        .changed()
                    {
                        NativeWindow::request_zoom(ctx, if enlarged { 1.25 } else { 1.0 });
                    }
                });
            });
        })?;
    Ok(())
}
```

## 窗口和输入

- 一次应用运行只可安装一个宿主。预留 `miuix` 和 `miuix-popup` 两个窗口名。前者是返回的带系统窗框的主窗口，后者只在原生弹层需要呈现时显示。两者共享一个 egui 上下文。安装前会拒绝非法尺寸和重名窗口。关闭后不能再次挂载，频繁打开的设置窗口可改为隐藏和显示。
- 绘制回调在事件线程上运行。锁定的模型应先复制出当前视图需要的数据。文件处理、网络访问等耗时工作放在后台。不要在绘制中创建其他窗口、运行第二个事件循环或替换 egui 的重绘回调。
- 在第一帧前用 `configure` 设置 egui。`system_fonts(true)` 默认开启，优先查找 `MIUIX_FONT`。要安装自己的字体，可设置 `system_fonts(false)` 并在 `configure` 中调用 `ctx.set_fonts(...)`。详见[字体选择与实测](FONTS.md)。
- 在 `configure` 中用 `NativeWindow::request_zoom(ctx, 1.25)` 设置首帧倍率，运行中用同一接口调整。宿主在下一批输入前应用最后一次有效请求，若鼠标按键或触点仍按下，则等释放后再切换。倍率须为有限正数，`1.0` 恢复系统缩放。`inner_size` 始终使用 Tauri 逻辑像素。不要混用 `ctx.set_zoom_factor`，以免首帧指针和画面倍率不一致。参见[缩放与弹层检查](../tools/native-window-wake.rs)。
- 文字复制、粘贴、鼠标光标、键盘和 Windows 输入法由原生宿主处理。打开外链需要应用自己处理。画面内容使用的是 egui 控件。调用 Tauri 的 HTML 或 CSS 样式接口不会改变它们。
- `attach` 将初始化错误返回给调用者。运行期间发生渲染错误时，宿主清理附加窗口并调用 `on_error`。如果该窗是应用最后一个窗口，Tauri 自身的退出策略仍然生效。

## 重绘与玻璃材质

后台更新可以使用已克隆的 `egui::Context` 调用 `request_repaint()` 或 `request_repaint_after(delay)`。也可以在事件循环启动后，从 `NativeWindow::waker(window)` 取得较轻的 [`NativeWake`](../desktop/src/host/external_repaint.rs)。它只持有弱引用，窗口销毁后请求自动失效。多个请求取较早的绘制期限。延迟表示请求下一帧的时机，不能用作精确定时器。

普通隐藏窗口会暂停渲染。直接从主线程调用窗口的 `show()` 或 `hide()` 后，再调用 `NativeWindow::refresh(&window)` 让宿主复查可见性。`visible(false).render_when_hidden(true)` 用于预热或离屏测试，此时仍按请求绘制，弹层也保持隐藏。

[玻璃示例](../desktop/examples/glass.rs)先画背景，再传入 `miuix_tauri::compositor::OVERLAY_GLASS`。这类纹理标记由本渲染器解释，只能采样当前帧中更早绘制的内容。程序可以用 `RenderCapabilities::current(ctx)` 和 `can_capture` 检查物理窗口尺寸。未提供可用的纹理时，保留组件的实体底色。更多内容见[材质与回退](MATERIALS.md)。

## 验证接入

在仓库根目录运行。先用工作区命令下载依赖，然后使用 Python 3.11 或更新版本构建独立消费者。脚本只从本机 Cargo 缓存解析依赖。

```sh
cargo test --locked --workspace
cargo test --locked -p miuix-desktop --no-default-features
python -B -X utf8 tools/test-native-window.py --check-only
python -B -X utf8 tools/test-native-window.py --repeat 3
```

[`--check-only`](../tools/test-native-window.py) 在新的 Tauri 项目中编译检查本页 Rust 片段、`native`、`glass` 和四个测试，不需要桌面会话。[SDK 接入示例](../tools/native-window-consumer.rs)展示如何保留已有的 `main` 窗口并挂载 Miuix。文件中的画刷片段只做编译检查，脚本不会运行双色壁纸示例。

去掉该参数后，脚本还会运行四个隐藏窗口测试，需要图形适配器和桌面会话。它们分别检查[非法参数与重名窗口](../tools/native-window-reject.rs)、[宿主状态与退出策略](../tools/native-window-consumer.rs)、[后台唤醒及隐藏弹层](../tools/native-window-wake.rs)和[附加窗口销毁后的主窗口关闭策略](../tools/native-window-retire.rs)。测试不会启动浏览器。

B24 在 Windows 上用独立应用复跑两次，四项隐藏测试每次都通过。两次后台线程的立即请求均在同一毫秒内观测到，900 毫秒的延时请求分别在 886 和 885 毫秒观测到。提前量包含既有帧调度的补偿。该接口适合唤醒界面，精确定时应由应用的时钟控制。脚本对文档和两个示例只做编译检查，重复运行时只链接四个需要启动的程序。

## Windows 前台手动检查

在仓库根目录依次运行下列程序。隐藏测试无法确认真实焦点、候选框位置和触控板手感。记录系统版本、两屏缩放比例、触控板型号和输入法，缺少设备的项目标为未测。

### 设置窗口

运行 `cargo run --locked -p miuix-desktop --example native`。[这个示例](../desktop/examples/native.rs)通过 `NativeWindow::attach` 打开设置窗口。它和 `glass` 都没有可操作的独立弹层入口。

- [ ] **中文输入法**　清空“昵称”，用微软拼音键入 `nihao`，确认候选框靠近插入点。按 Esc 取消后应仍为空。再输入并选中“你好”，切走再返回，文字只出现一次。把窗口拖至另一缩放比例的屏幕后重复。

### 主窗、弹层和 Color 子窗

运行 `cargo run --locked -p miuix-desktop -- --route=Preferences --two-windows`。完整演示由[桌面宿主](../desktop/src/host.rs)直接创建双窗，未调用 `NativeWindow::attach`。

- [ ] **实体触控板**　将指针放在 Preferences 长列表上，双指慢滑、快速滑动、抬手再反向滑动。检查列表跟随方向、停稳后不跳动，经过开关时不误触，Color 窗口不跟着滚动。
- [ ] **主窗与弹层**　在列表按 End，点 [Window Cascading Menu](../desktop/src/examples/preference_menus.rs) 右侧三点，再点 Sort by。按一次 Esc 应返回上级，再按一次收起。按 Home 应能滚回列表顶部。重新展开后用 Alt+Tab 切走，检查弹层不抢回焦点。
- [ ] **跨屏缩放**　收起菜单，把主窗从 100% 屏拖至 150% 屏再拖回，每次停稳后重开菜单。检查遮罩贴合主窗客户区、选项点击位置正确，原屏无残留。
- [ ] **多窗口**　关闭 Color 后确认主窗仍能滚动和打开菜单。重启双窗程序，先收起菜单再关主窗，检查 Color 与弹层均未残留。
