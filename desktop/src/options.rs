// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of example/shared/.../MainPage.kt, GlassIconDropdownMenu.kt
// and the row metrics and transitions from GlassPopup.kt and GlassMotion.kt.

//! Home toolbar menus. Selections outlive both the popup and its submenu.

use egui::{
    Area, Color32, Context, CursorIcon, FontId, Id, Key, Mesh, Modifiers, Order, Painter, Rect,
    Sense, Shape, Stroke, TextureId, Ui, WidgetInfo, WidgetType, pos2, vec2,
};
use miuix::{
    Palette, Symbol,
    geometry::{fill_squircle, squircle_points},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Menu {
    Tune,
    More,
    View,
    Filter,
}

impl Menu {
    fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Tune => &[
                "Sort by capture date",
                "Sort by date added",
                "Collapse On Selection",
                "View mode",
                "Filter",
            ],
            Self::More => &[
                "Selection 1",
                "Selection 2",
                "Multi selection 1",
                "Multi selection 2",
                "Multi selection 3",
            ],
            Self::View => &["View mode", "Group by date", "Compact"],
            Self::Filter => &["Filter", "All items", "Camera album"],
        }
    }

    fn secondary(self) -> bool {
        matches!(self, Self::View | Self::Filter)
    }

    fn arrow(self, i: usize) -> bool {
        (self == Self::Tune && i >= 3) || (self.secondary() && i == 0)
    }

    fn divider_index(self) -> usize {
        if self.secondary() { 1 } else { 2 }
    }

    fn row_height(self, i: usize) -> f32 {
        if self.arrow(i) { 52.0 } else { 44.0 }
    }

    // 8 points above/below the group, 7.75 on either side of a 0.5 divider.
    fn row_top(self, index: usize) -> f32 {
        8.0 + (0..index).map(|i| self.row_height(i)).sum::<f32>()
            + if index >= self.divider_index() {
                16.0
            } else {
                0.0
            }
    }

    fn height(self) -> f32 {
        self.row_top(self.labels().len()) + 8.0
    }
}

struct Selections {
    sort: usize,
    view: usize,
    filter: usize,
    collapse: bool,
    single: usize,
    multi: [bool; 3],
}

impl Default for Selections {
    fn default() -> Self {
        Self {
            sort: 0,
            view: 0,
            filter: 0,
            collapse: true,
            single: 0,
            multi: [false, true, true],
        }
    }
}

impl Selections {
    fn selected(&self, menu: Menu, i: usize) -> bool {
        match menu {
            Menu::Tune if i == 2 => self.collapse,
            Menu::Tune => i == self.sort,
            Menu::More if i < 2 => i == self.single,
            Menu::More => self.multi[i - 2],
            Menu::View => i == self.view + 1,
            Menu::Filter => i == self.filter + 1,
        }
    }
}

// Analytic damped spring. Keep the current velocity when reversing a transition.
#[derive(Default)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    fn advance(&mut self, open: bool, damping: f32, response: f32, dt: f32) -> f32 {
        let target = if open { 1.0 } else { 0.0 };
        let omega = std::f32::consts::TAU / response;
        let decay = omega * damping;
        let frequency = omega * (1.0 - damping * damping).sqrt();
        let (sin, cos) = (frequency * dt).sin_cos();
        let s = sin / frequency;
        let envelope = (-decay * dt).exp();
        let x = self.value - target;
        let v = self.velocity;
        self.value = target + envelope * (x * cos + (v + decay * x) * s);
        self.velocity = envelope * (v * cos - (omega * omega * x + decay * v) * s);
        if (self.value - target).abs() < 0.001 && self.velocity.abs() < omega * 0.001 {
            self.value = target;
            self.velocity = 0.0;
        }
        self.value
    }
}

struct Popup {
    root: Menu,
    anchor: Rect,
    child: Option<Menu>,
    closing: bool,
    returning: bool,
    bounds: Spring,
    center: Spring,
    stack: Spring,
}

impl Popup {
    fn active(&self) -> Menu {
        self.child.unwrap_or(self.root)
    }

    fn back(&mut self) {
        if self.child.is_some() && !self.returning {
            self.returning = true;
        } else {
            self.closing = true;
        }
    }

    fn activate(&mut self, i: usize, state: &mut Selections) {
        let menu = self.active();
        // Like the Compose callback, read collapseOnSelection before onClick.
        let dismiss = menu != Menu::More && state.collapse;
        match (menu, i) {
            (Menu::Tune, 0 | 1) => state.sort = i,
            (Menu::Tune, 2) => state.collapse = !state.collapse,
            (Menu::Tune, _) => {
                self.child = Some(if i == 3 { Menu::View } else { Menu::Filter });
                return;
            }
            (Menu::More, 0 | 1) => state.single = i,
            (Menu::More, _) => state.multi[i - 2] = !state.multi[i - 2],
            (Menu::View | Menu::Filter, 0) => return self.back(),
            (Menu::View, _) => state.view = i - 1,
            (Menu::Filter, _) => state.filter = i - 1,
        }
        self.closing = dismiss;
    }
}

#[derive(Default)]
pub struct Options {
    /// Use the opaque surface when glass or background blur is disabled.
    pub opaque: bool,
    state: Selections,
    popup: Option<Popup>,
}

impl Options {
    pub fn toggle(&mut self, more: bool, anchor: Rect) {
        let root = if more { Menu::More } else { Menu::Tune };
        if let Some(popup) = &mut self.popup
            && popup.root == root
        {
            popup.closing = !popup.closing;
            return;
        }
        self.popup = Some(Popup {
            root,
            anchor,
            child: None,
            closing: false,
            returning: false,
            bounds: Spring::default(),
            center: Spring::default(),
            stack: Spring::default(),
        });
    }

    pub fn show(&mut self, ctx: &Context) {
        let Some(popup) = &mut self.popup else { return };
        let screen = ctx.screen_rect();
        if screen.width() <= 24.0 || screen.height() <= 24.0 {
            return;
        }
        let dt = if ctx.style().animation_time > 0.0 {
            ctx.input(|i| i.stable_dt.min(0.1))
        } else {
            2.0
        };
        let open = !popup.closing;
        let bounds = popup
            .bounds
            .advance(open, 0.8, if open { 0.4 } else { 0.28 }, dt);
        let center = popup
            .center
            .advance(open, 0.8, if open { 0.25 } else { 0.4 }, dt);
        let stacked = popup.child.is_some() && !popup.returning;
        let stack = popup
            .stack
            .advance(stacked, 0.95, if stacked { 0.35 } else { 0.2 }, dt);
        if !open && bounds == 0.0 {
            self.popup = None;
            return;
        }
        if popup.returning && stack == 0.0 {
            popup.child = None;
            popup.returning = false;
        }
        if bounds != 1.0 || center != 1.0 || (stacked && stack != 1.0) || popup.returning {
            ctx.request_repaint();
        }
        let id = Id::new("home.toolbar.menu");
        let area = Area::new(id)
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .default_size(screen.size())
            .constrain(false)
            .fade_in(false)
            .sense(Sense::hover());
        ctx.memory_mut(|memory| memory.set_modal_layer(area.layer()));
        area.show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let outside = ui.interact(screen, id.with("outside"), Sense::click_and_drag());
            let palette = Palette::of(ui);
            let menu = popup.root;
            let width = menu
                .labels()
                .iter()
                .enumerate()
                .map(|(i, label)| {
                    let text = ui.painter().layout_no_wrap(
                        (*label).into(),
                        FontId::proportional(16.0),
                        Color32::WHITE,
                    );
                    text.size().x.ceil() + if menu.arrow(i) { 88.0 } else { 64.0 }
                })
                .fold(200.0, f32::max)
                .min(288.0)
                .min(screen.width() - 24.0);
            let safe = screen.shrink(12.0);
            let x = (popup.anchor.right() - width)
                .clamp(safe.left(), (safe.right() - width).max(safe.left()));
            let y = popup
                .anchor
                .top()
                .min(safe.bottom() - menu.height())
                .max(screen.top());
            let target = Rect::from_min_size(pos2(x, y), vec2(width, menu.height()));
            let anchor = popup.anchor;
            let rect = Rect::from_center_size(
                anchor.center().lerp(target.center(), center),
                anchor.size() + (target.size() - anchor.size()) * bounds.max(0.0),
            );
            let scale = 1.0 - 0.05 * stack;
            let primary = Rect::from_min_size(
                rect.right_top() - vec2(rect.width() * scale, 0.0),
                rect.size() * scale,
            );
            let interactive = open && !popup.returning && bounds > 0.85;
            let mut hit = draw_menu(
                ui,
                menu,
                primary,
                &self.state,
                interactive && !stacked,
                bounds,
                self.opaque,
            );
            if let Some(child) = popup.child {
                let mask = if palette.dark {
                    Color32::BLACK
                } else {
                    Color32::WHITE
                };
                fill_squircle(
                    ui.painter(),
                    primary,
                    24.0,
                    mask.gamma_multiply(0.4 * stack),
                );
                let row = if child == Menu::View { 3 } else { 4 };
                let start = target.top() + menu.row_top(row);
                let top = start.min(safe.bottom() - child.height()).max(safe.top());
                let t = stack.clamp(0.0, 1.0);
                let origin = pos2(target.left(), egui::lerp(start - 8.0..=top, t));
                let size = vec2(width, egui::lerp(68.0..=child.height(), t));
                let zoom = rect.width() / width;
                let secondary =
                    Rect::from_min_size(rect.min + (origin - target.min) * zoom, size * zoom);
                hit = draw_menu(
                    ui,
                    child,
                    secondary,
                    &self.state,
                    interactive && t > 0.7,
                    bounds * t,
                    self.opaque,
                );
            }
            if open {
                let back = ui.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Escape)
                        || (stacked && i.consume_key(Modifiers::NONE, Key::ArrowLeft))
                });
                if back || outside.clicked() {
                    popup.back();
                    ctx.request_repaint();
                } else if let Some(index) = hit {
                    popup.activate(index, &mut self.state);
                    ctx.request_repaint();
                }
            }
        });
    }
}

fn draw_menu(
    ui: &mut Ui,
    menu: Menu,
    rect: Rect,
    state: &Selections,
    interactive: bool,
    fade: f32,
    opaque: bool,
) -> Option<usize> {
    let p = Palette::of(ui);
    let id = ui.id().with(menu);
    let painter = ui.painter();
    glass(painter, rect, p, opaque);
    if interactive {
        ui.interact(rect, id.with("panel"), Sense::click_and_drag());
    }
    let mut painter = painter.with_clip_rect(rect.shrink(1.0));
    painter.set_opacity(fade.clamp(0.0, 1.0));
    let mut hit = None;
    let n = menu.labels().len();
    if interactive {
        let focused = ui.memory(|m| (0..n).find(|&i| m.has_focus(id.with(i))));
        let next = if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            Some(focused.map_or(0, |i| (i + 1) % n))
        } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            Some(focused.map_or(n - 1, |i| (i + n - 1) % n))
        } else {
            None
        };
        if let Some(index) = next {
            ui.memory_mut(|m| m.request_focus(id.with(index)));
        }
    }
    for (i, &label) in menu.labels().iter().enumerate() {
        let top = rect.top() + menu.row_top(i);
        let row = Rect::from_min_size(
            pos2(rect.left(), top),
            vec2(rect.width(), menu.row_height(i)),
        );
        if i == menu.divider_index() {
            painter.hline(
                row.left() + 20.0..=row.right() - 20.0,
                top - 8.0,
                Stroke::new(0.5_f32, p.divider),
            );
        }
        let selected = state.selected(menu, i);
        let ink = if selected {
            p.primary
        } else {
            p.on_surface_container
        };
        if interactive {
            let area = row.shrink2(vec2(7.0, 0.0));
            let response = ui
                .interact(area, id.with(i), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            response
                .widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, label));
            if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
                let alpha = if response.is_pointer_button_down_on() {
                    26
                } else {
                    14
                };
                let color = if p.dark {
                    Color32::from_white_alpha(alpha)
                } else {
                    Color32::from_black_alpha(alpha)
                };
                fill_squircle(&painter, area, 15.0, color);
            }
            if response.clicked()
                || (response.has_focus()
                    && menu == Menu::Tune
                    && menu.arrow(i)
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight)))
            {
                hit = Some(i);
            }
        }
        let right = row.right_center() - vec2(28.0, 0.0);
        let label_rect = row.shrink2(vec2(20.0, 0.0));
        painter.with_clip_rect(label_rect).text(
            label_rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(16.0),
            ink,
        );
        if selected {
            Symbol::Ok.paint_weighted(
                &painter,
                Rect::from_center_size(right, vec2(16.0, 16.0)),
                ink,
                700.0,
            );
        } else if menu.arrow(i) {
            let icon = if menu.secondary() {
                Symbol::ChevronBackward
            } else {
                Symbol::Next
            };
            icon.paint(
                &painter,
                Rect::from_center_size(right, vec2(16.0, 32.0)),
                p.foreground_variant,
            );
        }
    }
    hit
}

fn glass(painter: &Painter, rect: Rect, palette: Palette, opaque: bool) {
    let contour = squircle_points(rect, 24.0);
    if contour.len() < 3 {
        return;
    }
    let shadow = egui::epaint::Shadow {
        blur: 24,
        offset: [0, 4],
        color: Color32::from_black_alpha(32),
        ..Default::default()
    };
    painter.add(shadow.as_shape(rect, 24));
    if opaque {
        fill_squircle(painter, rect, 24.0, palette.surface_container);
        return;
    }
    let screen = painter.ctx().screen_rect();
    let texture = TextureId::User(u64::MAX - 1);
    let mut path = egui::epaint::tessellator::Path::default();
    path.add_line_loop(&contour);
    let mut mesh = Mesh::with_texture(texture);
    path.fill_with_uv(
        1.0 / painter.pixels_per_point(),
        Color32::WHITE,
        texture,
        |point| ((point - screen.min) / screen.size()).to_pos2(),
        &mut mesh,
    );
    painter.add(mesh);
    fill_squircle(
        painter,
        rect,
        24.0,
        palette.surface_container.gamma_multiply(0.72),
    );
    let rim = if palette.dark { 32 } else { 120 };
    painter.add(Shape::closed_line(
        contour,
        Stroke::new(0.8_f32, Color32::from_white_alpha(rim)),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput};

    fn frame(ctx: &Context, options: &mut Options, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 600.0))),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| options.show(ctx));
    }

    fn click(ctx: &Context, options: &mut Options, x: f32, y: f32) {
        let pos = pos2(x, y);
        for pressed in [true, false] {
            frame(
                ctx,
                options,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        frame(ctx, options, vec![]);
    }

    fn launch(ctx: &Context, options: &mut Options, more: bool) {
        ctx.style_mut(|s| s.animation_time = 0.0);
        options.toggle(
            more,
            Rect::from_min_size(pos2(315.0, 10.0), vec2(44.0, 44.0)),
        );
        frame(ctx, options, vec![]);
        frame(ctx, options, vec![]);
    }

    #[test]
    fn more_keeps_independent_selections_until_outside_click() {
        let ctx = Context::default();
        let mut options = Options::default();
        launch(&ctx, &mut options, true);
        assert_eq!(options.state.multi, [false, true, true]);
        click(&ctx, &mut options, 240.0, 84.0);
        click(&ctx, &mut options, 240.0, 144.0);
        click(&ctx, &mut options, 240.0, 188.0);
        assert_eq!(options.state.single, 1);
        assert_eq!(options.state.multi, [true, false, true]);
        assert!(options.popup.is_some());
        click(&ctx, &mut options, 20.0, 400.0);
        assert!(options.popup.is_none());
    }

    #[test]
    fn tune_preserves_children_and_respects_collapse_setting() {
        let ctx = Context::default();
        let mut options = Options::default();
        launch(&ctx, &mut options, false);
        click(&ctx, &mut options, 240.0, 192.0);
        assert_eq!(options.popup.as_ref().unwrap().active(), Menu::View);
        click(&ctx, &mut options, 240.0, 308.0);
        assert_eq!(options.state.view, 1);
        assert!(options.popup.is_none());
        launch(&ctx, &mut options, false);
        click(&ctx, &mut options, 240.0, 144.0);
        assert!(!options.state.collapse);
        assert!(options.popup.is_none());
        launch(&ctx, &mut options, false);
        click(&ctx, &mut options, 240.0, 84.0);
        assert_eq!(options.state.sort, 1);
        click(&ctx, &mut options, 240.0, 244.0);
        click(&ctx, &mut options, 240.0, 360.0);
        assert_eq!(options.state.filter, 1);
        assert_eq!(options.popup.as_ref().unwrap().active(), Menu::Filter);
        click(&ctx, &mut options, 240.0, 252.0);
        assert_eq!(options.popup.as_ref().unwrap().active(), Menu::Tune);
        assert_eq!(options.state.view, 1);
    }
}
