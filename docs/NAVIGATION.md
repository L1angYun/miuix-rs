<!-- SPDX-License-Identifier: GPL-3.0-only -->

# 底部导航、页面过渡与预测返回

用底栏切换首页、相册和设置等同级页面。要从列表打开详情并保留返回路径，见[页面过渡](#读取当前页面的过渡状态)和[预测返回](#让组件先处理返回)。示例只需直接依赖 `miuix`，通过 `miuix::egui` 使用 egui。

## 选择底栏

| 用途 | 组件 | 默认布局 |
| --- | --- | --- |
| 贴底显示图标与标签 | [`NavigationBar`](../src/navigation.rs) | 铺满可用宽度，等分各项，顶部有分隔线。常规行高至少 56 点 |
| 让一排图标悬浮在内容上方 | [`FloatingNavigationBar`](../src/navigation/bars.rs) | 按内容宽度居中，栏体至少 52 点高，有图标时隐藏标签 |
| 让用户横拖预览目标页 | [`GlassNavigationBar`](../src/glass.rs) | 铺满安全区内的可用宽度，栏体至少 54 点高，松开才提交选择 |
| 对当前选择执行分享、删除等操作 | [`GlassActionBar`](../src/glass_actions.rs) | 没有选中页。操作栏居中，宽度上限为 `min(344, 16 + 82 × 项数)` 点 |

前三种导航栏都接收从 0 开始的选中索引和标签列表。在应用中跨帧保存索引，先用 `TopBottomPanel` 给底栏留出空间，再把剩余区域交给 `CentralPanel`。若希望滚动内容从胶囊后方经过，可参考[示例的叠加布局](../desktop/src/demo/bottom.rs)。示例各自创建一个 egui 上下文演示一帧，接入现有应用时复用宿主的上下文。

### 贴底栏的标签和自定义图标

`mode` 可选 `IconAndText`（默认）、`IconOnly` 或 `IconWithSelectedLabel`（只有选中项显示标签）。使用内置符号时，直接调用 `.symbols(&icons)`。如需按显示模式调整字重，可用 `icon_content` 自绘图标。下面让选中的纯图标项加粗。

```rust
use miuix::{Badge, NavigationBar, NavigationBarDisplayMode as Mode, Symbol, egui};

fn main() {
    let ctx = egui::Context::default();
    let mut page = 0;
    let icons = [Symbol::HomeFill, Symbol::Photos, Symbol::SettingsFill];

    let _ = ctx.run(Default::default(), |ctx| {
        egui::TopBottomPanel::bottom("tabs")
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let bar = NavigationBar::new(&mut page, &["Home", "Photos", "Settings"])
                    .mode(Mode::IconOnly)
                    .badge(1, Badge::dot())
                    .icon_content(|slot, i, tint, selected| {
                        let bold = selected && Mode::of(slot) == Mode::IconOnly;
                        let weight = if bold { 550.0 } else { 330.0 };
                        icons[i].paint_weighted(slot.painter(), slot.max_rect(), tint, weight);
                    });
                ui.add(bar);
            });
    });
    assert_eq!(page, 0);
}
```

图标槽只负责绘制，底栏管理徽标、标签、键盘焦点和点击。可用 `.item_enabled(i, false)` 禁用某一项。`Mode::of(slot)` 读取最近的贴底栏模式，嵌套布局也能读取。要在子树内临时覆盖显示模式，可把绘制函数交给 `Mode::scope`，离开后恢复原值。普通悬浮栏的图标槽保留外层模式，玻璃栏独立处理标签。

### 普通悬浮栏与底部留白

宿主把系统边距以逻辑点传给 [`NavigationBarInsets`](../src/navigation/bars.rs)。若收到的是物理像素，先除以 `ui.pixels_per_point()`。下例假设系统导航区占 32 点，悬浮栏靠逻辑起始侧放置。

```rust
use miuix::{FloatingNavigationBar, NavigationBarInsets, Symbol, egui};

fn main() {
    let ctx = egui::Context::default();
    let mut page = 0;
    let insets = NavigationBarInsets {
        bottom: 32.0,
        ..Default::default()
    };
    let icons = [Symbol::HomeFill, Symbol::Photos, Symbol::SettingsFill];

    let _ = ctx.run(Default::default(), |ctx| {
        egui::TopBottomPanel::bottom("tabs")
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let id = ui.make_persistent_id("window-insets");
                let bar = FloatingNavigationBar::new(&mut page, &["Home", "Photos", "Settings"])
                    .symbols(&icons)
                    .horizontal_alignment(egui::Align::Min)
                    .horizontal_outside_padding(16.0)
                    .window_insets(id, insets);
                let gap = insets.floating_bottom_padding(ui, id);
                assert_eq!(gap, 32.0);
                assert_eq!(bar.height(ui), 52.0 + gap);
                ui.add(bar);
            });
    });
}
```

- `Align::Min` 和 `Align::Max` 分别靠起始侧和结束侧，默认外边距 36 点。居中时忽略这个边距。
- 贴底和普通悬浮栏都支持 `window_insets`。同一窗口的同一组边距使用稳定 ID，独立来源使用不同 ID。底部系统区、缺口、动画中的标题栏和圆角所需最小间距取最大值。标题栏变化持续 300 毫秒。桌面未提供圆角时，悬浮栏至少留 21 点，贴底栏不额外留白。
- 自定义底栏可用 `insets.with_bottom_padding(ui, id, |ui| ui.label("正在播放"))`。它只在下方留出普通悬浮栏所需的间距，先扣除留白再布局，返回区域包含留白且不超过可用高度。使用 `TopBottomPanel` 时，为面板指定能容纳内容和留白的高度。
- 需要给自绘内容对齐时，调用 `floating_bottom_padding` 或 `docked_bottom_padding`。三种导航栏的 `height(ui)` 都已包含底部留白。若父布局已处理安全区及最小间距，调用 `.default_window_insets_padding(false)`，避免重复预留。

### 角标布局

数字角标使用内容宽度和行高计算外框，宽度至少等于高度。圆点仍按圆点尺寸定位。限制角标字号不会限制底栏标签的字号。大字体下先测量图标和标签，再将角标限制在槽位允许的范围内，左右方向随布局镜像。避免再给角标手工叠加一层固定偏移。

[独立采样](../tools/compose-reference/BADGES.md)验证了玻璃底栏 36 组栏体和角标边界。贴底导航增加了选中项过渡和双向布局，5,832 条记录全部匹配。另测三种刷新率下的连续改选和底部留白变化，40,608 条记录中有 6 条角标纵向相差 1 像素。文字抗锯齿与整栏玻璃效果另见[控件测量](CONTROLS.md)和[首页截图](DESKTOP.md)。

### 玻璃栏的宽度与选中请求

[上游组件](https://github.com/compose-miuix-ui/miuix/blob/40b062d86f0d8708cf16680ce57e3360e1f5f420/miuix-glass/src/commonMain/kotlin/top/yukonga/miuix/kmp/glass/GlassNavigationBar.kt#L246)和 Rust 的 `GlassNavigationBar` **默认铺满可用宽度**。要复现[上游首页](https://github.com/compose-miuix-ui/miuix/blob/40b062d86f0d8708cf16680ce57e3360e1f5f420/example/shared/src/commonMain/kotlin/AppContent.kt#L810)，请像[桌面示例](../desktop/src/demo/bottom.rs)一样显式加上 `.horizontal_margin(24.0)`。从旧版升级且想保留原来的两侧留白时，也需要加这一行。

下例使用受控模式，只在宿主接受切换后更新索引。把 `has_edits` 换成当前页面的未保存状态即可。

```rust
use miuix::{GlassNavigationBar, Symbol, egui};

fn main() {
    let ctx = egui::Context::default();
    let mut page = 0;
    let has_edits = false;
    let labels = ["Home", "Icon", "Color", "TextStyle", "Settings"];
    let icons = [
        Symbol::HomeFill,
        Symbol::Photos,
        Symbol::DecorationMaintenance,
        Symbol::Book,
        Symbol::SettingsFill,
    ];

    let _ = ctx.run(Default::default(), |ctx| {
        let mut request = None;
        egui::TopBottomPanel::bottom("tabs")
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let bar = GlassNavigationBar::new(&mut page, &labels)
                    .horizontal_margin(24.0)
                    .icon_painter(|p, i, rect, tint, _| icons[i].paint_vector(p, rect, tint))
                    .controlled(true)
                    .on_select(|i| request = Some(i));
                ui.add(bar);
            });
        if let Some(next) = request.filter(|&i| !has_edits && i != page) {
            page = next;
            ctx.request_repaint();
        }
    });
    assert_eq!(page, 0);
}
```

三种导航栏的 `on_select` 都会报告重复点选。示例只保留本帧最后一次请求，需要按次处理时可在回调中入队。`controlled(true)` 让宿主决定是否写回，拒绝时保留原索引。直接绑定时则可用 `ui.add(bar).changed()` 判断选中值是否改变。

- 宽屏需要限制玻璃栏宽度时，使用 `.capsule_max_width(GlassNavigationBar::max_width(labels.len()))`。为纯图标项传空标签时，用 `content_description(i, name)` 补充可访问名称。
- 玻璃栏的[系统边距](../src/glass/insets.rs)通过 `horizontal_insets`、`bottom_inset`、`bottom_cutout_inset`、`caption_inset` 和 `screen_corner_radius` 设置。关闭自动留白后，显式设置的 `horizontal_margin` 仍然生效。
- 上例使用主题底色。要显示背景模糊，给 `backdrop_texture` 提供宿主已经处理过的全屏纹理。独立尾部按钮的布局可参考 [`GlassNavigationLayout`](../src/glass_actions/navigation_layout.rs) 和[玻璃组件示例](../desktop/src/glass_page.rs)。
- 操作栏调用 `GlassActionBar::new(&["Share", "More"]).icons(&[Symbol::Share, Symbol::More]).show(ui)`，从结果的 `inner` 读取本帧最后一次激活的索引。需要逐次接收操作时使用 `on_action`。

## 读取当前页面的过渡状态

[导航模块](../src/nav.rs)用 `NavController<K>` 保存逻辑栈，用 `NavDisplay<K>` 保存仍在屏幕上的页面实例。每个栈各保留一对，跨帧复用。

在 [`show_scoped`](../src/nav/display.rs) 回调中，路由键说明画什么，`scope.id` 区分重复入栈的同名页面。需要在外部查询时，把实例 ID 传给 `display.transition_scope(id)`。页面出栈后仍可查询，直到退场结束并卸载。

```rust
use miuix::egui;
use miuix::nav::{NavController, NavDisplay, NavRole};

pub fn draw(ui: &mut egui::Ui, display: &mut NavDisplay<u8>, nav: &mut NavController<u8>) {
    display.show_scoped(ui, nav, egui::Color32::WHITE, |ui, page, nav, scope| {
        ui.label(format!("第 {page} 页 · {:?}", scope.role()));
        if scope.role() != NavRole::Top || scope.is_running() {
            return;
        }
        if *page == 0 && ui.button("查看详情").clicked() {
            nav.push(1);
        }
    });
}
```

用 `NavController::new(0)` 和 `NavDisplay::new("pages")` 初始化这个示例。在回调里改栈，下一帧开始过渡。

- [`NavRole`](../src/nav/lifecycle.rs) 区分顶层、进入、退出和被覆盖。预测返回尚未提交时，页面还在栈中，向外移动也可能显示为 `Incoming`。`is_running()` 覆盖拖动和松手后的动画。
- `scope.change` 和 `display.change()` 保留最近一次实际栈变更。首次从空栈计算，普通重绘和取消手势不会清空它。用 `scope.pop` 判断此刻是否朝返回方向过渡。
- [`NavChange`](../src/nav.rs) 初值为 `None`，单页操作为 `Push`、`Pop`，连续增减用 `MultiPush(n)`、`MultiPop(n)` 表示。仅替换栈顶为 `Replace`，其他同时增删的变更为 `ReplaceAll`。

## 从列表项展开详情页

[`NavExpansionPreset`](../src/nav/transition.rs) 可以单独配置表面颜色、移动时的圆角和动效。下面用 [`nav_settle_sample`](../src/nav.rs) 把默认 500 毫秒的程序过渡改为 340 毫秒。它同时给出进度和对归一化时间的导数，[驱动器](../src/nav/motion.rs)会根据时长换算速度。

```rust
use miuix::egui;
use egui::{Color32, Ui};
use miuix::nav::*;
use std::time::Duration;

static CARD: NavExpansionPreset = NavExpansionPreset::new(Some(Color32::WHITE), 32., NavMotion {
    programmatic: NavSettleSpec::tween(Duration::from_millis(340), nav_settle_sample),
    ..NavMotion::DEFAULT
});

pub fn cards(ui: &mut Ui, pages: &mut NavDisplay<u8>, nav: &mut NavController<u8>,
             host: &mut NavExpansionHost<u8>) {
    let style = NavTransition::ExpansionWith(&CARD);
    pages.transition = Some(style.with_swipe(NavSwipeDirection::LeftToRight));
    pages.show_with_expansion(ui, nav, Color32::WHITE, host, |ui, page, nav| {
        if *page == 1 {
            ui.label("详情页");
            return None;
        }
        let shape = NavSourceShape::Corners([12.; 4]);
        let (hit, source) = NavTransitionSource::capture_on_click(ui, shape, Color32::WHITE,
            |ui| ui.add(egui::Button::new("打开详情").corner_radius(12_u8)));
        if hit.clicked() {
            nav.push(1);
        }
        source
    });
}
```

宿主用 `NavExpansionHost::new(filter, true)` 创建并保留展开状态。`filter` 实现[整组裁剪与透明度合成](../src/nav/renderer.rs)，可参考[桌面绘制路径](../desktop/src/routes/transition.rs)。同时需要页面作用域时用 `show_with_expansion_scoped`。

每帧用稳定的控件 ID 绘制[来源](../src/nav/source.rs)。打开时使用按下时的完整边界，返回跟随当前可见区域。四角按左上起顺时针排列，移动半径也跟随来源最新圆角。末段半径由 `NavDisplayEffects::corner_clip_radius` 决定。

展开时依次尝试预设色、显示容器的背板色、页面底色和来源色，采用第一个不透明颜色。缺少可用来源或不透明颜色时回退默认侧滑。

## 让组件先处理返回

在所属窗口创建并保留[预测返回处理器](../src/nav/display/window/handler.rs)。绘制导航栈前，先让最上层启用的组件调用 `handle_input()`。Escape、浏览器返回键和鼠标返回键只触发 `Commit`。原生手势由宿主按顺序交给同一个处理器，下面演示取消预览。

```rust
use miuix::egui;
use miuix::nav::{NavBackAction, NavBackEvent, WindowNavigationEventScope};

fn main() {
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput { focused: true, ..Default::default() }, |_| {});
    let window = WindowNavigationEventScope::new(&ctx);
    let mut events = Vec::new();
    let mut editor = window.predictive_back_handler(|event| events.push(event));
    let start = NavBackEvent::default();
    let token = editor.begin(start).unwrap();
    let half = NavBackEvent { progress: 0.5, ..start };
    assert!(editor.progress(token, half));
    assert!(editor.finish(token, false));
    drop(editor);
    assert_eq!(events.last(), Some(&NavBackAction::Cancel));
}
```

`begin` 立即发送首个进度。[`NavBackEvent`](../src/nav/driver/predictive.rs) 的 `touch_y` 是物理像素坐标，`frame_time_millis` 为零表示无时间戳。`finish` 返回真表示已处理该会话，取消也算。失焦后再次处理输入、禁用或正常释放组件会取消活动预览。旧令牌不能结束新手势。

[页面滑动返回](../src/nav/display.rs) 仍由导航容器处理。第二指在同一批输入中按下又抬起也会取消滑动。抬指位置参与速度计算，适配器补发的同位置移动不会再推进页面。

## 预览返回并一次退回列表

Rust 的 [`NavDisplay`](../src/nav/display.rs) 只控制应用内的页面栈。**Android 系统返回需要宿主接入。** 宿主负责接收系统手势、转发进度和提交或取消结果，并决定到达根页后如何处理返回。桌面上的 Escape 和鼠标返回键只发出一次返回请求。用指针在页面上拖动时，导航容器自行识别滑动。

假设用户从列表进入详情，又打开编辑页。下面用模拟的系统事件预览返回。拖动时仍在编辑页，提交时 `set_on_back` 一次退回列表。

```rust
use miuix::egui;
use miuix::nav::{CrossActivityEdge, NavBackEvent, NavController, NavDisplay};

fn main() {
    let ctx = egui::Context::default();
    let _ = ctx.run(Default::default(), |_| {});
    let mut nav = NavController::new("列表");
    nav.push("详情");
    nav.push("编辑");
    let mut display = NavDisplay::<&str>::new("articles");
    display.set_on_back(|nav| nav.pop_until(|page| *page == "列表"));

    let Some(mut stream) = display.begin_predictive_back_stream(&ctx, &nav) else {
        return;
    };
    let editor = display.current_id().unwrap();
    let start = NavBackEvent {
        progress: 0.0,
        swipe_edge: CrossActivityEdge::Left,
        touch_y: 400.0,
        frame_time_millis: 10,
    };
    let half = NavBackEvent {
        progress: 0.5,
        touch_y: 418.0,
        frame_time_millis: 210,
        ..start
    };
    assert!(stream.progress_sample(&mut display, &ctx, start.with_touch_x(0.0)));
    assert!(stream.progress_sample(&mut display, &ctx, half.with_touch_x(180.0)));
    assert_eq!(nav.current(), Some(&"编辑"));
    let touch = display.predictive_gesture().unwrap();
    assert_eq!(touch.initial_touch_y, 400.0);
    assert_eq!(touch.touch_x, Some(180.0));

    assert!(stream.finish(&mut display, &ctx, &mut nav, true));
    assert_eq!(nav.back_stack, ["列表"]);
    let exiting = display.transition_context(editor).unwrap();
    assert_eq!(exiting.predictive, Some(touch));
}
```

接入应用时跨帧保留[事件流](../src/nav/driver/predictive.rs)，按收到的顺序传入每个样本，最后只调用一次 `finish`。每帧照常用 `display.show` 或 `show_with_context` 绘制。

- 只有 Y 坐标时调用 `stream.progress(&mut display, &ctx, event)`，缺失的 X 保持 `None`。绝对坐标使用事件来源窗口的物理像素。`direction()` 由物理边缘决定。来自另一个窗口的事件用 [`bridge_from`](../src/nav/display/window.rs) 转发，桥接的 `begin_sample` 已包含首个样本。
- **栈的 `finish` 返回值表示栈是否缩短。** 传 `false` 取消预览。传 `true` 请求提交时，快速反向甩动仍可取消。自定义处理器也可以保留原页等待确认，或用 `replace` 替换栈顶，这两种情况都返回 `false`。`clear_on_back()` 恢复默认的单页返回。
- 跨页返回时，原编辑页退场期间仍可读取最后一个触点。它卸载后，即使详情页还在退场，`predictive_gesture()` 也已返回 `None`。替换栈顶不会把旧预览传给新页面。

## 保存和恢复访问路径

[`NavController` 的快照接口](../src/nav/snapshot.rs)把从根页到当前页的完整路由列表交给应用编码。下面用 0 表示首页，正整数表示文章 ID。重复访问同一篇文章会保留两个栈位置。

```rust
use miuix::nav::NavController;
use std::num::ParseIntError;

fn decode(text: &str) -> Result<Vec<u32>, ParseIntError> {
    text.split(',').map(str::parse).collect()
}

fn main() {
    let mut nav = NavController::new(0_u32);
    nav.push(42);
    nav.push(42);
    let saved = nav
        .try_save_state_with(|ids| {
            if ids.is_empty() {
                return Err("缺少首页");
            }
            Ok(ids.iter().map(u32::to_string).collect::<Vec<_>>().join(","))
        })
        .unwrap();

    let mut restored = NavController::new(0_u32);
    restored.try_restore_state_with(&saved, decode).unwrap();
    assert_eq!(restored.back_stack, [0, 42, 42]);
    assert!(restored.try_restore_state_with("0,?", decode).is_err());
    assert_eq!(restored.back_stack, [0, 42, 42]);
}
```

宿主保存编码结果，在下次启动的首次绘制前恢复。解码失败会保留现有栈。接口允许解码器返回空列表，要求始终有首页的应用应在解码时校验。

快照只包含路由。草稿和滚动位置需要应用另行保存，跨启动请使用持久的业务标识。同一会话中，可用 `scope.id` 区分同名页面，绘制后用 `pages.retain(|id, _| display.contains(*id))` 清理[按实例保存的状态](../desktop/src/routes.rs)。退场途中重新打开唯一匹配的页面可以复用实例。即使跳过中间帧，只要旧页已完全退出，再次打开也会获得新 ID。

## 从旧版升级

原有 `show`、`show_with_expansion`、`NavTransition::Expansion` 和单值函数 `nav_settle` 仍可使用。手写 `NavTransitionScope` 结构体字面量时需补 `change` 字段，穷举 `NavTransition` 时需处理 `ExpansionWith`。预设按引用标识，建议用同一个 `static` 实例。
