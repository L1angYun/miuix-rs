# 在自己的 egui 宿主中使用玻璃材质

只依赖 `miuix` 就能绘制 `GlassPanel::new().show(ui, |ui| ui.label("Downloads"))`。默认自动测量内容、绘制轮廓和阴影，缺少背景时使用主题表面色。库会复用轮廓和边光网格。它不会扫描之前的绘制命令或截取窗口。[Tauri 示例](../desktop/src/gpu.rs)能自动捕获指定面板背后的画面，靠的是该宿主自己的绘制标记和渲染阶段。其他应用不能照搬它的纹理 ID。

## 手动指定背景

已有模糊好的背景时，调用 `GlassPanel::new().backdrop_texture(id).show(ui, |ui| ui.label("Downloads"))` 即可。纹理的 UV 覆盖整个视口，允许降采样。使用当前 egui 渲染器注册的 ID，并让纹理存活至这一帧绘制完成。

没有现成纹理时，可用下面的函数在面板下画一块双色背景。应用在一次 egui 绘制中先记录背景，再尝试自己的渲染器，失败后使用库的内置软件材质。只用 egui 时，给每个面板保留一个初值为 `None` 的纹理槽，每帧调用 `panel(ui, &mut slot, |_| None)`。无需注册设备。

```rust
use miuix::{
    GlassDefaults, GlassEffect, GlassMaterial, LayerBackdrop, RenderCapabilities,
    StyledGlassMaterialRequest, egui,
};

pub fn panel(
    ui: &mut egui::Ui,
    slot: &mut Option<egui::TextureHandle>,
    render: impl FnOnce(StyledGlassMaterialRequest) -> Option<egui::TextureId>,
) {
    let (area, _) = ui.allocate_exact_size(egui::vec2(180., 80.), egui::Sense::hover());
    let source = LayerBackdrop::new(ui.id().with("swatch"));
    source.record(ui, area, |ui| {
        let mut left = area;
        left.max.x = area.center().x;
        let p = ui.painter();
        p.rect_filled(area, 0., egui::Color32::from_rgb(75, 130, 242));
        p.rect_filled(left, 0., egui::Color32::from_rgb(42, 206, 177));
    });
    let dark = ui.visuals().dark_mode;
    GlassEffect::new()
        .style(GlassDefaults::style(dark))
        .styled_material_with(GlassMaterial::pured_thin_glass(dark), |ui, styled| {
            let r = styled.request;
            let px = (r.screen_rect.size() * r.pixels_per_point).round();
            let size = [px.x as u32, px.y as u32];
            RenderCapabilities::current(ui.ctx())
                .filter(|caps| caps.can_capture(size))
                .and_then(|_| render(styled))
                .or_else(|| styled.texture(ui, &source, slot))
        })
        .paint(ui, area.shrink(12.));
}
```

这里的优先顺序由应用选择。`render` 使用宿主自己的背景源，返回包含样式、着色和透明度的屏幕空间纹理。库仍会画轮廓和边光。若两条路径都返回 `None`，组件会使用预先传入的背景或主题色。只需软件材质时，可以将整个 `styled_material_with(...)` 换成 `software_backdrop(&source, GlassMaterial::pured_thin_glass(dark), slot)`。

- 每次绘制都要在同一视口重新录制。多个面板可以共用一次录制，多个独立来源要使用不同的稳定 ID。
- [软件材质](../src/glass_effect/request.rs)可复用未变的录制和参数对应的纹理。应用不要改写槽中的纹理，清空槽可强制刷新。软件路径能读取字体图集，其他图片用 `styled.sample_with` 提供 CPU 图像。自定义绘制回调不能直接重放。
- `RenderCapabilities::current` 只返回宿主上报的能力。`can_capture` 检查格式能力与物理尺寸，不保证分配成功，也不会创建背景。

## 在 NativeWindow 中裁剪自绘回调

普通网格可以随 `SquircleSurface::show` 裁剪。已有 wgpu 回调需要连续圆角时，预乘 SrcOver 管线可选用 `compositor::paint_squircle_src_over`。依赖页面原色的回调应保留直绘。参见[自绘预览示例与父层裁剪限制](SQUIRCLE.md)。

## 在 wgpu 25 中缓存着色器管线

`MATERIAL_WGSL` 是可拼接的函数源码，提供轮廓距离、梯度和边光等计算。入口、绑定、绘制和背景捕获由应用实现。下面复用[现有色块示例](../examples/material_wgsl.rs)的完整入口，演示如何缓存可直接绘制的管线。色块用于单独预览材质，不能当作上面面板的全屏背景。

在仓库根目录用 Bash 或 PowerShell 7.4 及以上版本执行，保留原始字节。将两个文件复制到应用的 Rust 模块旁，在应用依赖中加入 `wgpu = "25"`。

```sh
cargo run --locked --quiet --example material_wgsl > swatch.wgsl
cargo run --locked --quiet --example material_wgsl -- --profile > profile.bin
```

```rust
use miuix::{RenderDevice, RuntimeShaderCache};
use std::sync::Arc;
use wgpu::{self as w, util::DeviceExt};

pub type SwatchCache = RuntimeShaderCache<(), (w::RenderPipeline, w::BindGroup)>;

pub fn draw_swatch(
    pass: &mut w::RenderPass<'_>,
    gpu: &w::Device,
    generation: &Arc<RenderDevice>,
    cache: &mut SwatchCache,
) -> Option<()> {
    let (pipeline, group) = cache.get_or_compile(generation, (), |_| {
        let shader = gpu.create_shader_module(w::include_wgsl!("swatch.wgsl"));
        let pipeline = gpu.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some("swatch"),
            layout: None,
            vertex: w::VertexState {
                module: &shader,
                entry_point: Some("triangle"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(w::FragmentState {
                module: &shader,
                entry_point: Some("swatch"),
                targets: &[Some(w::TextureFormat::Rgba8Unorm.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            depth_stencil: None,
            multiview: None,
            cache: None,
        });
        let bytes: &[u8; 96] = include_bytes!("profile.bin");
        let uniform = gpu.create_buffer_init(&w::util::BufferInitDescriptor {
            label: None,
            contents: bytes,
            usage: w::BufferUsages::UNIFORM,
        });
        let group = gpu.create_bind_group(&w::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[w::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        (pipeline, group)
    })?;
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
    Some(())
}
```

在宿主中保存 `SwatchCache::new(std::num::NonZeroUsize::MIN)`。每次提供一个 180 × 72 物理像素、单采样、无深度附件的 `Rgba8Unorm` 渲染通道。宿主结束通道并提交命令。此例只用一份固定源码、固定格式和固定的 96 字节轮廓参数，因此使用单槽缓存并保留绑定组。实际应用若改变格式、入口、编译选项或源码，应将这些差异放入管线键。动态参数和随窗口变化的纹理绑定单独更新。轮廓参数来自 `GlassSilhouette::shader_uniforms` 的六行，与 `GlassMaterial::shader_uniforms` 的四行调色参数不同。

## 在玻璃面板后绘制阴影

[Rust 示例](../examples/material_wgsl.rs)还可以生成阴影参数。运行 `cargo run --locked --quiet --example material_wgsl -- --shadow > shadow.bin`，得到 32 字节的小端浮点数据。保留原来的 `profile.bin`，将 `shadow.bin` 作为另一组参数。两者都按每逻辑点 1.5 个层像素计算。

`GlassShadow::shader_uniforms(density, alpha)` 返回两行 `vec4f`。第一行依次是水平偏移、垂直偏移、延伸距离和分散度。前三项已乘以 `density / 3`，只有延伸距离最低为 1 像素。第二行是未预乘的 sRGB 和有效透明度，后者已经包含颜色自身的透明度和限制在 0 到 1 之间的 `alpha`。输入非有限、密度非正或长度溢出时返回 `None`，跳过阴影即可。

将下面的片元入口追加到 `swatch.wgsl`，使用 `triangle` 和 `cast_shadow` 单独绘制阴影。沿用组 0 的绑定 0 传入轮廓，绑定 1 传入阴影。示例的 `REGULAR` 参数为 `(0, 1, 32, 0.5)`，所以 180 × 72 面板的阴影区域从相对面板左上角的 `(-32, -31)` 开始，大小为 244 × 136 像素。

```wgsl
@group(0) @binding(1) var<uniform> shadow_rows: array<vec4f, 2>;

@fragment
fn cast_shadow(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let params = shadow_rows[0];
    let local = p.xy + params.xy - vec2f(params.z);
    return miuix_glass_shadow(local, profile, params, shadow_rows[1]);
}
```

这里的 `p.xy` 从阴影纹理左上角起算。`local` 必须相对原面板左上角，直接在窗口绘制时改用片元位置减去面板原点。着色器会自行减去偏移量，并在衰减后预乘 RGB。将结果按预乘透明度从后向前合成，源因子用 `One`，目标因子用 `OneMinusSrcAlpha`，再绘制玻璃面板。不要再次乘透明度。

## 窗口和设备的生命周期

1. 创建设备后，用实际能力构造 `let generation = RenderDevice::new(caps);`。设备所有者长期持有这个 `Arc`，在构建 UI 前调用 `generation.install(ctx)`。上下文只持弱引用。即使能绘制色块，若宿主没有背景捕获通道，也应将 `filtered_backdrop` 设为 `false`。参见[格式探测](../desktop/src/gpu/capabilities.rs)。
2. 仅窗口大小或缩放变化时，沿用设备和兼容的管线，按需重建尺寸相关的纹理与绑定。新窗口若共享同一设备和能力，可对新上下文再次调用 `install`。只拆除一个窗口时，用 `RenderCapabilities::clear(old_ctx)` 注销它自己的报告。复用同一上下文时直接安装新报告，避免迟到的清理删掉新报告。
3. 真正丢失设备时，在[设备丢失回调](../desktop/src/gpu.rs)中对旧代调用 `generation.invalidate()`。在渲染线程停止提交旧帧，重建渲染器、纹理和绑定。即使新设备参数完全相同，也要创建并安装新的 `RenderDevice`。每个活跃设备使用独立缓存。[管线缓存](../src/material/shader_cache.rs)会在下次访问时淘汰旧代条目，主动调用 `cache.clear()` 可以立即释放缓存持有的句柄。外部克隆、已借出的资源和设备恢复仍由宿主负责。
