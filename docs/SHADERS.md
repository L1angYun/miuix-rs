# 在 Tauri 原生窗口中使用 WGSL 画刷

在[已有的 Tauri 应用](TAURI.md)中，即使设置 `default-features = false`，也可从 `miuix_tauri` 导入 [`RuntimeShader`、`ShaderBrush` 和 `ShaderError`](../desktop/src/shader.rs)。仓库示例用默认的 `demo` 功能启动独立窗口。

## 选择创建方式

只使用可信的 WGSL。定义 `fn shade(uv: vec2f) -> vec4f`，由宿主补齐顶点和片元入口。不要声明其他入口或使用 `override`。

| 使用场景 | 入口 | 调用时机 |
| --- | --- | --- |
| 应用自己保存一个着色器 | `RuntimeShader::new(source)?` | 在 `setup` 中创建一次。每次调用都在 CPU 上校验源码，无需设备。 |
| 多个控件或多帧共用一段源码 | [`RuntimeShader::cached(ui, source.clone())?`](../desktop/src/shader/render/local.rs) | 在 `NativeWindow::attach` 的绘制回调中调用。复用已校验的程序，每次取得独立的参数和纹理槽。 |

两种方式都先设置参数、绑定输入，再用 `shader.as_brush()?` 取得不可变快照。内容不变时可跨帧复用快照。修改参数后要取新快照，旧画刷仍持有原来的值和输入。

绘制时调用 `brush.paint(ui.painter(), rect)?`。普通图片上传和 GPU 管线创建推迟到首次可见绘制。矩形坐标必须是有限值。矩形完全被裁掉或画笔不透明度为零时，`paint` 跳过绘制并返回 `Ok(())`。

在仓库根目录运行 `cargo run --locked -p miuix-desktop --example runtime_shader`，可查看[双色壁纸](../desktop/examples/runtime_shader.rs)如何保存一个着色器。拖动滑块会更新 `amount` 参数，左半边保留原图，右半边改变着色强度。

## 让两个面板共用着色器

从仓库根目录运行[山间日色示例](../desktop/examples/scoped_shader.rs)。第一条命令在 CPU 上校验内置 WGSL 和两组参数。第二条打开原生窗口。拖动“晨光”下方的滑块，只有这幅画里的太阳会移动。缩窄窗口后，两幅画改为上下排列。

```sh
cargo run --locked -p miuix-desktop --no-default-features --example scoped_shader
cargo run --locked -p miuix-desktop --example scoped_shader
```

下面把两个面板简化为两条渐变色带。在 `setup` 中只调用一次 `let draw = make_swatches();`，把 `draw` 移入窗口的绘制回调。在 `CentralPanel::show` 内调用 `draw(ui)` 并处理返回的错误。

```rust
use miuix_tauri::{RuntimeShader, ShaderError, egui, miuix::LocalRuntimeShaderCache};
use std::sync::Arc;

pub fn make_swatches() -> impl Fn(&mut egui::Ui) -> Result<(), ShaderError> {
    let programs = LocalRuntimeShaderCache::<Arc<str>, RuntimeShader>::default();
    let source: Arc<str> = "
        @group(0) @binding(0) var<uniform> tint: vec4f;
        fn shade(uv: vec2f) -> vec4f { return tint * uv.x; }
    "
    .into();
    move |ui: &mut egui::Ui| {
        programs
            .scope(ui, |ui| {
                for tint in [egui::Color32::BLUE, egui::Color32::RED] {
                    let size = egui::vec2(ui.available_width(), 40.);
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    if rect.is_positive() && ui.is_rect_visible(rect) {
                        let mut shader = RuntimeShader::cached(ui, source.clone())?;
                        shader.set_color("tint", tint)?;
                        shader.as_brush()?.paint(ui.painter(), rect)?;
                    }
                }
                Ok(())
            })
            .inner
    }
}
```

`cached` 每次查找最近的 [`LocalRuntimeShaderCache<Arc<str>, RuntimeShader>`](../src/material/shader_cache/local.rs)。完整源码是键，复用 `Arc<str>` 可省去每帧复制文本的开销。两条色带各自设置 `tint`，颜色不进入缓存键。遇到缓存锁忙，`cached` 直接校验本次源码，不等待锁，也不写入缓存。

## 缓存与生命周期

| 资源 | 复用和释放 |
| --- | --- |
| 程序模板 | 省略 `scope` 时，同一 egui 上下文的各个视口共用默认缓存。显式缓存只影响 `scope` 内的子树，离开作用域后仍可复用。默认容量为 16 项，满时淘汰最久未使用的条目。 |
| GPU 管线 | [渲染器](../desktop/src/shader/render.rs)按设备代次、源码和输出格式复用，最多缓存 16 项。主窗口与原生弹层共享管线。换设备后按需重建。 |
| 普通图片 | 多次绑定同一个 `Arc<egui::ColorImage>` 可复用上传。渲染器最多常驻 32 项，像素预算合计 64 MiB。快照会持有图片。最后一个图片强引用释放后，渲染器在绘制轮次结束或上下文销毁时尝试清理过期条目。 |

同一个显式缓存只在共用设备的上下文之间共享。换设备后首次查表会丢弃上一代的模板。默认缓存随上下文释放，显式缓存随最后一个句柄释放。额外保存的句柄会延长缓存的生命周期。

要提前清空模板，可在移入绘制回调前保存 `let reset = programs.clone();`。需要清理时执行 `if let Some(mut cache) = reset.try_lock() { cache.clear(); }`。锁忙时本次不会清空。清空模板不影响已取得的画刷，也不清空渲染器的管线和图片。

## 绑定、尺寸与颜色

资源统一使用 `@group(0)`，每个 `@binding` 取 0 至 30 中不同的编号。宿主保留 31 和 `miuix_rt_` 名称前缀。

| 资源 | 写法与限制 |
| --- | --- |
| uniform | 最多 11 个绑定，每个最多 16 KiB，初值为零。`set_float` 和 `set_int` 分别接收 `f32` 和 `i32`。标量传 `[值]`，二至四维向量和符合 WGSL 布局的定长数组按分量展平。`set_color` 只写单个 `vec4f`，颜色数组用 `set_float`。 |
| 纹理 | 最多 16 个 `texture_2d<f32>`，每个都要按变量名绑定图片、背景或子画刷。`set_image` 接收 `egui::ColorImage` 或其 `Arc`。可声明一个 `sampler`，宿主提供线性过滤和边缘钳制。 |
| 子画刷 | [`set_input_shader("layer", &child, [宽, 高])`](../desktop/src/gpu/shader_tests.rs) 使用物理像素。绑定时宽高须为正，最多嵌套 16 层。可见绘制时还会检查整棵输入树是否超过当前设备的纹理边长上限。 |

设置结构体字段时传 `"amount"`，省去 `style.`。同一程序中的所有 uniform 绑定共用一组字段名。若两个绑定都含有 `tint` 字段，校验会返回 `ShaderError::Source`。不同程序可以各自使用 `tint`，类型也可以不同。

`paint` 的矩形使用 egui 逻辑点。若子画刷要匹配 200 × 80 点的区域，且 `ctx.pixels_per_point()` 为 1.5，传入 `[300, 120]`。跨屏缩放时重新计算。UV 从原矩形左上角的 `(0, 0)` 到右下角的 `(1, 1)`，裁剪不会拉伸图案。

图片、`set_color` 写入的 `vec4f` 和返回值均使用预乘 Alpha 的 sRGB。双色壁纸示例在 Alpha 大于零时先将 RGB 除以 Alpha 计算亮度，再给着色结果乘回原 Alpha。

## 把当前背景交给 WGSL

从仓库根目录运行[折射透镜示例](../desktop/examples/backdrop_shader.rs)。第一条命令只校验两段 WGSL，第二条打开原生窗口。把指针移过文字，圆形透镜会跟随指针放大背景。

```sh
cargo run --locked -p miuix-desktop --no-default-features --example backdrop_shader
cargo run --locked -p miuix-desktop --example backdrop_shader
```

示例用 `LayerBackdrop::record` 绘制并录制背景。在同一轮 egui 绘制中，录制完成后调用下列函数，最后再画前景。`lens` 和 `finish` 分别由示例的 `LENS` 和 `FINISH` 创建，可跨帧复用。`BackdropInput` 和由它生成的 `BackdropBrush` 只用于当前视口和本轮绘制。每轮重新捕获背景，保持绘制层变换不变直到本轮结束。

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

已有本轮的 `BackdropRegion` 时可用 [`BackdropInput::from_region`](../desktop/src/shader/backdrop.rs)。分块数据可用 [`from_tiles`](../desktop/src/shader/backdrop/tiles.rs)，按从上到下、每行从左到右的顺序提交对齐物理像素的区域，完整覆盖面板、画笔裁剪框与屏幕的交集，不留空隙、不重叠。`from_tiles` 接收分块时就会上传，可能在 `paint` 前返回错误。用 `?` 传播错误，遇到 `Ok(None)` 时跳过这次绘制。

**设备限制**　分块会写入同一张纹理，允许着色器跨块采样。合并后的宽高均不能超过设备纹理边长上限，可用 `miuix_tauri::miuix::RenderCapabilities::current(ctx).map(|c| c.max_texture_side)` 查询。嵌套处理还会占用同尺寸的中间纹理，尺寸合规也可能耗尽显存。

## 处理错误

**缓存只保存成功结果。** 源码校验或 GPU 管线编译失败时，[对应的缓存](../src/material/shader_cache.rs)不会记住错误，也不会为这次失败淘汰当前设备的有效条目。用相同源码再次调用会重试失败的步骤。`paint` 也可能在管线创建成功后失败，已成功的步骤仍可复用。

`RuntimeShader::is_supported(ctx)` 只检查当前上下文是否连接到有效的原生渲染器。`NativeWindow::configure` 执行时设备尚未安装。即使已有模板，`cached` 仍需要有效设备。请在绘制回调中查询，并处理每次调用返回的 `ShaderError`。

| 错误 | 处理方式 |
| --- | --- |
| `Source` | 检查 WGSL、绑定布局和重名字段。修正源码后重试。 |
| `Uniform` | 核对字段名、类型和分量数。 |
| `Input` | 检查纹理绑定、尺寸和嵌套深度。背景过期时重新捕获。 |
| `Unavailable` | 原生渲染器不可用时保留原图或画纯色。窗口销毁或设备丢失后，旧上下文不再支持画刷。 |
| `Backend` | 记录后端诊断，先用纯色回退。显存不足时避免立即再次上传大图。 |

[山间日色](../desktop/examples/scoped_shader.rs)把错误保存在应用自己的 `failure` 中，暂停调用画刷。用户点击“重试”后清除诊断并请求重绘，避免每帧重复执行失败的操作。`ShaderError` 标有 `#[non_exhaustive]`，在应用中用 `match` 时保留通配分支。`NativeWindow::on_error` 处理宿主渲染失败，画刷调用返回的错误由应用自行处理。

要验证关闭 SDK 的 `demo` 功能后仍能绘制，可按 [Tauri 接入检查](TAURI.md#验证接入)运行独立应用。[隐藏窗口测试](../tools/native-window-shader.rs)验证同名参数隔离、报错与回退绘制请求、跨帧复用和缓存释放，未读回回退画面的像素。`--check-only` 只做编译检查。
