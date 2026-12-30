<!-- SPDX-License-Identifier: GPL-3.0-only -->

# 在 NativeWindow 中裁剪自绘回调

普通文字、图片和网格直接放进 [`SquircleSurface::show`](../src/theme/squircle_surface.rs) 即可。组件用 wgpu 自绘视频帧、图表或材质预览时，先看绘制管线的混合方式。

- **预乘 SrcOver** 可以用 [`compositor::paint_squircle_src_over`](../desktop/src/gpu/squircle.rs) 单独裁剪。回调画到透明纹理上，再按圆角轮廓合成到页面。管线可用 `wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING`。输出 RGB 应已乘上自身 alpha，画笔透明度由宿主另乘一次。
- **Replace、擦除或依赖目标颜色** 的回调继续用 `ui.painter().add(callback)` 直绘，并遵守矩形裁剪。隔离后看不到原有页面，无法保留这些操作的效果。宿主不会检查自定义管线的混合状态。

## 平台与缓存

Rust 的 `SquircleSurface::show` 复用[圆角采样点](../src/geometry/corner.rs)，按当前布局组装轮廓，直接裁剪同层越界网格。只画背景时可设置 `.clip_content(false)`。`paint_squircle_src_over` 可复用隔离纹理，每次绘制前仍会[清空纹理并重新执行回调](../desktop/src/gpu.rs)。上游 Compose 的 `squircleSurface` 和 `squircleClip` 在 Android API 33+ 通常缓存离屏层，正圆、普通圆弧胶囊和超限区域除外。Skiko 直接用缓存的凸路径裁剪。

## 把已有绘制代码放进预览区

按[原生窗口接入说明](TAURI.md)依赖 `miuix_tauri`，再在应用的 `[dependencies]` 中加入 `egui-wgpu = { version = "0.32.3", default-features = false }`。下面的函数可放进组件模块。在 `NativeWindow::attach` 的绘制闭包里取得 `Ui` 后，调用 `preview(ui, draw)`，传入已有的 `egui_wgpu::CallbackTrait` 实现。

```rust
use egui_wgpu::{Callback, CallbackTrait};
use miuix_tauri::{compositor, egui, miuix::SquircleSurface};

pub fn preview(ui: &mut egui::Ui, draw: impl CallbackTrait + 'static) -> egui::Response {
    SquircleSurface::new(24.)
        .show(ui, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(180., 100.), egui::Sense::hover());
            let callback = Callback::new_paint_callback(rect, draw);
            let shape = SquircleSurface::corners(8., 8., 32., 32.);
            if !compositor::paint_squircle_src_over(ui, shape, callback) {
                ui.painter().rect_filled(rect, 0., ui.visuals().panel_fill);
            }
            response
        })
        .inner
}
```

`rect` 用当前图层的逻辑坐标，直接作为回调视口。不要预乘屏幕缩放，也不要再把这个回调加入画笔。传入的 `shape` 只提供轮廓，背景色由外层 `show` 或调用者绘制。返回的 `Response` 仍按矩形检测悬停。

## 父层裁剪与回退

- **同一图层**内，外层 24 点的轮廓与子回调的轮廓取交集。在父子矩形重合时，示例的上角受父层 24 点约束，下角受子层 32 点约束。宿主内部用 [`SurfacePaintCallback`](../src/material/clip.rs) 保存原回调、轮廓和透明度，供父层裁剪和后续缩放使用。组件无需构造这个内部标记。
- **独立图层**的弹窗不继承父轮廓。父层设置 `clip_content(false)` 或四角均为零时也不追加轮廓。直接加入画笔的普通回调只保留矩形裁剪。仅为裁圆角无需再包一层 `nav_filter`，重合的边缘会再次乘上覆盖率。
- **返回 `false`** 表示未入队，例如区域不可见、回调类型不匹配或设备不支持捕获。示例此时改画主题底色。`true` 只表示已入队，若最终裁剪为空或渲染目标超限，宿主会跳过该回调。需要始终保留底色时可给外层设置 `.color(...)`。
- 每个隔离组都占用一张与渲染目标同尺寸的纹理。列表中大量重复的缩略图优先用普通图片网格。可参照[嵌套裁剪与透明度读回测试](../desktop/src/gpu/squircle_gpu_tests.rs)核对父角、内容中心及相邻直绘回调。
