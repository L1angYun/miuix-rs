<!-- SPDX-License-Identifier: GPL-3.0-only -->

# 页面过渡与预测返回

[导航模块](../src/nav.rs)用 `NavController<K>` 保存逻辑栈，用 `NavDisplay<K>` 保存仍在屏幕上的页面实例。每个栈各保留一对，跨帧复用。下面三个示例仅需直接依赖 `miuix`。用于不同页面的函数可以分别放入应用模块。

## 读取当前页面的过渡状态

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

## 从旧版升级

原有 `show`、`show_with_expansion`、`NavTransition::Expansion` 和单值函数 `nav_settle` 仍可使用。手写 `NavTransitionScope` 结构体字面量时需补 `change` 字段，穷举 `NavTransition` 时需处理 `ExpansionWith`。预设按引用标识，建议用同一个 `static` 实例。
