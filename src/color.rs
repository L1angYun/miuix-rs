// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of basic/ColorPalette.kt and basic/ColorPicker.kt.

//! Preset colors and an HSV editor. Both keep the selected color's opacity.

use crate::{geometry::fill_squircle, motion::spring, theme::Palette};
use egui::{
    Color32, CursorIcon, EventFilter, Key, Mesh, PointerButton, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2, Widget, WidgetInfo, WidgetType, ecolor::Hsva, pos2, vec2,
};

/// Circular presets in a wrapping grid. The swatches contribute RGB only.
#[must_use = "add the palette to a Ui"]
pub struct ColorPalette<'a> {
    selected: &'a mut Color32,
    colors: &'a [Color32],
}

impl<'a> ColorPalette<'a> {
    pub fn new(selected: &'a mut Color32, colors: &'a [Color32]) -> Self {
        Self { selected, colors }
    }
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

impl Widget for ColorPalette<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        if self.colors.is_empty() {
            return ui.allocate_response(Vec2::ZERO, Sense::hover());
        }
        const PITCH: f32 = 42.0;
        const SIZE: f32 = 32.0;
        let columns =
            (((ui.available_width() + PITCH - SIZE) / PITCH) as usize).clamp(1, self.colors.len());
        let rows = self.colors.len().div_ceil(columns);
        let size = vec2((columns - 1) as f32, (rows - 1) as f32) * PITCH + Vec2::splat(SIZE);
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::hover());
        let palette = Palette::of(ui);
        let old = *self.selected;
        let mut items = Vec::with_capacity(self.colors.len());
        for (i, &color) in self.colors.iter().enumerate() {
            let offset = vec2((i % columns) as f32, (i / columns) as f32) * PITCH;
            let swatch = Rect::from_min_size(rect.min + offset, Vec2::splat(SIZE));
            let item = ui.interact(swatch, response.id.with(i), Sense::click());
            if item.clicked() {
                *self.selected = with_alpha(color, old.a());
            }
            items.push(item);
        }
        let selection = self
            .colors
            .iter()
            .position(|&c| with_alpha(c, old.a()) == *self.selected);
        for (index, item) in items.into_iter().enumerate() {
            let color = with_alpha(self.colors[index], 255);
            let selected = selection == Some(index);
            item.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    item.enabled(),
                    selected,
                    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b()),
                )
            });
            let center = item.rect.center();
            let radius = spring(
                ui,
                item.id.with("radius"),
                if item.is_pointer_button_down_on() {
                    13.6
                } else if item.hovered() {
                    16.8
                } else {
                    16.0
                },
            );
            ui.painter().circle_filled(center, radius, color);
            ui.painter()
                .circle_stroke(center, radius, Stroke::new(0.75_f32, palette.outline));
            if selected {
                ring(ui, center);
            }
            if item.has_focus() {
                ui.painter()
                    .circle_stroke(center, 19.0, Stroke::new(1.5_f32, palette.primary));
            }
            response |= item.on_hover_cursor(CursorIcon::PointingHand);
        }
        if old != *self.selected {
            response.mark_changed();
        }
        response
    }
}

/// An sRGB saturation/value field and hue strip. Arrow keys move the focused cursor.
/// Hue and saturation survive passing through gray or black, independently per picker.
#[must_use = "add the color picker to a Ui"]
pub struct ColorPicker<'a> {
    color: &'a mut Color32,
    width: Option<f32>,
}

impl<'a> ColorPicker<'a> {
    pub fn new(color: &'a mut Color32) -> Self {
        Self { color, width: None }
    }

    /// Override the available width. At least 52 points are reserved for the hue strip.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
}

#[derive(Clone, Copy)]
struct Selection {
    rgb: Color32,
    hsv: Hsva,
}

impl Selection {
    fn read(color: Color32, previous: Option<Self>) -> Self {
        if let Some(saved) = previous
            && saved.rgb == color
        {
            return saved;
        }
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        // Use HSV over the sRGB channels, not the linear-light conversion of Hsva::from(Color32).
        let mut hsv = Hsva::from_rgb([r, g, b].map(|x| f32::from(x) / 255.0));
        if let Some(saved) = previous {
            if hsv.s == 0.0 {
                hsv.h = saved.hsv.h;
            }
            if hsv.v == 0.0 {
                hsv.s = saved.hsv.s;
            }
        }
        Self { rgb: color, hsv }
    }
}

fn rgb(hsv: Hsva) -> Color32 {
    let [r, g, b] = hsv.to_rgb().map(|x| (x * 255.0).round() as u8);
    Color32::from_rgb(r, g, b)
}

fn ring(ui: &Ui, center: Pos2) {
    ui.painter().circle_stroke(
        center,
        7.0,
        Stroke::new(8.0_f32, Color32::from_black_alpha(45)),
    );
    ui.painter()
        .circle_stroke(center, 7.0, Stroke::new(6.0_f32, Color32::WHITE));
}

fn edit(ui: &Ui, part: &Response, hsv: &mut Hsva, hue: bool) {
    if !part.enabled() {
        return;
    }
    if (part.clicked_by(PointerButton::Primary)
        || part.dragged_by(PointerButton::Primary)
        || part.drag_stopped_by(PointerButton::Primary))
        && let Some(point) = part.interact_pointer_pos()
    {
        part.request_focus();
        let rect = part.rect;
        if hue {
            hsv.h = ((point.x - rect.left() - 13.0) / (rect.width() - 26.0)).clamp(0.0, 1.0);
        } else {
            hsv.s = ((point.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            hsv.v = ((rect.bottom() - point.y) / rect.height()).clamp(0.0, 1.0);
        }
    }
    if part.has_focus() {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                part.id,
                EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: !hue,
                    ..Default::default()
                },
            )
        });
        ui.input(|input| {
            let delta = |plus, minus| {
                (input.num_presses(plus) as f32 - input.num_presses(minus) as f32) * 0.01
            };
            let dx = delta(Key::ArrowRight, Key::ArrowLeft);
            if hue {
                hsv.h = (hsv.h + dx).clamp(0.0, 1.0);
            } else {
                hsv.s = (hsv.s + dx).clamp(0.0, 1.0);
                hsv.v = (hsv.v + delta(Key::ArrowUp, Key::ArrowDown)).clamp(0.0, 1.0);
            }
        });
        ui.painter().rect_stroke(
            part.rect.expand(2.0),
            15,
            Stroke::new(1.5_f32, Palette::of(ui).primary),
            StrokeKind::Outside,
        );
    }
}

// A single pair of triangles would interpolate the two diagonals differently.
// Sample the bilinear SV field in small quads and round the four corners.
fn field(ui: &Ui, rect: Rect, hue: f32) {
    let mut mesh = Mesh::default();
    const COLS: u32 = 16;
    const ROWS: u32 = 24;
    let radius = 14.0_f32;
    for row in 0..=ROWS {
        let t = row as f32 / ROWS as f32;
        let y = (1.0 - (t * std::f32::consts::PI).cos()) * 0.5;
        let dy = (radius - rect.height() * y.min(1.0 - y)).max(0.0);
        let inset = radius - (radius * radius - dy * dy).sqrt();
        for col in 0..=COLS {
            let x = inset + (rect.width() - 2.0 * inset) * col as f32 / COLS as f32;
            let color = rgb(Hsva::new(hue, x / rect.width(), 1.0 - y, 1.0));
            mesh.colored_vertex(rect.min + vec2(x, rect.height() * y), color);
            if row > 0 && col > 0 {
                let bottom = row * (COLS + 1) + col;
                let top = bottom - COLS - 1;
                mesh.add_triangle(top - 1, top, bottom);
                mesh.add_triangle(top - 1, bottom, bottom - 1);
            }
        }
    }
    ui.painter().add(mesh);
}

fn strip(ui: &Ui, rect: Rect) {
    fill_squircle(ui.painter(), rect, 13.0, Color32::RED);
    let mut mesh = Mesh::default();
    for i in 0..=6 {
        let t = i as f32 / 6.0;
        let x = rect.left() + 13.0 + (rect.width() - 26.0) * t;
        let color = rgb(Hsva::new(t, 1.0, 1.0, 1.0));
        mesh.colored_vertex(pos2(x, rect.top()), color);
        mesh.colored_vertex(pos2(x, rect.bottom()), color);
        if i > 0 {
            let n = 2 * i;
            mesh.add_triangle(n - 2, n, n + 1);
            mesh.add_triangle(n - 2, n + 1, n - 1);
        }
    }
    ui.painter().add(mesh);
}

impl Widget for ColorPicker<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let width = self.width.unwrap_or(ui.available_width());
        let width = if width.is_finite() {
            width.max(52.0)
        } else {
            260.0
        };
        let height = (width * 0.6).clamp(96.0, 180.0);
        let (rect, mut response) =
            ui.allocate_exact_size(vec2(width, height + 38.0), Sense::hover());
        let id = response.id.with("hsv");
        let mut state = Selection::read(*self.color, ui.data(|d| d.get_temp(id)));
        let before = state.hsv;
        let area = Rect::from_min_size(rect.min, vec2(width, height));
        let bar = Rect::from_min_size(rect.left_bottom() - vec2(0.0, 26.0), vec2(width, 26.0));
        let sv = ui.interact(area, id.with("sv"), Sense::click_and_drag());
        let hue = ui.interact(bar, id.with("hue"), Sense::click_and_drag());
        edit(ui, &sv, &mut state.hsv, false);
        edit(ui, &hue, &mut state.hsv, true);
        if before != state.hsv {
            state.rgb = with_alpha(rgb(state.hsv), self.color.a());
            if state.rgb != *self.color {
                *self.color = state.rgb;
                response.mark_changed();
            }
        }
        ui.data_mut(|d| d.insert_temp(id, state));
        let hsv = state.hsv;
        sv.widget_info(|| {
            WidgetInfo::labeled(WidgetType::ColorButton, sv.enabled(), "Saturation / value")
        });
        hue.widget_info(|| WidgetInfo::slider(hue.enabled(), f64::from(hsv.h) * 360.0, "Hue"));
        if ui.is_rect_visible(rect) {
            field(ui, area, hsv.h);
            strip(ui, bar);
            let center = area.min + vec2(width * hsv.s, height * (1.0 - hsv.v));
            ring(ui, area.shrink(11.0).clamp(center));
            ring(
                ui,
                pos2(bar.left() + 13.0 + (width - 26.0) * hsv.h, bar.center().y),
            );
        }
        response |= sv.on_hover_cursor(CursorIcon::Crosshair);
        response | hue.on_hover_cursor(CursorIcon::PointingHand)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Modifiers, RawInput};

    fn frame(
        ctx: &Context,
        click: Option<Pos2>,
        mut widget: impl FnMut(&mut Ui) -> Response,
    ) -> Response {
        let mut input = RawInput::default();
        if let Some(pos) = click {
            input.events.push(Event::PointerMoved(pos));
            for pressed in [true, false] {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        let mut result = None;
        let _ = ctx.run(input, |ctx| {
            result = Some(CentralPanel::default().show(ctx, &mut widget).inner);
        });
        result.unwrap()
    }

    #[test]
    fn palette_selects_rgb_preserving_alpha() {
        let ctx = Context::default();
        let mut color = Color32::from_black_alpha(121);
        let choices = [Color32::RED, Color32::BLUE];
        let mut draw = |pos| {
            frame(&ctx, pos, |ui| {
                ui.add(ColorPalette::new(&mut color, &choices))
            })
        };
        let second = draw(None).rect.right_center() - vec2(16.0, 0.0);
        assert!(draw(Some(second)).changed());
        assert!(!draw(Some(second)).changed());
        assert_eq!(color, Color32::from_rgba_unmultiplied(0, 0, 255, 121));
    }

    #[test]
    fn hue_chosen_at_black_survives_value_change() {
        let ctx = Context::default();
        let mut color = Color32::from_black_alpha(137);
        let mut draw = |pos| {
            frame(&ctx, pos, |ui| {
                ui.add(ColorPicker::new(&mut color).width(266.0))
            })
        };
        let rect = draw(None).rect;
        let green = rect.left_bottom() + vec2(93.0, -13.0);
        assert!(!draw(Some(green)).changed());
        assert!(draw(Some(rect.right_top() + vec2(-1.0, 1.0))).changed());
        assert_eq!(color.a(), 137);
        assert!(color.g() >= 135 && color.r() <= 2 && color.b() <= 2);
    }

    #[test]
    fn disabled_picker_is_read_only() {
        let ctx = Context::default();
        let mut color = Color32::RED;
        let mut draw = |pos| {
            frame(&ctx, pos, |ui| {
                ui.add_enabled(false, ColorPicker::new(&mut color).width(180.0))
            })
        };
        let pos = draw(None).rect.center();
        assert!(!draw(Some(pos)).changed());
        assert_eq!(color, Color32::RED);
    }
}
