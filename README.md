# miuix-rs

使用 Rust 移植 [Miuix](https://github.com/compose-miuix-ui/miuix)。组件库使用 egui，桌面示例用 Tauri 2 创建原生窗口，通过 wgpu 绘制。运行时不创建 WebView，无需 Node.js、Kotlin 或 JVM。

## 运行示例

在已安装 Rust stable 和 [Tauri 桌面构建依赖](https://v2.tauri.app/start/prerequisites/) 的机器上执行

```sh
git clone https://github.com/L1angYun/miuix-rs.git
cd miuix-rs
cargo run --locked -p miuix-desktop
```

程序使用本机中文字体，可通过环境变量 `MIUIX_FONT` 指定一个带中文字形的 TTF 或 TTC 文件。当前在 Windows x64 上验证。示例里的时间、亮度、消息等仅用于交互预览，不会更改系统设置。

## 在 egui 应用中使用

```toml
[dependencies]
egui = "0.32.3"
miuix = { git = "https://github.com/L1angYun/miuix-rs.git" }
```

```rust
use miuix::{Card, Palette, Preference, Switch};

fn setup(ctx: &egui::Context) {
    Palette::LIGHT.apply(ctx);
}

fn settings(ui: &mut egui::Ui, enabled: &mut bool) {
    Card::new().show(ui, |ui| {
        Preference::new("通知").summary("接收应用消息").show(ui, |ui| {
            ui.add(Switch::new(enabled));
        });
    });
}
```

## 架构和验证

- [组件库](src/lib.rs)可在其他 egui 宿主中独立使用。状态由调用方持有，弹簧按控件 ID 存放在 egui 上下文。
- [原生宿主](desktop/src/host.rs)用 Tauri 的 `WindowBuilder` 和 Wry 运行时插件处理单窗口事件。[输入适配](desktop/src/events.rs)处理 DPI、键盘、鼠标、触控和剪贴板。[渲染器](desktop/src/gpu.rs)用于窗口呈现和离屏快照。
- `wry_plugin` 为非稳定接口，示例固定 Tauri 及其运行时版本。Tao 当前提供输入法提交文本，尚未接入预编辑候选串。

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run --locked -p miuix-desktop -- --smoke-test
cargo run --locked -p miuix-desktop -- --snapshot light.png
cargo run --locked -p miuix-desktop -- --snapshot dark.png --dark
```

## 上游和许可

参考 [compose-miuix-ui/miuix @ 11f6898](https://github.com/compose-miuix-ui/miuix/tree/11f6898ce364ff38a8b5f4bfb0e0c3a66094aa06)。本仓库是独立的 Rust 移植，组件覆盖和视觉一致性仍在验证中。

本项目使用 [GNU GPL v3.0 only](LICENSE)。上游采用 [Apache License 2.0](licenses/Apache-2.0.txt)，来源和修改说明见 [NOTICE](NOTICE)。
