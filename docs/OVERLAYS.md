<!-- SPDX-License-Identifier: GPL-3.0-only -->

# 自定义弹层

对话框和底部面板可以替换背景绘制。列表弹层可以跟随锚点定位。玻璃搜索层还允许单独调整输入框和取消按钮共用的光照。以下示例均只需直接依赖 `miuix`。

## 对话框和底部面板背景

[Dialog::surface](../src/dialog.rs#L529) 和 [BottomSheet::surface](../src/sheets.rs#L348) 接收绘制回调，返回的 `Shape` 放在内容后面。在应用状态里保存 `Panels::default()`，每帧调用 `panels.show(ui)`。`Some(true)` 表示打开，`Some(false)` 表示正在关闭。收到 `finished` 后恢复为 `None`，空闲时不再构造绘制回调。

```rust
use miuix::{
    BottomSheet, Colors, Dialog,
    egui::{Shape, Stroke, Ui},
    geometry::{DEFAULT_EXTENSION, squircle_points_with_corners, squircle_shape},
};

#[derive(Default)]
pub struct Panels {
    dialog: Option<bool>,
    sheet: Option<bool>,
}

impl Panels {
    pub fn show(&mut self, ui: &mut Ui) {
        if ui.button("查看说明").clicked() {
            self.dialog = Some(true);
        }
        if ui.button("更多选项").clicked() {
            self.sheet = Some(true);
        }

        let fill = Colors::of(ui).surface_container_high;
        if let Some(open) = &mut self.dialog {
            let response = Dialog::new("使用说明")
                .surface(move |s| squircle_shape(s.rect, s.corner_radius * s.scale, fill))
                .show_open(ui.ctx(), open, |ui| {
                    ui.label("按 Esc 可以关闭对话框。");
                    if ui.button("知道了").clicked() {
                        ui.close();
                    }
                });
            if response.finished {
                self.dialog = None;
            }
        }

        if let Some(open) = &mut self.sheet {
            let response = BottomSheet::new("more-options")
                .title("更多选项")
                .surface(move |s| {
                    let r = s.corner_radius;
                    let path =
                        squircle_points_with_corners(s.rect, [r, r, 0., 0.], DEFAULT_EXTENSION);
                    Shape::convex_polygon(path, fill, Stroke::NONE)
                })
                .show(ui.ctx(), open, |ui| {
                    ui.label("向上拖动顶部手柄，观察面板底边。");
                    if ui.button("取消").clicked() {
                        ui.close();
                    }
                });
            if response.finished {
                self.sheet = None;
            }
        }
    }
}
```

- [DialogSurfaceScope](../src/dialog.rs#L76) 的 `rect` 已包含平移和缩放，按布局点给出的圆角还需乘以 `scale`。动画退场复用最后一次内容和绘制回调，继续传入当帧的缩放与遮罩。回调要求 `Fn + Send + Sync + 'static`，用到纹理时应持有其句柄。[退场测试](../src/dialog/tests.rs#L2219)也覆盖预测返回。
- [BottomSheet::surface](../src/sheets.rs#L348) 使用 `FnMut`。每次绘制可见面板时，回调收到一个连续的屏幕矩形。同一帧重新布局时可能再次调用。上拉手柄时，[绘制范围](../src/sheets/interaction_tests.rs#L634)延伸到客户区底部或键盘上沿，`BottomSheetResponse::rect` 仍只包含标题区和正文。
- 两种回调的 `scrim_color` 都是当前窗口遮罩色，关闭调暗时为透明。宿主已绘制遮罩，例中无需重复叠加。返回 `Shape::Noop` 会留空背景，点击范围和返回操作仍由宿主管理。[GlassDialog](../src/glass_dialog.rs#L445) 和 [GlassBottomSheet](../src/glass_bottom_sheet.rs#L97) 的同名方法接收专用表面对象。

## 窗口底部面板与分段补绘

### 从旧版 `surface` 升级

如果背景是连续的纯色、渐变或纹理，保留 `.surface(...)`，移除 `is_overscroll` 分支。此时 [`corner_radius`](../src/sheets.rs#L60) 是配置值，`is_overscroll` 始终为假。上游 40b062d [创建作用域时也传入 false](https://github.com/compose-miuix-ui/miuix/blob/40b062d86f0d8708cf16680ce57e3360e1f5f420/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/layout/BottomSheetContentLayout.kt#L364-L366)，上拉时[增加背景高度](https://github.com/compose-miuix-ui/miuix/blob/40b062d86f0d8708cf16680ce57e3360e1f5f420/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/layout/BottomSheetContentLayout.kt#L1136-L1139)。

如果旧回调依赖主体的原始高度，或要给底部补绘条单独着色，请改用 [`.surface_with_overscroll(...)`](../src/sheets.rs#L360)。主体的圆角会按尺寸收紧。只有露出可见的补绘条时，才会[单独传入它的矩形](../src/sheets/interaction_tests.rs#L562)，此时 `is_overscroll` 为真，圆角为零。直接填充即可，描边会在接缝处多画一条线。

### 独立示例

在页面状态中保存初值为 `false` 的 `open`，每帧调用 `downloads`，关闭时也继续调用。示例为默认高度的自绘标题栏预留空间，面板本身使用直角。按住手柄上拉，底部会露出一条主题色带，松开后消失。

```rust
use miuix::{
    BottomSheet, Colors, MiuixWindowInfo, SafeInsets,
    egui::{Shape, Ui},
};

pub fn downloads(ui: &mut Ui, open: &mut bool) {
    if ui.button("查看下载").clicked() {
        *open = true;
    }
    let frame = MiuixWindowInfo::default().component_frame(SafeInsets::default(), 16.);
    let colors = Colors::of(ui);
    frame.scope(ui, |ui| {
        BottomSheet::new("downloads")
            .window(true)
            .corner_radius(0.)
            .surface_with_overscroll(|s| {
                let fill = if s.is_overscroll {
                    colors.primary
                } else {
                    colors.surface_container_high
                };
                Shape::rect_filled(s.rect, 0., fill)
            })
            .show_in_ui(ui, open, |ui| {
                ui.label("下载完成");
                if ui.button("关闭").clicked() {
                    ui.close();
                }
            });
    });
}
```

[`component_frame`](../src/window/geometry.rs#L177) 会加上标题栏高度。接入时传入实际的窗口信息和未计入标题栏的边距，单位为逻辑点。`window(true)` 向宿主请求独立弹窗。宿主在 `Context::run` 后用 [`take_window_popup`](../src/menus.rs#L748) 读取根视口的请求，其他视口用 `take_window_popup_for`。

[`show_in_ui`](../src/sheets.rs#L259) 继承最近的 `frame.scope`，显式传入的 [`window_frame(frame)`](../src/sheets.rs#L225) 优先。只用 `show(ctx, ...)` 时需显式传入窗口框架才能使用这组圆角。

### 裁剪和输入

- [窗口圆角](../src/sheets/host_tests.rs#L604)裁剪遮罩和同层网格。自定义 GPU 绘制回调只得到[矩形裁剪](../src/material/clip.rs#L138-L175)，曲线裁剪和子控件的精确命中需自行处理，可用 `frame.outline(ui.ctx().screen_rect())` 取得轮廓。
- [圆角外](../src/sheets/host_tests.rs#L846-L894)不能开始拖动手柄或用滚轮滚动正文，已在框内开始的拖动可继续。允许关闭时，点击[窗口框架的留白](https://github.com/compose-miuix-ui/miuix/blob/40b062d86f0d8708cf16680ce57e3360e1f5f420/miuix-ui/src/commonMain/kotlin/top/yukonga/miuix/kmp/window/WindowComponentHost.kt#L134-L139)可关闭面板。被取消的触摸、[面板外边距与键盘留白](../src/sheets/host_tests.rs#L897-L981)、[上拉补绘条](../src/sheets/interaction_tests.rs#L724)都不会触发外部点击关闭。
- 用 Tab 切换到屏幕外的正文按钮时，面板会[滚动到新焦点](../src/sheets/host_tests.rs#L350)。之后手动滚动不会被原焦点拉回。

## 锚点列表与退场

示例从展开状态开始，无需打开窗口即可模拟失焦并检查退场只完成一次。

接入页面时保存 `SortMenu::default()`，每帧在相同的 UI 作用域调用 `sort_menu`。点击 Sort 展开菜单。用窗口焦点判断失焦，避免从按钮切换到菜单项时误关。

```rust
use miuix::{
    ListPopup, Scaffold, egui,
    list_popup::{PopupPosition, paint_inert_popup},
};

#[derive(Default)]
struct SortMenu {
    open: bool,
    selected: usize,
    finished: usize,
}

fn centered(p: PopupPosition) -> egui::Pos2 {
    let mut pos = p.default_position();
    pos.x = p.anchor.center().x - p.size.x * 0.5;
    pos
}

fn sort_menu(ui: &mut egui::Ui, state: &mut SortMenu) {
    let anchor = ui.button("Sort");
    if !ui.input(|i| i.focused) {
        state.open = false;
    } else if anchor.clicked() {
        state.open = !state.open;
    }

    let labels = ["Name", "Date", "Size"];
    let SortMenu {
        open,
        selected,
        finished,
    } = state;
    let _ = ListPopup::new_in(ui, &anchor)
        .in_scaffold(ui)
        .position_provider(&centered)
        .visible(*open)
        .on_dismiss_request(|| *open = false)
        .on_dismiss_finished(|| *finished += 1)
        .show_rows(labels.len(), |ui, index| {
            if ui
                .selectable_label(*selected == index, labels[index])
                .clicked()
            {
                *selected = index;
                ui.close();
            }
        });
}

pub fn paint_covered_panel(ctx: &egui::Context, id: egui::Id, bounds: egui::Rect, alpha: f32) {
    let mut painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id));
    painter.set_opacity(alpha);
    paint_inert_popup(&painter, id, bounds, |ui| {
        let _ = ui.button("Sort");
    });
}

fn main() {
    let ctx = egui::Context::default();
    let mut state = SortMenu {
        open: true,
        ..Default::default()
    };
    for (time, focused, finished) in [
        (0.0, true, 0),
        (0.5, true, 0),
        (0.55, false, 0),
        (0.9, false, 1),
    ] {
        let input = egui::RawInput {
            time: Some(time),
            focused,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let _ = egui::CentralPanel::default().show(ctx, |ui| {
                let _ = Scaffold::new().show(ui, |ui| sort_menu(ui, &mut state));
            });
        });
        assert_eq!((state.open, state.finished), (focused, finished));
    }
}
```

[列表弹层](../src/list_popup.rs) 的 `new_in` 会带入锚点所在界面的圆角偏好。`in_scaffold` 把菜单和遮罩限定在最近的 Scaffold 内。`centered` 保留默认纵向定位，只调整横坐标，结果会按可用区域修正。

`visible` 由调用方控制。点击外部、按 Escape 或调用 `ui.close()` 会发出关闭请求。例子接受请求，也主动在窗口失焦时关闭。如果只需按钮自动切换，可以改用 `open(open)` 并移除手动切换和请求回调。

退场期间仍要提交锚点和列表，组件会回放最后一帧内容。退场结束时调用 `on_dismiss_finished`，中途重开会取消本次完成回调。禁用动画时可以当帧完成。

`paint_covered_panel` 供自绘弹层单独使用。传入稳定的独立 ID、窗口逻辑坐标和透明度，用[非交互绘制](../src/list_popup/inert.rs)替代被遮挡的交互区域及其遮罩。闭包仍会执行，请把业务操作放在外面。普通列表退场无需额外绘制。

启用 `window(true)` 需要[桌面宿主](DESKTOP.md)配合。宿主在 `Context::run` 后取走 `miuix::take_window_popup` 请求，并合并主窗和弹窗的焦点，避免焦点移交触发误关。窗口模式下，点击 `bounds` 外的客户区边距也会请求关闭。

## 玻璃搜索框的描边与阴影

把 `SettingsSearch` 存在页面状态里，每帧调用一次 `show`，关闭时也继续调用，直至退场结束。宿主提供覆盖屏幕、已处理模糊的结果区纹理，并保持纹理有效。传入 `None` 时仍能搜索，输入框和取消按钮改用纯色背景，不画玻璃描边和阴影。

```rust
use miuix::egui::{Color32, TextureId, Ui, vec2};
use miuix::{EdgeBlendMode, EdgeStroke, GlassSearchOverlay, GlassShadow};

#[derive(Default)]
pub struct SettingsSearch {
    open: bool,
    query: String,
}

impl SettingsSearch {
    pub fn show(&mut self, ui: &mut Ui, glass: Option<TextureId>) -> Option<&'static str> {
        if ui.button("搜索设置").clicked() {
            self.open = true;
        }
        let mut edge = EdgeStroke::middle(ui.visuals().dark_mode);
        edge.primary.color = Color32::from_rgb(105, 172, 255);
        let shadow = GlassShadow {
            offset: vec2(0., 12.),
            radius: 36.,
            ..GlassShadow::FLOAT
        };
        let mut search = GlassSearchOverlay::new(ui.id().with("settings-search"))
            .label("搜索设置")
            .edge_stroke(edge)
            .stroke_blend_mode(EdgeBlendMode::SrcOver)
            .shadow_style(shadow);
        if let Some(texture) = glass {
            search = search.backdrop_texture(texture);
        }
        let top = search.content_top();
        let result = search.show(ui.ctx(), &mut self.open, &mut self.query, |ui, query| {
            ui.add_space(top + 12.);
            for title in ["显示", "声音", "通知"] {
                if title.contains(query) && ui.button(title).clicked() {
                    ui.close();
                    return Some(title);
                }
            }
            None
        })?;
        result.inner
    }
}
```

点选结果后，调用方可用返回的标题打开对应页面。搜索浮层关闭时会清空查询，因此示例通过 `result.inner` 传出选择。每个浮层需使用独立、稳定的 ID。

### 样式与单位

- [搜索浮层](../src/glass_search.rs#L477)的输入框和取消按钮共用一套样式。`edge_stroke(None)` 和 `shadow_style(None)` 分别关闭描边和阴影。`stroke(true)` 恢复随主题变化的 Middle 描边，`shadow(true)` 恢复 Float 阴影。同一项以后一次设置为准。混合方式独立设置，默认是加法 `Plus`，示例用源覆盖 `SrcOver`。
- [描边宽度和斜面宽度](../src/glass_effect/light.rs#L98)使用 egui 逻辑点。[阴影的偏移和半径](../src/glass_effect/geometry.rs#L203)使用三倍设计单位。示例在完全展开时下移 4 点，向外延伸 12 点。取消按钮的阴影随按钮缩放，不扩大点击范围。
- [玻璃弹出菜单](../src/glass_popup.rs#L771)通过 `surface(GlassSurface::new().edge_stroke(edge).shadow_style(shadow))` 传入样式。[GlassSurface](../src/material.rs#L251) 的布尔开关会保留已设的自定义值，重新开启时继续使用。菜单描边使用加法混合。

### 滚动与采样

省略滚动阈值时，只要启用模糊并提供纹理，就会应用玻璃样式。若设置 `scroll_material_threshold(8.)`，每帧还要通过 `scroll_offset` 传入滚动距离，超过 8 个逻辑点才开始切换。关闭模糊也会关闭两处玻璃装饰。

稳定时会[复用网格](../src/glass_search/pill.rs#L98)，光源、阴影、混合方式或采样范围变化后重新生成。缓存不会替宿主更新纹理像素。若渲染器在绘制时截取结果，使用 [backdrop_capture](../src/glass_search.rs#L436) 标出两处共用的采样位置，避免将顶端渐变和已绘制的阴影再次采入。
