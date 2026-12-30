# 在 Tauri 原生窗口中使用 WGSL 画刷

在仓库根目录运行 `cargo run --locked -p miuix-desktop --example runtime_shader`。拖动[双色壁纸示例](../desktop/examples/runtime_shader.rs)的滑块，左半边保留原图，右半边改变着色强度。

示例需要默认的 `demo` 功能。在[已有应用](TAURI.md)中可设 `default-features = false`，从 `miuix_tauri` 导入 [`RuntimeShader`、`ShaderBrush` 和 `ShaderError`](../desktop/src/shader.rs)。单独构建库可运行 `cargo build --locked -p miuix-desktop --lib --no-default-features`。

## 从创建到绘制

1. 在应用的 `setup` 中调用一次 `RuntimeShader::new(source)?`。它在 CPU 上校验可信的 WGSL。定义 `fn shade(uv: vec2f) -> vec4f`，省略顶点和片元入口，不使用 `override`。
2. 绑定图片和参数后调用 `shader.as_brush()?`，得到不可变快照。内容不变时可跨帧复用。滑块改变后用 `shader.set_float("amount", [amount])` 更新参数，再取新快照。旧画刷不受影响。
3. 在 `NativeWindow::attach` 的绘制回调中调用 `brush.paint(ui.painter(), rect)`。首次绘制可见区域时才创建 GPU 管线。如果矩形完全被裁掉或 `Painter` 的不透明度为零，调用会跳过绘制并返回成功。

`RuntimeShader::is_supported(ctx)` 检查当前上下文是否连接到有效的原生渲染器。请在绘制回调中查询，`NativeWindow::configure` 执行时设备尚未安装。Miuix 窗口与其原生弹层共享渲染器。该窗口销毁或设备丢失后，旧上下文无法再通过此检查。

## 绑定、尺寸与颜色

资源统一使用 `@group(0)`，每个 `@binding` 取 0 至 30 中不同的编号。宿主保留 31 和 `miuix_rt_` 名称前缀。

| 资源 | 写法与限制 |
| --- | --- |
| uniform | 最多 11 个绑定，每个最多 16 KiB，初值为零。`set_float` 和 `set_int` 分别接收 `f32` 和 `i32`。标量传 `[值]`，二至四维向量和符合 WGSL 布局的定长数组按分量展平。结构体字段名须唯一，传 `"amount"`，省去 `style.`。 |
| 纹理 | 最多 16 个 `texture_2d<f32>`，每个都要按变量名绑定图片、背景或子画刷。`set_image` 接收 `egui::ColorImage`，复用同一个 `Arc` 可命中上传缓存。可声明一个 `sampler`，宿主提供线性过滤和边缘钳制。 |
| 子画刷 | [`set_input_shader("layer", &child, [宽, 高])`](../desktop/src/gpu/shader_tests.rs) 使用物理像素，宽高须为正且不超过设备纹理上限，最多嵌套 16 层。 |

`paint` 的矩形使用 egui 逻辑点。若子画刷要匹配 200 × 80 点的区域，且 `ctx.pixels_per_point()` 为 1.5，传入 `[300, 120]`。跨屏缩放时重新计算。UV 从原矩形左上角的 `(0, 0)` 到右下角的 `(1, 1)`，裁剪不会拉伸图案。

图片、`set_color` 写入的 `vec4f` 和返回值均使用预乘 Alpha 的 sRGB。示例在 Alpha 大于零时先将 RGB 除以 Alpha 计算亮度，再给着色结果乘回原 Alpha。

## 把当前背景交给 WGSL

从仓库根目录运行[折射透镜示例](../desktop/examples/backdrop_shader.rs)。第一条命令只校验两段 WGSL，第二条打开原生窗口。把指针移过文字，圆形透镜会跟随指针放大背景。

```sh
cargo run --locked -p miuix-desktop --no-default-features --example backdrop_shader
cargo run --locked -p miuix-desktop --example backdrop_shader
```

示例用 `LayerBackdrop::record` 绘制并录制背景。在同一轮 egui 绘制中，录制完成后调用下列函数，最后再画前景。`lens` 和 `finish` 分别由示例的 `LENS` 和 `FINISH` 创建，可跨帧复用。每轮重新捕获背景，保持消费层变换不变直到本轮结束。

```rust
use miuix_tauri::{
    RuntimeShader, ShaderError, egui,
    miuix::{BackdropEffects, LayerBackdrop},
    shader::BackdropInput,
};

fn draw_lens(
    ui: &egui::Ui,
    panel: egui::Rect,
    source: &LayerBackdrop,
    effects: &BackdropEffects,
    lens: &mut RuntimeShader,
    finish: &mut RuntimeShader,
) -> Result<(), ShaderError> {
    let Some(input) = BackdropInput::capture(ui, source, panel, effects, |_| None) else {
        return Ok(());
    };
    lens.set_float("tile", input.surface_uv())?;
    finish.set_float("tile", input.surface_uv())?;
    lens.with_backdrop("page", &input)?
        .then("lens", finish)?
        .paint()
}
```

`capture` 在 CPU 上渲染背景和内建滤镜。图形和文字可直接录制。使用外部图片时，把 `|_| None` 换成按 `TextureId` 返回 `Option<&egui::ColorImage>` 的函数。可见绘制回调、缺失的图片或不可用的录制会使捕获返回 `None`，上例保留原背景。

`with_backdrop` 把背景绑定到第一段 WGSL 的 `page`，`then` 把放大后的结果交给第二段的 `lens` 绘制边缘。两段都在 GPU 上执行。`uv` 覆盖实际输入图像，`tile.xy + uv * tile.zw` 才是完整面板中的位置。用后者计算透镜中心，面板部分被裁掉时中心仍然不动。

已有本轮的 `BackdropRegion` 时可用 [`BackdropInput::from_region`](../desktop/src/shader/backdrop.rs)。分块数据可用 [`from_tiles`](../desktop/src/shader/backdrop/tiles.rs)，按从上到下、每行从左到右的顺序提交对齐物理像素的区域，完整覆盖面板、画笔裁剪框与屏幕的交集，不留空隙、不重叠。

**设备限制**　分块会写入同一张纹理，允许着色器跨块采样。合并后的宽高均不能超过设备纹理边长上限，可用 `miuix_tauri::miuix::RenderCapabilities::current(ctx).map(|c| c.max_texture_side)` 查询。嵌套处理还会占用同尺寸的中间纹理，尺寸合规也可能耗尽显存。

## 处理错误

初始化时可用 `?` 传播 `Source`（源码或布局）、`Uniform`（字段、类型或长度）和 `Input`（纹理或尺寸）错误。`from_tiles` 在接收分块时就会上传，需处理返回的错误。即使支持性检查通过，也要处理 `paint` 返回的错误。遇到 `Unavailable` 或 `Backend` 可改画纯色并记录错误。`NativeWindow::on_error` 处理宿主渲染失败，画刷调用返回的错误由调用方处理。
